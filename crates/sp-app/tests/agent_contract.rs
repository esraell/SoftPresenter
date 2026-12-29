//! The agent contract: what a program driving SoftPresenter through `sp` or its control socket is
//! told back, so that it can act on a reply without reading the window.
//!
//! Two kinds of test, each on a quiet copy of the app started for it (`SOFTPRESENTER_QUIET=1`),
//! with a data folder and a control socket of its own, in a temporary folder named `spac-…`:
//!
//! - **Pinning tests** (`today_…`) pass today. Each holds a reply an agent meets now and names
//!   the rule of the full-control plan that will change it: a row of §1.21 (where the window and
//!   the command disagree) or a rule of §4 (responses an agent can trust). When that change
//!   lands, the pinning test fails on purpose, and the contract test for the rule takes its place.
//! - **Contract tests** hold the replies as §4 says they are to be: one envelope (`ok`, `code`,
//!   `id`, `text`, `data.changed`, `data.state`, `warnings`), a code for each kind of refusal,
//!   exit codes from one table, the request's id echoed back, revisions and `if_rev`, and the
//!   state after a change, and `dry_run` (the policy kind: a change planned apart from made is
//!   still to come). One still to be built would be `#[ignore = "phase A"]` and fail today; run
//!   such with `cargo test -p sp-app --test agent_contract -- --ignored`.
//!
//! The launcher is a small copy of the one in `e2e.rs`, which keeps its helpers to itself. One
//! copy runs at a time, whatever `--test-threads` says. A copy is always quit when its test ends,
//! passed or failed: `menu Quit` through its own socket, and killed if it hasn't gone 30 seconds
//! later. Unlike e2e's, a test's folder is removed even when the test fails, as an ignored
//! contract test does until it is built. `SOFTPRESENTER_E2E=off` skips these tests too, and so does a Linux
//! computer with no display.

use std::io::{BufRead, BufReader, Read, Write};
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
#[cfg(windows)]
use uds_windows::UnixStream;

/// The program: the app, and `sp` too (the same program with a command after it). The one Cargo
/// built, unless `SOFTPRESENTER_E2E_APP` names another (as for the end-to-end tests).
static APP: LazyLock<String> = LazyLock::new(|| {
    std::env::var("SOFTPRESENTER_E2E_APP")
        .ok()
        .filter(|program| !program.is_empty())
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_softpresenter").to_owned())
});

/// The app's own limits on a quit.
#[path = "../src/quit_watch/limits.rs"]
mod quit_limits;

/// One copy at a time (AGENTS.md: run one instance at a time).
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// How long a copy may take to answer its first command: generous, for a cold start on a
/// computer that draws in software.
const START_WITHIN: Duration = Duration::from_secs(120);
/// How long a copy may take to close after `menu Quit` before it is killed: saving, and then as long as
/// the app gives itself. Longer where it may draw in software, which it never does on a Mac.
const QUIT_WITHIN: Duration =
    Duration::from_secs(quit_limits::at_most(!cfg!(target_os = "macos")).as_secs() + SAVING_WITHIN.as_secs());
/// What of that is for saving.
const SAVING_WITHIN: Duration = Duration::from_secs(10);
/// How long one command may take (the app answers within 15 seconds, or says it didn't).
const COMMAND_WITHIN: Duration = Duration::from_secs(45);
/// The longest a socket's path may be: the app refuses a longer one (`control::listen_at`).
const SOCKET_PATH_MOST: usize = 100;

// ---------------------------------------------------------------------------------------------
// The rules each pinning test names

const AUDIO_PREVIOUS: &str = "§1.21 `audio previous`";
const MADE_THINGS: &str = "§4.1 `data.changed`: what a command made, with its id";

/// The words every pinning test's failure carries: which rule changed the reply.
fn pinned(rule: &str) -> String {
    format!("today's reply, pinned by {rule}; once that rule is built, this test gives way to its contract test")
}

// ---------------------------------------------------------------------------------------------
// Skipping, said out loud

/// Why these tests are skipped on this computer, if they are, and whether somebody chose that
/// (`SOFTPRESENTER_E2E=off`, as for the end-to-end tests) or the computer can't run them (Linux
/// with no display).
fn skipped_here() -> Option<(String, bool)> {
    if let Ok(said) = std::env::var("SOFTPRESENTER_E2E")
        && switched_off(&said)
    {
        return Some((format!("SOFTPRESENTER_E2E={said}"), true));
    }
    let no_display = cfg!(all(unix, not(target_os = "macos")))
        && std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none();
    no_display
        .then(|| ("no display here (DISPLAY and WAYLAND_DISPLAY are unset); run them under xvfb-run".to_owned(), false))
}

/// Whether `SOFTPRESENTER_E2E` says the tests are off: `off`, `0`, `no` or `false`, with a reason
/// after it if one is given (`off (why)`).
fn switched_off(said: &str) -> bool {
    let first = said.split(|c: char| c.is_whitespace() || c == '(' || c == ':').find(|word| !word.is_empty());
    first.is_some_and(|word| matches!(word.to_ascii_lowercase().as_str(), "off" | "0" | "no" | "false"))
}

// ---------------------------------------------------------------------------------------------
// A run: a test's folder, and its turn

/// One test's folder (its copy's data folder and socket) and its turn: no other test's copy runs
/// while it is held. The folder is removed when the test ends, however it ends.
struct Run {
    name: &'static str,
    root: PathBuf,
    data: PathBuf,
    socket: PathBuf,
    /// Copies started so far in this run (a test may start a second on the same data).
    started: AtomicUsize,
    _turn: MutexGuard<'static, ()>,
}

impl Run {
    /// A run for the test `name`, or `None` (said) when the tests are skipped here.
    fn new(name: &'static str) -> Option<Run> {
        if let Some((why, chosen)) = skipped_here() {
            assert!(
                chosen || std::env::var_os("GITHUB_ACTIONS").is_none(),
                "{name}: these tests can't run here, and on GitHub a skip is a failure unless the job sets \
                 SOFTPRESENTER_E2E=off (why): {why}"
            );
            static SAID: Once = Once::new();
            SAID.call_once(|| {
                let _ = writeln!(std::io::stderr(), "agent_contract: skipped every test: {why}");
            });
            return None;
        }
        let turn = ONE_AT_A_TIME.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        // A short path, so the socket's stays under the limit: /tmp on a Mac and Linux, the
        // user's temporary folder on Windows, or the folder SOFTPRESENTER_E2E_FOLDER names.
        let base = match std::env::var_os("SOFTPRESENTER_E2E_FOLDER").filter(|folder| !folder.is_empty()) {
            Some(folder) => PathBuf::from(folder),
            None if cfg!(unix) => PathBuf::from("/tmp"),
            None => std::env::temp_dir(),
        };
        let root = base.join(format!("spac-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("the test's folder");
        // The socket's own folder is left for the app to make, for this user only.
        let socket = root.join("s").join("ctl.sock");
        assert!(
            socket.as_os_str().len() <= SOCKET_PATH_MOST,
            "the socket's path is too long for the app: {}",
            socket.display()
        );
        Some(Run { name, data: root.join("data"), root, socket, started: AtomicUsize::new(0), _turn: turn })
    }

    /// The program with this run's copy's variables, and nothing else of SoftPresenter's from the
    /// environment the tests run in: never the owner's library, log or socket.
    fn program(&self) -> Command {
        let mut command = Command::new(&*APP);
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("SOFTPRESENTER_") {
                command.env_remove(&name);
            }
        }
        command
            .env("SOFTPRESENTER_QUIET", "1")
            .env("SOFTPRESENTER_DATA", &self.data)
            .env("SOFTPRESENTER_CONTROL_SOCKET", &self.socket)
            .env("SOFTPRESENTER_LANGUAGE", "en")
            .stdin(Stdio::null());
        command
    }

    /// Starts a copy and waits until it answers.
    fn start(&self) -> Copy<'_> {
        self.start_with(&[])
    }

    /// Starts a copy with these variables set too (a test copy's switches), and waits until it
    /// answers.
    fn start_with(&self, set: &[(&str, &str)]) -> Copy<'_> {
        self.start_as(&[], set)
    }

    /// The same, with these words on its command line (`--screens-only`).
    fn start_as(&self, words: &[&str], set: &[(&str, &str)]) -> Copy<'_> {
        let number = self.started.fetch_add(1, Ordering::Relaxed);
        let out = self.root.join(format!("app-{number}.out"));
        let err = self.root.join(format!("app-{number}.err"));
        let mut program = self.program();
        program.args(words);
        for (name, value) in set {
            program.env(name, value);
        }
        let child = program
            .stdout(std::fs::File::create(&out).expect("the copy's output file"))
            .stderr(std::fs::File::create(&err).expect("the copy's error file"))
            .spawn()
            .unwrap_or_else(|e| panic!("could not start {}: {e}", *APP));
        let mut copy = Copy { run: self, child, exit: None };
        copy.wait_until_it_answers();
        copy
    }

    /// Runs `sp` with these words and `--json`, as a script would, and takes its answer as it
    /// comes: the exit code, and the reply if it is JSON (`Null` if it isn't).
    fn sp(&self, args: &[&str]) -> Answer {
        let mut command = self.program();
        command.args(args).arg("--json");
        let words = args.join(" ");
        let (status, stdout, stderr) = run_to_end(command, COMMAND_WITHIN);
        let Some(status) = status else {
            panic!("sp {words} took longer than {COMMAND_WITHIN:?}{}", self.context());
        };
        let reply = serde_json::from_str(stdout.trim()).unwrap_or(Value::Null);
        Answer { words, exit: status.code(), reply, stdout, stderr }
    }

    /// Sends one request straight to the copy's socket, as a JSON line, and reads the line it
    /// answers: what `sp` can't send (a request id, protocol version 3, `if_rev`).
    fn raw(&self, request: &Value) -> Value {
        let mut stream = UnixStream::connect(&self.socket)
            .unwrap_or_else(|e| panic!("could not reach the copy's socket: {e}{}", self.context()));
        let _ = stream.set_read_timeout(Some(COMMAND_WITHIN));
        stream.write_all(format!("{request}\n").as_bytes()).expect("the request written");
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).expect("the reply read");
        serde_json::from_str(line.trim())
            .unwrap_or_else(|e| panic!("the socket didn't answer {request} in JSON ({e}): {line:?}{}", self.context()))
    }

    /// The copy's log, as far as it has been written.
    fn log(&self) -> String {
        std::fs::read_to_string(self.data.join("SoftPresenter.log")).unwrap_or_default()
    }

    /// Whether the look at the library's files, every two seconds, read this song again. (A command
    /// that reads one says "its file changed outside SoftPresenter".)
    fn looked_at(&self, title: &str) -> bool {
        let read = format!("read {title} again");
        self.log().lines().any(|line| line.contains(&read) && line.contains(": changed outside SoftPresenter"))
    }

    /// The end of the log and of the copies' standard error, for a failure's message.
    fn context(&self) -> String {
        let tail = |text: &str, lines: usize| {
            let all: Vec<&str> = text.lines().collect();
            all[all.len().saturating_sub(lines)..].join("\n")
        };
        let mut said = format!("\n\n--- the test {} in {}", self.name, self.root.display());
        said.push_str(&format!("\n--- the end of the copy's log:\n{}", tail(&self.log(), 30)));
        for number in 0..self.started.load(Ordering::Relaxed) {
            let err = std::fs::read_to_string(self.root.join(format!("app-{number}.err"))).unwrap_or_default();
            if !err.trim().is_empty() {
                said.push_str(&format!("\n--- the end of copy {number}'s standard error:\n{}", tail(&err, 15)));
            }
        }
        said
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// What `sp … --json` gave back.
#[derive(Debug)]
struct Answer {
    words: String,
    /// The exit code (`None` if a signal ended it).
    exit: Option<i32>,
    /// The reply, or `Null` when what it wrote isn't JSON.
    reply: Value,
    stdout: String,
    stderr: String,
}

impl Answer {
    fn ok(&self) -> bool {
        self.reply["ok"].as_bool() == Some(true)
    }

    fn text(&self) -> &str {
        self.reply["text"].as_str().unwrap_or_default()
    }

    fn data(&self) -> &Value {
        &self.reply["data"]
    }

    /// The reply's own fields, by name.
    fn fields(&self) -> Vec<&str> {
        self.reply.as_object().map(|fields| fields.keys().map(String::as_str).collect()).unwrap_or_default()
    }
}

// ---------------------------------------------------------------------------------------------
// A copy of the app, running

/// A copy that is running. However its test ends, it is quit: `menu Quit` through its own socket,
/// then killed if it hasn't gone in time.
struct Copy<'a> {
    run: &'a Run,
    child: Child,
    exit: Option<ExitStatus>,
}

impl Copy<'_> {
    fn wait_until_it_answers(&mut self) {
        let began = Instant::now();
        loop {
            if let Ok(Some(status)) = self.child.try_wait() {
                self.exit = Some(status);
                panic!("the copy stopped before it answered ({status}){}", self.run.context());
            }
            let mut command = self.run.program();
            command.args(["status", "--json"]);
            let (status, stdout, _) = run_to_end(command, COMMAND_WITHIN);
            if status.is_some_and(|status| status.success()) && stdout.contains("\"ok\": true") {
                return;
            }
            if began.elapsed() > START_WITHIN {
                self.kill();
                panic!("the copy didn't answer within {START_WITHIN:?}{}", self.run.context());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn sp(&self, args: &[&str]) -> Answer {
        self.run.sp(args)
    }

    /// `sp` with these words, which must be done: a test's own steps, the same before and after
    /// the contract.
    fn ok(&self, args: &[&str]) -> Answer {
        let answer = self.run.sp(args);
        assert!(
            answer.ok() && answer.exit == Some(0),
            "sp {} was refused: {} (exit {:?}){}",
            answer.words,
            answer.reply,
            answer.exit,
            self.run.context()
        );
        answer
    }

    fn raw(&self, request: &Value) -> Value {
        self.run.raw(request)
    }

    /// Quits the copy as a person would (`menu Quit`), and waits for it to go.
    fn quit(mut self) {
        self.ask_to_quit();
        if self.wait_exit(QUIT_WITHIN).is_none() {
            self.kill();
            panic!("the copy hadn't quit {QUIT_WITHIN:?} after menu Quit; it was killed{}", self.run.context());
        }
    }

    /// `menu Quit` through its own socket, whatever it answers (a copy already closing may not).
    fn ask_to_quit(&self) {
        let mut command = self.run.program();
        command.args(["menu", "Quit"]);
        let _ = run_to_end(command, Duration::from_secs(20));
    }

    fn wait_exit(&mut self, within: Duration) -> Option<ExitStatus> {
        if let Some(status) = self.exit {
            return Some(status);
        }
        let began = Instant::now();
        while began.elapsed() < within {
            if let Ok(Some(status)) = self.child.try_wait() {
                self.exit = Some(status);
                return Some(status);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    fn kill(&mut self) {
        let _ = self.child.kill();
        self.exit = self.child.wait().ok();
    }
}

impl Drop for Copy<'_> {
    /// A copy still running when its test ends (a failed assertion) is quit, then killed.
    fn drop(&mut self) {
        if self.exit.is_some() {
            return;
        }
        self.ask_to_quit();
        if self.wait_exit(QUIT_WITHIN).is_none() {
            let _ = writeln!(std::io::stderr(), "agent_contract: {}: the copy didn't quit; killed it", self.run.name);
            self.kill();
        }
    }
}

/// Runs a command to its end; gives up (and kills it) after `within`. The exit status (`None`
/// when it took too long) and what it wrote.
fn run_to_end(mut command: Command, within: Duration) -> (Option<ExitStatus>, String, String) {
    let began = Instant::now();
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().unwrap_or_else(|e| panic!("could not run {}: {e}", *APP));
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_string(&mut text);
            }
            text
        })
    };
    let out = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let err = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if began.elapsed() < within => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    (status, out.join().unwrap_or_default(), err.join().unwrap_or_default())
}

// ---------------------------------------------------------------------------------------------
// Reading the copy back

/// The words of a song's slide (from 1), as `slides SONG` lists them.
fn words_of(copy: &Copy<'_>, song: &str, slide: usize) -> String {
    let slides = copy.ok(&["slides", song]);
    slides.data()[slide - 1]["words"].as_str().unwrap_or_default().to_owned()
}

/// The titles of the library's songs, as `songs` lists them.
fn song_titles(copy: &Copy<'_>) -> Vec<String> {
    let songs = copy.ok(&["songs"]);
    songs.data().as_array().into_iter().flatten().filter_map(|song| song["title"].as_str().map(str::to_owned)).collect()
}

/// A song's entry in `songs`.
fn song_entry(copy: &Copy<'_>, title: &str) -> Value {
    let songs = copy.ok(&["songs"]);
    let found = songs.data().as_array().into_iter().flatten().find(|song| song["title"] == title).cloned();
    found.unwrap_or_else(|| panic!("no song {title} in {}", songs.reply))
}

/// The titles of a playlist's items.
fn titles_in(copy: &Copy<'_>, playlist: &str) -> Vec<String> {
    let items = copy.ok(&["playlist", playlist]);
    items.data().as_array().into_iter().flatten().filter_map(|item| item["title"].as_str().map(str::to_owned)).collect()
}

/// A timer's entry in `timers`.
fn timer(copy: &Copy<'_>, name: &str) -> Value {
    let timers = copy.ok(&["timers"]);
    let found = timers.data().as_array().into_iter().flatten().find(|one| one["name"] == name).cloned();
    found.unwrap_or_else(|| panic!("no timer {name} in {}", timers.reply))
}

/// The file in the copy's Songs folder that holds these words.
fn song_file_with(data: &Path, words: &str) -> Option<PathBuf> {
    std::fs::read_dir(data.join("Songs"))
        .ok()?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ending| ending == "sppres"))
        .find(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains(words)))
}

/// A copy with the song River on screen, read from its file at the start, whose file has since
/// been changed outside the app: a change to it is made in the app, and not saved over the file.
fn a_copy_whose_song_changed_outside(run: &Run) -> Copy<'_> {
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    copy.quit();
    let copy = run.start();
    copy.ok(&["go", "River", "1"]);
    let file = song_file_with(&run.data, "The river flows").expect("River's file");
    let text = std::fs::read_to_string(&file).expect("River's file");
    std::fs::write(&file, text.replace("The river flows", "The river turned, outside")).expect("changed outside");
    copy
}

// ---------------------------------------------------------------------------------------------
// Pinning tests: the replies agents meet today

/// The question a song changed outside waits with, answered Reload while a slide the file changes is
/// open in the editor: refused, and the question stays; the editor closed, the file is read.
#[test]
fn a_changed_songs_question_answered_reload_leaves_the_slide_in_the_editor() {
    let Some(run) = Run::new("a_changed_songs_question_answered_reload_leaves_the_slide_in_the_editor") else { return };
    let copy = a_copy_whose_song_changed_outside(&run);
    // Edit opens the song chosen in the window, which `go` leaves as it was.
    copy.ok(&["select", "River"]);
    copy.ok(&["view", "edit"]);
    let began = Instant::now();
    let question = loop {
        let listed = copy.ok(&["notices"]).data().clone();
        let open = copy.sp(&["pick", "1"]).text().contains("The Edit view is open");
        let found =
            listed.as_array().into_iter().flatten().find(|notice| notice.to_string().contains("outside:reload"));
        if let (Some(notice), true) = (found, open) {
            break notice["id"].as_u64().expect("its number").to_string();
        }
        assert!(began.elapsed() < Duration::from_secs(30), "no question, or no editor: {listed}{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    };
    let answer = ["notices", "answer", &question, "outside:reload"];
    let refused = copy.sp(&answer);
    assert_eq!(refused.reply["code"], "editing_at_computer", "{refused:?}");
    assert!(refused.text().contains("Slide 1 of River is open in the editor"), "{refused:?}");
    assert_eq!(words_of(&copy, "River", 1), "The river flows", "nothing read");
    copy.ok(&["view", "service"]);
    let began = Instant::now();
    while !copy.sp(&answer).ok() {
        assert!(began.elapsed() < Duration::from_secs(20), "never answered{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(words_of(&copy, "River", 1), "The river turned, outside");
    copy.quit();
}

/// `sp menu Bold` with no editor open: the window does nothing, and the command says so, with the
/// code `nothing_done` (exit 5), the slide as it was.
#[test]
fn a_menu_item_with_nothing_to_act_on_answers_nothing_done() {
    let Some(run) = Run::new("a_menu_item_with_nothing_to_act_on_answers_nothing_done") else { return };
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    let before = copy.ok(&["slide", "River", "1"]).data().clone();
    let chosen = copy.sp(&["menu", "Bold"]);
    assert!(!chosen.ok() && chosen.exit == Some(5), "§4.1: nothing was done: {chosen:?}");
    assert_eq!(chosen.reply["code"], "nothing_done", "§4.1: {chosen:?}");
    let after = copy.ok(&["slide", "River", "1"]).data().clone();
    assert_eq!(after, before, "nothing changed");
    copy.quit();
}

/// §1.21: `slide style keys` offers the values `slide style` takes, and every one it offers is
/// taken.
#[test]
fn slide_style_keys_offers_the_values_slide_style_takes() {
    let Some(run) = Run::new("slide_style_keys_offers_the_values_slide_style_takes") else { return };
    let copy = run.start();
    let keys = copy.ok(&["slide", "style", "keys"]);
    assert!(!keys.text().contains("small_caps") && !keys.text().contains("line_returns_as_slashes"), "{keys:?}");
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    for (key, values) in [
        ("caps", "none|all_caps|lowercase|title_case|start_case"),
        ("line_transform", "none|remove_line_returns|replace_line_returns|one_word_per_line|one_character_per_line"),
    ] {
        assert!(keys.text().contains(&format!("{key}={values}")), "{key}: {keys:?}");
        for value in values.split('|') {
            copy.ok(&["slide", "style", "River", "1", &format!("{key}={value}")]);
        }
    }
    copy.quit();
}

/// §1.21: `help settings` offers the keys `settings set` takes: not `start_with=` and
/// `start_audience=` (macros now, refused), and `interface_size=` and `slide_size=`, taken.
#[test]
fn the_settings_help_offers_the_keys_settings_set_takes() {
    let Some(run) = Run::new("the_settings_help_offers_the_keys_settings_set_takes") else { return };
    let copy = run.start();
    let help = copy.ok(&["help", "settings"]);
    assert!(!help.text().contains("start_with=") && !help.text().contains("start_audience="), "{help:?}");
    assert!(help.text().contains("interface_size=") && help.text().contains("slide_size="), "{help:?}");
    for (refused, now) in [("start_with=nothing", "is a macro now"), ("start_audience=off", "is a macro step now")] {
        let answer = copy.sp(&["settings", "set", refused]);
        assert!(!answer.ok() && answer.text().contains(now), "{refused}: {answer:?}");
    }
    copy.ok(&["settings", "set", "interface_size=100"]);
    copy.ok(&["settings", "set", "slide_size=medium"]);
    copy.quit();
}

/// §1.21: `settings set slide_size=` chooses the slides' size as View › Size does, and `columns=`
/// takes no more than the slides are drawn across (two to seven).
#[test]
fn the_slides_size_is_chosen_as_view_size_chooses_it() {
    let Some(run) = Run::new("the_slides_size_is_chosen_as_view_size_chooses_it") else { return };
    let copy = run.start();
    copy.ok(&["settings", "set", "slide_size=large"]);
    let settings = copy.ok(&["settings"]);
    assert_eq!(settings.data()["slide_size"], "large", "{}", settings.reply);
    assert!(settings.text().contains("large slides"), "{settings:?}");
    copy.ok(&["settings", "set", "columns=4"]);
    let settings = copy.ok(&["settings"]);
    assert!(settings.data()["slide_size"].is_null(), "columns takes the size's place: {}", settings.reply);
    assert!(settings.text().contains("4 across"), "{settings:?}");
    for refused in ["slide_size=huge", "columns=12", "columns=1"] {
        let answer = copy.sp(&["settings", "set", refused]);
        assert!(!answer.ok(), "{refused}: {answer:?}");
    }
    copy.quit();
}

/// §1.21: the command takes any text on one line as the CCLI licence, as the window's field does.
#[test]
fn the_command_takes_a_ccli_licence_of_any_text_as_the_window_does() {
    let Some(run) = Run::new("the_command_takes_a_ccli_licence_of_any_text") else { return };
    let copy = run.start();
    copy.ok(&["settings", "set", "ccli_licence=CSPL-12345"]);
    let settings = copy.ok(&["settings"]);
    assert_eq!(settings.data()["ccli_licence"], "CSPL-12345", "{}", settings.reply);
    let refused = copy.sp(&["settings", "set", "ccli_licence=12\n34"]);
    assert_eq!(refused.reply["code"], "bad_request", "a line break is refused: {refused:?}");
    copy.quit();
}

/// §1.21: `timer set` changes a timer as its settings in the window do: a new length keeps it
/// running; another kind starts it again, stopped.
#[test]
fn timer_set_keeps_a_running_timer_running_given_a_new_length_as_the_window_does() {
    let Some(run) = Run::new("timer_set_keeps_a_running_timer_running_given_a_new_length") else { return };
    let copy = run.start();
    copy.ok(&["timer", "new", "Sermon", "countdown", "30:00"]);
    copy.ok(&["timer", "start", "Sermon"]);
    let set = copy.ok(&["timer", "set", "Sermon", "countdown", "20:00"]);
    assert!(set.text().contains("keeps running"), "{set:?}");
    let after = timer(&copy, "Sermon");
    assert_eq!(after["running"], true, "the same kind, a new length, and it runs on: {after}");
    let set = copy.ok(&["timer", "set", "Sermon", "up"]);
    assert!(set.text().contains("stopped at its start"), "{set:?}");
    let after = timer(&copy, "Sermon");
    assert_eq!(after["running"], false, "another kind starts it again, stopped: {after}");
    copy.quit();
}

/// §1.21: words shown with `message show --text` stay until taken off, as the Messages tab's
/// field shows them, whatever leave time the message they are kept in was given.
#[test]
fn typed_words_stay_on_screen_until_taken_off_as_the_window_shows_them() {
    let Some(run) = Run::new("typed_words_stay_on_screen_until_taken_off") else { return };
    let copy = run.start();
    copy.ok(&["message", "show", "--text", "Welcome"]);
    copy.ok(&["message", "set", "Quick message", "leaves=10"]);
    copy.ok(&["message", "show", "--text", "Parents to the nursery, please"]);
    let messages = copy.ok(&["messages"]);
    let quick = messages.data().as_array().into_iter().flatten().find(|one| one["quick"] == true).cloned();
    let quick = quick.unwrap_or_else(|| panic!("no quick message in {}", messages.reply));
    assert_eq!(quick["text"], "Parents to the nursery, please", "{quick}");
    assert_eq!(quick["showing"], true, "{quick}");
    assert!(quick["leaves_after"].is_null(), "typed words stay until taken off: {quick}");
    copy.quit();
}

/// §1.21: `message hide NAME` takes off that message only, as its card in the Messages tab does;
/// `message hide` whatever message is up, as the typed field's Take off does.
#[test]
fn message_hide_takes_off_the_message_named_only_as_the_window_does() {
    let Some(run) = Run::new("message_hide_takes_off_the_message_named_only") else { return };
    let copy = run.start();
    copy.ok(&["message", "new", "Parking", "A car has its lights on"]);
    copy.ok(&["message", "new", "Nursery", "Parents to the nursery, please"]);
    let showing = |name: &str| {
        let messages = copy.ok(&["messages"]);
        let found = messages.data().as_array().into_iter().flatten().find(|one| one["name"] == name).cloned();
        found.unwrap_or_else(|| panic!("no message {name} in {}", messages.reply))["showing"] == true
    };
    copy.ok(&["message", "show", "Parking"]);
    let other = copy.ok(&["message", "hide", "Nursery"]);
    assert!(other.text().contains("isn't on the screens"), "{other:?}");
    assert!(showing("Parking"), "another message's hide leaves Parking up");
    copy.ok(&["message", "hide", "Parking"]);
    assert!(!showing("Parking"), "Parking is off");
    copy.ok(&["message", "show", "Nursery"]);
    copy.ok(&["message", "hide"]);
    assert!(!showing("Nursery"), "message hide takes off whatever is up");
    let nothing = copy.ok(&["message", "hide"]);
    assert!(nothing.text().contains("No message is on the screens"), "{nothing:?}");
    copy.quit();
}

/// §1.21: there is always one audience screen, as the Screens window greys its − for the only one
/// (`bad_request`); a stage screen may go. A screen added goes nowhere until told where, as the
/// window's + adds one.
#[test]
fn screens_keep_one_audience_screen_and_a_new_one_goes_nowhere_as_the_window_does() {
    let Some(run) = Run::new("screens_keep_one_audience_screen_and_a_new_one_goes_nowhere") else { return };
    let copy = run.start();
    let audience = || -> Vec<String> {
        let screens = copy.ok(&["screens"]);
        let list = screens.data().as_array().cloned().unwrap_or_default();
        list.iter()
            .filter(|one| one["kind"] == "audience")
            .map(|one| one["name"].as_str().unwrap_or("").to_owned())
            .collect()
    };
    let first = audience();
    assert_eq!(first.len(), 1, "one audience screen to start with: {first:?}");
    let added = copy.ok(&["screen", "add", "stage", "Band"]);
    assert!(added.text().contains("goes nowhere yet"), "{added:?}");
    let on = copy.ok(&["screen", "add", "stage", "Choir", "on", "window"]);
    assert!(on.text().contains("on a window"), "{on:?}");
    let refused = copy.sp(&["screen", "delete", &first[0], "--yes"]);
    assert!(!refused.ok(), "the only audience screen stays: {refused:?}");
    assert_eq!(refused.reply["code"], "bad_request", "{refused:?}");
    assert_eq!(refused.exit, Some(2), "{refused:?}");
    let refused = copy.sp(&["screen", "set", &first[0], "kind=stage"]);
    assert_eq!(refused.reply["code"], "bad_request", "nor is it made a stage screen: {refused:?}");
    copy.ok(&["screen", "delete", "Band", "--yes"]);
    copy.ok(&["screen", "add", "audience", "Lobby", "on", "window"]);
    copy.ok(&["screen", "delete", &first[0], "--yes"]);
    assert_eq!(audience(), ["Lobby"], "with another, the first may go");
    copy.quit();
}

/// §1.21: the main theme may be deleted, as the window's Delete lets it; the built-in theme is
/// the main theme then.
#[test]
fn the_main_theme_may_be_deleted_as_the_window_lets_it() {
    let Some(run) = Run::new("the_main_theme_may_be_deleted_as_the_window_lets_it") else { return };
    let copy = run.start();
    // A theme of its own (the Built-in theme is never deleted, for a reason of its own).
    copy.ok(&["theme", "duplicate", "1", "as", "Sunday Look"]);
    copy.ok(&["theme", "main", "Sunday Look"]);
    let asked = copy.sp(&["theme", "delete", "Sunday Look"]);
    assert!(!asked.ok() && asked.text().contains("built-in theme instead"), "the ask says so: {asked:?}");
    let deleted = copy.ok(&["theme", "delete", "Sunday Look", "--yes"]);
    assert!(deleted.text().contains("the built-in theme is the main theme now"), "{deleted:?}");
    let themes = copy.ok(&["themes"]);
    assert!(!themes.text().contains("Sunday Look"), "the theme is gone: {themes:?}");
    copy.quit();
}

/// §1.21: `bible rows` chooses the translations as the page does: four at most, each Bible once
/// (`bad_request`), and nothing changes when refused.
#[test]
fn bible_rows_keep_the_pages_limits_as_the_window_does() {
    let Some(run) = Run::new("bible_rows_keep_the_pages_limits") else { return };
    let copy = run.start();
    let before = copy.ok(&["bible", "rows"]).data().clone();
    let twice = copy.sp(&["bible", "rows", "KJV", "KJV"]);
    assert_eq!(twice.reply["code"], "bad_request", "a Bible twice: {twice:?}");
    let five = copy.sp(&["bible", "rows", "KJV", "KJV", "KJV", "KJV", "KJV"]);
    assert_eq!(five.reply["code"], "bad_request", "five rows: {five:?}");
    assert!(five.text().contains("at most"), "{five:?}");
    assert_eq!(copy.ok(&["bible", "rows"]).data(), &before, "nothing changed");
    copy.ok(&["bible", "rows", "KJV"]);
    let after = copy.ok(&["bible", "rows"]).data().clone();
    assert_eq!(after.as_array().map(Vec::len), Some(1), "{after}");
    copy.quit();
}

/// §1.21: another template for the main theme's Bible slides points the translations at its boxes,
/// as choosing one in Bible Options does: a second translation with no box there shows nowhere.
#[test]
fn another_bible_template_for_the_main_theme_gives_the_boxes_out_again_as_the_window_does() {
    let Some(run) = Run::new("another_bible_template_gives_the_boxes_out_again") else { return };
    let copy = run.start();
    copy.ok(&["theme", "duplicate", "1", "as", "Sunday Look"]);
    copy.ok(&["theme", "main", "Sunday Look"]);
    copy.ok(&["bible", "rows", "KJV", "SYN"]);
    let rows = copy.ok(&["bible", "rows"]);
    assert!(rows.data()[1].as_str().is_some_and(|row| row.ends_with("words in Translation")), "{}", rows.reply);
    copy.ok(&["theme", "template", "Sunday Look", "One language", "for=bible"]);
    let rows = copy.ok(&["bible", "rows"]);
    assert!(rows.data()[0].as_str().is_some_and(|row| row.ends_with("words in Main")), "{}", rows.reply);
    assert!(rows.data()[1].as_str().is_some_and(|row| row.ends_with("not shown")), "{}", rows.reply);
    copy.quit();
}

/// §1.21: `bible REFERENCE` without `--show` leaves the operator's window as it is: an Edit view
/// open at the computer stays open (a command never takes the operator's view).
#[test]
fn a_passage_looked_up_leaves_the_operators_edit_view_open() {
    let Some(run) = Run::new("a_passage_looked_up_leaves_the_operators_edit_view_open") else { return };
    let copy = run.start();
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    copy.ok(&["view", "edit"]);
    // `redo` takes the Edit view's step while it is open, and changes nothing either way here.
    let editing = || copy.ok(&["redo"]).text().contains("Edit view");
    let began = Instant::now();
    while !editing() {
        assert!(began.elapsed() < Duration::from_secs(20), "the Edit view never opened");
        std::thread::sleep(Duration::from_millis(100));
    }
    let looked = copy.ok(&["bible", "John 3:16"]);
    assert!(looked.text().contains("on the Bible page"), "{looked:?}");
    copy.ok(&["bible", "John 3:17", "--add", "to", "Sunday"]);
    assert!(editing(), "the Edit view is still open");
    copy.quit();
}

/// A command that changes the slide or the theme's template open in an editor leaves the operator
/// typing there, with the selection where it was (a prop and a stage layout: tested in
/// `commands::object_rows`).
#[test]
fn a_change_to_what_an_editor_has_open_leaves_the_operator_typing() {
    let Some(run) = Run::new("a_change_to_what_an_editor_has_open_leaves_the_operator_typing") else { return };
    let targets: [(&str, &[&str]); 2] =
        [("edit", &["slide", "River", "1"]), ("themes", &["template", "Sunday Look", "1"])];
    for (view, target) in targets {
        let copy = run.start_with(&[("SOFTPRESENTER_TYPING_IN", "Typed")]);
        if view == "edit" {
            copy.ok(&["song", "new", "River", "--words", "The river flows"]);
            copy.ok(&["theme", "duplicate", "1", "as", "Sunday Look"]);
            copy.ok(&["theme", "main", "Sunday Look"]);
        }
        let object = |verb: &str, rest: &[&str]| {
            copy.ok(&[&["object", verb], target, rest].concat());
        };
        // The log's lines since this copy started, of what is typed in.
        let from = run.log().len();
        let said = || -> Vec<String> {
            let log = run.log();
            let lines = log.get(from..).unwrap_or_default().lines();
            lines.filter_map(|line| Some(line.split_once("Testing aid: ")?.1.to_owned())).collect()
        };
        let wait_for = |count: usize| -> String {
            let began = Instant::now();
            loop {
                let lines = said();
                if let Some(line) = lines.iter().find(|line| line.ends_with(&format!("of {count} objects"))) {
                    return line.clone();
                }
                assert!(
                    began.elapsed() < Duration::from_secs(20),
                    "{view}: {count} objects: {lines:?}{}",
                    run.context()
                );
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        object("add", &["text", "Words being typed", "name=Typed"]);
        let listed = copy.ok(&[&["object", "list"], target].concat());
        let count = listed.data()["objects"].as_array().expect("its objects").len();
        copy.ok(&["view", view]);
        assert_eq!(wait_for(count), format!("typing in Typed, 2 to 5 selected, of {count} objects"));
        object("add", &["shape", "name=Bar"]);
        assert_eq!(wait_for(count + 1), format!("typing in Typed, 2 to 5 selected, of {} objects", count + 1));
        object("delete", &["Bar"]);
        object("set", &["Typed", "size=90"]);
        copy.ok(&["status"]);
        assert!(said().iter().all(|line| line.starts_with("typing in Typed, 2 to 5 selected")), "{view}: {:?}", said());
        copy.quit();
    }
}

/// What the log has said, from `from` on, of the box typed in (`SOFTPRESENTER_TYPING_IN`).
fn typing_said(run: &Run, from: usize) -> Vec<String> {
    let log = run.log();
    let lines = log.get(from..).unwrap_or_default().lines();
    lines.filter_map(|line| Some(line.split_once("Testing aid: ")?.1.to_owned())).collect()
}

/// Waits until the slide or template open in the editor has `count` objects, as last said there.
fn wait_for_objects(run: &Run, from: usize, count: usize) {
    let began = Instant::now();
    loop {
        let said = typing_said(run, from);
        if said.last().is_some_and(|line| line.ends_with(&format!("of {count} objects"))) {
            return;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "never {count} objects: {said:?}{}", run.context());
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// While the operator types on a slide, commands move it and delete others, and he types on;
/// deleting that slide or the box he types in, and reading the song again with other words there,
/// is refused, and nothing is changed. Undo in the editor of a command's change to that slide
/// takes it off the slide there too, and Redo puts it back.
#[test]
fn commands_leave_the_operator_typing_on_his_slide() {
    let Some(run) = Run::new("commands_leave_the_operator_typing_on_his_slide") else { return };
    let copy = run.start_with(&[("SOFTPRESENTER_TYPING_IN", "Typed")]);
    copy.ok(&["song", "new", "River", "--words", "Alder\n\nBirch\n\nCedar"]);
    copy.ok(&["object", "add", "slide", "River", "1", "text", "Words being typed", "name=Typed"]);
    let listed = copy.ok(&["object", "list", "slide", "River", "1"]);
    let count = listed.data()["objects"].as_array().expect("its objects").len();
    let from = run.log().len();
    copy.ok(&["view", "edit"]);
    wait_for_objects(&run, from, count);
    let refused = |words: &[&str], why: &str| {
        let before = copy.ok(&["song", "text", "River"]).text().to_owned();
        let refused = copy.sp(words);
        assert!(!refused.ok() && refused.exit == Some(5), "{words:?}: {refused:?}");
        assert_eq!(refused.reply["code"], "editing_at_computer", "{words:?}: {refused:?}");
        assert!(refused.text().contains(why), "{words:?}: {refused:?}");
        assert_eq!(copy.ok(&["song", "text", "River"]).text(), before, "{words:?}: nothing changed");
    };
    copy.ok(&["slide", "move", "River", "1", "to", "3"]);
    refused(&["slide", "delete", "River", "3"], "Slide 3 of River is open in the editor");
    copy.ok(&["slide", "delete", "River", "1"]);
    refused(&["slide", "delete", "River", "2"], "Slide 2 of River is open in the editor");
    refused(&["object", "delete", "slide", "River", "2", "Typed"], "Typed is being edited at the computer");

    copy.ok(&["object", "add", "slide", "River", "2", "shape", "name=Bar"]);
    wait_for_objects(&run, from, count + 1);
    copy.ok(&["menu", "Undo"]);
    wait_for_objects(&run, from, count);
    copy.ok(&["menu", "Redo"]);
    wait_for_objects(&run, from, count + 1);

    // Its file as the app wrote it: read again, nothing changes in the editor.
    copy.ok(&["song", "reload", "River", "--now"]);
    let file = song_file_with(&run.data, "Words being typed").expect("River's file");
    let text = std::fs::read_to_string(&file).expect("River's file");
    std::fs::write(&file, text.replace("Words being typed", "Words from elsewhere")).expect("changed outside");
    refused(&["song", "reload", "River", "--now"], "Slide 2 of River is open in the editor");

    copy.ok(&["status"]);
    let said = typing_said(&run, from);
    assert!(said.iter().all(|line| line.starts_with("typing in Typed, 2 to 5 selected")), "{said:?}");
    copy.quit();
}

/// `theme box` on the theme open in the Theme Editor is what the operator's next change there goes
/// on from: it doesn't put the box back as it was.
#[test]
fn the_theme_editors_next_change_keeps_what_a_command_changed() {
    let Some(run) = Run::new("the_theme_editors_next_change_keeps_what_a_command_changed") else { return };
    let copy = run.start_with(&[("SOFTPRESENTER_TYPING_IN", "Typed")]);
    copy.ok(&["theme", "duplicate", "1", "as", "Sunday Look"]);
    copy.ok(&["theme", "main", "Sunday Look"]);
    copy.ok(&["object", "add", "template", "Sunday Look", "1", "text", "Words being typed", "name=Typed"]);
    let objects = || {
        let listed = copy.ok(&["object", "list", "template", "Sunday Look", "1"]);
        listed.data()["objects"].as_array().expect("its objects").len()
    };
    let boxes = || copy.ok(&["theme", "templates", "Sunday Look"]).data()["templates"][0]["boxes"].clone();
    let (count, before) = (objects(), boxes());
    let from = run.log().len();
    copy.ok(&["view", "themes"]);
    wait_for_objects(&run, from, count);
    copy.ok(&["theme", "box", "Sunday Look", "1", "1", "size=61"]);
    let changed = boxes();
    assert_ne!(changed, before);
    copy.ok(&["menu", "InsertText"]);
    let began = Instant::now();
    while objects() != count + 1 {
        assert!(began.elapsed() < Duration::from_secs(20), "the text was never added{}", run.context());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(boxes(), changed, "the editor's change went on from the command's");
    copy.quit();
}

/// While the operator types in a template, a prop or a stage layout, commands and their undo
/// change the ones beside it and he types on; what would delete the open one is refused.
#[test]
fn commands_leave_the_operator_typing_in_a_template_prop_or_stage_layout() {
    let Some(run) = Run::new("commands_leave_the_operator_typing_in_a_template_prop_or_stage_layout") else { return };
    for (edit, new, target, delete, renamed) in [
        (
            "themes",
            &["theme", "duplicate", "1", "as", "Look"][..],
            "template",
            &["theme", "template", "delete"][..],
            "2",
        ),
        ("props", &["prop", "new", "Look"][..], "prop", &["prop", "delete"][..], "Other"),
        ("stage", &["stage", "layout", "new", "Look"][..], "stage", &["stage", "layout", "delete"][..], "Other"),
    ] {
        let env: &[(&str, &str)] = match edit {
            "themes" => &[("SOFTPRESENTER_TYPING_IN", "Typed")],
            "props" => &[("SOFTPRESENTER_TYPING_IN", "Typed"), ("SOFTPRESENTER_EDIT", "props")],
            _ => &[("SOFTPRESENTER_TYPING_IN", "Typed"), ("SOFTPRESENTER_EDIT", "stage")],
        };
        // Made in a run before, so that it is there when the editor opens on the first of them.
        let copy = run.start();
        copy.ok(new);
        match edit {
            "themes" => {
                copy.ok(&["theme", "main", "Look"]);
            }
            "props" => {
                copy.ok(&["prop", "new", "Other"]);
            }
            _ => {
                copy.ok(&["stage", "layout", "new", "Other"]);
                copy.ok(&["stage", "layout", "move", "Look", "1"]);
            }
        }
        let mut place = vec!["object", "add", target, "Look"];
        let mut list = vec!["object", "list", target, "Look"];
        if edit == "themes" {
            place.push("1");
            list.push("1");
        }
        place.extend(["text", "Words being typed", "name=Typed"]);
        copy.ok(&place);
        copy.quit();
        let from = run.log().len();
        let copy = run.start_with(env);
        if edit == "themes" {
            copy.ok(&["view", "themes"]);
        }
        let count = copy.ok(&list).data()["objects"].as_array().expect("its objects").len();
        wait_for_objects(&run, from, count);
        let open: &[&str] = if edit == "themes" { &["Look", "1"] } else { &["Look"] };
        let other: &[&str] = if edit == "themes" { &["Look", renamed] } else { &[renamed] };
        let refused = copy.sp(&[delete, open].concat());
        assert_eq!(refused.reply["code"], "editing_at_computer", "{edit}: {refused:?}");
        copy.ok(&[delete, other].concat());
        copy.ok(&["undo"]);
        copy.ok(&["redo"]);
        copy.ok(&["undo"]);
        assert_eq!(copy.ok(&list).data()["objects"].as_array().expect("its objects").len(), count, "{edit}");
        copy.ok(&["status"]);
        let said = typing_said(&run, from);
        assert!(!said.is_empty(), "{edit}");
        assert!(said.iter().all(|line| line.starts_with("typing in Typed, 2 to 5 selected")), "{edit}: {said:?}");
        copy.quit();
    }
}

/// Waits until River's words hold `gone` no more, and gives them.
fn river_without(copy: &Copy<'_>, gone: &str) -> String {
    let began = Instant::now();
    loop {
        let words = copy.ok(&["song", "text", "River"]).text().to_owned();
        if !words.contains(gone) {
            return words;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "{gone} was never deleted: {words}{}", copy.run.context());
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A slide picked at the computer (here by the window's Undo of a delete) stays the one picked
/// when commands delete a slide before it and put it back: the operator's Delete takes that slide
/// and no other. A command's undo picks nothing.
#[test]
fn a_slide_picked_at_the_computer_is_the_one_delete_takes_after_commands() {
    let Some(run) = Run::new("a_slide_picked_at_the_computer_is_the_one_delete_takes_after_commands") else { return };
    for undone in [false, true] {
        let copy = run.start();
        if undone {
            copy.ok(&["song", "delete", "River", "--yes"]);
        }
        copy.ok(&["song", "new", "River", "--words", "Alder\n\nBirch\n\nCedar\n\nDogwood"]);
        copy.ok(&["select", "River"]);
        copy.ok(&["slide", "delete", "River", "3"]);
        copy.ok(&["menu", "Undo"]);
        assert_eq!(words_of(&copy, "River", 3), "Cedar", "put back, and picked");
        copy.ok(&["slide", "delete", "River", "1"]);
        if undone {
            copy.ok(&["undo"]);
            assert_eq!(words_of(&copy, "River", 1), "Alder", "put back, and not picked");
        }
        copy.ok(&["menu", "Delete"]);
        let left = river_without(&copy, "Cedar");
        assert_eq!(left.contains("Alder"), undone, "{left}");
        assert!(left.contains("Birch") && left.contains("Dogwood"), "undone {undone}: {left}");
        copy.quit();
    }
}

/// §1.21: duplicating a song into a playlist puts the copy just after the song's item there, as
/// Duplicate on that item does in the window, or at the place given; without `--playlist` the
/// copy stays out of the playlists.
#[test]
fn a_song_duplicated_into_a_playlist_goes_just_after_it_as_the_window_puts_it() {
    let Some(run) = Run::new("a_song_duplicated_into_a_playlist_goes_just_after_it") else { return };
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    copy.ok(&["song", "new", "Hill", "--words", "On the hill"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "River", "to", "Sunday"]);
    copy.ok(&["playlist", "add", "Hill", "to", "Sunday"]);
    copy.ok(&["song", "duplicate", "River", "as", "River Alone"]);
    assert_eq!(titles_in(&copy, "Sunday"), ["River", "Hill"], "without --playlist it stays out");
    let put = copy.ok(&["song", "duplicate", "River", "as", "River Again", "--playlist", "Sunday"]);
    assert!(put.text().contains("place 2 in Sunday"), "{put:?}");
    assert_eq!(titles_in(&copy, "Sunday"), ["River", "River Again", "Hill"]);
    copy.ok(&["song", "duplicate", "Hill", "--playlist", "Sunday", "at", "1"]);
    assert_eq!(titles_in(&copy, "Sunday").first().map(String::as_str), Some("Hill copy"));
    let refused = copy.sp(&["song", "duplicate", "Hill", "--playlist", "Sunday", "at", "9"]);
    assert!(!refused.ok(), "no place 9: {refused:?}");
    copy.quit();
}

/// The window's Previous, with no track loaded, lines up the track before the one ready (a choice
/// the Audio tab keeps to itself); `audio previous` needs a track playing. Its restart after three
/// seconds is the window's own rule (`AudioRequest::previous_restarts`, tested in `home`).
#[test]
fn today_audio_previous_needs_a_track_playing() {
    let Some(run) = Run::new("today_audio_previous_needs_a_track_playing") else { return };
    let why = pinned(AUDIO_PREVIOUS);
    let copy = run.start();
    let refused = copy.sp(&["audio", "previous"]);
    assert!(!refused.ok() && refused.exit == Some(1), "{why}: {refused:?}");
    assert!(refused.text().contains("No track is playing"), "{why}: {refused:?}");
    copy.quit();
}

/// A timer made from the command line: the reply names no id for it in `data.changed` (a new
/// song's has it, a song's copy's too (`a_change_names_what_it_made_changed_or_removed_with_its_rev`),
/// and so does a playlist item's: see `a_playlist_item_put_in_is_answered_with_its_uid`), and only
/// a list finds it.
#[test]
fn today_a_made_item_or_timer_is_answered_without_its_id() {
    let Some(run) = Run::new("today_a_made_item_or_timer_is_answered_without_its_id") else { return };
    let why = pinned(MADE_THINGS);
    let copy = run.start();
    let made = copy.ok(&["timer", "new", "Sermon", "countdown", "30:00"]);
    assert!(made.data()["changed"].is_null(), "{why}: no id for the timer: {}", made.reply);
    copy.quit();
}

/// §4.1 and §4.6: a change names in `data.changed` each kept thing it made, changed or removed,
/// with its id and new revision, whichever command made it: a song's copy, the playlist an item
/// went into, a song renamed, a playlist deleted (`removed`). The revision is the one the list
/// gives.
#[test]
fn a_change_names_what_it_made_changed_or_removed_with_its_rev() {
    let Some(run) = Run::new("a_change_names_what_it_made_changed_or_removed_with_its_rev") else { return };
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    let copied = copy.ok(&["song", "duplicate", "River", "as", "River Copy"]);
    let named = |answer: &Answer, kind: &str| -> Vec<Value> {
        let list = answer.data()["changed"].as_array().cloned().unwrap_or_default();
        list.into_iter().filter(|thing| thing["kind"] == kind).collect()
    };
    let copies = named(&copied, "song");
    let copy_entry = song_entry(&copy, "River Copy");
    assert!(
        copies.iter().any(|thing| thing["id"] == copy_entry["id"] && thing["rev"] == copy_entry["rev"]),
        "§4.1: the copy named, with its id and the rev `songs` gives: {} / {copy_entry}",
        copied.reply
    );
    copy.ok(&["playlist", "new", "Sunday"]);
    let added = copy.ok(&["playlist", "add", "River", "to", "Sunday"]);
    let lists = named(&added, "playlist");
    let revs = copy.ok(&["playlists", "--rev"]);
    let sunday = revs.data()["playlists"].as_array().into_iter().flatten().find(|list| list["name"] == "Sunday");
    let sunday = sunday.cloned().unwrap_or_else(|| panic!("playlists --rev lists Sunday: {}", revs.reply));
    assert!(
        lists.iter().any(|thing| thing["id"] == "Sunday" && thing["rev"] == sunday["rev"]),
        "§4.6: the playlist named with its new rev: {} / {sunday}",
        added.reply
    );
    let renamed = copy.ok(&["song", "rename", "River Copy", "to", "Stream"]);
    let river_copy = copy_entry["id"].clone();
    assert!(
        named(&renamed, "song").iter().any(|thing| thing["id"] == river_copy && thing["title"] == "Stream"),
        "§4.1: a song renamed is named: {}",
        renamed.reply
    );
    let deleted = copy.ok(&["playlist", "delete", "Sunday"]);
    assert!(
        named(&deleted, "playlist").iter().any(|thing| thing["id"] == "Sunday" && thing["removed"] == true),
        "§4.1: a playlist deleted is named as removed: {}",
        deleted.reply
    );
    let read = copy.ok(&["songs"]);
    assert!(read.data()["changed"].is_null(), "a read names nothing: {}", read.reply);
    copy.quit();
}

// ---------------------------------------------------------------------------------------------
// Contract tests: the replies as §4 says they are to be

/// §4.1 `data.changed`: a playlist item put in names its uid, the id `playlist` lists it by, and
/// items taken out name theirs, with `removed`.
#[test]
fn a_playlist_item_put_in_is_answered_with_its_uid() {
    let Some(run) = Run::new("a_playlist_item_put_in_is_answered_with_its_uid") else { return };
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    let added = copy.ok(&["playlist", "add", "River", "to", "Sunday"]);
    let made = &added.data()["changed"][0];
    assert_eq!((made["kind"].as_str(), made["made"].as_bool()), (Some("item"), Some(true)), "§4.1: {}", added.reply);
    let items = copy.ok(&["playlist", "Sunday"]);
    assert_eq!(made["id"], items.data()[0]["uid"], "§4.1: the item's uid: {}", added.reply);
    let removed = copy.ok(&["playlist", "remove", "1", "from", "Sunday"]);
    let gone = &removed.data()["changed"][0];
    assert_eq!((&gone["id"], gone["removed"].as_bool()), (&made["id"], Some(true)), "§4.1: {}", removed.reply);
    copy.quit();
}

/// §4.1: every reply is one envelope. A change says what it made, with ids and revs, and the
/// state's version after it; a read and a refusal carry the same fields; a refusal has a code.
#[test]
fn every_reply_is_one_envelope() {
    let Some(run) = Run::new("every_reply_is_one_envelope") else { return };
    let copy = run.start();
    let made = copy.sp(&["song", "new", "River", "--words", "The river flows"]);
    let reply = &made.reply;
    for field in ["ok", "code", "text", "data", "warnings"] {
        assert!(made.fields().contains(&field), "§4.1: a change's reply has `{field}`: {reply}");
    }
    assert!(made.ok() && reply["code"].is_null(), "§4.1: `code` is null on plain success: {reply}");
    assert!(reply["warnings"].as_array().is_some_and(Vec::is_empty), "§4.1: no warnings: {reply}");
    let changed = reply["data"]["changed"].as_array().cloned().unwrap_or_default();
    assert!(
        changed.iter().any(|thing| thing["kind"] == "song" && thing["id"].is_string() && thing["rev"].is_string()),
        "§4.1: `data.changed` names the song made, with its id and rev: {reply}"
    );
    let state = &reply["data"]["state"];
    assert!(state["version"].is_u64() && state["token"].is_string(), "§4.1: `data.state` after the change: {reply}");
    for args in [&["songs"][..], &["go", "No Such Song"][..]] {
        let answer = copy.sp(args);
        for field in ["ok", "code", "text", "warnings"] {
            assert!(answer.fields().contains(&field), "§4.1: sp {} has `{field}`: {}", answer.words, answer.reply);
        }
    }
    let refused = copy.sp(&["go", "No Such Song"]);
    assert!(refused.reply["code"].is_string(), "§4.1: a refusal has a code: {}", refused.reply);
    copy.quit();
}

/// §4.1 and §4.7: a code for each kind of refusal that `sp` meets from the computer's own user:
/// `not_running`, `usage` (a command's words that don't parse), `unknown_command` (typed, and
/// sent to the socket), `not_found` (with `data.param`) and `ambiguous` (with `data.candidates`).
/// (`changed` is `if_rev`'s, below. A removal without `--yes` is left out: no table says yet
/// whether it is `usage` or `needs_confirmation`, which §4.7 puts in different rows. `failed`,
/// `refused_*`, `held`, `busy`, `rate_limited`, `editing_at_computer` and `timeout` need a
/// failing device, another way in, the window or a wait, and aren't covered here.)
#[test]
fn each_kind_of_refusal_has_its_code() {
    let Some(run) = Run::new("each_kind_of_refusal_has_its_code") else { return };
    let mut wrong = Vec::new();
    let nothing = run.sp(&["status"]);
    if nothing.reply["code"] != "not_running" {
        wrong.push(format!("not_running: sp status with nothing running answered {}", nothing.reply));
    }
    let copy = run.start();
    copy.ok(&["song", "new", "River Alpha", "--words", "The river flows"]);
    copy.ok(&["song", "new", "River Beta", "--words", "The river turns"]);
    let refusals: [(&[&str], &str); 4] = [
        (&["timer", "new"], "usage"),
        (&["frobnicate"], "unknown_command"),
        (&["go", "No Such Song"], "not_found"),
        (&["go", "River"], "ambiguous"),
    ];
    for (args, code) in refusals {
        let refused = copy.sp(args);
        if refused.ok() || refused.reply["code"] != code {
            wrong.push(format!("{code}: sp {} answered {:?}", refused.words, refused));
        }
    }
    let unknown = copy.raw(&json!({"v": 2, "args": ["frobnicate"]}));
    if unknown["code"] != "unknown_command" {
        wrong.push(format!("unknown_command: the socket answered {unknown}"));
    }
    let missing = copy.sp(&["go", "No Such Song"]);
    if !missing.data()["param"].is_string() {
        wrong.push(format!("not_found names the param in `data.param`: {}", missing.reply));
    }
    let several = copy.sp(&["go", "River"]);
    let candidates = several.data()["candidates"].as_array().cloned().unwrap_or_default();
    let listed = candidates.len() == 2
        && candidates.iter().all(|one| one["id"].is_string() && one["name"].is_string() && one["kind"] == "song");
    if !listed {
        wrong.push(format!("ambiguous lists `data.candidates` as {{id, name, kind}}: {}", several.reply));
    }
    assert!(wrong.is_empty(), "§4.1/§4.7: replies without their code:\n{}", wrong.join("\n"));
    copy.quit();
}

/// §4.7: `sp`'s exit code comes from the reply's code, from one table: 0 success, 2 usage or an
/// unknown command, 3 not found or ambiguous, 6 not running. (`changed`'s 5 is `if_rev`'s test's,
/// below.)
#[test]
fn exit_codes_follow_one_table() {
    let Some(run) = Run::new("exit_codes_follow_one_table") else { return };
    let mut wrong = Vec::new();
    let nothing = run.sp(&["status"]);
    if nothing.exit != Some(6) {
        wrong.push(format!("not_running: sp status with nothing running exited {:?}", nothing.exit));
    }
    let copy = run.start();
    copy.ok(&["song", "new", "River Alpha", "--words", "The river flows"]);
    copy.ok(&["song", "new", "River Beta", "--words", "The river turns"]);
    let table: [(&[&str], i32, &str); 5] = [
        (&["songs"], 0, "success"),
        (&["timer", "new"], 2, "usage"),
        (&["frobnicate"], 2, "unknown_command"),
        (&["go", "No Such Song"], 3, "not_found"),
        (&["go", "River"], 3, "ambiguous"),
    ];
    for (args, exit, what) in table {
        let answer = copy.sp(args);
        if answer.exit != Some(exit) {
            wrong.push(format!("{what}: sp {} exited {:?}, not {exit}: {}", answer.words, answer.exit, answer.reply));
        }
    }
    assert!(wrong.is_empty(), "§4.7: exit codes off the table:\n{}", wrong.join("\n"));
    copy.quit();
}

/// D4: `until` is answered by the app once its condition holds, or refused with `timeout` (exit 7)
/// when its time is up, held meanwhile, so a script asks once; one that holds now is answered at
/// once, and one naming nothing is `not_found`. (A job waited for this way is the `--wait`
/// end-to-end test's, with a Bible's download.)
#[test]
fn until_is_answered_once_it_holds_or_refused_as_timeout() {
    let Some(run) = Run::new("until_is_answered_once_it_holds_or_refused_as_timeout") else { return };
    let copy = run.start();
    let now = copy.ok(&["until", "remote", "off", "--timeout", "5"]);
    assert_eq!((now.data()["met"].clone(), now.data()["waited_ms"].clone()), (json!(true), json!(0)), "{now:?}");
    let asked = std::time::Instant::now();
    let late = copy.sp(&["until", "voxlive", "connected", "--timeout", "1"]);
    let took = asked.elapsed();
    assert_eq!((late.reply["code"].as_str(), late.exit), (Some("timeout"), Some(7)), "§4.7: {late:?}");
    assert_eq!(late.data()["met"], false, "{late:?}");
    assert_eq!(late.data()["now"]["connected"], false, "{late:?}");
    assert!(late.data()["waited_ms"].as_u64().is_some_and(|ms| ms >= 900), "held for its second: {late:?}");
    assert!(took >= Duration::from_millis(900) && took < Duration::from_secs(10), "answered after {took:?}");
    let none = copy.sp(&["until", "job", "4242"]);
    assert_eq!((none.reply["code"].as_str(), none.exit), (Some("not_found"), Some(3)), "{none:?}");
    let screen = copy.sp(&["until", "screen", "No Such Screen", "good", "--timeout", "1"]);
    assert_eq!(screen.reply["code"], "not_found", "{screen:?}");
    let wrong = copy.sp(&["until", "audio", "louder"]);
    assert_eq!((wrong.reply["code"].as_str(), wrong.exit), (Some("usage"), Some(2)), "{wrong:?}");
    copy.quit();
}

/// §4.7: a word that is no command, typed with `--json` as a script types it, is answered in the
/// envelope on the standard output, `unknown_command`, exit 2, and nothing on the standard error;
/// with or without a copy running.
#[test]
fn an_unknown_command_with_json_is_answered_in_the_envelope() {
    let Some(run) = Run::new("an_unknown_command_with_json_is_answered_in_the_envelope") else { return };
    let answer = run.sp(&["frobnicate"]);
    assert_eq!(answer.exit, Some(2), "§4.7: {answer:?}");
    assert_eq!(answer.reply["code"], "unknown_command", "§4.7: {answer:?}");
    assert!(answer.stdout.trim_start().starts_with('{') && answer.stderr.trim().is_empty(), "{answer:?}");
}

/// §4.4: a version 3 request's id comes back in its reply, a refusal's too; version 2 requests
/// keep working.
#[test]
fn a_request_id_is_echoed_back() {
    let Some(run) = Run::new("a_request_id_is_echoed_back") else { return };
    let copy = run.start();
    let read = copy.raw(&json!({"v": 3, "id": "r-17", "args": ["status"]}));
    assert_eq!(read["ok"], true, "§4.4: a version 3 request is answered: {read}");
    assert_eq!(read["id"], "r-17", "§4.4: the reply echoes the request's id: {read}");
    let unknown = copy.raw(&json!({"v": 3, "id": "r-18", "args": ["frobnicate"]}));
    assert_eq!(unknown["id"], "r-18", "§4.4: a refusal echoes it too: {unknown}");
    assert_eq!(unknown["code"], "unknown_command", "§4.4: {unknown}");
    let old = copy.raw(&json!({"v": 2, "args": ["status"]}));
    assert_eq!(old["ok"], true, "§4.4: version 2 requests keep working: {old}");
    copy.quit();
}

/// §4.5, the policy kind: `sp --dry-run` answers which command it is, what it changes and
/// whether undo takes it back, and changes nothing; a refusal in a dry run (a name that isn't
/// there) is the real call's, with the same code and exit. What exactly a change would make
/// needs the change planned apart from made, as it is for the rows on plan and apply (the plan
/// kind, below); any other command's reply says which kind of dry run it was: `"dry_run": "policy"`.
#[test]
fn dry_run_says_what_would_change_and_changes_nothing() {
    let Some(run) = Run::new("dry_run_says_what_would_change_and_changes_nothing") else { return };
    let copy = run.start();
    let tried = copy.sp(&["--dry-run", "song", "new", "River", "--words", "The river flows"]);
    assert!(tried.ok() && tried.exit == Some(0), "§4.5: a dry run answers as the real call would: {tried:?}");
    assert_eq!(tried.data()["dry_run"], "plan", "§4.5: it says it was a dry run, and which: {}", tried.reply);
    assert_eq!(tried.data()["id"], "song.new-words", "§4.5: the command it is: {}", tried.reply);
    assert!(
        tried.data()["access"].is_string() && tried.data()["undo"].is_string() && tried.data()["touches"].is_array(),
        "§4.5: what it changes, and whether undo takes it back: {}",
        tried.reply
    );
    assert!(!song_titles(&copy).iter().any(|title| title == "River"), "§4.5: nothing was made");
    // `--dry-run` anywhere among the words, as `--json` is: never sent as one of the command's.
    let after = copy.sp(&["song", "new", "Brook", "--words", "Still waters", "--dry-run"]);
    assert_eq!((after.ok(), &after.data()["dry_run"]), (true, &json!("plan")), "{after:?}");
    assert!(!song_titles(&copy).iter().any(|title| title == "Brook"), "§4.5: nothing was made");
    // What asks first is said (from sp, the real call needs --yes), and nothing is deleted.
    copy.ok(&["song", "new", "Delta", "--words", "Wide and slow"]);
    let asks = copy.sp(&["--dry-run", "song", "delete", "Delta"]);
    assert_eq!((asks.ok(), &asks.data()["asks_first"]), (true, &json!(true)), "{asks:?}");
    let given = copy.sp(&["--dry-run", "song", "delete", "Delta", "--yes"]);
    assert_eq!((given.ok(), &given.data()["asks_first"]), (true, &json!(false)), "{given:?}");
    assert!(song_titles(&copy).iter().any(|title| title == "Delta"), "§4.5: nothing was deleted");
    let refused = copy.sp(&["--dry-run", "announce", "No Such Song"]);
    let real = copy.sp(&["announce", "No Such Song"]);
    assert_eq!(refused.reply["code"], "not_found", "§4.5: the refusal has its code: {}", refused.reply);
    assert_eq!(refused.data()["dry_run"], "policy", "§4.5: a dry run's refusal says so: {}", refused.reply);
    assert_eq!(
        (&refused.reply["code"], refused.exit),
        (&real.reply["code"], real.exit),
        "§4.5: a dry run's refusal is the real call's"
    );
    copy.quit();
}

/// §4.5, the plan kind: a dry run of a playlist change is planned as the real call is, and says
/// what it would do, in words (`data.plan`) and as data (`data.changed`: each item it would take
/// out, by its id), with `"dry_run": "plan"`; nothing changes. The real call then does what the plan said, and a dry
/// run's refusal is the real call's, with the same code and exit.
#[test]
fn a_playlist_changes_dry_run_says_its_plan_and_changes_nothing() {
    let Some(run) = Run::new("a_playlist_changes_dry_run_says_its_plan_and_changes_nothing") else { return };
    let copy = run.start();
    for title in ["Amazing Grace", "How Great", "River"] {
        copy.ok(&["song", "new", title, "--words", &format!("[Verse 1]\n{title} words")]);
    }
    copy.ok(&["playlist", "new", "Sunday"]);
    for title in ["Amazing Grace", "River", "How Great"] {
        copy.ok(&["playlist", "add", title, "to", "Sunday"]);
    }
    let items = |copy: &Copy<'_>| copy.ok(&["playlist", "Sunday"]).data().clone();
    let order = |copy: &Copy<'_>| copy.ok(&["playlists", "--rev"]).data().clone();
    let (items_before, order_before) = (items(&copy), order(&copy));
    let uid = |at: usize| items_before[at]["uid"].clone();

    let tried = copy.sp(&["--dry-run", "playlist", "remove", "1,3", "from", "Sunday"]);
    assert!(tried.ok() && tried.exit == Some(0), "{tried:?}{}", run.context());
    assert_eq!(tried.data()["dry_run"], "plan", "§4.5: it says it was planned: {}", tried.reply);
    assert_eq!(tried.data()["id"], "playlist.remove", "{}", tried.reply);
    let plan = &tried.data()["plan"];
    assert_eq!(plan["words"], "Remove 2 items from Sunday: Amazing Grace, How Great.", "{}", tried.reply);
    assert!(tried.text().starts_with("Remove 2 items from Sunday: Amazing Grace, How Great."), "{}", tried.text());
    let sunday = order_before["playlists"].as_array().into_iter().flatten().find(|list| list["name"] == "Sunday");
    assert_eq!(plan["playlist"]["rev"], sunday.expect("Sunday")["rev"], "the revision it was planned against");
    let changed = tried.data()["changed"].as_array().into_iter().flatten();
    let planned: Vec<Value> = changed.filter(|thing| thing["kind"] == "item").map(|item| item["id"].clone()).collect();
    assert_eq!(planned, [uid(0), uid(2)], "§4.5: the items it would take out, by their ids: {}", tried.reply);
    assert_eq!((items(&copy), order(&copy)), (items_before.clone(), order_before.clone()), "§4.5: nothing changed");

    // A refusal is the real call's, and the real call does what the plan said.
    let refused = copy.sp(&["--dry-run", "playlist", "remove", "1,9", "from", "Sunday"]);
    let real_refusal = copy.sp(&["playlist", "remove", "1,9", "from", "Sunday"]);
    assert_eq!(refused.data()["dry_run"], "plan", "{}", refused.reply);
    assert_eq!(
        (&refused.reply["code"], refused.exit, refused.text()),
        (&real_refusal.reply["code"], real_refusal.exit, real_refusal.text()),
        "§4.5: a dry run's refusal is the real call's"
    );
    assert_eq!(items(&copy), items_before, "nothing changed");
    let done = copy.ok(&["playlist", "remove", "1,3", "from", "Sunday"]);
    assert_eq!(done.text(), "Took 2 items out of Sunday: Amazing Grace, How Great.");
    let removed: Vec<Value> = done.data()["changed"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|thing| thing["kind"] == "item")
        .map(|item| item["id"].clone())
        .collect();
    assert_eq!(removed, planned, "the real call took out what the plan named");
    copy.quit();
}

/// §4.5, the plan kind: for each row on plan and apply, a dry run's `data.changed` is what the
/// real call's reply then names, entry for entry and in order (the items, then the playlists
/// made, changed with their new rev, or removed), but for the id of an item put in, which only
/// the real call makes. When nothing is named, both leave `changed` out, as for a change that
/// is already so.
#[test]
fn a_playlist_changes_dry_run_names_what_the_real_call_then_names() {
    let Some(run) = Run::new("a_playlist_changes_dry_run_names_what_the_real_call_then_names") else { return };
    let picture = run.root.join("Olive.png");
    image::RgbImage::from_pixel(64, 36, image::Rgb([90, 110, 60])).save(&picture).expect("the picture");
    let copy = run.start();
    for title in ["Amazing Grace", "How Great", "River"] {
        copy.ok(&["song", "new", title, "--words", &format!("[Verse 1]\n{title} words")]);
    }
    copy.ok(&["playlist", "new", "Sunday"]);
    for title in ["Amazing Grace", "River"] {
        copy.ok(&["playlist", "add", title, "to", "Sunday"]);
    }
    copy.ok(&["media", "add", &picture.to_string_lossy()]);
    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["theme", "duplicate", "1", "as", "Evening"]);
    copy.ok(&["version", "add", "Offering", "to", "Evening"]);

    let mut tried = std::collections::BTreeSet::new();
    for words in [
        &["playlist", "new", "Youth"][..],
        &["playlist", "rename", "Youth", "to", "Night"],
        &["playlist", "open", "Night"],
        &["playlist", "move", "Night", "1"],
        &["playlist", "add", "How Great", "at", "1", "to", "Sunday"],
        &["playlist", "header", "Welcome", "in", "Sunday"],
        &["playlist", "media", "1", "in", "Sunday"],
        &["playlist", "media-playlist", "Loop", "in", "Sunday"],
        &["playlist", "placeholder", "Sermon", "in", "Sunday"],
        &["playlist", "fill", "Sermon", "with", "River", "in", "Sunday"],
        &["playlist", "item", "2", "show-with", "Offering", "in", "Sunday"],
        // Already so: the items are as they were, and no playlist is named.
        &["playlist", "item", "2", "show-with", "Offering", "in", "Sunday"],
        &["playlist", "move", "3", "to", "1", "in", "Sunday"],
        &["playlist", "remove", "1,3", "from", "Sunday"],
        &["playlist", "delete", "Night"],
    ] {
        let dry: Vec<&str> = ["--dry-run"].into_iter().chain(words.iter().copied()).collect();
        let dry = copy.sp(&dry);
        assert!(dry.ok() && dry.exit == Some(0), "{words:?}: {dry:?}{}", run.context());
        assert_eq!(dry.data()["dry_run"], "plan", "{words:?}: {}", dry.reply);
        let real = copy.ok(words);
        let mut named = real.data()["changed"].clone();
        for thing in named.as_array_mut().into_iter().flatten() {
            if thing["kind"] == "item"
                && thing["made"] == true
                && let Some(fields) = thing.as_object_mut()
            {
                assert!(fields.remove("id").is_some_and(|id| id.is_string()), "{words:?}: {}", real.reply);
            }
        }
        assert_eq!(
            dry.data()["changed"],
            named,
            "§4.5: {words:?}: the dry run {} / the real call {}",
            dry.reply,
            real.reply
        );
        tried.insert(dry.data()["id"].as_str().unwrap_or_default().to_owned());
    }
    let help = copy.ok(&["help"]);
    let planned: std::collections::BTreeSet<String> = help.data()["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["dry_run"] == "plan")
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .filter(|id| id.starts_with("playlist."))
        .collect();
    assert_eq!(tried, planned, "each playlist row a dry run plans is compared here");
    copy.quit();
}

/// §4.5, the plan kind, for a song: a dry run of `song rename` is planned as the real call is,
/// and says what it would do, in words and as data (the song as found, the title it would have,
/// and in `data.changed` the song and the playlist its new title goes into); nothing changes.
/// The real call then names what the plan named.
#[test]
fn a_song_renames_dry_run_says_its_plan_and_changes_nothing() {
    let Some(run) = Run::new("a_song_renames_dry_run_says_its_plan_and_changes_nothing") else { return };
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "[Verse 1]\nRiver words"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "River", "to", "Sunday"]);
    let items = |copy: &Copy<'_>| copy.ok(&["playlist", "Sunday"]).data().clone();
    let river = song_entry(&copy, "River");
    let before = (song_titles(&copy), items(&copy), river.clone());

    let tried = copy.sp(&["--dry-run", "song", "rename", "River", "to", "Rivers"]);
    assert!(tried.ok() && tried.exit == Some(0), "{tried:?}{}", run.context());
    assert_eq!(tried.data()["dry_run"], "plan", "§4.5: it says it was planned: {}", tried.reply);
    assert_eq!(tried.data()["id"], "song.rename", "{}", tried.reply);
    let plan = &tried.data()["plan"];
    assert_eq!(plan["words"], "Rename River to Rivers.", "{}", tried.reply);
    assert!(tried.text().starts_with("Rename River to Rivers. Nothing was done"), "{}", tried.text());
    assert_eq!(
        (&plan["song"]["id"], &plan["song"]["rev"], &plan["to"]),
        (&river["id"], &river["rev"], &json!("Rivers")),
        "the song as it was found, and its new title: {}",
        tried.reply
    );
    let named: Vec<(Value, Value)> = tried.data()["changed"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|thing| {
            let name = if thing["kind"] == "song" { &thing["title"] } else { &thing["name"] };
            (thing["kind"].clone(), name.clone())
        })
        .collect();
    assert_eq!(
        named,
        [(json!("song"), json!("Rivers")), (json!("playlist"), json!("Sunday"))],
        "§4.5: the song and the playlist it would change: {}",
        tried.reply
    );
    assert_eq!((song_titles(&copy), items(&copy), song_entry(&copy, "River")), before, "§4.5: nothing changed");

    let done = copy.ok(&["song", "rename", "River", "to", "Rivers"]);
    assert_eq!(done.text(), "Renamed River to Rivers.");
    assert_eq!(done.data()["changed"], tried.data()["changed"], "the real call changed what the plan named");
    assert!(song_titles(&copy).iter().any(|title| title == "Rivers"));
    copy.quit();
}

/// §4.5, the plan kind: for each song and library row on plan and apply, a dry run's
/// `data.changed` is what the real call's reply then names, entry for entry and in order: the
/// song with the rev it would have, or removed, then each playlist its new title changes. A
/// library change names nothing, nor does a change that leaves the song as it is; both leave
/// `changed` out. A row the songs here can't carry out is refused alike by both.
#[test]
fn a_song_or_library_changes_dry_run_names_what_the_real_call_then_names() {
    let Some(run) = Run::new("a_song_or_library_changes_dry_run_names_what_the_real_call_then_names") else { return };
    let file = run.root.join("words.txt");
    std::fs::write(&file, "[Verse 1]\nFrom a file\n\n[Chorus]\nAnd its chorus").expect("the words file");
    let file = file.to_string_lossy().into_owned();
    let copy = run.start();
    for title in ["Amazing Grace", "How Great"] {
        copy.ok(&["song", "new", title, "--words", &format!("[Verse 1]\n{title} words")]);
    }
    copy.ok(&["song", "new", "River", "--words", "[Verse 1]\nOne\n\n[Chorus]\nTwo"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    for title in ["Amazing Grace", "River"] {
        copy.ok(&["playlist", "add", title, "to", "Sunday"]);
    }
    copy.ok(&["theme", "duplicate", "1", "as", "Evening"]);
    // An arrangement gets an id of its own when it is made: these are made here, so the dry
    // runs below and their real calls change the same ones.
    copy.ok(&["song", "arrangement", "River", "set", "Short", "Verse 1"]);
    copy.ok(&["song", "arrangement", "River", "chorus-after"]);
    // Something of it comes at a click, for `song steps` to change.
    copy.ok(&["object", "build", "slide", "River", "1", "main", "in", "dissolve", "start=click"]);

    let mut tried = std::collections::BTreeSet::new();
    for words in [
        &["library", "new", "Youth"][..],
        &["library", "rename", "Youth", "to", "Kids"],
        &["library", "add", "River", "How Great", "to", "Kids"],
        &["library", "remove", "How Great", "from", "Kids"],
        &["library", "open", "Kids"],
        &["library", "open", "all"],
        &["library", "move", "Kids", "1"],
        &["library", "delete", "Kids"],
        &["song", "rename", "River", "to", "Rivers"],
        &["song", "theme", "Rivers", "Evening"],
        // Already so: the song is as it was, and nothing is named.
        &["song", "theme", "Rivers", "Evening"],
        &["song", "transition", "Rivers", "cut"],
        &["song", "info", "Rivers", "artist=Ann", "year=1999"],
        &["song", "loop", "Rivers", "on"],
        &["song", "steps", "Rivers", "at-once"],
        &["song", "arrangement", "Rivers", "set", "Short", "Chorus"],
        &["song", "arrangement", "Rivers", "use", "Short"],
        &["song", "arrangement", "Rivers", "chorus-after"],
        &["song", "arrangement", "Rivers", "delete", "Short"],
        &["song", "words", "Rivers", "[Verse 1]\nNew words\n\n[Chorus]\nNew chorus"],
        &["song", "text", "Rivers", file.as_str()],
        // A song in Sunday: compared with the real call's own delete.
        &["song", "delete", "Amazing Grace", "--yes"],
    ] {
        let dry: Vec<&str> = ["--dry-run"].into_iter().chain(words.iter().copied()).collect();
        let dry = copy.sp(&dry);
        assert!(dry.ok() && dry.exit == Some(0), "{words:?}: {dry:?}{}", run.context());
        assert_eq!(dry.data()["dry_run"], "plan", "{words:?}: {}", dry.reply);
        let real = copy.ok(words);
        assert_eq!(
            dry.data()["changed"],
            real.data()["changed"],
            "§4.5: {words:?}: the dry run {} / the real call {}",
            dry.reply,
            real.reply
        );
        // A song a playlist uses: the plan counts it, and it comes out of Sunday, so the song is
        // named, removed, and then the playlist, with the revision it has without it.
        if words[..2] == ["song", "delete"] {
            let named = dry.data()["changed"].as_array().cloned().unwrap_or_default();
            assert_eq!(dry.data()["plan"]["playlists"], 1, "{}", dry.reply);
            assert!(
                named.len() == 2
                    && named[0]["kind"] == "song"
                    && named[0]["removed"] == true
                    && named[1]["kind"] == "playlist"
                    && named[1]["name"] == "Sunday",
                "the song is named, removed, and the playlist it was in: {}",
                dry.reply
            );
        }
        tried.insert(dry.data()["id"].as_str().unwrap_or_default().to_owned());
    }
    // Nothing waits on a choice here, and no song has a newer catalog version: both refused,
    // by the dry run as by the real call.
    for (id, words) in
        [("song.keep", &["song", "keep", "Rivers"][..]), ("catalog.keep-mine", &["catalog", "keep-mine", "Rivers"])]
    {
        let dry: Vec<&str> = ["--dry-run"].into_iter().chain(words.iter().copied()).collect();
        let dry = copy.sp(&dry);
        let real = copy.sp(words);
        assert_eq!(dry.data()["dry_run"], "plan", "{words:?}: {}", dry.reply);
        assert!(!real.ok(), "{words:?}: {}", real.reply);
        assert_eq!(
            (&dry.reply["code"], dry.exit, dry.text()),
            (&real.reply["code"], real.exit, real.text()),
            "§4.5: {words:?}: a dry run's refusal is the real call's"
        );
        tried.insert(id.to_owned());
    }
    let help = copy.ok(&["help"]);
    let planned: std::collections::BTreeSet<String> = help.data()["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["dry_run"] == "plan")
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .filter(|id| ["song.", "library.", "catalog."].iter().any(|start| id.starts_with(start)))
        // A song made: compared with its replies, in `songs_made_and_copied_answer_as_they_did`.
        .filter(|id| !["song.new", "song.duplicate"].iter().any(|start| id.starts_with(start)))
        // Compared in `the_catalogs_songs_and_a_tidied_library_answer_as_they_did`.
        .filter(|id| !["catalog.add", "catalog.use-newer", "library.tidy-apply"].contains(&id.as_str()))
        .collect();
    assert_eq!(tried, planned, "each song and library row a dry run plans is compared here");
    copy.quit();
}

/// §4.5, the plan kind: for each slide row on plan and apply, and Edit Words opened, a dry run's
/// `data.changed` is what the real call's reply then names, entry for entry and in order (each
/// slide deleted, copied or moved, then the song with the rev it would have), but for what only
/// the real call makes: a copied slide's id, and the rev of a song given a slide, group or object
/// with an id of its own, which the plan leaves out. Edit Words opened names nothing. A row the
/// song can't carry out is refused alike by both.
#[test]
fn a_slide_changes_dry_run_names_what_the_real_call_then_names() {
    let Some(run) = Run::new("a_slide_changes_dry_run_names_what_the_real_call_then_names") else { return };
    let picture = run.root.join("Sunrise.png");
    image::RgbImage::from_pixel(64, 36, image::Rgb([200, 120, 60])).save(&picture).expect("the picture");
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "[Verse 1]\nOne\n\n[Chorus]\nTwo\n\n[Verse 2]\nThree"]);
    copy.ok(&["media", "add", &picture.to_string_lossy()]);
    copy.ok(&["macro", "new", "Start"]);
    copy.ok(&["timer", "new", "Countdown", "countdown", "5:00"]);

    let mut tried = std::collections::BTreeSet::new();
    let mut made = 0;
    for words in [
        &["slide", "text", "River", "2", "New words"][..],
        &["slide", "style", "River", "all", "size=90"],
        &["slide", "frame", "River", "1", "1", "x=100", "y=100", "w=800", "h=400"],
        &["slide", "add", "River", "after", "1", "Added"],
        &["slide", "add", "River", "--blank"],
        &["slide", "add", "River", "--media", "Sunrise.png"],
        &["slide", "delete", "River", "6"],
        &["slide", "delete", "River", "4,5"],
        &["slide", "duplicate", "River", "1"],
        &["slide", "duplicate", "River", "1-2"],
        &["slide", "move", "River", "3", "to", "1"],
        &["slide", "move", "River", "2,3", "to", "1"],
        // Every slide moved to where they are: nothing is put, and nothing named.
        &["slide", "move", "River", "1-6", "to", "1"],
        &["slide", "group", "River", "2", "Bridge"],
        &["slide", "label", "River", "2", "Ending"],
        &["slide", "notes", "River", "2", "Slow down"],
        &["slide", "disable", "River", "2"],
        &["slide", "enable", "River", "2"],
        &["slide", "checked", "River", "2"],
        &["slide", "hotkey", "River", "2", "A"],
        &["slide", "transition", "River", "2", "dissolve", "1"],
        &["slide", "go-next", "River", "2", "8"],
        &["slide", "template", "River", "2", "auto"],
        &["slide", "media", "River", "2", "Sunrise.png"],
        &["slide", "macro", "River", "2", "Start"],
        &["slide", "timer", "River", "2", "Countdown"],
        &["slide", "web", "River", "2", "example.org"],
        &["slide", "web", "River", "2", "off"],
        &["slide", "link", "River", "2", "1", "fields"],
        &["slide", "link", "River", "all", "1", "show-when", "speaker"],
        &["slide", "link", "River", "all", "1", "off"],
        &["view", "words", "River"],
    ] {
        let dry: Vec<&str> = ["--dry-run"].into_iter().chain(words.iter().copied()).collect();
        let dry = copy.sp(&dry);
        assert!(dry.ok() && dry.exit == Some(0), "{words:?}: {dry:?}{}", run.context());
        assert_eq!(dry.data()["dry_run"], "plan", "{words:?}: {}", dry.reply);
        let real = copy.ok(words);
        let planned = dry.data()["changed"].as_array().cloned().unwrap_or_default();
        let mut named = real.data()["changed"].clone();
        for (k, thing) in named.as_array_mut().into_iter().flatten().enumerate() {
            let Some(fields) = thing.as_object_mut() else { continue };
            let plan = planned.get(k).and_then(Value::as_object);
            // Made as the real call puts it: its id, and so its song's rev, are only known then.
            if fields.get("made") == Some(&json!(true)) {
                assert!(fields.remove("id").is_some_and(|id| id.is_string()), "{words:?}: {}", real.reply);
            }
            if fields.get("kind") == Some(&json!("song")) && plan.is_some_and(|plan| !plan.contains_key("rev")) {
                assert!(fields.remove("rev").is_some_and(|rev| rev.is_string()), "{words:?}: {}", real.reply);
                made += 1;
            }
        }
        assert_eq!(
            dry.data()["changed"],
            named,
            "§4.5: {words:?}: the dry run {} / the real call {}",
            dry.reply,
            real.reply
        );
        tried.insert(dry.data()["id"].as_str().unwrap_or_default().to_owned());
    }
    assert!(made >= 4, "the slides and copies made leave their song's rev out, and no others: {made}");
    // Refused alike: a slide the song hasn't, and a media item the bin hasn't.
    for words in [&["slide", "delete", "River", "99"][..], &["slide", "add", "River", "--media", "Nowhere.png"]] {
        let dry: Vec<&str> = ["--dry-run"].into_iter().chain(words.iter().copied()).collect();
        let dry = copy.sp(&dry);
        let real = copy.sp(words);
        assert_eq!(dry.data()["dry_run"], "plan", "{words:?}: {}", dry.reply);
        assert!(!real.ok(), "{words:?}: {}", real.reply);
        assert_eq!(
            (&dry.reply["code"], dry.exit, dry.text()),
            (&real.reply["code"], real.exit, real.text()),
            "§4.5: {words:?}: a dry run's refusal is the real call's"
        );
    }
    let help = copy.ok(&["help"]);
    let planned: std::collections::BTreeSet<String> = help.data()["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["dry_run"] == "plan")
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .filter(|id| ["slide.", "view."].iter().any(|start| id.starts_with(start)))
        .collect();
    assert_eq!(tried, planned, "each slide row a dry run plans is compared here");
    copy.quit();
}

/// §4.5, the plan kind: for each theme, version, prop and stage row on plan and apply, a dry
/// run's `data.changed` is what the real call's reply then names, entry for entry and in order,
/// but for what only the real call knows: the id of a theme or stage layout made, and the rev of
/// one given a template, version or object with an id of its own. It is so with a slide of the
/// theme, a version and a prop on the screens, and for a version that goes with its last theme
/// while a playlist's item is set to it: the item keeps it, so Undo brings its look back. A dry
/// run changes none of what the lists show, and a row refused is refused alike by both.
#[test]
fn a_look_changes_dry_run_names_what_the_real_call_then_names() {
    let Some(run) = Run::new("a_look_changes_dry_run_names_what_the_real_call_then_names") else { return };
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "[Verse 1]\nOne\n\n[Chorus]\nTwo"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "River", "to", "Sunday"]);
    copy.ok(&["playlist", "open", "Sunday"]);
    copy.ok(&["screen", "add", "stage", "Foyer"]);

    let looks = || {
        let read =
            [&["themes"][..], &["version", "list"], &["props"], &["stage", "layouts"], &["screens"]].map(|read| {
                let read = copy.sp(read);
                (read.text().to_owned(), read.data()["themes"].clone(), read.data()["layouts"].clone())
            });
        (read, copy.ok(&["status"]).data()["live"].clone())
    };
    let mut tried = std::collections::BTreeSet::new();
    let mut compare = |words: &[&str]| {
        let dry: Vec<&str> = ["--dry-run"].into_iter().chain(words.iter().copied()).collect();
        let before = looks();
        let (dry, again) = (copy.sp(&dry), copy.sp(&dry));
        assert!(dry.ok() && dry.exit == Some(0), "{words:?}: {dry:?}{}", run.context());
        assert_eq!(dry.data()["dry_run"], "plan", "{words:?}: {}", dry.reply);
        // The same plan again, from what it acts on at the same revision.
        assert_eq!(dry.data()["plan"], again.data()["plan"], "{words:?}: the dry run changed nothing");
        assert_eq!(looks(), before, "{words:?}: the dry run changed nothing");
        let real = copy.ok(words);
        let planned = dry.data()["changed"].as_array().cloned().unwrap_or_default();
        let mut named = real.data()["changed"].clone();
        for (k, thing) in named.as_array_mut().into_iter().flatten().enumerate() {
            let Some(fields) = thing.as_object_mut() else { continue };
            let plan = planned.get(k).and_then(Value::as_object);
            for only_then in ["id", "rev"] {
                if plan.is_some_and(|plan| !plan.contains_key(only_then)) {
                    assert!(fields.remove(only_then).is_none_or(|made| made.is_string()), "{words:?}: {}", real.reply);
                }
            }
        }
        assert_eq!(
            dry.data()["changed"],
            named,
            "§4.5: {words:?}: the dry run {} / the real call {}",
            dry.reply,
            real.reply
        );
        tried.insert(dry.data()["id"].as_str().unwrap_or_default().to_owned());
        dry
    };

    // Themes, their templates and their versions, first with nothing on the screens.
    compare(&["theme", "duplicate", "Built-in", "as", "Evening"]);
    compare(&["theme", "duplicate", "Built-in"]);
    compare(&["theme", "rename", "Built-in copy", "to", "Night"]);
    compare(&["theme", "main", "Evening"]);
    compare(&["theme", "main", "Evening"]);
    compare(&["theme", "box", "Evening", "One language", "1", "size=80", "x=0"]);
    compare(&["theme", "template", "Evening", "Blank", "for=bible"]);
    compare(&["theme", "template", "add", "Evening", "after", "Blank", "as", "Big"]);
    compare(&["theme", "template", "duplicate", "Evening", "Big", "as", "Bigger"]);
    compare(&["theme", "template", "rename", "Evening", "Bigger", "to", "Biggest"]);
    compare(&["theme", "template", "move", "Evening", "Biggest", "1"]);
    compare(&["theme", "template", "move", "Evening", "Biggest", "1"]);
    compare(&["theme", "template", "delete", "Evening", "Big"]);
    compare(&["version", "add", "Offering", "to", "Evening"]);
    compare(&["version", "add", "Offering", "to", "Night", "from", "Blank"]);
    compare(&["version", "rename", "Offering", "to", "Giving"]);
    compare(&["theme", "template", "duplicate", "Evening", "Blank", "to", "Giving"]);
    // With a slide on the screens, in a version and without.
    copy.ok(&["go", "River", "1"]);
    compare(&["version", "use", "Giving", "--keep"]);
    compare(&["version", "keep", "off"]);
    let held = compare(&["theme", "template", "add", "Evening", "in", "Giving", "as", "Extra"]);
    assert_eq!(held.data()["plan"]["on_screen"], "when_shown", "{}", held.reply);
    assert_eq!(held.data()["plan"]["songs"], song_titles(&copy).len(), "{}", held.reply);
    compare(&["version", "off"]);
    compare(&["version", "off"]);
    copy.ok(&["go", "River", "2"]);
    let shown = compare(&["theme", "box", "Evening", "One language", "1", "size=70"]);
    assert_eq!(shown.data()["plan"]["on_screen"], "now", "{}", shown.reply);
    copy.ok(&["clear", "all"]);
    // The version goes with its last theme. The playlist's item set to it keeps it: put back by
    // Undo, the item shows in it again.
    copy.ok(&["playlist", "item", "1", "show-with", "Giving"]);
    compare(&["version", "remove", "Giving", "from", "Night"]);
    copy.ok(&["version", "remove", "Giving", "from", "Evening"]);
    copy.ok(&["undo"]);
    copy.ok(&["playlist", "go", "1", "1", "in", "Sunday"]);
    let status = copy.ok(&["status"]);
    assert_eq!(status.data()["version"]["name"], "Giving", "{}", status.reply);
    copy.ok(&["clear", "all"]);
    copy.ok(&["version", "off"]);
    let last = compare(&["version", "remove", "Giving", "from", "Evening"]);
    let kinds: Vec<&Value> = last.data()["changed"].as_array().into_iter().flatten().map(|one| &one["kind"]).collect();
    assert_eq!(kinds, ["theme"], "{}", last.reply);
    compare(&["theme", "delete", "Night", "--yes"]);

    // Props, one of them on the screens.
    compare(&["prop", "new", "Logo"]);
    compare(&["prop", "show", "Logo"]);
    compare(&["prop", "set", "Logo", "clears=5"]);
    compare(&["prop", "duplicate", "Logo"]);
    compare(&["prop", "rename", "2", "to", "Second"]);
    compare(&["prop", "move", "Second", "1"]);
    compare(&["prop", "hide", "Second"]);
    compare(&["prop", "delete", "Logo", "--yes"]);

    // The stage screens' message and layouts, one of them on a stage screen as it goes.
    compare(&["stage", "message", "Two", "minutes"]);
    compare(&["stage", "message", "clear"]);
    compare(&["stage", "message", "clear"]);
    compare(&["stage", "layout", "new", "Band"]);
    compare(&["stage", "layout", "duplicate", "Band"]);
    compare(&["stage", "layout", "rename", "Band copy", "to", "Drums"]);
    compare(&["stage", "layout", "move", "Drums", "1"]);
    compare(&["stage", "layout", "Foyer", "Drums"]);
    compare(&["stage", "layout", "Foyer", "Drums"]);
    compare(&["stage", "picture", "Drums", "main"]);
    compare(&["stage", "frame", "Drums", "1", "x=100", "y=100"]);
    compare(&["stage", "picture", "Drums", "off"]);
    compare(&["stage", "layout", "delete", "Drums"]);

    // Refused alike.
    for words in [
        &["theme", "delete", "Built-in", "--yes"][..],
        &["theme", "main", "Nowhere"],
        &["theme", "template", "delete", "Evening", "Nowhere"],
        &["version", "use", "Nowhere"],
        &["version", "keep", "on"],
        &["prop", "show", "Nowhere"],
        &["stage", "layout", "Foyer", "Nowhere"],
    ] {
        let dry: Vec<&str> = ["--dry-run"].into_iter().chain(words.iter().copied()).collect();
        let dry = copy.sp(&dry);
        let real = copy.sp(words);
        assert_eq!(dry.data()["dry_run"], "plan", "{words:?}: {}", dry.reply);
        assert!(!real.ok(), "{words:?}: {}", real.reply);
        assert_eq!(
            (&dry.reply["code"], dry.exit, dry.text()),
            (&real.reply["code"], real.exit, real.text()),
            "§4.5: {words:?}: a dry run's refusal is the real call's"
        );
    }
    let help = copy.ok(&["help"]);
    let planned: std::collections::BTreeSet<String> = help.data()["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["dry_run"] == "plan")
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .filter(|id| ["theme.", "version.", "prop.", "stage."].iter().any(|start| id.starts_with(start)))
        // The links are the live values' (`live_values_sources_outputs_and_links_answer_as_they_did`).
        .filter(|id| !["theme.link", "prop.link"].contains(&id.as_str()))
        .collect();
    assert_eq!(tried, planned, "each theme, version, prop and stage row a dry run plans is compared here");
    copy.quit();
}

/// §4.5, the plan kind: for each settings row on plan and apply, a dry run changes nothing the
/// app says of its settings, and its `data.changed` is what the real call's reply then names: the
/// main theme with the rev it would have, for the end of song look, and nothing for any other. A
/// row that can't be carried out is refused alike by both.
#[test]
fn a_settings_changes_dry_run_names_what_the_real_call_then_names() {
    let Some(run) = Run::new("a_settings_changes_dry_run_names_what_the_real_call_then_names") else { return };
    let copy = run.start();
    let kept = || SETTINGS_READ.map(|words| copy.ok(words).reply);
    let mut tried = std::collections::BTreeSet::new();
    let mut themes = 0;
    for (row, words) in SETTINGS_TRIED {
        let before = kept();
        let dry: Vec<&str> = ["--dry-run"].into_iter().chain(words.iter().copied()).collect();
        let dry = copy.sp(&dry);
        assert_eq!(dry.data()["dry_run"], "plan", "{words:?}: {}{}", dry.reply, run.context());
        assert_eq!(kept(), before, "{words:?}: a dry run changes nothing");
        // A refusal doesn't say its row.
        if dry.ok() {
            assert_eq!(dry.data()["id"], *row, "{words:?}: {}", dry.reply);
        }
        tried.insert((*row).to_owned());
        let real = copy.sp(words);
        assert_eq!(dry.ok(), real.ok(), "§4.5: {words:?}: the dry run {} / the real call {}", dry.reply, real.reply);
        if real.ok() {
            // The list of things changed (`keys set` says in its own `changed`, as it always did,
            // whether the key does something else than its layout gives it).
            assert_eq!(
                dry.data()["changed"].as_array(),
                real.data()["changed"].as_array(),
                "§4.5: {words:?}: the dry run {} / the real call {}",
                dry.reply,
                real.reply
            );
            themes += real.data()["changed"].as_array().map_or(0, Vec::len);
        } else {
            assert_eq!(
                (&dry.reply["code"], dry.exit, dry.text()),
                (&real.reply["code"], real.exit, real.text()),
                "§4.5: {words:?}: a dry run's refusal is the real call's"
            );
        }
    }
    assert_eq!(themes, 1, "the end of song look names the main theme, once, and nothing else names anything");
    let help = copy.ok(&["help"]);
    let planned: std::collections::BTreeSet<String> = help.data()["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["dry_run"] == "plan")
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .filter(|id| SETTINGS_ROWS.iter().any(|start| id.starts_with(start)))
        .collect();
    assert_eq!(tried, planned, "each settings row a dry run plans is compared here");
    copy.quit();
}

/// What the app says of its settings.
const SETTINGS_READ: [&[&str]; 6] =
    [&["settings"], &["keys"], &["mixer", "ceiling"], &["mixer", "follow"], &["mixer", "link"], &["atem"]];

/// How the settings rows' ids start.
const SETTINGS_ROWS: &[&str] = &[
    "settings.",
    "keys.",
    "mixer.",
    "atem.",
    "notices.",
    "mirror.",
    "voxlive.",
    "canva.",
    "timelychurch.",
    "reports.",
];

/// Each settings row on plan and apply, with words of it, tried in turn on a copy just made.
const SETTINGS_TRIED: &[(&str, &[&str])] = &[
    ("settings.set", &["settings", "set", "continuous=on", "transition=push:0.6:from-left", "copyright=first"]),
    ("settings.set", &["settings", "set", "end_look_mark=bullet", "end_look_size=120"]),
    // The look it has already: the theme isn't named.
    ("settings.set", &["settings", "set", "end_look_mark=bullet"]),
    ("settings.set", &["settings", "set", "live_edit=on"]),
    ("settings.set", &["settings", "set", "church_languages=ru,en"]),
    ("settings.set-language", &["settings", "set", "language=de"]),
    ("settings.set-language", &["settings", "set", "language=en"]),
    ("settings.set", &["settings", "set", "columns=9"]),
    ("settings.set", &["settings", "set", "continuous"]),
    ("keys.set", &["keys", "set", "esc", "clear_slide"]),
    ("keys.add", &["keys", "add", "b"]),
    ("keys.remove", &["keys", "remove", "b"]),
    ("keys.remove", &["keys", "remove", "b"]),
    ("keys.layout", &["keys", "layout", "alternative"]),
    ("keys.click", &["keys", "click", "double"]),
    ("keys.reset", &["keys", "reset"]),
    // The mixer's setup, with no mixer: each is kept, and nothing is there to connect to.
    ("mixer.connect", &["mixer", "connect"]),
    ("mixer.allow", &["mixer", "allow", "mutes", "on"]),
    ("mixer.ceiling-set", &["mixer", "ceiling", "-6"]),
    ("mixer.automation", &["mixer", "automation", "off"]),
    ("mixer.follow-set", &["mixer", "follow", "1", "unmute", "1", "2", "mute", "3"]),
    ("mixer.follow-off", &["mixer", "follow", "1", "off"]),
    ("mixer.follow-clear", &["mixer", "follow", "clear"]),
    ("mixer.name", &["mixer", "name", "1", "Pastor"]),
    ("mixer.link-set", &["mixer", "link", "7"]),
    ("mixer.disconnect", &["mixer", "disconnect", "--yes"]),
    // The switcher with none there: only what is kept is changed; the rest is refused.
    ("atem.connect", &["atem", "connect", "nowhere"]),
    ("atem.switch", &["atem", "on"]),
    ("atem.allow", &["atem", "allow", "cut"]),
    ("atem.forbid", &["atem", "forbid", "all"]),
    ("atem.keyer", &["atem", "keyer", "2", "fill", "7", "key", "8"]),
    ("atem.cut", &["atem", "cut"]),
    ("atem.auto", &["atem", "auto"]),
    ("atem.program", &["atem", "program", "2"]),
    ("atem.preview", &["atem", "preview", "3"]),
    ("atem.dsk", &["atem", "dsk", "on"]),
    ("atem.dsk-tie", &["atem", "dsk", "tie", "on"]),
    ("atem.dsk-sources", &["atem", "dsk", "fill", "7"]),
    ("atem.dsk-premultiplied", &["atem", "dsk", "premultiplied", "on"]),
    ("atem.usk", &["atem", "usk", "on"]),
    ("atem.macro-run", &["atem", "macro", "run", "3"]),
    ("atem.macro-stop", &["atem", "macro", "stop"]),
    ("atem.label", &["atem", "label", "1", "Pulpit"]),
    ("atem.stream", &["atem", "stream", "start"]),
    ("atem.record", &["atem", "record", "start"]),
    ("atem.audio-set", &["atem", "audio", "7", "on"]),
    ("atem.disconnect", &["atem", "disconnect"]),
    ("notices.seen", &["notices", "seen"]),
    ("notices.clear", &["notices", "clear"]),
    // The services with none connected: what needs one is refused.
    ("mirror.name", &["mirror", "name", "Front"]),
    ("mirror.ask", &["mirror", "ask", "off"]),
    ("mirror.stop", &["mirror", "stop"]),
    ("voxlive.refresh", &["voxlive", "refresh"]),
    ("voxlive.look-set", &["voxlive", "look", "1", "size=4"]),
    ("canva.stop", &["canva", "stop"]),
    ("canva.divider", &["canva", "divider", "4"]),
    ("timelychurch.check", &["timelychurch", "check"]),
    ("timelychurch.keep-mine", &["timelychurch", "keep-mine", "Nowhere"]),
    ("timelychurch.disconnect", &["timelychurch", "disconnect", "--yes"]),
    ("reports.reset-id", &["reports", "reset-id"]),
];

/// §4.5 for the media rows on plan and apply: each one's dry run changes nothing (the bin, the
/// audio and media playlists, the switches and what is behind the words are as they were) and
/// names in `data.changed` just what its real call then names; a row this copy can't carry out
/// (no track plays here) is refused by its dry run as by its real call. Every media row a dry
/// run plans is tried here.
#[test]
fn a_media_changes_dry_run_names_what_the_real_call_then_names() {
    let Some(run) = Run::new("a_media_changes_dry_run_names_what_the_real_call_then_names") else { return };
    let mut files = Vec::new();
    for (name, rgb) in [("Olive.png", [90, 110, 60]), ("Sky.png", [40, 90, 200]), ("Sea.png", [20, 60, 120])] {
        let path = run.root.join(name);
        image::RgbImage::from_pixel(64, 36, image::Rgb(rgb)).save(&path).expect("the picture");
        files.push(path.to_string_lossy().into_owned());
    }
    // Two sounds: a second of silence each (mono, 16 bits, 8000 samples a second).
    let mut sounds = Vec::new();
    for name in ["Prelude.wav", "Organ.wav"] {
        let path = run.root.join(name);
        let mut wav = b"RIFF".to_vec();
        wav.extend((36u32 + 16000).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        for field in [16u32.to_le_bytes(), [1, 0, 1, 0], 8000u32.to_le_bytes(), 16000u32.to_le_bytes(), [2, 0, 16, 0]] {
            wav.extend(field);
        }
        wav.extend(b"data");
        wav.extend(16000u32.to_le_bytes());
        wav.resize(44 + 16000, 0);
        std::fs::write(&path, wav).expect("the sound");
        sounds.push(path.to_string_lossy().into_owned());
    }
    let folder = run.root.join("Notices");
    std::fs::create_dir_all(&folder).expect("a folder to follow");
    let folder = folder.to_string_lossy().into_owned();
    let copy = run.start_with(&[("SOFTPRESENTER_NDI_FOUND", "PC (Lectern)|PC (Wide)")]);
    copy.ok(&["media", "add", &files[0], &files[1], &files[2]]);
    copy.ok(&["audio", "add", &sounds[0], &sounds[1]]);
    copy.ok(&["media", "input", "add", "Lectern"]);
    // What a change could touch, read back after each dry run.
    let seen = || {
        let read = |words: &[&str]| copy.ok(words).reply.to_string();
        [
            read(&["media", "--ids"]),
            read(&["audio"]),
            read(&["audio", "playlists"]),
            read(&["media-playlist", "--ids"]),
            copy.sp(&["media-playlist", "items", "Loop"]).reply.to_string(),
            read(&["video", "level"]),
            read(&["backdrop"]),
            copy.ok(&["status"]).data()["media"].to_string(),
            // The video's end, points and sound, and whether it plays; never where it is.
            {
                let status = copy.sp(&["video", "status"]);
                let status = status.data();
                ["end_action", "starts_at", "ends_at", "muted", "playing"].map(|key| status[key].to_string()).join(" ")
            },
        ]
    };
    // What the copy shows has come to rest after a real call: the same, read twice apart.
    let settled = || {
        let began = Instant::now();
        let mut was = seen();
        loop {
            std::thread::sleep(Duration::from_millis(300));
            let now = seen();
            if now == was || began.elapsed() > Duration::from_secs(10) {
                return;
            }
            was = now;
        }
    };

    let mut tried = std::collections::BTreeSet::new();
    for words in [
        &["audio", "pause"][..],
        &["audio", "stop"],
        &["audio", "volume", "70"],
        &["audio", "mute", "on"],
        &["audio", "mute", "off"],
        &["audio", "shuffle", "on"],
        &["audio", "through", "on"],
        &["audio", "loop", "on"],
        &["audio", "crossfade", "3"],
        &["audio", "playlist", "new", "Walk-in"],
        &["audio", "playlist", "use", "Walk-in"],
        &["audio", "playlist", "rename", "Walk-in", "to", "Gathering"],
        &["audio", "playlist", "use", "Audio"],
        &["audio", "track", "move", "Prelude", "to", "2"],
        &["audio", "track", "rename", "Organ", "to", "Organ in G"],
        &["audio", "track", "remove", "Prelude"],
        &["audio", "playlist", "delete", "Gathering"],
        &["media-playlist", "new", "Loop"],
        &["media-playlist", "add", "Olive.png", "Sky.png", "to", "Loop"],
        &["media-playlist", "remove", "Sky.png", "from", "Loop"],
        &["media-playlist", "off", "Olive.png", "in", "Loop"],
        &["media-playlist", "on", "Olive.png", "in", "Loop"],
        &["media-playlist", "seconds", "Loop", "10"],
        &["media-playlist", "item-seconds", "Olive.png", "in", "Loop", "5"],
        &["media-playlist", "announce", "Loop", "on"],
        &["media-playlist", "follow", "Loop", &folder],
        &["media-playlist", "follow", "Loop", "off"],
        &["media-playlist", "stop"],
        &["media", "next"],
        &["media", "previous"],
        &["media", "set", "Olive.png", "scaling=fill"],
        &["media", "move", "Olive.png", "later"],
        &["media", "move", "Olive.png", "to", "1"],
        &["media", "input", "rename", "Lectern", "to", "Pulpit"],
        &["media", "input", "mute", "Pulpit", "on"],
        &["media", "delete", "Sea.png", "--yes"],
        &["media-playlist", "delete", "Loop", "--yes"],
        &["backdrop", "clear"],
        &["video", "level", "80"],
    ] {
        let before = seen();
        let dry: Vec<&str> = ["--dry-run"].into_iter().chain(words.iter().copied()).collect();
        let dry = copy.sp(&dry);
        assert!(dry.ok() && dry.exit == Some(0), "{words:?}: {dry:?}{}", run.context());
        assert_eq!(dry.data()["dry_run"], "plan", "{words:?}: {}", dry.reply);
        assert!(dry.data()["plan"]["words"].is_string(), "{words:?}: {}", dry.reply);
        assert_eq!(seen(), before, "{words:?}: the dry run changed nothing");
        let real = copy.ok(words);
        assert_eq!(
            dry.data()["changed"],
            real.data()["changed"],
            "§4.5: {words:?}: the dry run {} / the real call {}",
            dry.reply,
            real.reply
        );
        // A bin item deleted is named, removed, with its place before: by the plan too.
        if words[..2] == ["media", "delete"] {
            let named = dry.data()["changed"].as_array().cloned().unwrap_or_default();
            assert!(
                named.len() == 1 && named[0]["kind"] == "media" && named[0]["was"] == 3 && named[0]["removed"] == true,
                "the item is named, removed: {}",
                dry.reply
            );
        }
        tried.insert(dry.data()["id"].as_str().unwrap_or_default().to_owned());
    }
    // A four-minute video, shown and playing: what the preview block's row asks of it. It is
    // still playing at the last row, however long this computer takes for each: told to go to
    // the next item at its end, a short one would be gone by then.
    let video = run.root.join("Trim.mkv");
    let made = sp_video::ffmpeg_program().is_some_and(|ffmpeg| {
        Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=64x36:r=30:d=240", "-c:v", "ffv1"])
            .arg(&video)
            .stdin(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    });
    let video_rows = [
        "video.play",
        "video.pause",
        "video.restart",
        "video.seek",
        "video.loop",
        "video.mute",
        "video.end",
        "video.starts-at",
        "video.ends-at",
    ];
    if made {
        copy.ok(&["media", "add", &video.to_string_lossy()]);
        copy.ok(&["media", "show", "Trim"]);
        let began = Instant::now();
        loop {
            let status = copy.sp(&["video", "status"]);
            if status.data()["ends_at"].as_f64() == Some(240.0) && status.data()["playing"] == true {
                break;
            }
            assert!(began.elapsed() < Duration::from_secs(30), "the video never played{}", run.context());
            std::thread::sleep(Duration::from_millis(100));
        }
        for words in [
            &["video", "pause"][..],
            &["video", "play"],
            &["video", "restart"],
            &["video", "seek", "10"],
            &["video", "loop", "on"],
            &["video", "mute", "on"],
            &["video", "end", "next"],
            &["video", "starts-at", "5"],
            &["video", "ends-at", "20"],
        ] {
            settled();
            let before = seen();
            let dry: Vec<&str> = ["--dry-run"].into_iter().chain(words.iter().copied()).collect();
            let dry = copy.sp(&dry);
            assert_eq!(dry.data()["dry_run"], "plan", "{words:?}: {}{}", dry.reply, run.context());
            assert!(dry.data()["plan"]["words"].is_string(), "{words:?}: {}", dry.reply);
            assert_eq!(seen(), before, "{words:?}: the dry run changed nothing");
            let real = copy.ok(words);
            assert_eq!(
                dry.data()["changed"],
                real.data()["changed"],
                "§4.5: {words:?}: {} / {}",
                dry.reply,
                real.reply
            );
            tried.insert(dry.data()["id"].as_str().unwrap_or_default().to_owned());
        }
    } else {
        eprintln!("agent_contract: the video rows aren't tried here: this computer's FFmpeg makes no test video");
    }
    // No track plays here: pausing one, or moving in one, is refused by the dry run as by the
    // real call.
    for (id, words) in [("audio.pause-set", &["audio", "pause", "on"][..]), ("audio.seek", &["audio", "seek", "10"])] {
        let dry: Vec<&str> = ["--dry-run"].into_iter().chain(words.iter().copied()).collect();
        let dry = copy.sp(&dry);
        let real = copy.sp(words);
        assert!(!real.ok(), "{words:?}: {}", real.reply);
        assert_eq!(dry.data()["dry_run"], "plan", "{words:?}: {}", dry.reply);
        assert_eq!(
            (&dry.reply["code"], dry.exit, dry.text()),
            (&real.reply["code"], real.exit, real.text()),
            "§4.5: {words:?}: a dry run's refusal is the real call's"
        );
        tried.insert(id.to_owned());
    }
    // A delete without its --yes is planned, naming nothing changed, and refused only when it is
    // carried out, as a song's is.
    let dry = copy.sp(&["--dry-run", "media", "delete", "Olive.png"]);
    assert!(dry.ok() && dry.data()["plan"]["yes"] == false && dry.data()["changed"].is_null(), "{}", dry.reply);
    let real = copy.sp(&["media", "delete", "Olive.png"]);
    assert!(!real.ok() && real.text().ends_with("Add --yes to do it."), "{}", real.reply);
    let help = copy.ok(&["help"]);
    let planned: std::collections::BTreeSet<String> = help.data()["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["dry_run"] == "plan")
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .filter(|id| {
            ["audio.", "media.", "media-playlist.", "video.", "backdrop."].iter().any(|start| id.starts_with(start))
        })
        // Those that need a video, on a computer that can't make one: not tried, and said above.
        .filter(|id| made || !video_rows.contains(&id.as_str()))
        .collect();
    assert_eq!(tried, planned, "each media row a dry run plans is compared here");
    copy.quit();
}

/// A song change refused for what the app has of the song, whose file changed outside the app:
/// the real call reads the song again, as its command always read it first, and plans it once
/// more, so an arrangement added in the file is found then, and on each call after. A dry run
/// reads nothing again: it says the refusal, and changes nothing.
#[test]
fn a_song_change_refused_on_an_outdated_song_reads_it_again_and_goes_through() {
    let Some(run) = Run::new("a_song_change_refused_on_an_outdated_song_reads_it_again_and_goes_through") else {
        return;
    };
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "[Verse 1]\nThe river flows\n\n[Chorus]\nAnd on"]);
    copy.ok(&["song", "arrangement", "River", "set", "Long", "Verse 1", "Chorus"]);
    copy.quit();
    // Without its own look at the library's folders, which finds the change a second or more after it
    // is made: before a slow computer's dry run has asked.
    let copy = run.start_with(&[("SOFTPRESENTER_LIBRARY_LOOK", "off")]);
    let file = song_file_with(&run.data, "The river flows").expect("River's file");
    let text = std::fs::read_to_string(&file).expect("River's file");
    assert!(text.contains("\"Long\"") && !text.contains("\"Short\""), "the arrangement in the file");
    std::fs::write(&file, text.replace("\"Long\"", "\"Short\"")).expect("changed outside");
    let dry = copy.sp(&["--dry-run", "song", "arrangement", "River", "use", "Short"]);
    assert_eq!((dry.ok(), dry.reply["code"].as_str()), (false, Some("not_found")), "{}{}", dry.reply, run.context());
    let used = copy.sp(&["song", "arrangement", "River", "use", "Short"]);
    assert!(used.ok(), "River read again, then the change made: {}{}", used.reply, run.context());
    let again = copy.sp(&["song", "arrangement", "River", "use", "Short"]);
    assert!(again.ok(), "{}", again.reply);
    copy.quit();
}

/// Every id in this part of a song's file made new (each a UUID as text), so a copy of a group
/// can join the song beside the one it was copied from.
fn fresh_ids(value: &mut Value, made: &mut u32) {
    match value {
        Value::String(text) if text.len() == 36 && [8, 13, 18, 23].iter().all(|at| text.as_bytes()[*at] == b'-') => {
            *made += 1;
            *text = format!("{:08x}{}", 0x5eed_0000 + *made, &text[8..]);
        }
        Value::Array(items) => items.iter_mut().for_each(|item| fresh_ids(item, made)),
        Value::Object(fields) => fields.values_mut().for_each(|field| fresh_ids(field, made)),
        _ => {}
    }
}

/// The commands that keep the app's version of a song, refused: the song is never read again for
/// them, though its file changed outside the app, so it is as it was and Undo still takes back
/// the last change to it.
#[test]
fn a_refused_keep_mine_leaves_the_song_and_its_undo_as_they_were() {
    let Some(run) = Run::new("a_refused_keep_mine_leaves_the_song_and_its_undo_as_they_were") else { return };
    // A song's file with these words in it, once the app's save of it is there.
    let saved = |words: &str| {
        let until = Instant::now() + COMMAND_WITHIN;
        loop {
            if let Some(file) = song_file_with(&run.data, words) {
                return file;
            }
            assert!(Instant::now() < until, "{words:?} was never saved{}", run.context());
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let outside = |file: &Path, from: &str, to: &str| {
        let text = std::fs::read_to_string(file).expect("the song's file");
        std::fs::write(file, text.replace(from, to)).expect("changed outside");
    };
    let copy = run.start();
    for (k, keep) in [["catalog", "keep-mine"], ["timelychurch", "keep-mine"], ["song", "keep"]].iter().enumerate() {
        let (river, brook) = (format!("River {k}"), format!("Brook {k}"));
        let (flows, turns) = (format!("The river flows {k}"), format!("The river turns {k}"));
        copy.ok(&["song", "new", &river, "--words", &flows]);
        copy.ok(&["song", "new", &brook, "--words", "The brook"]);
        copy.ok(&["slide", "text", &river, "1", &turns]);
        copy.ok(&["slide", "text", &brook, "1", &format!("The brook runs {k}")]);
        // Brook's save, sent after River's, is over once the app reads what its file was then
        // changed to: so is River's, and nothing but the command keeps River from being read.
        let (file, other) = (saved(&turns), saved(&format!("The brook runs {k}")));
        outside(&other, "The brook runs", "The brook dries");
        let until = Instant::now() + COMMAND_WITHIN;
        while !copy.ok(&["slide", &brook, "1"]).data().to_string().contains("The brook dries") {
            assert!(Instant::now() < until, "Brook was never read again{}", run.context());
            std::thread::sleep(Duration::from_millis(50));
        }
        outside(&file, &turns, "As the file says");
        let refused = copy.sp(&[keep[0], keep[1], &river]);
        assert!(!refused.ok() && refused.text().contains(&river), "{keep:?}: {}", refused.reply);
        let undone = copy.sp(&["undo"]);
        // On a slow computer the library's own look comes between the two, and takes the file.
        if !undone.ok() && run.looked_at(&river) {
            println!("{keep:?}: the library's look read {river} before Undo: that part not tried");
            continue;
        }
        assert!(undone.ok() && undone.data()["song"] == river, "{keep:?}: {}{}", undone.reply, run.context());
        let slide = copy.ok(&["slide", &river, "1"]).data().to_string();
        assert!(slide.contains(&flows), "{keep:?}: River as it was before its last change: {slide}");
    }
    copy.quit();
}

/// `go SONG N` for a slide added to the song's file outside the app: the plan, reading the song
/// as the app has it, refuses it; the real call then reads the song again (`App::perform`,
/// `songs::read_again_named`) and puts the new slide on screen, which its `#id` finds too. A dry
/// run reads nothing again: it says the refusal, and shows nothing.
#[test]
fn go_to_a_slide_added_outside_the_app_reads_the_song_again_and_shows_it() {
    let Some(run) = Run::new("go_to_a_slide_added_outside_the_app_reads_the_song_again_and_shows_it") else {
        return;
    };
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "[Verse 1]\nThe river flows\n\n[Chorus]\nAnd on"]);
    copy.quit();
    // Without its own look at the library's folders, which may find the slide before the dry run asks.
    let copy = run.start_with(&[("SOFTPRESENTER_LIBRARY_LOOK", "off")]);
    let file = song_file_with(&run.data, "The river flows").expect("River's file");
    let text = std::fs::read_to_string(&file).expect("River's file");
    let mut song: Value = serde_json::from_str(&text).expect("River as data");
    // A third group: the chorus's copy, with ids of its own.
    let mut bridge = song["groups"][1].clone();
    fresh_ids(&mut bridge, &mut 0);
    bridge["name"] = json!("Bridge");
    let id = bridge["slides"][0]["id"].as_str().expect("the new slide's id").to_owned();
    song["groups"].as_array_mut().expect("River's groups").push(bridge);
    std::fs::write(&file, serde_json::to_string_pretty(&song).expect("River as text")).expect("changed outside");

    let dry = copy.sp(&["--dry-run", "go", "River", "3"]);
    assert!(!dry.ok() && dry.text().contains("no slide 3"), "{}", dry.reply);
    assert!(copy.ok(&["status"]).data()["live"].is_null(), "the dry run showed nothing");
    let shown = copy.sp(&["go", "River", "3"]);
    assert!(shown.ok(), "River read again, then its new slide shown: {}{}", shown.reply, run.context());
    let live = copy.ok(&["status"]).data()["live"].clone();
    assert_eq!((&live["song"], &live["slide"], &live["slides"]), (&json!("River"), &json!(3), &json!(3)), "{live}");
    copy.ok(&["go", "River", "1"]);
    copy.ok(&["go", "River", &format!("#{id}")]);
    assert_eq!(copy.ok(&["status"]).data()["live"]["slide"], 3, "the new slide by its id");
    copy.quit();
}

/// A slide command for a slide added to the song's file outside the app goes through, however it
/// is typed (`--yes`, `reset`, a label of several words, the slide's `#id`): its plan, refused on
/// the song as the app has it, is made again from the song's file (`App::perform`).
#[test]
fn a_slide_added_outside_the_app_is_changed_however_the_command_is_typed() {
    let Some(run) = Run::new("a_slide_added_outside_the_app_is_changed_however_the_command_is_typed") else {
        return;
    };
    let words = "[Verse 1]\nThe river flows\n\n[Chorus]\nAnd on";
    let by_id = "#";
    let cases: [&[&str]; 8] = [
        &["slide", "delete", "River", "3", "--yes"],
        &["slide", "style", "River", "3", "reset"],
        &["slide", "label", "River", "3", "Big", "Ending"],
        &["slide", "label", "River", by_id, "Ending"],
        &["slide", "delete", "River", by_id],
        &["slide", "disable", "River", by_id],
        &["slide", "text", "River", by_id, "New"],
        &["slide", "move", "River", "1", "to", "3"],
    ];
    let copy = run.start();
    for k in 0..cases.len() {
        let title = format!("River {k}");
        copy.ok(&["song", "new", &title, "--words", &format!("{words} {k}")]);
    }
    copy.quit();
    let copy = run.start();
    for (k, typed) in cases.iter().enumerate() {
        let file = song_file_with(&run.data, &format!("And on {k}")).expect("the song's file");
        let text = std::fs::read_to_string(&file).expect("the song's file");
        let mut song: Value = serde_json::from_str(&text).expect("the song as data");
        let mut bridge = song["groups"][1].clone();
        fresh_ids(&mut bridge, &mut (k as u32 * 100));
        bridge["name"] = json!("Bridge");
        let id = format!("#{}", bridge["slides"][0]["id"].as_str().expect("the new slide's id"));
        song["groups"].as_array_mut().expect("the song's groups").push(bridge);
        std::fs::write(&file, serde_json::to_string_pretty(&song).expect("as text")).expect("changed outside");
        let title = format!("River {k}");
        let typed: Vec<&str> = typed
            .iter()
            .map(|word| match *word {
                "River" => title.as_str(),
                "#" => id.as_str(),
                word => word,
            })
            .collect();
        let dry = copy.sp(&[&["--dry-run"][..], &typed].concat());
        // (Unless the library's own look read it just before.)
        assert!(!dry.ok() || run.looked_at(&title), "{typed:?}: a dry run reads nothing again: {}", dry.reply);
        let real = copy.sp(&typed);
        assert!(real.ok(), "{typed:?}: {}{}", real.reply, run.context());
    }
    copy.quit();
}

/// A request in the structured form (version 3: `cmd`, a command's id, with `params`) is carried
/// out as the row's words are; one of the wrong shape is refused with its code, naming the param,
/// and nothing is done. A dry run (version 4) of a change changes nothing, and is never kept by
/// its key: the same key then makes the change. An option is never added that wasn't given: a
/// delete without `--yes` asks for it, as its typed words do. A version 3 request is refused a
/// dry run: an app of version 3 from before dry runs would have carried it out.
#[test]
fn a_structured_request_is_carried_out_as_its_rows_words() {
    let Some(run) = Run::new("a_structured_request_is_carried_out_as_its_rows_words") else { return };
    let copy = run.start();
    let made = copy.raw(&json!({"v": 3, "id": 1, "cmd": "playlist.new", "params": {"title": "Evening"}}));
    assert_eq!((&made["ok"], &made["id"]), (&json!(true), &json!(1)), "{made}{}", run.context());
    let dry = copy.raw(&json!({
        "v": 4, "id": 2, "cmd": "playlist.new", "params": {"title": "Morning"}, "dry_run": true, "key": "dry-morning"
    }));
    assert_eq!((&dry["ok"], &dry["data"]["dry_run"]), (&json!(true), &json!("plan")), "{dry}");
    assert_eq!((&dry["data"]["id"], &dry["data"]["params"]), (&json!("playlist.new"), &json!({"title": "Morning"})));
    assert_eq!(dry["data"]["plan"]["words"], "Make the playlist Morning.", "{dry}");
    for (params, param) in [(json!({}), "title"), (json!({"title": "Noon", "colour": "red"}), "colour")] {
        let wrong = copy.raw(&json!({"v": 3, "cmd": "playlist.new", "params": params}));
        assert_eq!((&wrong["code"], &wrong["data"]["param"]), (&json!("usage"), &json!(param)), "{wrong}");
    }
    let unknown = copy.raw(&json!({"v": 3, "cmd": "playlist.make", "params": {"title": "Noon"}}));
    assert_eq!(unknown["code"], "unknown_command", "{unknown}");
    let neither = copy.raw(&json!({"v": 3, "id": 9}));
    assert_eq!(neither["code"], "bad_request", "neither args nor cmd: {neither}");
    let not_there = copy.raw(&json!({"v": 4, "cmd": "announce", "params": {"song": "No Such Song"}, "dry_run": true}));
    assert_eq!((&not_there["code"], &not_there["data"]["dry_run"]), (&json!("not_found"), &json!("policy")));
    let older = copy.raw(&json!({"v": 3, "cmd": "playlist.new", "params": {"title": "Noon"}, "dry_run": true}));
    assert_eq!(older["code"], "bad_request", "a dry run comes with version 4: {older}");
    // No `--yes` given, none added: the dry run says it asks first, and the delete is refused.
    copy.ok(&["song", "new", "Delta", "--words", "Wide and slow"]);
    let delete = json!({"v": 4, "cmd": "song.delete", "params": {"song": "Delta"}});
    let mut dry_delete = delete.clone();
    dry_delete["dry_run"] = json!(true);
    let asks = copy.raw(&dry_delete);
    assert_eq!((&asks["ok"], &asks["data"]["asks_first"]), (&json!(true), &json!(true)), "{asks}");
    let unasked = copy.raw(&delete);
    assert_eq!(unasked["ok"], false, "no yes, no delete: {unasked}");
    assert!(song_titles(&copy).iter().any(|title| title == "Delta"), "Delta is still there");
    let lists = copy.ok(&["playlists"]);
    assert!(lists.text().contains("Evening"), "made: {lists:?}");
    assert!(!lists.text().contains("Morning") && !lists.text().contains("Noon"), "nothing else made: {lists:?}");
    let keyed = copy.raw(&json!({"v": 3, "cmd": "playlist.new", "params": {"title": "Morning"}, "key": "dry-morning"}));
    assert!(keyed["ok"] == json!(true) && keyed["warnings"].is_null(), "the change itself, not a kept reply: {keyed}");
    assert!(copy.ok(&["playlists"]).text().contains("Morning"));
    copy.quit();
}

/// A reply as a pin holds it: `ok` or its code, its words, and its data but for `state`, with
/// what differs each time (the test's folder, ids, revisions, a webhook's secret) put as a
/// word of its own.
fn steady(run: &Run, reply: &Value) -> String {
    fn even(value: &mut Value) {
        match value {
            Value::Object(fields) => {
                fields.remove("state");
                for (key, value) in fields {
                    if key == "rev" { *value = json!("REV") } else { even(value) }
                }
            }
            Value::Array(items) => items.iter_mut().for_each(even),
            _ => {}
        }
    }
    let mut data = reply["data"].clone();
    even(&mut data);
    let mut said = if reply["ok"] == true { "ok".to_owned() } else { text_of(&reply["code"]) };
    said.push_str(" | ");
    said.push_str(&text_of(&reply["text"]));
    if data.as_object().is_some_and(|fields| !fields.is_empty()) || data.is_array() {
        said.push_str(&format!(" | {data}"));
    }
    let mut said = with_folder_named(run, &said);
    // The day in the name of the folder a tidy keeps the songs' files in.
    const BACKUP: &str = "Backup before tidying ";
    let mut from = 0;
    while let Some(at) = said[from..].find(BACKUP).map(|at| from + at + BACKUP.len()) {
        said.replace_range(at..at + "2026-12-22".len(), "DATE");
        from = at;
    }
    let is_hex = |c: char| c.is_ascii_hexdigit();
    // The start of an id, as a refusal that lists several gives it, `(#3f2a9c1d)`, or as a list
    // of objects ends its lines.
    let short = |rest: &str| rest[9..].is_empty() || rest[9..].starts_with([')', '\n']) || rest[9..].starts_with(" | ");
    let mut out = String::new();
    let mut rest = said.as_str();
    while let Some(first) = rest.chars().next() {
        let uuid = rest.get(..36).is_some_and(|id| {
            id.char_indices().all(|(at, c)| if [8, 13, 18, 23].contains(&at) { c == '-' } else { is_hex(c) })
        });
        if uuid {
            out.push_str("ID");
            rest = &rest[36..];
        } else if rest.get(..69).is_some_and(|word| word.starts_with("spwh_") && word[5..].chars().all(is_hex)) {
            out.push_str("SECRET");
            rest = &rest[69..];
        } else if rest.get(..9).is_some_and(|id| id.starts_with('#') && id[1..].chars().all(is_hex)) && short(rest) {
            out.push_str("#ID");
            rest = &rest[9..];
        } else {
            out.push(first);
            rest = &rest[first.len_utf8()..];
        }
    }
    out
}

fn text_of(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_owned()
}

/// Live values, their sources and outputs, and the links to them, step by step, each with the
/// reply it gives (`steady`): held as they were before the rows were on plan and apply. Nothing
/// here sends or reads: each output and each source by address is paused.
const VALUE_STEPS: &[(&[&str], &str)] = &[
    (
        &["value"],
        r##"failed | Use value list, add, edit, set, set-many, clear, next, prev, current or remove. See sp help."##,
    ),
    (
        &["value", "zzz"],
        r##"failed | Use value list, add, edit, set, set-many, clear, next, prev, current or remove. See sp help."##,
    ),
    (
        &["value", "add"],
        r##"failed | Use value list, add, edit, set, set-many, clear, next, prev, current or remove. See sp help."##,
    ),
    (&["value", "add", "fundraiser", "kind=record", "prefix=$"], r##"ok | Added the live value fundraiser."##),
    (&["value", "add", "needs", "kind=list"], r##"ok | Added the live value needs."##),
    (&["value", "add", "speaker"], r##"ok | Added the live value speaker."##),
    (&["value", "add", "timed", "kind=number", "stale=60"], r##"ok | Added the live value timed."##),
    (&["value", "add", "speaker"], r##"failed | A live value already has the name speaker."##),
    (
        &["value", "add", "Bad/Name"],
        r##"failed | Use 1 to 40 letters, digits, spaces, hyphens or underscores for the name."##,
    ),
    (&["value", "add", "other", "kind=zzz"], r##"failed | Use kind=text, number, picture, record or list."##),
    (&["value", "add", "other", "plain"], r##"failed | Use key=value for each live value setting."##),
    (
        &["value", "edit", "speaker"],
        r##"failed | Use value list, add, edit, set, set-many, clear, next, prev, current or remove. See sp help."##,
    ),
    (&["value", "edit", "speaker", "name=Fundraiser"], r##"failed | A live value already has the name Fundraiser."##),
    (&["value", "edit", "speaker", "name=preacher"], r##"ok | Updated the live value preacher."##),
    (&["value", "edit", "preacher", "name=speaker"], r##"ok | Updated the live value speaker."##),
    (&["value", "edit", "nobody", "decimals=2"], r##"failed | There is no live value named nobody."##),
    (&["value", "edit", "timed", "decimals=2"], r##"ok | Updated the live value timed."##),
    (&["value", "edit", "timed", "decimals=2"], r##"ok | Updated the live value timed."##),
    (
        &["value", "set"],
        r##"failed | Use value list, add, edit, set, set-many, clear, next, prev, current or remove. See sp help."##,
    ),
    (
        &["value", "set", "speaker"],
        r##"failed | Use value list, add, edit, set, set-many, clear, next, prev, current or remove. See sp help."##,
    ),
    (&["value", "set", "speaker", "Ann", "Lee"], r##"ok | Set speaker."##),
    (&["value", "set", "speaker", "Ann", "Lee"], r##"ok | Set speaker."##),
    (&["value", "set", "timed", "12.5"], r##"ok | Set timed."##),
    (&["value", "set", "timed", "12.5"], r##"ok | Set timed."##),
    (&["value", "set", "timed", "twelve"], r##"failed | timed: Enter a finite number, such as 1520, -3.5 or 1e3."##),
    (&["value", "set", "nobody", "1"], r##"failed | There is no live value named nobody."##),
    (&["value", "set", "fundraiser", r#"{"raised":15200}"#], r##"ok | Set fundraiser."##),
    (
        &["value", "set", "fundraiser", "nonsense"],
        r##"failed | Give a record as a JSON object, and a list as a JSON array."##,
    ),
    (&["value", "set", "fundraiser.goal", "50000"], r##"ok | Set fundraiser.goal."##),
    (&["value", "set", "needs", r#"[{"text":"One"},{"text":"Two"}]"#], r##"ok | Set needs."##),
    (&["value", "set", "needs.9.text", "x"], r##"failed | needs.9.text: There is no such part of the live value."##),
    (
        &["value", "set-many"],
        r##"failed | Use value list, add, edit, set, set-many, clear, next, prev, current or remove. See sp help."##,
    ),
    (
        &["value", "set-many", r#"{"speaker":"Bo","needs.current":2}"#],
        r##"ok | Set live values: 2 changed. | {"changed":["needs.current","speaker"]}"##,
    ),
    (&["value", "set-many", r#"{"speaker":"Bo"}"#], r##"ok | Set live values: 0 changed. | {"changed":[]}"##),
    (&["value", "set-many", r#"{"speaker":"Cy","zebra":1}"#], r##"failed | There is no live value named zebra."##),
    (
        &["value", "set-many", "nonsense"],
        r##"failed | Give one JSON object, each key a path such as fundraiser.raised and each value what it is set to."##,
    ),
    (&["value", "next", "needs"], r##"ok | Showing item 1 of 2. | {"count":2,"current":1}"##),
    (&["value", "next", "needs"], r##"ok | Showing item 2 of 2. | {"count":2,"current":2}"##),
    (
        &["value", "next", "needs", "more"],
        r##"failed | Use value list, add, edit, set, set-many, clear, next, prev, current or remove. See sp help."##,
    ),
    (&["value", "next", "speaker"], r##"failed | speaker isn't a list."##),
    (&["value", "next", "nobody"], r##"failed | There is no live value named nobody."##),
    (&["value", "prev", "needs"], r##"ok | Showing item 1 of 2. | {"count":2,"current":1}"##),
    (&["value", "current", "needs", "2"], r##"ok | Showing item 2 of 2. | {"count":2,"current":2}"##),
    (&["value", "current", "needs", "9"], r##"failed | needs.current: Give an item's number, from 1 to 2."##),
    (
        &["value", "current", "needs"],
        r##"failed | Use value list, add, edit, set, set-many, clear, next, prev, current or remove. See sp help."##,
    ),
    (&["value", "current", "speaker", "1"], r##"failed | speaker.current: There is no such part of the live value."##),
    (&["value", "clear", "needs"], r##"ok | Cleared needs."##),
    (&["value", "next", "needs"], r##"failed | The list needs has no items."##),
    (&["value", "clear", "needs"], r##"ok | Cleared needs."##),
    (&["value", "clear", "nobody"], r##"failed | There is no live value named nobody."##),
    (
        &["value", "clear", "speaker", "extra"],
        r##"failed | Use value list, add, edit, set, set-many, clear, next, prev, current or remove. See sp help."##,
    ),
    (
        &["value", "remove", "timed", "extra"],
        r##"failed | Use value list, add, edit, set, set-many, clear, next, prev, current or remove. See sp help."##,
    ),
    (&["value", "remove", "timed"], r##"ok | Removed the live value timed."##),
    (&["value", "remove", "timed"], r##"failed | There is no live value named timed."##),
    (&["sources", "add"], r##"usage | sources lists the sources; source add, edit and the rest change them."##),
    (
        &["source", "zzz"],
        r##"usage | Write it as: source list | add NAME KIND ADDRESS [--format F] [--every SECONDS] [--header 'Name: value'] [--secret-header 'Name: value'] [--map FROM=TO] [--on EVENT] [--into PATH] [--subscribe TEXT] [--paused] | add --json '{…}' | edit NAME [options] | remove NAME | pause NAME | resume NAME | test NAME"##,
    ),
    (
        &["source", "add"],
        r##"usage | Write it as: source list | add NAME KIND ADDRESS [--format F] [--every SECONDS] [--header 'Name: value'] [--secret-header 'Name: value'] [--map FROM=TO] [--on EVENT] [--into PATH] [--subscribe TEXT] [--paused] | add --json '{…}' | edit NAME [options] | remove NAME | pause NAME | resume NAME | test NAME"##,
    ),
    (
        &["source", "add", "feed"],
        r##"usage | Write it as: source list | add NAME KIND ADDRESS [--format F] [--every SECONDS] [--header 'Name: value'] [--secret-header 'Name: value'] [--map FROM=TO] [--on EVENT] [--into PATH] [--subscribe TEXT] [--paused] | add --json '{…}' | edit NAME [options] | remove NAME | pause NAME | resume NAME | test NAME"##,
    ),
    (
        &["source", "add", "feed", "zzz", "https://example.org/x"],
        r##"usage | The kind of source is fetch, sse, websocket or file."##,
    ),
    (
        &[
            "source",
            "add",
            "feed",
            "fetch",
            "https://example.org/x",
            "--paused",
            "--secret-header",
            "X-Key: hidden-1234",
            "--map",
            "total=fundraiser.raised",
        ],
        r##"ok | Added the source feed. | {"name":"feed"}"##,
    ),
    (
        &["source", "add", "feed", "fetch", "https://example.org/x", "--paused"],
        r##"failed | There is already a source named feed."##,
    ),
    (
        &["source", "add", "bad/name", "fetch", "https://example.org/x", "--paused"],
        r##"usage | A source's name is 1 to 40 letters, digits, hyphens or underscores."##,
    ),
    (
        &["source", "add", "other", "fetch", "ftp://example.org/x", "--paused"],
        r##"usage | The address starts with http:// or https://."##,
    ),
    (
        &["source", "add", "other", "fetch", "https://example.org/x", "--zzz"],
        r##"usage | --zzz isn't something this command understands."##,
    ),
    (
        &["source", "add", "other", "--json", "nonsense"],
        r##"usage | The kind of source is fetch, sse, websocket or file."##,
    ),
    (&["source", "add", "--json", "nonsense"], r##"usage | The settings given couldn't be read (line 1, column 2)."##),
    (
        &["source", "add", "--json", r#"{"name":"json","kind":"file","url":"FOLDER/feed.json","paused":true}"#],
        r##"ok | Added the source json. | {"name":"json"}"##,
    ),
    (&["source", "add", "half", "file", "feed.json", "--paused"], r##"usage | A file is given by its full path."##),
    (
        &["source", "edit"],
        r##"usage | Write it as: source list | add NAME KIND ADDRESS [--format F] [--every SECONDS] [--header 'Name: value'] [--secret-header 'Name: value'] [--map FROM=TO] [--on EVENT] [--into PATH] [--subscribe TEXT] [--paused] | add --json '{…}' | edit NAME [options] | remove NAME | pause NAME | resume NAME | test NAME"##,
    ),
    (
        &["source", "edit", "nobody", "--every", "60"],
        r##"not_found | There is no source named nobody. | {"param":"source"}"##,
    ),
    (&["source", "edit", "feed", "--every", "60"], r##"ok | Changed the source feed. | {"name":"feed"}"##),
    (&["source", "edit", "feed", "--every", "0"], r##"usage | The time between fetches is 1 to 86,400 seconds."##),
    (
        &["source", "edit", "feed", "--url", "https://example.org/y", "--no-headers"],
        r##"ok | Changed the source feed. | {"name":"feed"}"##,
    ),
    (
        &["source", "edit", "json", "--json", r#"{"name":"zzz","kind":"file","url":"FOLDER/feed.json"}"#],
        r##"ok | Changed the source json. | {"name":"json"}"##,
    ),
    (
        &["source", "pause", "feed"],
        r##"ok | Paused the source feed: its values keep what they last showed. | {"name":"feed","paused":true}"##,
    ),
    (&["source", "pause", "nobody"], r##"not_found | There is no source named nobody. | {"param":"source"}"##),
    (
        &["source", "pause"],
        r##"usage | Write it as: source list | add NAME KIND ADDRESS [--format F] [--every SECONDS] [--header 'Name: value'] [--secret-header 'Name: value'] [--map FROM=TO] [--on EVENT] [--into PATH] [--subscribe TEXT] [--paused] | add --json '{…}' | edit NAME [options] | remove NAME | pause NAME | resume NAME | test NAME"##,
    ),
    (&["source", "resume", "json"], r##"ok | The source json runs again. | {"name":"json","paused":false}"##),
    (&["source", "resume", "json"], r##"ok | The source json runs again. | {"name":"json","paused":false}"##),
    (
        &["source", "pause", "json"],
        r##"ok | Paused the source json: its values keep what they last showed. | {"name":"json","paused":true}"##,
    ),
    (
        &["source", "remove"],
        r##"usage | Write it as: source list | add NAME KIND ADDRESS [--format F] [--every SECONDS] [--header 'Name: value'] [--secret-header 'Name: value'] [--map FROM=TO] [--on EVENT] [--into PATH] [--subscribe TEXT] [--paused] | add --json '{…}' | edit NAME [options] | remove NAME | pause NAME | resume NAME | test NAME"##,
    ),
    (&["source", "remove", "nobody"], r##"not_found | There is no source named nobody. | {"param":"source"}"##),
    (&["source", "delete", "json"], r##"ok | Removed the source json. | {"name":"json"}"##),
    (&["source", "remove", "feed"], r##"ok | Removed the source feed. | {"name":"feed"}"##),
    (&["sources"], r##"ok | There are no sources. | {"sources":[]}"##),
    (&["outputs", "add"], r##"usage | outputs lists the outputs; output add, set and the rest change them."##),
    (
        &["output", "zzz"],
        r##"usage | Write it as: output list | add osc HOST:PORT [--keys KEY,…|all] [--rate N] [--events NAME,…|all|none] [--paused] | add files FOLDER [--paused] | add webhook URL [--events NAME,…|all] [--paused] | set ID key=value… | remove ID | pause ID | resume ID | test ID"##,
    ),
    (
        &["output", "add"],
        r##"usage | Write it as: output list | add osc HOST:PORT [--keys KEY,…|all] [--rate N] [--events NAME,…|all|none] [--paused] | add files FOLDER [--paused] | add webhook URL [--events NAME,…|all] [--paused] | set ID key=value… | remove ID | pause ID | resume ID | test ID"##,
    ),
    (
        &["output", "add", "osc"],
        r##"usage | Write it as: output list | add osc HOST:PORT [--keys KEY,…|all] [--rate N] [--events NAME,…|all|none] [--paused] | add files FOLDER [--paused] | add webhook URL [--events NAME,…|all] [--paused] | set ID key=value… | remove ID | pause ID | resume ID | test ID"##,
    ),
    (
        &["output", "add", "osc", "192.168.250.20:9000", "--keys", "song,slide", "--rate", "5", "--paused"],
        r##"ok | Added osc-1: OSC to 192.168.250.20:9000. | {"id":"osc-1","kind":"osc","target":"192.168.250.20:9000"}"##,
    ),
    (
        &["output", "add", "osc", "nonsense"],
        r##"usage | Give the OSC program's address and port, such as 192.168.1.20:8000."##,
    ),
    (
        &["output", "add", "osc", "192.168.250.20:9000", "--zzz"],
        r##"usage | Write it as: output list | add osc HOST:PORT [--keys KEY,…|all] [--rate N] [--events NAME,…|all|none] [--paused] | add files FOLDER [--paused] | add webhook URL [--events NAME,…|all] [--paused] | set ID key=value… | remove ID | pause ID | resume ID | test ID"##,
    ),
    (
        &["output", "add", "osc", "192.168.250.20:9000", "--rate", "0"],
        r##"usage | --rate is how many times a second, 1 to 30."##,
    ),
    (
        &["output", "add", "files", "FOLDER/now", "--paused"],
        r##"ok | Added files-1: files to FOLDER/now. | {"id":"files-1","kind":"files","target":"FOLDER/now"}"##,
    ),
    (
        &["output", "add", "files", "relative", "--paused"],
        r##"usage | Give the folder by its full path, from the top of the disk."##,
    ),
    (
        &[
            "output",
            "add",
            "webhook",
            "https://hooks.example.org/x/k3y0123456789abcdef",
            "--events",
            "slide.changed",
            "--paused",
        ],
        r##"ok | Added webhook-1: webhook to https://hooks.example.org/x/k3y0123456789abcdef. Its secret signs each request and is shown only now: SECRET | {"id":"webhook-1","kind":"webhook","secret":"SECRET","target":"https://hooks.example.org/x/k3y0123456789abcdef"}"##,
    ),
    (
        &["output", "add", "webhook", "nonsense"],
        r##"usage | Give the webhook's full address, starting with https://."##,
    ),
    (
        &["output", "set"],
        r##"usage | Write it as: output list | add osc HOST:PORT [--keys KEY,…|all] [--rate N] [--events NAME,…|all|none] [--paused] | add files FOLDER [--paused] | add webhook URL [--events NAME,…|all] [--paused] | set ID key=value… | remove ID | pause ID | resume ID | test ID"##,
    ),
    (
        &["output", "set", "osc-1"],
        r##"usage | Write it as: output list | add osc HOST:PORT [--keys KEY,…|all] [--rate N] [--events NAME,…|all|none] [--paused] | add files FOLDER [--paused] | add webhook URL [--events NAME,…|all] [--paused] | set ID key=value… | remove ID | pause ID | resume ID | test ID"##,
    ),
    (&["output", "set", "osc-1", "rate=10"], r##"ok | Changed osc-1. | {"id":"osc-1"}"##),
    (
        &["output", "set", "osc-1", "zzz=1"],
        r##"usage | osc-1 takes: target=HOST:PORT keys=KEY,…|all rate=N events=NAME,…|all|none"##,
    ),
    (
        &["output", "set", "osc-1", "folder=/tmp"],
        r##"usage | osc-1 takes: target=HOST:PORT keys=KEY,…|all rate=N events=NAME,…|all|none"##,
    ),
    (
        &["output", "set", "osc-9", "rate=10"],
        r##"not_found | There's no output osc-9. See: sp output list | {"param":"output"}"##,
    ),
    (&["output", "set", "files-1", "folder=FOLDER/then"], r##"ok | Changed files-1. | {"id":"files-1"}"##),
    (
        &["output", "set", "webhook-1", "url=https://hooks.example.org/y/k3y0123456789abcdef"],
        r##"ok | Changed webhook-1. | {"id":"webhook-1"}"##,
    ),
    (
        &["output", "set", "webhook-1", "secret=new"],
        r##"ok | Changed webhook-1. Its new secret is shown only now: SECRET | {"id":"webhook-1","secret":"SECRET"}"##,
    ),
    (
        &["output", "pause", "osc-1"],
        r##"ok | Paused osc-1: it sends nothing until it is resumed. | {"id":"osc-1","paused":true}"##,
    ),
    (
        &["output", "pause", "OSC-1"],
        r##"ok | Paused osc-1: it sends nothing until it is resumed. | {"id":"osc-1","paused":true}"##,
    ),
    (
        &["output", "pause", "osc-9"],
        r##"not_found | There's no output osc-9. See: sp output list | {"param":"output"}"##,
    ),
    (
        &["output", "pause"],
        r##"usage | Write it as: output list | add osc HOST:PORT [--keys KEY,…|all] [--rate N] [--events NAME,…|all|none] [--paused] | add files FOLDER [--paused] | add webhook URL [--events NAME,…|all] [--paused] | set ID key=value… | remove ID | pause ID | resume ID | test ID"##,
    ),
    (
        &["output", "remove"],
        r##"usage | Write it as: output list | add osc HOST:PORT [--keys KEY,…|all] [--rate N] [--events NAME,…|all|none] [--paused] | add files FOLDER [--paused] | add webhook URL [--events NAME,…|all] [--paused] | set ID key=value… | remove ID | pause ID | resume ID | test ID"##,
    ),
    (
        &["output", "remove", "osc-9"],
        r##"not_found | There's no output osc-9. See: sp output list | {"param":"output"}"##,
    ),
    (&["output", "delete", "files-1"], r##"ok | Removed files-1. | {"id":"files-1"}"##),
    (&["output", "remove", "osc-1"], r##"ok | Removed osc-1. | {"id":"osc-1"}"##),
    (&["output", "remove", "webhook-1"], r##"ok | Removed webhook-1. | {"id":"webhook-1"}"##),
    (&["outputs"], r##"ok | No outputs. | []"##),
    (
        &["slide", "link"],
        r##"usage | slide link SONG N|all OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off [fields|picture|fill|show-when]"##,
    ),
    (
        &["slide", "link", "Fundraiser", "1"],
        r##"usage | slide link SONG N|all OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off [fields|picture|fill|show-when]"##,
    ),
    (
        &["slide", "link", "Fundraiser", "1", "1", "zzz"],
        r##"usage | slide link SONG N|all OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off [fields|picture|fill|show-when]"##,
    ),
    (
        &["slide", "link", "Fundraiser", "1", "1", "fields"],
        r##"ok | Fundraiser, slide 1: Main follows fields. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"Fundraiser"}]}"##,
    ),
    // Again: the song is as it was, so nothing is named as changed (as `theme link` below).
    (&["slide", "link", "Fundraiser", "1", "1", "fields"], r##"ok | Fundraiser, slide 1: Main follows fields."##),
    (
        &["slide", "link", "Fundraiser", "1", "Bar", "fill", "fundraiser.raised", "/", "fundraiser.goal"],
        r##"ok | Fundraiser, slide 1: Bar follows fill fundraiser.raised / fundraiser.goal. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"Fundraiser"}]}"##,
    ),
    (
        &["slide", "link", "Fundraiser", "1", "Bar", "fill", "///"],
        r##"failed | "///" isn't a value's part, or one out of another (fundraiser.raised / fundraiser.goal)."##,
    ),
    (
        &["slide", "link", "Fundraiser", "1", "Bar", "picture", "speaker"],
        r##"failed | Only a picture shows a picture value."##,
    ),
    (
        &["slide", "link", "Fundraiser", "all", "1", "show-when", "speaker"],
        r##"ok | Fundraiser, every slide: Main follows show-when speaker. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"Fundraiser"}]}"##,
    ),
    (
        &["slide", "link", "Fundraiser", "all", "Bar", "off"],
        r##"ok | Fundraiser, every slide: Bar follows no live values. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"Fundraiser"}]}"##,
    ),
    (&["slide", "link", "Fundraiser", "all", "Nothing", "off"], r##"failed | No slide has that object."##),
    (&["slide", "link", "Fundraiser", "9", "Bar", "off"], r##"failed | Slide numbers go from 1 to 2."##),
    (&["slide", "link", "Nobody", "1", "Bar", "off"], r##"not_found | No song called “Nobody”. | {"param":"song"}"##),
    (
        &["slide", "link", "Fundraiser", "1", "1", "off"],
        r##"ok | Fundraiser, slide 1: Main follows no live values. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"Fundraiser"}]}"##,
    ),
    (
        &["prop", "link"],
        r##"usage | prop link PROP OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off [fields|picture|fill|show-when]"##,
    ),
    (
        &["prop", "link", "Ticker", "1", "zzz"],
        r##"usage | prop link PROP OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off [fields|picture|fill|show-when]"##,
    ),
    (&["prop", "link", "Ticker", "1", "fields"], r##"ok | Ticker: Words follows fields."##),
    (&["prop", "link", "Ticker", "1", "fields"], r##"ok | Ticker: Words follows fields."##),
    (&["prop", "link", "Ticker", "1", "picture", "speaker"], r##"failed | Only a picture shows a picture value."##),
    (
        &["prop", "link", "Ticker", "9", "fields"],
        r##"not_found | Object numbers on this prop go from 1 to 1. | {"param":"object"}"##,
    ),
    (&["prop", "link", "Nobody", "1", "fields"], r##"not_found | No prop called “Nobody”. | {"param":"prop"}"##),
    (&["prop", "link", "Ticker", "1", "off"], r##"ok | Ticker: Words follows no live values."##),
    (
        &["theme", "link"],
        r##"usage | theme link THEME TEMPLATE OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off [fields|picture|fill|show-when]"##,
    ),
    (&["theme", "link", "Evening", "Blank", "1", "fields"], r##"failed | Only a text box has fields."##),
    (
        &["theme", "link", "Nobody", "Blank", "1", "fields"],
        r##"not_found | No theme called “Nobody”. | {"param":"theme"}"##,
    ),
    (
        &["theme", "link", "Evening", "Nobody", "1", "fields"],
        r##"not_found | No template called “Nobody”. Evening has: Two languages, One language, Bible, Blank. | {"param":"template"}"##,
    ),
    (
        &["theme", "link", "Evening", "Blank", "1", "zzz"],
        r##"usage | theme link THEME TEMPLATE OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off [fields|picture|fill|show-when]"##,
    ),
    (
        &["theme", "link", "Evening", "Blank", "Bar", "fill", "a.b", "/", "a.c"],
        r##"ok | Evening, Blank: Bar follows fill a.b / a.c. | {"changed":[{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}]}"##,
    ),
    (
        &["theme", "link", "Evening", "Blank", "Bar", "fill", "a.b", "/", "a.c"],
        r##"ok | Evening, Blank: Bar follows fill a.b / a.c."##,
    ),
    (
        &["theme", "link", "Evening", "Blank", "Bar", "picture", "a.b"],
        r##"failed | Only a picture shows a picture value."##,
    ),
    (
        &["theme", "link", "Evening", "Blank", "Bar", "off"],
        r##"ok | Evening, Blank: Bar follows no live values. | {"changed":[{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}]}"##,
    ),
];

/// Remote Control's devices and pairings while it is off, a room box let go, and the Updates
/// row's keys, as [`VALUE_STEPS`]: held as they were before the rows were on plan and apply.
const REMOTE_STEPS: &[(&[&str], &str)] = &[
    (&["remote", "password"], r##"failed | Give the password on the standard input: sp remote password"##),
    (&["remote", "password", "short"], r##"failed | A password needs at least 10 letters, figures or signs."##),
    (
        &["remote", "password", "a-long-enough-password"],
        r##"ok | The password is set; every device signs in again with it.
Remote Control listens on every network this computer is on.
Pages connected: 0   Devices remembered: 0 | {"address":null,"address_by_ip":null,"devices":[],"fingerprint":null,"listen":"network","name":null,"on":false,"pages":[],"pairing":null,"password_set":true,"password_short":false,"port":4316,"port_problem":null}"##,
    ),
    (&["remote", "forget"], r##"usage | remote forget ID|all"##),
    (&["remote", "forget", "nobody"], r##"failed | No device nobody is remembered (sp remote lists them)."##),
    (
        &["remote", "forget", "all"],
        r##"ok | Forgot every device.
Remote Control listens on every network this computer is on.
Pages connected: 0   Devices remembered: 0 | {"address":null,"address_by_ip":null,"devices":[],"fingerprint":null,"listen":"network","name":null,"on":false,"pages":[],"pairing":null,"password_set":true,"password_short":false,"port":4316,"port_problem":null}"##,
    ),
    (&["remote", "forget", "ALL"], r##"failed | No device ALL is remembered (sp remote lists them)."##),
    (
        &["remote", "disconnect"],
        r##"usage | remote disconnect N   (use the page number listed under Pages connected in sp remote)"##,
    ),
    (
        &["remote", "disconnect", "x"],
        r##"usage | remote disconnect N   (use the page number listed under Pages connected in sp remote)"##,
    ),
    (&["remote", "disconnect", "4"], r##"failed | No page 4 is connected. See Pages connected in sp remote."##),
    (&["remote", "pair"], r##"failed | Switch Remote Control on first: sp remote on."##),
    (&["remote", "pair", "--editing"], r##"failed | Switch Remote Control on first: sp remote on."##),
    (&["remote", "pair", "--read"], r##"failed | Switch Remote Control on first: sp remote on."##),
    (&["remote", "pair", "--main"], r##"failed | Switch Remote Control on first: sp remote on."##),
    (
        &["remote", "pair", "--agent"],
        r##"failed | Pairing a program as an agent isn't built yet. An AI assistant on this computer connects through sp mcp."##,
    ),
    (&["remote", "pair", "zzz"], r##"usage | remote pair [--editing | --read | --main] | remote pair off"##),
    (&["remote", "pair", "--read", "more"], r##"usage | remote pair [--editing | --read | --main] | remote pair off"##),
    (&["remote", "pair", "off"], r##"ok | Pairing is closed."##),
    (&["remote", "pair", "OFF"], r##"ok | Pairing is closed."##),
    (
        &["remote", "overlays", "pair"],
        r##"failed | Turn on Remote Control first: a browser source on another computer comes in through it."##,
    ),
    (
        &["remote", "overlays", "pair", "off"],
        r##"ok | The overlay pairing is closed.
The overlay pages are off for this computer (sp remote overlays on).
For another computer, switch Remote Control on (sp remote on).
Corner mark: no picture. | {"local":{"address":null,"on":false,"port":4317,"streams":0},"logo":false,"pages":["words","song","next","message","bug","all","timer","value"],"remote":{"address":null}}"##,
    ),
    (
        &["remote", "overlays", "pair", "zzz"],
        r##"usage | remote overlays [status] | on | off | port N | pair | pair off | logo FILE | logo off | custom | custom example"##,
    ),
    (
        &["remote", "overlays", "logo", "off"],
        r##"ok | No corner mark's picture was chosen.
The overlay pages are off for this computer (sp remote overlays on).
For another computer, switch Remote Control on (sp remote on).
Corner mark: no picture. | {"local":{"address":null,"on":false,"port":4317,"streams":0},"logo":false,"pages":["words","song","next","message","bug","all","timer","value"],"remote":{"address":null}}"##,
    ),
    (
        &["remote", "overlays", "zzz"],
        r##"usage | remote overlays [status] | on | off | port N | pair | pair off | logo FILE | logo off | custom | custom example"##,
    ),
    (
        &["room", "detach"],
        r##"usage | room | room attach ADDRESS:PORT --code NNNNNN --check XXXX-XXXX-XXXX-XXXX | room release NAME | room take NAME | room detach NAME | room main [disconnect|connect]"##,
    ),
    (&["room", "detach", "Hall"], r##"failed | No room attached is Hall."##),
    (&["room", "detach", "Main", "Hall"], r##"failed | No room attached is Main Hall."##),
    (
        &["room", "zzz"],
        r##"usage | room | room attach ADDRESS:PORT --code NNNNNN --check XXXX-XXXX-XXXX-XXXX | room release NAME | room take NAME | room detach NAME | room main [disconnect|connect]"##,
    ),
    (
        &["update", "agree"],
        concat!("failed | No new version is waiting for a yes. This is version ", env!("CARGO_PKG_VERSION"), "."),
    ),
    (
        &["update", "agree", "on"],
        concat!("failed | No new version is waiting for a yes. This is version ", env!("CARGO_PKG_VERSION"), "."),
    ),
    (
        &["update", "agree", "off"],
        concat!("failed | No new version is waiting for a yes. This is version ", env!("CARGO_PKG_VERSION"), "."),
    ),
    (
        &["update", "agree", "yes"],
        concat!("failed | No new version is waiting for a yes. This is version ", env!("CARGO_PKG_VERSION"), "."),
    ),
    (
        &["update", "agree", "no"],
        concat!("failed | No new version is waiting for a yes. This is version ", env!("CARGO_PKG_VERSION"), "."),
    ),
    (&["update", "agree", "maybe"], r##"usage | update agree [on|off]"##),
    (
        &["update", "agree", "on", "now"],
        r##"usage | update [status] | update check | update install | update agree [on|off] | update cancel | update daily on|off | update copies | update put-back N --yes | update go-back --yes"##,
    ),
    (
        &["update", "cancel"],
        concat!("failed | Nothing is downloading. This is version ", env!("CARGO_PKG_VERSION"), "."),
    ),
    (
        &["update", "cancel", "now"],
        r##"usage | update [status] | update check | update install | update agree [on|off] | update cancel | update daily on|off | update copies | update put-back N --yes | update go-back --yes"##,
    ),
    (&["update", "daily"], r##"usage | update daily on|off"##),
    (
        &["update", "daily", "on"],
        r##"ok | SoftPresenter checks for a newer version once a day, never while anything is on the screens."##,
    ),
    (&["update", "daily", "off"], r##"ok | SoftPresenter checks for a newer version only when asked."##),
    (&["update", "daily", "maybe"], r##"usage | update daily on|off"##),
    (
        &["update", "zzz"],
        r##"usage | update [status] | update check | update install | update agree [on|off] | update cancel | update daily on|off | update copies | update put-back N --yes | update go-back --yes"##,
    ),
];

/// The objects of a slide, a prop, a template and a stage layout, added, set, moved in the stack,
/// renamed, hidden, locked, copied and deleted, on the screens and off them, as
/// [`VALUE_STEPS`]: held as they were before the rows were on plan and apply.
const OBJECT_STEPS: &[(&[&str], &str)] = &[
    (
        &["object"],
        r##"usage | object list|info|add|set|delete|duplicate|order|rename|hide|lock|build|builds slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT …, object keys"##,
    ),
    (
        &["object", "zzz"],
        r##"usage | object list|info|add|set|delete|duplicate|order|rename|hide|lock|build|builds slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT …, object keys"##,
    ),
    (
        &["object", "add"],
        r##"usage | object add slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT text [WORDS] | shape [SHAPE] | media ITEM | web URL | ndi [SOURCE] | airplay | linked WHAT [key=value…]"##,
    ),
    (
        &["object", "add", "prop"],
        r##"usage | object add slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT text [WORDS] | shape [SHAPE] | media ITEM | web URL | ndi [SOURCE] | airplay | linked WHAT [key=value…]"##,
    ),
    (
        &["object", "add", "prop", "Welcome"],
        r##"usage | object add slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT text [WORDS] | shape [SHAPE] | media ITEM | web URL | ndi [SOURCE] | airplay | linked WHAT [key=value…]"##,
    ),
    (
        &["object", "add", "prop", "Nobody"],
        r##"usage | object add slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT text [WORDS] | shape [SHAPE] | media ITEM | web URL | ndi [SOURCE] | airplay | linked WHAT [key=value…]"##,
    ),
    (
        &["object", "set", "prop", "Nobody", "Bar"],
        r##"usage | object set slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT key=value…   (sp object keys lists them)"##,
    ),
    (
        &["object", "set", "prop", "Nobody", "Bar", "x=1"],
        r##"not_found | No prop called “Nobody”. | {"param":"prop"}"##,
    ),
    (
        &["object", "order", "prop", "Nobody", "Bar", "sideways"],
        r##"not_found | No prop called “Nobody”. | {"param":"prop"}"##,
    ),
    (
        &["object", "add", "slide", "River"],
        r##"usage | object add slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT text [WORDS] | shape [SHAPE] | media ITEM | web URL | ndi [SOURCE] | airplay | linked WHAT [key=value…]"##,
    ),
    (
        &["object", "rename", "slide", "Nobody", "1", "Bar", "Line"],
        r##"not_found | No song called “Nobody”. | {"param":"song"}"##,
    ),
    (&["object", "add", "prop", "Nobody", "text"], r##"not_found | No prop called “Nobody”. | {"param":"prop"}"##),
    (
        &["object", "add", "prop", "Welcome", "zzz"],
        r##"usage | object add slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT text [WORDS] | shape [SHAPE] | media ITEM | web URL | ndi [SOURCE] | airplay | linked WHAT [key=value…]"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "text"],
        r##"ok | the prop Welcome: Text 2 added (text). | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Text 2"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Text 2","number":2,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "text", "Good morning", "size=80", "name=Title"],
        r##"ok | the prop Welcome: Title added (text), says "Good morning", named Title, size 80. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Title"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Title","number":3,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "shape"],
        r##"ok | the prop Welcome: Rectangle added (shape). | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Rectangle"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Rectangle","number":4,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "SHAPE", "star", "fill=#c00000", "x=100", "y=100", "name=Bar"],
        r##"ok | the prop Welcome: Bar added (shape), fill #c00000, named Bar, at x=100 y=100 w=600 h=400. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Bar"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":100.0,"y":100.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":5,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (&["object", "add", "prop", "Welcome", "shape", "blob"], r##"failed | No shape is called blob."##),
    (&["object", "add", "prop", "Welcome", "shape", "star", "x=nan"], r##"failed | x is a number, not nan."##),
    (&["object", "add", "prop", "Welcome", "shape", "star", "w=1e39"], r##"failed | w is a number, not 1e39."##),
    (
        &["object", "add", "prop", "Welcome", "shape", "star", "w=100001"],
        r##"failed | w is between -100000 and 100000, not 100001."##,
    ),
    (&["object", "add", "prop", "Welcome", "shape", "star", "w=0"], r##"failed | w must be more than 0, not 0."##),
    (
        &["object", "add", "prop", "Welcome", "shape", "star", "url=example.org"],
        r##"failed | url isn't a setting of a shape object. See: sp object keys"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "ndi", "STREAM-PC (Camera 1)", "quality=light"],
        r##"ok | the prop Welcome: NDI source added (ndi), source STREAM-PC (Camera 1), Light quality. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"NDI source"}],"object":{"box":{"h":1080.0,"own":true,"w":1920.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"ndi","locked":false,"name":"NDI source","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "ndi"],
        r##"ok | the prop Welcome: NDI source 2 added (ndi). | {"changed":[{"id":"ID","kind":"object","made":true,"name":"NDI source 2"}],"object":{"box":{"h":1080.0,"own":true,"w":1920.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"ndi","locked":false,"name":"NDI source 2","number":2,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "airplay", "scaling=fill"],
        r##"ok | the prop Welcome: AirPlay added (airplay), fits Fill. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"AirPlay"}],"object":{"box":{"h":1080.0,"own":true,"w":1920.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"airplay","locked":false,"name":"AirPlay","number":3,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "linked"],
        r##"usage | object add slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT text [WORDS] | shape [SHAPE] | media ITEM | web URL | ndi [SOURCE] | airplay | linked WHAT [key=value…]"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "linked", "Clock"],
        r##"ok | the prop Welcome: Clock added (linked). | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Clock"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Clock","number":9,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "linked", "nothing"],
        r##"not_found | No linked text called “nothing”. Linked text shows: Clock, Date, Song Title, Group, Slide Label, Next Slide, Slide Notes, Stage Message, Copyright, Timer: The first one running, Timer: Countdown. | {"param":"linked_text"}"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "linked", "Timer: Countdown"],
        r##"ok | the prop Welcome: Timer: Countdown added (linked). | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Timer: Countdown"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Timer: Countdown","number":10,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (&["object", "add", "prop", "Welcome", "linked", "Date", "x=nan"], r##"failed | x is a number, not nan."##),
    (
        &["object", "add", "prop", "Welcome", "text", "text=Twice"],
        r##"ok | the prop Welcome: Text 11 added (text), says "Twice". | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Text 11"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Text 11","number":11,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (&["object", "add", "prop", "Welcome", "text", "a", "name="], r##"failed | An object's name can't be empty."##),
    (
        &["object", "add", "prop", "Welcome", "text", "a", "shows=Clock"],
        r##"bad_request | shows isn't a setting slide style knows (see slide style keys)."##,
    ),
    (
        &["object", "add", "prop", "Welcome", "web"],
        r##"usage | object add slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT text [WORDS] | shape [SHAPE] | media ITEM | web URL | ndi [SOURCE] | airplay | linked WHAT [key=value…]"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "web", "example.org", "x=10"],
        r##"ok | the prop Welcome: Web page added (web), shows the web page https://example.org, at x=10 y=0 w=1920 h=1080. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Web page"}],"object":{"box":{"h":1080.0,"own":true,"w":1920.0,"x":10.0,"y":0.0},"hidden":false,"id":"ID","kind":"web","locked":false,"name":"Web page","number":4,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "web", "notaweb://x"],
        r##"failed | notaweb://x isn't an address SoftPresenter shows: it must start with https://."##,
    ),
    (
        &["object", "add", "prop", "Welcome", "media"],
        r##"usage | object add slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT text [WORDS] | shape [SHAPE] | media ITEM | web URL | ndi [SOURCE] | airplay | linked WHAT [key=value…]"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "media", "Nowhere.png"],
        r##"not_found | No media item called “Nowhere.png”. | {"param":"media_item"}"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "media", "Sunrise.png", "name=Sky", "fit=fill"],
        r##"ok | the prop Welcome: Sky added (media), named Sky, fits Fill. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Sky"}],"object":{"box":{"h":540.0,"own":true,"w":960.0,"x":480.0,"y":270.0},"hidden":false,"id":"ID","kind":"media","locked":false,"name":"Sky","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "media", "Sunrise.png", "url=example.org"],
        r##"failed | url isn't a setting of a media object. See: sp object keys"##,
    ),
    (
        &["object", "add", "prop", "Welcome", "shape", "rectangle", "build_in=dissolve", "name=Built"],
        r##"ok | the prop Welcome: Built added (shape), build in Dissolve, named Built. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Built"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Built","number":14,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "add", "template", "Evening", "Two languages", "text", "build_in=dissolve"],
        r##"failed | This template has no builds: objects come on and go off by builds on slides and props only."##,
    ),
    (
        &["object", "add", "template", "Evening", "Two languages", "text", "Hello"],
        r##"ok | Evening, Two languages: Text 4 added (text), says "Hello". | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Text 4"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Text 4","number":4,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "add", "template", "Evening", "Two languages", "shape", "name=Bar"],
        r##"ok | Evening, Two languages: Bar added (shape), named Bar. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Bar"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "add", "template", "Evening", "Two languages", "linked", "Clock"],
        r##"ok | Evening, Two languages: Clock added (linked). | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Clock"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Clock","number":2,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "add", "template", "Evening", "Nobody", "shape"],
        r##"not_found | No template called “Nobody”. Evening has: Two languages, One language, Bible, Blank. | {"param":"template"}"##,
    ),
    (
        &["object", "add", "template", "Nobody", "Blank", "shape"],
        r##"not_found | No theme called “Nobody”. | {"param":"theme"}"##,
    ),
    (
        &["object", "add", "stage", "Band", "text", "Hello"],
        r##"ok | the stage layout Band: Text 7 added (text), says "Hello". | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Text 7"},{"id":"ID","kind":"layout","name":"Band","rev":"REV"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Text 7","number":7,"role":null},"of":{"at":{"layout":2},"kind":"stage layout","name":"the stage layout Band"}}"##,
    ),
    (
        &["object", "add", "stage", "Band", "shape", "name=Bar"],
        r##"ok | the stage layout Band: Bar added (shape), named Bar. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Bar"},{"id":"ID","kind":"layout","name":"Band","rev":"REV"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":8,"role":null},"of":{"at":{"layout":2},"kind":"stage layout","name":"the stage layout Band"}}"##,
    ),
    (
        &["object", "add", "stage", "Band", "linked", "Clock"],
        r##"ok | the stage layout Band: Clock added (linked). | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Clock"},{"id":"ID","kind":"layout","name":"Band","rev":"REV"}],"object":{"box":{"h":200.0,"own":true,"w":800.0,"x":560.0,"y":440.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Clock","number":9,"role":"clock"},"of":{"at":{"layout":2},"kind":"stage layout","name":"the stage layout Band"}}"##,
    ),
    (
        &["object", "add", "stage", "Band", "linked", "Timer: Countdown"],
        r##"ok | the stage layout Band: Timer: Countdown added (linked). | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Timer: Countdown"},{"id":"ID","kind":"layout","name":"Band","rev":"REV"}],"object":{"box":{"h":200.0,"own":true,"w":800.0,"x":560.0,"y":440.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Timer: Countdown","number":10,"role":"timer"},"of":{"at":{"layout":2},"kind":"stage layout","name":"the stage layout Band"}}"##,
    ),
    (
        &["object", "add", "stage", "Nobody", "shape"],
        r##"not_found | No stage layout called “Nobody”. The stage layouts: Words and Next, Band, Words Only, Words and Notes, Clock and Timer. | {"param":"stage_layout"}"##,
    ),
    (
        &["object", "add", "stage", "Band", "shape", "build_out=fly"],
        r##"failed | This stage layout has no builds: objects come on and go off by builds on slides and props only."##,
    ),
    (
        &["object", "add", "template", "Evening", "Two languages", "ndi", "CAM"],
        r##"ok | Evening, Two languages: NDI source added (ndi), source CAM. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"NDI source"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":1080.0,"own":true,"w":1920.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"ndi","locked":false,"name":"NDI source","number":2,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "add", "template", "Evening", "Two languages", "airplay"],
        r##"ok | Evening, Two languages: AirPlay added (airplay). | {"changed":[{"id":"ID","kind":"object","made":true,"name":"AirPlay"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":1080.0,"own":true,"w":1920.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"airplay","locked":false,"name":"AirPlay","number":3,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "add", "template", "Evening", "Two languages", "web", "example.org"],
        r##"ok | Evening, Two languages: Web page added (web), shows the web page https://example.org. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Web page"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":1080.0,"own":true,"w":1920.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"web","locked":false,"name":"Web page","number":4,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "add", "template", "Evening", "Two languages", "media", "Sunrise.png"],
        r##"ok | Evening, Two languages: Sunrise added (media). | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Sunrise"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":540.0,"own":true,"w":960.0,"x":480.0,"y":270.0},"hidden":false,"id":"ID","kind":"media","locked":false,"name":"Sunrise","number":1,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "add", "stage", "Band", "media", "Sunrise.png", "name=Photo"],
        r##"ok | the stage layout Band: Photo added (media), named Photo. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Photo"},{"id":"ID","kind":"layout","name":"Band","rev":"REV"}],"object":{"box":{"h":540.0,"own":true,"w":960.0,"x":480.0,"y":270.0},"hidden":false,"id":"ID","kind":"media","locked":false,"name":"Photo","number":1,"role":null},"of":{"at":{"layout":2},"kind":"stage layout","name":"the stage layout Band"}}"##,
    ),
    (
        &["object", "add", "slide", "River", "1", "media", "Sunrise.png", "name=Photo"],
        r##"ok | River, slide 1: Photo added (media), named Photo. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Photo"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":540.0,"own":true,"w":960.0,"x":480.0,"y":270.0},"hidden":false,"id":"ID","kind":"media","locked":false,"name":"Photo","number":1,"role":null},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "add", "stage", "Band", "ndi"],
        r##"ok | the stage layout Band: NDI source added (ndi). | {"changed":[{"id":"ID","kind":"object","made":true,"name":"NDI source"},{"id":"ID","kind":"layout","name":"Band","rev":"REV"}],"object":{"box":{"h":1080.0,"own":true,"w":1920.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"ndi","locked":false,"name":"NDI source","number":2,"role":null},"of":{"at":{"layout":2},"kind":"stage layout","name":"the stage layout Band"}}"##,
    ),
    (
        &["object", "undo"],
        r##"usage | object list|info|add|set|delete|duplicate|order|rename|hide|lock|build|builds slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT …, object keys"##,
    ),
    (
        &["undo"],
        r##"ok | Put the objects of the stage layout Band back as they were. The original change was made from the command line. | {"by":"from the command line","changed":[{"id":"ID","kind":"layout","name":"Band","rev":"REV"}]}"##,
    ),
    (
        &["object", "add", "slide", "River", "1", "shape", "name=Bar", "fill=#c00000"],
        r##"ok | River, slide 1: Bar added (shape), named Bar, fill #c00000. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Bar"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":3,"role":null},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "add", "slide", "River", "1", "text", "Second box", "name=Second"],
        r##"ok | River, slide 1: Second added (text), says "Second box", named Second. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Second"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Second","number":4,"role":null},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "add", "slide", "River", "1", "linked", "Slide Notes", "name=Notes"],
        r##"ok | River, slide 1: Notes added (linked), named Notes. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Notes"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Notes","number":5,"role":null},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (&["object", "add", "slide", "River", "9", "shape"], r##"failed | Slide numbers go from 1 to 2."##),
    (
        &["object", "add", "slide", "Nobody", "1", "shape"],
        r##"not_found | No song called “Nobody”. | {"param":"song"}"##,
    ),
    (
        &["object", "set"],
        r##"usage | object set slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT key=value…   (sp object keys lists them)"##,
    ),
    (
        &["object", "set", "prop", "Welcome"],
        r##"usage | object set slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT key=value…   (sp object keys lists them)"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar"],
        r##"usage | object set slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT key=value…   (sp object keys lists them)"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Nothing", "x=1"],
        r##"not_found | This prop has no object called Nothing. It has: 1 Sky, 2 NDI source, 3 NDI source 2, 4 AirPlay, 5 Web page, 6 Words, 7 Text 2, 8 Title, 9 Rectangle, 10 Bar, 11 Clock, 12 Timer: Countdown, 13 Text 11, 14 Built. | {"param":"object"}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "99", "x=1"],
        r##"not_found | Object numbers on this prop go from 1 to 14. | {"param":"object"}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "plain"],
        r##"failed | plain: write each setting as key=value. See: sp object keys"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "fill=#00ff00", "corners=20"],
        r##"failed | Only a rectangle has corners to round."##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "fill=#00ff00", "x=50", "y=60", "w=70", "h=80"],
        r##"ok | the prop Welcome: Bar fill #00ff00, at x=50 y=60 w=70 h=80. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":10,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "fill=#00ff00", "x=50", "y=60", "w=70", "h=80"],
        r##"ok | the prop Welcome: Bar is already so; nothing changed. | {"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":10,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (&["object", "set", "prop", "Welcome", "Bar", "x=inf"], r##"failed | x is a number, not inf."##),
    (
        &["object", "set", "prop", "Welcome", "Bar", "x=-100001"],
        r##"failed | x is between -100000 and 100000, not -100001."##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "rotation=nan"],
        r##"failed | rotation goes from -360 to 360, not nan."##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "rotation=1e39"],
        r##"failed | rotation goes from -360 to 360, not 1e39."##,
    ),
    (&["object", "set", "prop", "Welcome", "Bar", "opacity=101"], r##"failed | opacity goes from 0 to 100, not 101."##),
    (
        &["object", "set", "prop", "Welcome", "Bar", "opacity=50", "stroke=3", "stroke_color=#ffffff"],
        r##"ok | the prop Welcome: Bar opacity 50%, stroke 3, stroke colour #ffffff. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":10,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "box_shadow=on", "box_shadow_blur=nan"],
        r##"failed | box_shadow_blur goes from 0 to 200, not nan."##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "gradient=linear", "gradient_to=#000000", "gradient_angle=45"],
        r##"ok | the prop Welcome: Bar gradient linear, gradient_to #000000, gradient_angle 45. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":10,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "shape=ellipse"],
        r##"ok | the prop Welcome: Bar shape Ellipse. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":10,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "corners=20"],
        r##"failed | Only a rectangle has corners to round."##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "flip_h=on", "flip_v=maybe"],
        r##"failed | flip_v is on or off, not maybe."##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "zzz=1"],
        r##"failed | zzz isn't a setting of a shape object. See: sp object keys"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "text=Hello"],
        r##"failed | text isn't a setting of a shape object. See: sp object keys"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Title", "text=Hi\\nthere", "size=90", "weight=bold"],
        r##"ok | the prop Welcome: Title says "Hi / there", size 90, weight bold. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Title"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Title","number":8,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Title", "size=nan"],
        r##"bad_request | size goes from 1 to 1000, not nan."##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Title", "size=1001"],
        r##"bad_request | size goes from 1 to 1000, not 1001."##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Title", "reset"],
        r##"ok | the prop Welcome: Title back to the theme's look. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Title"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Title","number":8,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Title", "shows=Clock"],
        r##"ok | the prop Welcome: Title shows Clock. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Title"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Title","number":8,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Title", "clock_hours=24", "clock_seconds=off"],
        r##"ok | the prop Welcome: Title clock hours 24, clock seconds off. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Title"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Title","number":8,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Title", "text=Again"],
        r##"failed | A linked box shows what it is linked to: it has no words of its own to set."##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Title", "shows=own"],
        r##"ok | the prop Welcome: Title shows its own words. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Title"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Title","number":8,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Title", "timer_format=hms"],
        r##"failed | timer_format is for a box that shows a timer."##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Title", "shows=Timer: Countdown", "timer_format=minutes"],
        r##"ok | the prop Welcome: Title shows Timer: Countdown, timer format minutes. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Title"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Title","number":8,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Title", "shows=nothing"],
        r##"not_found | No linked text called “nothing”. Shows: own, Clock, Date, Song Title, Group, Slide Label, Next Slide, Slide Notes, Stage Message, Copyright, Timer: The first one running, Timer: Countdown. | {"param":"linked_text"}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Title", "shows=Clock", "shows=Date", "size=55"],
        r##"ok | the prop Welcome: Title shows Clock, shows Date, size 55. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Title"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Title","number":8,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Title", "shows=Clock", "size=nan"],
        r##"bad_request | size goes from 1 to 1000, not nan."##,
    ),
    (&["object", "set", "prop", "Welcome", "Bar", "shows=Clock"], r##"failed | Only a text box shows linked text."##),
    (
        &["object", "set", "prop", "Welcome", "Web page", "url=example.com"],
        r##"ok | the prop Welcome: Web page shows the web page https://example.com. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Web page"}],"object":{"box":{"h":1080.0,"own":true,"w":1920.0,"x":10.0,"y":0.0},"hidden":false,"id":"ID","kind":"web","locked":false,"name":"Web page","number":5,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Web page", "url=notaweb://x"],
        r##"failed | notaweb://x isn't an address SoftPresenter shows: it must start with https://."##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "url=example.org"],
        r##"failed | url isn't a setting of a shape object. See: sp object keys"##,
    ),
    (&["object", "set", "prop", "Welcome", "Bar", "name="], r##"failed | An object's name can't be empty."##),
    (
        &["object", "set", "prop", "Welcome", "Bar", "name=Block", "hidden=on", "locked=on"],
        r##"ok | the prop Welcome: Block named Block, hidden, locked. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Block"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":true,"id":"ID","kind":"shape","locked":true,"name":"Block","number":10,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Block", "name=Bar", "hidden=off", "locked=off"],
        r##"ok | the prop Welcome: Bar named Bar, shown, unlocked. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":10,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "build_in=fly", "build_in_side=left", "build_in_seconds=11"],
        r##"failed | build_in_seconds goes from 0 to 10, not 11."##,
    ),
    (
        &["object", "set", "template", "Evening", "Two languages", "Main", "size=70", "x=10"],
        r##"ok | Evening, Two languages: Main at x=10 y=170 w=1680 h=400, size 70. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Main"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":400.0,"own":true,"w":1680.0,"x":10.0,"y":170.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Main","number":7,"role":"primary"},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "set", "template", "Evening", "Two languages", "Main", "shows=Clock"],
        r##"failed | This box holds the slide's words (its Holds row): it shows nothing else."##,
    ),
    (
        &["object", "set", "template", "Evening", "Two languages", "Bar", "build_in=zoom"],
        r##"failed | This template has no builds: objects come on and go off by builds on slides and props only."##,
    ),
    (
        &["object", "set", "template", "Evening", "Two languages", "Bar", "x=0", "y=0", "w=100", "h=20"],
        r##"ok | Evening, Two languages: Bar at x=0 y=0 w=100 h=20. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":20.0,"own":true,"w":100.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":2,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "set", "template", "Evening", "Two languages", "Bar", "x=0", "y=0", "w=100", "h=20"],
        r##"ok | Evening, Two languages: Bar is already so; nothing changed. | {"object":{"box":{"h":20.0,"own":true,"w":100.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":2,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "set", "stage", "Band", "Clock", "opacity=80", "box_shadow=on"],
        r##"ambiguous | This stage layout has 2 objects called Clock: 2 Clock (#ID), 10 Clock (#ID). Name one by its number or its #ID. | {"candidates":[{"id":"ID","kind":"linked","name":"Clock","number":2},{"id":"ID","kind":"linked","name":"Clock","number":10}],"param":"object"}"##,
    ),
    (
        &["object", "set", "stage", "Band", "Clock", "opacity=80", "box_shadow=on"],
        r##"ambiguous | This stage layout has 2 objects called Clock: 2 Clock (#ID), 10 Clock (#ID). Name one by its number or its #ID. | {"candidates":[{"id":"ID","kind":"linked","name":"Clock","number":2},{"id":"ID","kind":"linked","name":"Clock","number":10}],"param":"object"}"##,
    ),
    (&["object", "set", "stage", "Band", "1", "shows=Clock"], r##"failed | Only a text box shows linked text."##),
    (
        &["object", "set", "stage", "Band", "1", "opacity=80", "box_shadow=on"],
        r##"ok | the stage layout Band: Photo opacity 80%, box shadow on. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Photo"},{"id":"ID","kind":"layout","name":"Band","rev":"REV"}],"object":{"box":{"h":540.0,"own":true,"w":960.0,"x":480.0,"y":270.0},"hidden":false,"id":"ID","kind":"media","locked":false,"name":"Photo","number":1,"role":null},"of":{"at":{"layout":2},"kind":"stage layout","name":"the stage layout Band"}}"##,
    ),
    (
        &["object", "set", "stage", "Band", "1", "opacity=80", "box_shadow=on"],
        r##"ok | the stage layout Band: Photo is already so; nothing changed. | {"object":{"box":{"h":540.0,"own":true,"w":960.0,"x":480.0,"y":270.0},"hidden":false,"id":"ID","kind":"media","locked":false,"name":"Photo","number":1,"role":null},"of":{"at":{"layout":2},"kind":"stage layout","name":"the stage layout Band"}}"##,
    ),
    (&["object", "set", "stage", "Band", "Bar", "x=nan"], r##"failed | x is a number, not nan."##),
    (
        &["object", "set", "slide", "River", "1", "main", "size=90", "build_in=dissolve"],
        r##"ok | River, slide 1: Main build in Dissolve, size 90. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Main"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":600.0,"own":false,"w":1680.0,"x":120.0,"y":240.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Main","number":2,"role":"primary"},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "set", "slide", "River", "1", "main", "size=90", "build_in=dissolve"],
        r##"ok | River, slide 1: Main is already so; nothing changed. | {"object":{"box":{"h":600.0,"own":false,"w":1680.0,"x":120.0,"y":240.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Main","number":2,"role":"primary"},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "set", "slide", "River", "1", "Bar", "x=10", "y=20", "w=300", "h=40"],
        r##"ok | River, slide 1: Bar at x=10 y=20 w=300 h=40. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":40.0,"own":true,"w":300.0,"x":10.0,"y":20.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":3,"role":null},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (&["object", "set", "slide", "River", "x", "Bar", "x=10"], r##"failed | Slide numbers go from 1 to 2."##),
    (
        &["object", "build"],
        r##"usage | object build slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT in|out [none|dissolve|fly|zoom] [side=left|right|top|bottom] [seconds=0-10] [delay=0-30] [start=slide|click] [paragraphs=on|off]"##,
    ),
    (
        &["object", "build", "prop", "Welcome", "Built"],
        r##"usage | object build slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT in|out [none|dissolve|fly|zoom] [side=left|right|top|bottom] [seconds=0-10] [delay=0-30] [start=slide|click] [paragraphs=on|off]"##,
    ),
    (
        &["object", "build", "prop", "Welcome", "Built", "in"],
        r##"usage | object build slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT in|out [none|dissolve|fly|zoom] [side=left|right|top|bottom] [seconds=0-10] [delay=0-30] [start=slide|click] [paragraphs=on|off]"##,
    ),
    (
        &["object", "build", "prop", "Welcome", "Built", "in", "fly", "side=left", "seconds=1", "start=click"],
        r##"ok | the prop Welcome: Built build in Fly In, build in From Left, build in 1 s, build in on a click. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Built"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Built","number":14,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "build", "prop", "Welcome", "Built", "in", "delay=0.5"],
        r##"ok | the prop Welcome: Built build in after 0.5 s. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Built"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Built","number":14,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "build", "prop", "Welcome", "Built", "in", "delay=nan"],
        r##"failed | build_in_delay goes from 0 to 30, not nan."##,
    ),
    (
        &["object", "build", "prop", "Welcome", "Built", "out", "zoom"],
        r##"ok | the prop Welcome: Built build out Zoom. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Built"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Built","number":14,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "build", "prop", "Welcome", "Built", "in", "none"],
        r##"ok | the prop Welcome: Built no build in. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Built"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Built","number":14,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "build", "prop", "Welcome", "Built", "in", "side=left"],
        r##"failed | build_in_side: choose its effect first (build_in=dissolve|fly|zoom)."##,
    ),
    (
        &["object", "build", "prop", "Welcome", "Built", "sideways", "fly"],
        r##"usage | object build slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT in|out [none|dissolve|fly|zoom] [side=left|right|top|bottom] [seconds=0-10] [delay=0-30] [start=slide|click] [paragraphs=on|off]"##,
    ),
    (
        &["object", "build", "prop", "Welcome", "Built", "in", "fly", "side=up"],
        r##"failed | build_in_side is left, right, top or bottom, not up."##,
    ),
    (
        &["object", "build", "slide", "River", "1", "main", "out", "dissolve"],
        r##"ok | River, slide 1: Main build out Dissolve. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Main"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":600.0,"own":false,"w":1680.0,"x":120.0,"y":240.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Main","number":2,"role":"primary"},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "build", "stage", "Band", "Bar", "in", "fly"],
        r##"failed | This stage layout has no builds: objects come on and go off by builds on slides and props only."##,
    ),
    (
        &["object", "build", "template", "Evening", "Two languages", "Bar", "in", "fly"],
        r##"failed | This template has no builds: objects come on and go off by builds on slides and props only."##,
    ),
    (
        &["object", "order"],
        r##"usage | object order slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT front|forward|backward|bottom|N"##,
    ),
    (
        &["object", "order", "prop", "Welcome", "Bar"],
        r##"usage | object order slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT front|forward|backward|bottom|N"##,
    ),
    (
        &["object", "order", "prop", "Welcome", "Bar", "front"],
        r##"ok | the prop Welcome: Bar is number 14 of 14 from the bottom. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":14,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "order", "prop", "Welcome", "Bar", "front"],
        r##"ok | the prop Welcome: Bar is already so; nothing changed. | {"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":14,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "order", "prop", "Welcome", "Bar", "1"],
        r##"ok | the prop Welcome: Bar is number 1 of 14 from the bottom. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "order", "prop", "Welcome", "Bar", "forward"],
        r##"ok | the prop Welcome: Bar is number 2 of 14 from the bottom. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":2,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "order", "prop", "Welcome", "Bar", "backward"],
        r##"ok | the prop Welcome: Bar is number 1 of 14 from the bottom. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "order", "prop", "Welcome", "Bar", "bottom"],
        r##"ok | the prop Welcome: Bar is already so; nothing changed. | {"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "order", "prop", "Welcome", "Bar", "BACK"],
        r##"ok | the prop Welcome: Bar is already so; nothing changed. | {"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "order", "prop", "Welcome", "Bar", "0"],
        r##"usage | object order … front|forward|backward|bottom|N (1 to 14)"##,
    ),
    (
        &["object", "order", "prop", "Welcome", "Bar", "99"],
        r##"usage | object order … front|forward|backward|bottom|N (1 to 14)"##,
    ),
    (
        &["object", "order", "prop", "Welcome", "Bar", "sideways"],
        r##"usage | object order … front|forward|backward|bottom|N (1 to 14)"##,
    ),
    (
        &["object", "order", "template", "Evening", "Two languages", "Bar", "front"],
        r##"ok | Evening, Two languages: Bar is number 10 of 10 from the bottom. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":20.0,"own":true,"w":100.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":10,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "order", "template", "Evening", "Two languages", "Bar", "1"],
        r##"ok | Evening, Two languages: Bar is number 1 of 10 from the bottom. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":20.0,"own":true,"w":100.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "order", "stage", "Band", "Bar", "1"],
        r##"ok | the stage layout Band: Bar is number 1 of 11 from the bottom. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"},{"id":"ID","kind":"layout","name":"Band","rev":"REV"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"layout":2},"kind":"stage layout","name":"the stage layout Band"}}"##,
    ),
    (
        &["object", "order", "slide", "River", "1", "Bar", "1"],
        r##"ok | River, slide 1: Bar is number 1 of 5 from the bottom. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":40.0,"own":true,"w":300.0,"x":10.0,"y":20.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "rename", "prop", "Welcome", "Bar"],
        r##"usage | object rename slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT NAME"##,
    ),
    (
        &["object", "rename", "prop", "Welcome", "Bar", " "],
        r##"usage | object rename slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT NAME"##,
    ),
    (
        &["object", "rename", "prop", "Welcome", "Bar", "Block"],
        r##"ok | the prop Welcome: Block renamed Block. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Block"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Block","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "rename", "prop", "Welcome", "Block", "Block"],
        r##"ok | the prop Welcome: Block is already so; nothing changed. | {"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Block","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "rename", "prop", "Welcome", "Block", "Bar"],
        r##"ok | the prop Welcome: Bar renamed Bar. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "rename", "template", "Evening", "Two languages", "Bar", "Rule"],
        r##"ok | Evening, Two languages: Rule renamed Rule. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Rule"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":20.0,"own":true,"w":100.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Rule","number":1,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "rename", "template", "Evening", "Two languages", "Main", "Words"],
        r##"ok | Evening, Two languages: Words renamed Words. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Words"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":400.0,"own":true,"w":1680.0,"x":10.0,"y":170.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Words","number":7,"role":"primary"},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "rename", "stage", "Band", "Bar", "Big bar"],
        r##"ok | the stage layout Band: Big bar renamed Big bar. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Big bar"},{"id":"ID","kind":"layout","name":"Band","rev":"REV"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Big bar","number":1,"role":null},"of":{"at":{"layout":2},"kind":"stage layout","name":"the stage layout Band"}}"##,
    ),
    (
        &["object", "rename", "slide", "River", "1", "Bar", "Line"],
        r##"ok | River, slide 1: Line renamed Line. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Line"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":40.0,"own":true,"w":300.0,"x":10.0,"y":20.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Line","number":1,"role":null},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "hide", "prop", "Welcome", "Bar"],
        r##"ok | the prop Welcome: Bar hidden. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":true,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "hide", "prop", "Welcome", "Bar"],
        r##"ok | the prop Welcome: Bar is already so; nothing changed. | {"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":true,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "hide", "prop", "Welcome", "Bar", "off"],
        r##"ok | the prop Welcome: Bar shown. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "hide", "prop", "Welcome", "Bar", "maybe"],
        r##"usage | object hide slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT [on|off]"##,
    ),
    (
        &["object", "hide", "prop", "Welcome", "Bar", "on", "off"],
        r##"usage | object hide slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT [on|off]"##,
    ),
    (
        &["object", "hide", "template", "Evening", "Two languages", "Rule"],
        r##"ok | Evening, Two languages: Rule hidden. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Rule"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":20.0,"own":true,"w":100.0,"x":0.0,"y":0.0},"hidden":true,"id":"ID","kind":"shape","locked":false,"name":"Rule","number":1,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "hide", "stage", "Band", "Big bar", "ON"],
        r##"ok | the stage layout Band: Big bar hidden. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Big bar"},{"id":"ID","kind":"layout","name":"Band","rev":"REV"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":true,"id":"ID","kind":"shape","locked":false,"name":"Big bar","number":1,"role":null},"of":{"at":{"layout":2},"kind":"stage layout","name":"the stage layout Band"}}"##,
    ),
    (
        &["object", "hide", "slide", "River", "1", "Line"],
        r##"ok | River, slide 1: Line hidden. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Line"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":40.0,"own":true,"w":300.0,"x":10.0,"y":20.0},"hidden":true,"id":"ID","kind":"shape","locked":false,"name":"Line","number":1,"role":null},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "lock", "prop", "Welcome", "Bar"],
        r##"ok | the prop Welcome: Bar locked. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":true,"name":"Bar","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "lock", "prop", "Welcome", "Bar"],
        r##"ok | the prop Welcome: Bar is already so; nothing changed. | {"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":true,"name":"Bar","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "lock", "prop", "Welcome", "Bar", "off"],
        r##"ok | the prop Welcome: Bar unlocked. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "lock", "prop", "Welcome", "Bar", "off"],
        r##"ok | the prop Welcome: Bar is already so; nothing changed. | {"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "lock", "template", "Evening", "Two languages", "Rule"],
        r##"ok | Evening, Two languages: Rule locked. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Rule"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":20.0,"own":true,"w":100.0,"x":0.0,"y":0.0},"hidden":true,"id":"ID","kind":"shape","locked":true,"name":"Rule","number":1,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "lock", "stage", "Band", "Big bar"],
        r##"ok | the stage layout Band: Big bar locked. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Big bar"},{"id":"ID","kind":"layout","name":"Band","rev":"REV"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":true,"id":"ID","kind":"shape","locked":true,"name":"Big bar","number":1,"role":null},"of":{"at":{"layout":2},"kind":"stage layout","name":"the stage layout Band"}}"##,
    ),
    (
        &["object", "lock", "slide", "River", "1", "Line"],
        r##"ok | River, slide 1: Line locked. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Line"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":40.0,"own":true,"w":300.0,"x":10.0,"y":20.0},"hidden":true,"id":"ID","kind":"shape","locked":true,"name":"Line","number":1,"role":null},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "duplicate"],
        r##"usage | object duplicate slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT"##,
    ),
    (
        &["object", "duplicate", "prop", "Welcome", "Bar"],
        r##"ok | the prop Welcome: Bar duplicated. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":90.0,"y":100.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":15,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "set", "prop", "Welcome", "Bar", "x=5"],
        r##"ambiguous | This prop has 2 objects called Bar: 1 Bar (#ID), 15 Bar (#ID). Name one by its number or its #ID. | {"candidates":[{"id":"ID","kind":"shape","name":"Bar","number":1},{"id":"ID","kind":"shape","name":"Bar","number":15}],"param":"object"}"##,
    ),
    (
        &["object", "duplicate", "prop", "Welcome", "Nothing"],
        r##"not_found | This prop has no object called Nothing. It has: 1 Bar, 2 Sky, 3 NDI source, 4 NDI source 2, 5 AirPlay, 6 Web page, 7 Words, 8 Text 2, 9 Title, 10 Rectangle, 11 Clock, 12 Timer: Countdown, 13 Text 11, 14 Built, 15 Bar. | {"param":"object"}"##,
    ),
    (
        &["object", "duplicate", "prop", "Welcome", "Web page"],
        r##"ok | the prop Welcome: Web page duplicated. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Web page"}],"object":{"box":{"h":1080.0,"own":true,"w":1920.0,"x":50.0,"y":40.0},"hidden":false,"id":"ID","kind":"web","locked":false,"name":"Web page","number":16,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "duplicate", "template", "Evening", "Two languages", "Rule"],
        r##"ok | Evening, Two languages: Rule duplicated. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Rule"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":20.0,"own":true,"w":100.0,"x":40.0,"y":40.0},"hidden":true,"id":"ID","kind":"shape","locked":true,"name":"Rule","number":7,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "duplicate", "template", "Evening", "Two languages", "1"],
        r##"ok | Evening, Two languages: Rule duplicated. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Rule"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":20.0,"own":true,"w":100.0,"x":40.0,"y":40.0},"hidden":true,"id":"ID","kind":"shape","locked":true,"name":"Rule","number":8,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "duplicate", "stage", "Band", "Clock"],
        r##"ambiguous | This stage layout has 2 objects called Clock: 3 Clock (#ID), 10 Clock (#ID). Name one by its number or its #ID. | {"candidates":[{"id":"ID","kind":"linked","name":"Clock","number":3},{"id":"ID","kind":"linked","name":"Clock","number":10}],"param":"object"}"##,
    ),
    (
        &["object", "duplicate", "slide", "River", "1", "Second"],
        r##"ok | River, slide 1: Second duplicated. | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Second"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":280.0,"y":175.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Second","number":6,"role":null},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "delete"],
        r##"usage | object delete slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT"##,
    ),
    (
        &["object", "delete", "prop", "Welcome", "1"],
        r##"ok | the prop Welcome: Bar deleted. | {"changed":[{"deleted":true,"id":"ID","kind":"object","name":"Bar"}],"object":{"box":{"h":80.0,"own":true,"w":70.0,"x":50.0,"y":60.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":1,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "delete", "prop", "Welcome", "Nothing"],
        r##"not_found | This prop has no object called Nothing. It has: 1 Sky, 2 NDI source, 3 NDI source 2, 4 AirPlay, 5 Web page, 6 Words, 7 Text 2, 8 Title, 9 Rectangle, 10 Clock, 11 Timer: Countdown, 12 Text 11, 13 Built, 14 Bar, 15 Web page. | {"param":"object"}"##,
    ),
    (
        &["object", "delete", "prop", "Welcome", "Nothing", "more"],
        r##"usage | object delete slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT OBJECT"##,
    ),
    (
        &["object", "delete", "template", "Evening", "Two languages", "Rule"],
        r##"ambiguous | This template has 3 objects called Rule: 1 Rule (#ID), 7 Rule (#ID), 8 Rule (#ID). Name one by its number or its #ID. | {"candidates":[{"id":"ID","kind":"shape","name":"Rule","number":1},{"id":"ID","kind":"shape","name":"Rule","number":7},{"id":"ID","kind":"shape","name":"Rule","number":8}],"param":"object"}"##,
    ),
    (
        &["object", "delete", "template", "Evening", "Two languages", "1"],
        r##"ok | Evening, Two languages: Rule deleted. | {"changed":[{"deleted":true,"id":"ID","kind":"object","name":"Rule"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":20.0,"own":true,"w":100.0,"x":0.0,"y":0.0},"hidden":true,"id":"ID","kind":"shape","locked":true,"name":"Rule","number":1,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "delete", "stage", "Band", "Big bar"],
        r##"ok | the stage layout Band: Big bar deleted. | {"changed":[{"deleted":true,"id":"ID","kind":"object","name":"Big bar"},{"id":"ID","kind":"layout","name":"Band","rev":"REV"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":true,"id":"ID","kind":"shape","locked":true,"name":"Big bar","number":1,"role":null},"of":{"at":{"layout":2},"kind":"stage layout","name":"the stage layout Band"}}"##,
    ),
    (
        &["object", "delete", "slide", "River", "1", "Second"],
        r##"ambiguous | This slide has 2 objects called Second: 4 Second (#ID), 6 Second (#ID). Name one by its number or its #ID. | {"candidates":[{"id":"ID","kind":"text","name":"Second","number":4},{"id":"ID","kind":"text","name":"Second","number":6}],"param":"object"}"##,
    ),
    (
        &["object", "delete", "slide", "River", "1", "Notes"],
        r##"ok | River, slide 1: Notes deleted. | {"changed":[{"deleted":true,"id":"ID","kind":"object","name":"Notes"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Notes","number":5,"role":null},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["undo"],
        r##"ok | Undid a change to River, slide 1, made from the command line. | {"by":"from the command line","changed":[{"id":"ID","kind":"song","rev":"REV","title":"River"}],"number":9,"song":"River"}"##,
    ),
    (
        &["object", "delete", "slide", "River", "1", "main"],
        r##"ok | River, slide 1: Main deleted. | {"changed":[{"deleted":true,"id":"ID","kind":"object","name":"Main"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":600.0,"own":false,"w":1680.0,"x":120.0,"y":240.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Main","number":3,"role":"primary"},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["undo"],
        r##"ok | Undid a change to River, slide 1, made from the command line. | {"by":"from the command line","changed":[{"id":"ID","kind":"song","rev":"REV","title":"River"}],"number":9,"song":"River"}"##,
    ),
    (
        &["object", "delete", "slide", "River", "1", "2"],
        r##"ok | River, slide 1: Photo deleted. | {"changed":[{"deleted":true,"id":"ID","kind":"object","name":"Photo"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":540.0,"own":true,"w":960.0,"x":480.0,"y":270.0},"hidden":false,"id":"ID","kind":"media","locked":false,"name":"Photo","number":2,"role":null},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["undo"],
        r##"ok | Undid a change to River, slide 1, made from the command line. | {"by":"from the command line","changed":[{"id":"ID","kind":"song","rev":"REV","title":"River"}],"number":9,"song":"River"}"##,
    ),
    (
        &["object", "info", "slide", "River", "1", "Notes"],
        r##"ok | River, slide 1:
 5. Notes (linked) at x=240 y=135 w=1440 h=810  #ID
    linked text: "[Slide Notes]" | {"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Notes","number":5,"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"},"role":null,"settings":{"frame":{"h":810.0,"w":1440.0,"x":240.0,"y":135.0},"id":"ID","kind":"text","link":{"to":"notes"},"name":"Notes","text":"[Slide Notes]"}}"##,
    ),
    (
        &["object", "keys", "more"],
        r##"usage | object list|info|add|set|delete|duplicate|order|rename|hide|lock|build|builds slide SONG N | prop PROP | template THEME TEMPLATE | stage LAYOUT …, object keys"##,
    ),
    (
        &["object", "list", "prop", "Welcome"],
        r##"ok | the prop Welcome, from the bottom up:
 1. Sky (media) at x=480 y=270 w=960 h=540  #ID
 2. NDI source (ndi) at x=0 y=0 w=1920 h=1080  #ID
 3. NDI source 2 (ndi) at x=0 y=0 w=1920 h=1080  #ID
 4. AirPlay (airplay) at x=0 y=0 w=1920 h=1080  #ID
 5. Web page (web) at x=10 y=0 w=1920 h=1080  #ID
 6. Words (text) at x=60 y=40 w=700 h=110  #ID
 7. Text 2 (text) at x=240 y=135 w=1440 h=810  #ID
 8. Title (linked) at x=240 y=135 w=1440 h=810  #ID
 9. Rectangle (shape) at x=660 y=340 w=600 h=400  #ID
10. Clock (linked) at x=240 y=135 w=1440 h=810  #ID
11. Timer: Countdown (linked) at x=240 y=135 w=1440 h=810  #ID
12. Text 11 (text) at x=240 y=135 w=1440 h=810  #ID
13. Built (shape) at x=660 y=340 w=600 h=400  #ID
14. Bar (shape) at x=90 y=100 w=70 h=80  #ID
15. Web page (web) at x=50 y=40 w=1920 h=1080  #ID | {"objects":[{"box":{"h":540.0,"own":true,"w":960.0,"x":480.0,"y":270.0},"hidden":false,"id":"ID","kind":"media","locked":false,"name":"Sky","number":1,"role":null},{"box":{"h":1080.0,"own":true,"w":1920.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"ndi","locked":false,"name":"NDI source","number":2,"role":null},{"box":{"h":1080.0,"own":true,"w":1920.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"ndi","locked":false,"name":"NDI source 2","number":3,"role":null},{"box":{"h":1080.0,"own":true,"w":1920.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"airplay","locked":false,"name":"AirPlay","number":4,"role":null},{"box":{"h":1080.0,"own":true,"w":1920.0,"x":10.0,"y":0.0},"hidden":false,"id":"ID","kind":"web","locked":false,"name":"Web page","number":5,"role":null},{"box":{"h":110.0,"own":true,"w":700.0,"x":60.0,"y":40.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Words","number":6,"role":"prop"},{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Text 2","number":7,"role":null},{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Title","number":8,"role":null},{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Rectangle","number":9,"role":null},{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Clock","number":10,"role":null},{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Timer: Countdown","number":11,"role":null},{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Text 11","number":12,"role":null},{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Built","number":13,"role":null},{"box":{"h":80.0,"own":true,"w":70.0,"x":90.0,"y":100.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Bar","number":14,"role":null},{"box":{"h":1080.0,"own":true,"w":1920.0,"x":50.0,"y":40.0},"hidden":false,"id":"ID","kind":"web","locked":false,"name":"Web page","number":15,"role":null}],"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (
        &["object", "list", "template", "Evening", "Two languages"],
        r##"ok | Evening, Two languages, from the bottom up:
 1. Sunrise (media) at x=480 y=270 w=960 h=540  #ID
 2. NDI source (ndi) at x=0 y=0 w=1920 h=1080  #ID
 3. AirPlay (airplay) at x=0 y=0 w=1920 h=1080  #ID
 4. Web page (web) at x=0 y=0 w=1920 h=1080  #ID
 5. Clock (linked) at x=240 y=135 w=1440 h=810  #ID
 6. Rule (shape) at x=40 y=40 w=100 h=20, hidden, locked  #ID
 7. Rule (shape) at x=40 y=40 w=100 h=20, hidden, locked  #ID
 8. Words (text) at x=10 y=170 w=1680 h=400  #ID
 9. Translation (text) at x=120 y=610 w=1680 h=320  #ID
10. Reference (text) at x=120 y=950 w=1680 h=80  #ID
11. Text 4 (text) at x=240 y=135 w=1440 h=810  #ID | {"objects":[{"box":{"h":540.0,"own":true,"w":960.0,"x":480.0,"y":270.0},"hidden":false,"id":"ID","kind":"media","locked":false,"name":"Sunrise","number":1,"role":null},{"box":{"h":1080.0,"own":true,"w":1920.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"ndi","locked":false,"name":"NDI source","number":2,"role":null},{"box":{"h":1080.0,"own":true,"w":1920.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"airplay","locked":false,"name":"AirPlay","number":3,"role":null},{"box":{"h":1080.0,"own":true,"w":1920.0,"x":0.0,"y":0.0},"hidden":false,"id":"ID","kind":"web","locked":false,"name":"Web page","number":4,"role":null},{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Clock","number":5,"role":null},{"box":{"h":20.0,"own":true,"w":100.0,"x":40.0,"y":40.0},"hidden":true,"id":"ID","kind":"shape","locked":true,"name":"Rule","number":6,"role":null},{"box":{"h":20.0,"own":true,"w":100.0,"x":40.0,"y":40.0},"hidden":true,"id":"ID","kind":"shape","locked":true,"name":"Rule","number":7,"role":null},{"box":{"h":400.0,"own":true,"w":1680.0,"x":10.0,"y":170.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Words","number":8,"role":"primary"},{"box":{"h":320.0,"own":true,"w":1680.0,"x":120.0,"y":610.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Translation","number":9,"role":"translation"},{"box":{"h":80.0,"own":true,"w":1680.0,"x":120.0,"y":950.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Reference","number":10,"role":"reference"},{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Text 4","number":11,"role":null}],"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (
        &["object", "list", "stage", "Band"],
        r##"ok | the stage layout Band, from the bottom up:
 1. Photo (media) at x=480 y=270 w=960 h=540  #ID
 2. Clock (linked) at x=1360 y=24 w=520 h=90  #ID
 3. Timer (linked) at x=60 y=24 w=900 h=90  #ID
 4. Current Slide (text) at x=60 y=130 w=1800 h=560  #ID
 5. Next Label (text) at x=60 y=712 w=600 h=50  #ID
 6. Next Slide (linked) at x=60 y=770 w=1800 h=280  #ID
 7. Stage Message (linked) at x=0 y=120 w=1920 h=110  #ID
 8. Text 7 (text) at x=240 y=135 w=1440 h=810  #ID
 9. Clock (linked) at x=560 y=440 w=800 h=200  #ID
10. Timer: Countdown (linked) at x=560 y=440 w=800 h=200  #ID | {"objects":[{"box":{"h":540.0,"own":true,"w":960.0,"x":480.0,"y":270.0},"hidden":false,"id":"ID","kind":"media","locked":false,"name":"Photo","number":1,"role":null},{"box":{"h":90.0,"own":true,"w":520.0,"x":1360.0,"y":24.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Clock","number":2,"role":"clock"},{"box":{"h":90.0,"own":true,"w":900.0,"x":60.0,"y":24.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Timer","number":3,"role":"timer"},{"box":{"h":560.0,"own":true,"w":1800.0,"x":60.0,"y":130.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Current Slide","number":4,"role":"now"},{"box":{"h":50.0,"own":true,"w":600.0,"x":60.0,"y":712.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Next Label","number":5,"role":"next-label"},{"box":{"h":280.0,"own":true,"w":1800.0,"x":60.0,"y":770.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Next Slide","number":6,"role":"next"},{"box":{"h":110.0,"own":true,"w":1920.0,"x":0.0,"y":120.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Stage Message","number":7,"role":"stage-message"},{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Text 7","number":8,"role":null},{"box":{"h":200.0,"own":true,"w":800.0,"x":560.0,"y":440.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Clock","number":9,"role":"clock"},{"box":{"h":200.0,"own":true,"w":800.0,"x":560.0,"y":440.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Timer: Countdown","number":10,"role":"timer"}],"of":{"at":{"layout":2},"kind":"stage layout","name":"the stage layout Band"}}"##,
    ),
    (
        &["object", "list", "slide", "River", "1"],
        r##"ok | River, slide 1, from the bottom up:
 1. Line (shape) at x=10 y=20 w=300 h=40, hidden, locked  #ID
 2. Photo (media) at x=480 y=270 w=960 h=540  #ID
 3. Main (text) at x=120 y=240 w=1680 h=600  #ID
 4. Second (text) at x=240 y=135 w=1440 h=810  #ID
 5. Notes (linked) at x=240 y=135 w=1440 h=810  #ID
 6. Second (text) at x=280 y=175 w=1440 h=810  #ID | {"objects":[{"box":{"h":40.0,"own":true,"w":300.0,"x":10.0,"y":20.0},"hidden":true,"id":"ID","kind":"shape","locked":true,"name":"Line","number":1,"role":null},{"box":{"h":540.0,"own":true,"w":960.0,"x":480.0,"y":270.0},"hidden":false,"id":"ID","kind":"media","locked":false,"name":"Photo","number":2,"role":null},{"box":{"h":600.0,"own":false,"w":1680.0,"x":120.0,"y":240.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Main","number":3,"role":"primary"},{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Second","number":4,"role":null},{"box":{"h":810.0,"own":true,"w":1440.0,"x":240.0,"y":135.0},"hidden":false,"id":"ID","kind":"linked","locked":false,"name":"Notes","number":5,"role":null},{"box":{"h":810.0,"own":true,"w":1440.0,"x":280.0,"y":175.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Second","number":6,"role":null}],"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "builds", "prop", "Welcome"],
        r##"ok | the prop Welcome, the objects with builds:
13. Built: comes on: shows with the slide, at once; goes off: Zoom, when Next is clicked, over 0.6 s.
Click order:
 1. Built: Zoom (out) | {"clicks":[{"build":"out","effect":"zoom","id":"ID","name":"Built","number":13,"step":1}],"objects":[{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"build_in":null,"build_out":{"delay":0.0,"effect":"zoom","seconds":0.6000000238418579,"start":"click"},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Built","number":13,"role":null}],"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (&["settings", "set", "live_edit=off"], r##"ok | Settings: Live Edit off."##),
    (&["go", "River", "1"], r##"ok | On screen: River, slide 1 of 2 (Verse 1)."##),
    (
        &["object", "set", "slide", "River", "1", "main", "size=60"],
        r##"ok | River, slide 1: Main size 60. It is on screen: the screens show the change when it is next shown (Live Edit is off). | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Main"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":600.0,"own":false,"w":1680.0,"x":120.0,"y":240.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Main","number":3,"role":"primary"},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "set", "slide", "River", "1", "main", "size=60"],
        r##"ok | River, slide 1: Main is already so; nothing changed. | {"object":{"box":{"h":600.0,"own":false,"w":1680.0,"x":120.0,"y":240.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Main","number":3,"role":"primary"},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "rename", "slide", "River", "2", "main", "On two"],
        r##"ok | River, slide 2: On two renamed On two. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"On two"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":600.0,"own":false,"w":1680.0,"x":120.0,"y":240.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"On two","number":1,"role":"primary"},"of":{"at":{"slide":2,"song":9},"kind":"slide","name":"River, slide 2"}}"##,
    ),
    (
        &["object", "add", "slide", "River", "1", "shape", "name=Dot"],
        r##"ok | River, slide 1: Dot added (shape), named Dot. It is on screen: the screens show the change when it is next shown (Live Edit is off). | {"changed":[{"id":"ID","kind":"object","made":true,"name":"Dot"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Dot","number":7,"role":null},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "set", "template", "Evening", "Two languages", "1", "x=30"],
        r##"ok | Evening, Two languages: Sunrise at x=30 y=270 w=960 h=540. A slide is on screen: the screens show the change from the next slide shown. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Sunrise"},{"id":"ID","kind":"theme","name":"Evening","rev":"REV"}],"object":{"box":{"h":540.0,"own":true,"w":960.0,"x":30.0,"y":270.0},"hidden":false,"id":"ID","kind":"media","locked":false,"name":"Sunrise","number":1,"role":null},"of":{"at":{"template":1,"theme":2},"kind":"template","name":"Evening, Two languages"}}"##,
    ),
    (&["settings", "set", "live_edit=on"], r##"ok | Settings: Live Edit on."##),
    (
        &["object", "set", "slide", "River", "1", "main", "size=65"],
        r##"ok | River, slide 1: Main size 65. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Main"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":600.0,"own":false,"w":1680.0,"x":120.0,"y":240.0},"hidden":false,"id":"ID","kind":"text","locked":false,"name":"Main","number":3,"role":"primary"},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (
        &["object", "delete", "slide", "River", "1", "Dot"],
        r##"ok | River, slide 1: Dot deleted. | {"changed":[{"deleted":true,"id":"ID","kind":"object","name":"Dot"},{"id":"ID","kind":"song","rev":"REV","title":"River"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Dot","number":7,"role":null},"of":{"at":{"slide":1,"song":9},"kind":"slide","name":"River, slide 1"}}"##,
    ),
    (&["prop", "show", "Welcome"], r##"ok | Showing the prop Welcome."##),
    (
        &["object", "set", "prop", "Welcome", "Built", "opacity=40"],
        r##"ok | the prop Welcome: Built opacity 40%. It is on screen: it shows the change when it is next shown. | {"changed":[{"id":"ID","kind":"object","made":false,"name":"Built"}],"object":{"box":{"h":400.0,"own":true,"w":600.0,"x":660.0,"y":340.0},"hidden":false,"id":"ID","kind":"shape","locked":false,"name":"Built","number":13,"role":null},"of":{"at":{"prop":1},"kind":"prop","name":"the prop Welcome"}}"##,
    ),
    (&["clear", "all"], r##"ok | Cleared all."##),
];

/// Songs made and copied, as [`VALUE_STEPS`]: held as they were before the rows were on plan and
/// apply.
const SONG_MADE_STEPS: &[(&[&str], &str)] = &[
    (&["song", "new"], r##"usage | song new TITLE [FILE.txt]"##),
    (&["song", "new", " "], r##"usage | song new TITLE [FILE.txt]"##),
    (
        &["song", "new", "Morning"],
        r##"ok | Made the presentation Morning. | {"changed":[{"id":"ID","kind":"song","rev":"REV"}],"id":"ID"}"##,
    ),
    (
        &["song", "new", "Morning"],
        r##"ok | Made the presentation Morning. There was already a presentation called Morning; give its number (sp presentations) to tell them apart. | {"changed":[{"id":"ID","kind":"song","rev":"REV"}],"id":"ID"}"##,
    ),
    (
        &["song", "new", "Rock &amp; Roll"],
        r##"ok | Made the presentation Rock & Roll. | {"changed":[{"id":"ID","kind":"song","rev":"REV"}],"id":"ID"}"##,
    ),
    (
        &["song", "new", "Listen", "(live)"],
        r##"ok | Made the presentation Listen (live). | {"changed":[{"id":"ID","kind":"song","rev":"REV"}],"id":"ID"}"##,
    ),
    (
        &["song", "new", "Evening", "Song", "FOLDER/words.txt"],
        r##"ok | Made the song Evening Song. | {"changed":[{"id":"ID","kind":"song","rev":"REV"}],"id":"ID"}"##,
    ),
    (&["song", "new", "Evening", "Song", "FOLDER/nowhere.txt"], r##"failed | There is no file FOLDER/nowhere.txt."##),
    (&["song", "new", "Evening", "nowhere.txt"], r##"failed | There is no file nowhere.txt."##),
    (
        &["song", "new", "Noon", "--words", "[Verse 1]\nWake up\n\n[Chorus]\nWake up, wake up"],
        r##"ok | Made the song Noon. | {"changed":[{"id":"ID","kind":"song","rev":"REV"}],"id":"ID"}"##,
    ),
    (&["song", "new", "Noon", "--words"], r##"failed | --words needs a value after it: song new TITLE --words …"##),
    (&["song", "new", "Noon", "--words", "a", "--words", "b"], r##"failed | Give --words once."##),
    (
        &["song", "new", "Noon", "--words", "a", "--blank"],
        r##"usage | song new TITLE --blank, or song new TITLE --words TEXT"##,
    ),
    (
        &["song", "new", "Welcome", "--blank"],
        r##"ok | Made the presentation Welcome. | {"changed":[{"id":"ID","kind":"song","rev":"REV"}],"id":"ID"}"##,
    ),
    (&["song", "new", "Welcome", "--blank", "--blank"], r##"failed | Give --blank once."##),
    (
        &["song", "new", "Slide", "--blank", "--template", "Blank"],
        r##"ok | Made the presentation Slide. | {"changed":[{"id":"ID","kind":"song","rev":"REV"}],"id":"ID"}"##,
    ),
    (
        &["song", "new", "Slide", "--blank", "--template", "Nothing"],
        r##"not_found | No template called “Nothing”. The theme Built-in has: Blank, Two languages, One language, Bible. | {"param":"template"}"##,
    ),
    (
        &["song", "new", "Slide", "--template", "Blank"],
        r##"failed | --template is for a blank slide: song new TITLE --blank --template TEMPLATE"##,
    ),
    (
        &["song", "new", "Slide", "--blank", "--theme", "Evening", "--template", "Bible"],
        r##"ok | Made the presentation Slide. There was already a presentation called Slide; give its number (sp presentations) to tell them apart. | {"changed":[{"id":"ID","kind":"song","rev":"REV"}],"id":"ID"}"##,
    ),
    (
        &["song", "new", "Slide", "--theme", "Nothing"],
        r##"not_found | No theme called “Nothing”. | {"param":"theme"}"##,
    ),
    (
        &["song", "new", "Slide", "--theme", "main", "--words", "Plain"],
        r##"ok | Made the song Slide. There was already a presentation called Slide; give its number (sp presentations) to tell them apart. | {"changed":[{"id":"ID","kind":"song","rev":"REV"}],"id":"ID"}"##,
    ),
    (
        &["song", "new", "Late", "--words", "Good night", "--theme", "Evening", "--playlist", "Sunday", "at", "2"],
        r##"ok | Made the song Late. Put it at place 2 in Sunday. | {"changed":[{"id":"ID","kind":"song","rev":"REV"},{"id":"Sunday","kind":"playlist","name":"Sunday","rev":"REV"}],"id":"ID"}"##,
    ),
    (
        &["song", "new", "Late", "--playlist", "Sunday"],
        r##"ok | Made the presentation Late. There was already a presentation called Late; give its number (sp presentations) to tell them apart. Put it at place 3 in Sunday. | {"changed":[{"id":"ID","kind":"song","rev":"REV"},{"id":"Sunday","kind":"playlist","name":"Sunday","rev":"REV"}],"id":"ID"}"##,
    ),
    (
        &["song", "new", "Late", "--playlist", "Nobody"],
        r##"not_found | No playlist called “Nobody”. | {"param":"playlist"}"##,
    ),
    (
        &["song", "new", "Late", "--playlist", "Sunday", "at", "99"],
        r##"failed | Sunday has 3 items; a song can go at 1 to 4."##,
    ),
    (
        &["song", "new", "Late", "--playlist", "Sunday", "at", "0"],
        r##"failed | Sunday has 3 items; a song can go at 1 to 4."##,
    ),
    (
        &["song", "new", "Late", "--playlist"],
        r##"failed | --playlist needs a value after it: song new TITLE --playlist …"##,
    ),
    (&["song", "new", "Late", "--theme"], r##"failed | --theme needs a value after it: song new TITLE --theme …"##),
    (
        &["song", "new", "--library", "Youth", "Young"],
        r##"ok | Made the presentation Young into the library Youth. | {"changed":[{"id":"ID","kind":"song","rev":"REV"}],"id":"ID"}"##,
    ),
    (
        &["song", "new", "Young", "--library", "none"],
        r##"ok | Made the presentation Young. There was already a presentation called Young; give its number (sp presentations) to tell them apart. | {"changed":[{"id":"ID","kind":"song","rev":"REV"}],"id":"ID"}"##,
    ),
    (
        &["song", "new", "Young", "--library", "Nobody"],
        r##"not_found | No library called “Nobody”. | {"param":"library"}"##,
    ),
    (&["song", "new", "Young", "--library"], r##"failed | --library NAME, or --library none"##),
    (
        &["song", "new", "Young", "--library", "Youth", "--library", "none", "--words", "Sing"],
        r##"ok | Made the song Young. There was already a presentation called Young; give its number (sp presentations) to tell them apart. | {"changed":[{"id":"ID","kind":"song","rev":"REV"}],"id":"ID"}"##,
    ),
    (&["song", "duplicate"], r##"usage | Which song? | {"param":"song"}"##),
    (&["song", "duplicate", "Nobody"], r##"not_found | No song called “Nobody”. | {"param":"song"}"##),
    (
        &["song", "duplicate", "River"],
        r##"ok | Copied River as River copy. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"River copy"}]}"##,
    ),
    (
        &["song", "duplicate", "River", "as", "River (short)"],
        r##"ok | Copied River as River (short). | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"River (short)"}]}"##,
    ),
    (
        &["song", "duplicate", "River", "as", " "],
        r##"ok | Copied River as River copy. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"River copy"}]}"##,
    ),
    (
        &["song", "duplicate", "River", "--playlist", "Sunday"],
        r##"ok | Copied River as River copy, and put it at place 2 in Sunday. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"River copy"},{"id":"Sunday","kind":"playlist","name":"Sunday","rev":"REV"}]}"##,
    ),
    (
        &["song", "duplicate", "River", "as", "River again", "--playlist", "Sunday", "at", "1"],
        r##"ok | Copied River as River again, and put it at place 1 in Sunday. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"River again"},{"id":"Sunday","kind":"playlist","name":"Sunday","rev":"REV"}]}"##,
    ),
    (
        &["song", "duplicate", "River", "--playlist", "Sunday", "at", "99"],
        r##"failed | Sunday has 5 items; the copy can go at 1 to 6."##,
    ),
    (
        &["song", "duplicate", "River", "--playlist", "Nobody"],
        r##"not_found | No playlist called “Nobody”. | {"param":"playlist"}"##,
    ),
    (&["song", "duplicate", "River", "--playlist"], r##"failed | --playlist needs a value after it."##),
    (
        &["song", "duplicate", "River", "--name", "Other"],
        r##"usage | song duplicate SONG [as TITLE] [--playlist P [at N]]"##,
    ),
    (
        &["song", "duplicate", "River", "--theme", "Evening"],
        r##"usage | song duplicate SONG [as TITLE] [--playlist P [at N]]"##,
    ),
    (
        &["song", "duplicate", "Late", "--playlist", "Sunday", "--playlist", "Sunday"],
        r##"failed | Give --playlist once."##,
    ),
    (
        &["song", "duplicate", "River", "--library", "Youth"],
        r##"ok | Copied River as River copy. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"River copy"}]}"##,
    ),
    (
        &["song", "duplicate", "River", "--library", "Nobody"],
        r##"not_found | No library called “Nobody”. | {"param":"library"}"##,
    ),
    (
        &["song", "duplicate", "1", "as", "First"],
        r##"ok | Copied Sample song as First. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"First"}]}"##,
    ),
    (
        &["playlist", "Sunday"],
        r##"ok | Sunday
  1. River again
  2. River
  3. River copy
  4. Late
  5. Late | [{"id":"ID","item":1,"kind":"song","missing":false,"number":22,"text":"River again","title":"River again","uid":"ID"},{"id":"ID","item":2,"kind":"song","missing":false,"number":2,"text":"River","title":"River","uid":"ID"},{"id":"ID","item":3,"kind":"song","missing":false,"number":21,"text":"River copy","title":"River copy","uid":"ID"},{"id":"ID","item":4,"kind":"song","missing":false,"number":13,"text":"Late","title":"Late","uid":"ID"},{"id":"ID","item":5,"kind":"song","missing":false,"number":14,"text":"Late","title":"Late","uid":"ID"}]"##,
    ),
    (
        &["undo"],
        r##"ok | Undid a change to Sample song copy, made from the command line. | {"by":"from the command line","changed":[{"id":"ID","kind":"song","rev":"REV","title":"Sample song copy"}],"number":31,"song":"Sample song copy"}"##,
    ),
];

/// The things [`VALUE_STEPS`] change: a song, a prop and a theme of its own, each with an object
/// a value can be linked to, and a file a source reads.
fn value_things(run: &Run, copy: &Copy<'_>) {
    copy.ok(&["song", "new", "Fundraiser", "--words", "[Verse 1]\nTotal\n\n[Verse 2]\nMore"]);
    copy.ok(&["object", "add", "slide", "Fundraiser", "1", "shape", "name=Bar"]);
    copy.ok(&["prop", "new", "Ticker"]);
    copy.ok(&["theme", "duplicate", "1", "as", "Evening"]);
    copy.ok(&["object", "add", "template", "Evening", "Blank", "shape", "name=Bar"]);
    std::fs::write(run.root.join("feed.json"), "{}").expect("the feed");
}

/// The things [`OBJECT_STEPS`] and [`SONG_MADE_STEPS`] change, each of its own: a song, a prop, a
/// theme, a stage layout, a timer and a picture in the media bin.
fn object_things(run: &Run, copy: &Copy<'_>) {
    let picture = run.root.join("Sunrise.png");
    image::RgbImage::from_pixel(64, 36, image::Rgb([200, 120, 60])).save(&picture).expect("the picture");
    copy.ok(&["song", "new", "River", "--words", "[Verse 1]\nOne\n\n[Verse 2]\nTwo"]);
    copy.ok(&["prop", "new", "Welcome"]);
    copy.ok(&["theme", "duplicate", "1", "as", "Evening"]);
    copy.ok(&["stage", "layout", "duplicate", "1", "as", "Band"]);
    copy.ok(&["timer", "new", "Countdown", "countdown", "5:00"]);
    copy.ok(&["media", "add", &picture.to_string_lossy()]);
}

/// The words of a step, with the test's folder where it says `FOLDER`: with `/` on Windows too,
/// which takes it, as a `\` in a step's JSON would begin an escape.
fn in_folder(run: &Run, words: &[&str]) -> Vec<String> {
    let folder = run.root.to_string_lossy();
    let folder = if cfg!(windows) { folder.replace('\\', "/") } else { folder.into_owned() };
    words.iter().map(|word| word.replace("FOLDER", &folder)).collect()
}

/// `said` with the test's folder as `FOLDER`, and `/` in the paths in it, as the replies are pinned:
/// on Windows a path has `\`, two of them in JSON, or `/` where the step gave it so.
fn with_folder_named(run: &Run, said: &str) -> String {
    let folder = run.root.to_string_lossy();
    if !cfg!(windows) {
        return said.replace(&*folder, "FOLDER");
    }
    let said = said.replace(&folder.replace('\\', "\\\\"), "FOLDER").replace(&*folder, "FOLDER");
    let said = said.replace(&folder.replace('\\', "/"), "FOLDER");
    let mut parts = said.split("FOLDER");
    let mut out = parts.next().unwrap_or_default().to_owned();
    for part in parts {
        let (path, rest) = part.split_at(part.find(['"', '\n']).unwrap_or(part.len()));
        out.push_str("FOLDER");
        out.push_str(&path.replace("\\\\", "/").replace('\\', "/"));
        out.push_str(rest);
    }
    out
}

/// What the steps give away of where a source reads and an output sends, of a header and of a
/// password, which no dry run may say back.
const KEPT_BACK: &[&str] = &["hidden-1234", "k3y0123456789abcdef", "example.org", "feed.json", "192.168.250.20"];

/// What a real call's `data.changed` named, but for what only it knows, where its dry run
/// (`planned`) left that out: the id of what it made, and the revision of the thing that is in.
fn but_for_what_is_made(planned: &Value, real: &Value) -> Value {
    let mut named = real.clone();
    for (k, thing) in named.as_array_mut().into_iter().flatten().enumerate() {
        let Some(fields) = thing.as_object_mut() else { continue };
        for key in ["id", "rev"] {
            if planned[k].is_object() && planned[k].get(key).is_none() {
                fields.remove(key);
            }
        }
    }
    named
}

/// Sends each step in turn, and holds its reply to the one pinned. Each is sent as a dry run
/// first, so every reply after it is also held to nothing having been changed by one. For a row
/// on plan and apply, what the dry run answers is what the real call then does: refused alike,
/// or done, and naming in `data.changed` what it names. The rows so compared.
fn answer_as_pinned(run: &Run, copy: &Copy<'_>, steps: &[(&[&str], &str)]) -> std::collections::BTreeSet<String> {
    let mut wrong = Vec::new();
    let mut tried = std::collections::BTreeSet::new();
    for (words, expected) in steps {
        let args = in_folder(run, words);
        let dry = copy.raw(&json!({"v": 4, "args": args, "dry_run": true}));
        let real = copy.raw(&json!({"v": 4, "args": args}));
        if dry["data"]["dry_run"] == "plan" {
            assert_eq!(dry["ok"], real["ok"], "{words:?}: the dry run {dry} / the real call {real}{}", run.context());
            if real["ok"] == true {
                let named = but_for_what_is_made(&dry["data"]["changed"], &real["data"]["changed"]);
                assert_eq!(dry["data"]["changed"], named, "{words:?}: {dry} / {real}");
                tried.insert(dry["data"]["id"].as_str().unwrap_or_default().to_owned());
                let said = dry.to_string();
                // A web box's address is on the slide for all to see; its own caller typed it here.
                let own_address = |kept: &str| {
                    let object = args[0] == "object" && kept == "example.org";
                    object && args.iter().any(|word| word.contains(kept))
                };
                assert!(!KEPT_BACK.iter().any(|kept| said.contains(kept) && !own_address(kept)), "{words:?}: {said}");
                // What the plan says was typed by its caller, or is in the real call's reply to
                // it: nothing a caller in a narrower role would first learn from a dry run.
                let known = format!("{} {}", args.join(" "), real).to_lowercase();
                for (key, value) in dry["data"]["plan"].as_object().into_iter().flatten() {
                    let told = |value: &Value| match value {
                        Value::String(text) => known.contains(&text.to_lowercase()),
                        Value::Number(number) => known.contains(&number.to_string()),
                        _ => true,
                    };
                    let all = value.as_array().map_or_else(|| told(value), |values| values.iter().all(told));
                    let own = ["words", "kind", "on_screen", "devices", "song", "slides"].contains(&key.as_str());
                    assert!(own || all, "{words:?}: a dry run alone says {key} {value}: {dry} / {real}");
                }
            } else {
                assert_eq!((&dry["code"], &dry["text"]), (&real["code"], &real["text"]), "{words:?}: refused alike");
            }
        }
        let said = steady(run, &real);
        if said != *expected {
            wrong.push(format!("    (&{words:?}, r##\"{said}\"##),"));
        }
    }
    assert!(wrong.is_empty(), "replies not as pinned:\n{}{}", wrong.join("\n"), run.context());
    tried
}

/// The rows on plan and apply whose id begins with one of these.
fn rows_planned(copy: &Copy<'_>, starts: &[&str]) -> std::collections::BTreeSet<String> {
    let help = copy.ok(&["help"]);
    help.data()["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["dry_run"] == "plan")
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .filter(|id| starts.iter().any(|start| id.starts_with(start)))
        .collect()
}

#[test]
fn remote_devices_pairings_rooms_and_the_updates_keys_answer_as_they_did() {
    let Some(run) = Run::new("remote_devices_pairings_rooms_and_the_updates_keys_answer_as_they_did") else { return };
    let copy = run.start();
    let tried = answer_as_pinned(&run, &copy, REMOTE_STEPS);
    // Done only with a page connected, a room attached, Remote Control on or a version waiting:
    // refused alike here, and planned in tests of their own.
    let elsewhere = [
        "remote.disconnect",
        "remote.overlays-pair",
        "remote.pair",
        "remote.pair-main",
        "remote.pair-read",
        "room.detach",
        "update.agree",
        "update.cancel",
    ];
    let mut planned = rows_planned(&copy, &["remote.", "room.", "update."]);
    planned.retain(|id| !elsewhere.contains(&id.as_str()));
    assert_eq!(tried, planned, "each row a dry run plans is compared here");
    copy.quit();
}

#[test]
fn live_values_sources_outputs_and_links_answer_as_they_did() {
    let Some(run) = Run::new("live_values_sources_outputs_and_links_answer_as_they_did") else { return };
    let copy = run.start();
    value_things(&run, &copy);
    let mut tried = answer_as_pinned(&run, &copy, VALUE_STEPS);
    // An output running, one that sends nowhere but to a folder of the test's own.
    let folder = run.root.join("running").to_string_lossy().into_owned();
    copy.ok(&["output", "add", "files", &folder, "--paused"]);
    let listed = || copy.ok(&["outputs"]).data()[0]["paused"].clone();
    let dry = copy.ok(&["--dry-run", "output", "resume", "files-1"]);
    assert_eq!((dry.data()["changed"].is_null(), listed()), (true, json!(true)), "{}", dry.reply);
    assert!(copy.ok(&["output", "resume", "files-1"]).data()["changed"].is_null());
    assert_eq!(listed(), json!(false));
    copy.ok(&["output", "remove", "files-1"]);
    tried.insert(dry.data()["id"].as_str().unwrap_or_default().to_owned());
    // As a person types it: the words of what it would do, and then it done.
    copy.ok(&["value", "add", "offering", "kind=number"]);
    let dry = copy.ok(&["--dry-run", "value", "set", "offering", "1200"]);
    assert_eq!(dry.text(), "Set offering. Nothing was done: this was a dry run.");
    assert_eq!(dry.data()["plan"], json!({"value": "offering", "words": "Set offering."}));
    let held = || copy.ok(&["values"]).data().to_string();
    let before = held();
    assert!(!before.contains("1200"), "{before}");
    assert_eq!(copy.ok(&["value", "set", "offering", "1200"]).text(), "Set offering.");
    assert!(held().contains("1200"), "{}", held());
    let rows = ["value.", "source.", "output.", "slide.link", "prop.link", "theme.link"];
    let planned = rows_planned(&copy, &rows);
    assert_eq!(tried, planned, "each row a dry run plans is compared here");
    copy.quit();
}

#[test]
fn the_objects_of_a_slide_a_prop_a_template_and_a_stage_layout_answer_as_they_did() {
    let Some(run) = Run::new("the_objects_of_a_slide_a_prop_a_template_and_a_stage_layout_answer_as_they_did") else {
        return;
    };
    let copy = run.start();
    object_things(&run, &copy);
    let tried = answer_as_pinned(&run, &copy, OBJECT_STEPS);
    let mut planned = rows_planned(&copy, &["object."]);
    planned.extend(["settings.set", "go", "prop.show", "clear"].map(str::to_owned));
    assert_eq!(tried, planned, "each row a dry run plans is compared here");
    copy.quit();
}

#[test]
fn songs_made_and_copied_answer_as_they_did() {
    let Some(run) = Run::new("songs_made_and_copied_answer_as_they_did") else { return };
    let copy = run.start();
    object_things(&run, &copy);
    std::fs::write(run.root.join("words.txt"), "[Verse 1]\nFrom a file\n\n[Chorus]\nAnd its chorus").expect("words");
    copy.ok(&["library", "new", "Youth"]);
    copy.ok(&["library", "open", "all"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "River", "to", "Sunday"]);
    let tried = answer_as_pinned(&run, &copy, SONG_MADE_STEPS);
    let planned = rows_planned(&copy, &["song.new", "song.duplicate"]);
    assert_eq!(tried, planned, "each row a dry run plans is compared here");
    copy.quit();
}

/// The song catalog's songs in the library, and the library tidied, as [`VALUE_STEPS`].
const CATALOG_STEPS: &[(&[&str], &str)] = &[
    (&["catalog", "add"], r##"usage | catalog add KEY [--second LANGUAGE]"##),
    (&["catalog", "add", "en:morning", "--second"], r##"failed | --second takes a language: --second en"##),
    (&["catalog", "add", "en:morning", "more", "words"], r##"usage | catalog add KEY [--second LANGUAGE]"##),
    (
        &["catalog", "add", "en:morning", "--second", "ru", "--second", "en"],
        r##"usage | catalog add KEY [--second LANGUAGE]"##,
    ),
    (&["catalog", "add", "en"], r##"failed | Give the song's key (catalog search shows it), or the start of it."##),
    (&["catalog", "add", "en:nowhere"], r##"failed | The catalog has no song with the key en:nowhere."##),
    (
        &["catalog", "add", "en:evening"],
        r##"failed | 2 songs start with that: en:evening-shade~c1f1a5e0, en:evening-star~200471f4…"##,
    ),
    (
        &["catalog", "add", "en:morning"],
        r##"ok | “Morning Star” is in your library now, in the library Worship Leader App. | {"already":false,"changed":[{"id":"ID","kind":"song","rev":"REV","title":"Morning Star"}],"id":"ID","key":"en:morning-star~35cbdf2e","library":"Worship Leader App","only_main":[],"only_second":[],"second":null,"song":"Morning Star"}"##,
    ),
    (
        &["catalog", "add", "en:morning", "--second", "ru"],
        r##"ok | “Morning Star” is in your library already. | {"already":true,"id":"ID","key":"en:morning-star~35cbdf2e","library":"Worship Leader App","only_main":[],"only_second":[],"second":null,"song":"Morning Star"}"##,
    ),
    (
        &["catalog", "add", "en:evening-star", "--second", "ru"],
        r##"ok | “Evening Star” is in your library now, in the library Worship Leader App. With its Russian version below. Verse 2 shows one language only: the Russian version has no such group. | {"already":false,"changed":[{"id":"ID","kind":"song","rev":"REV","title":"Evening Star"}],"id":"ID","key":"en:evening-star~200471f4","library":"Worship Leader App","only_main":["Verse 2"],"only_second":[],"second":"ru","song":"Evening Star"}"##,
    ),
    (
        &["catalog", "add", "en:evening-shade", "--second", "de"],
        r##"ok | “Evening Shade” is in your library now, in the library Worship Leader App. | {"already":false,"changed":[{"id":"ID","kind":"song","rev":"REV","title":"Evening Shade"}],"id":"ID","key":"en:evening-shade~c1f1a5e0","library":"Worship Leader App","only_main":[],"only_second":[],"second":null,"song":"Evening Shade"}"##,
    ),
    (&["catalog", "add", "zz:else"], r##"failed | The catalog has no song with the key zz:else."##),
    (
        &["catalog", "zz"],
        r##"usage | catalog doesn't know “zz”. It takes: search WORDS, list LANG, add KEY, newer, use-newer SONG, keep-mine SONG, download LANG, check, remove LANG --yes, sizes [LANG…]."##,
    ),
    (&["catalog", "use-newer"], r##"usage | catalog use-newer SONG"##),
    (&["catalog", "use-newer", "Nowhere"], r##"not_found | No song called “Nowhere”. | {"param":"song"}"##),
    (&["catalog", "use-newer", "River"], r##"failed | River isn't from Worship Leader App."##),
    (&["catalog", "use-newer", "Morning Star"], r##"failed | Morning Star has no newer version waiting."##),
    (
        &["song", "words", "Morning Star", "[Verse 1]\nOurs"],
        r##"ok | Morning Star now has the words given: 1 slides. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"Morning Star"}]}"##,
    ),
    (
        &["song", "words", "Evening Star", "[Verse 1]\nOurs too"],
        r##"ok | Evening Star now has the words given: 1 slides. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"Evening Star"}]}"##,
    ),
    (
        &["playlist", "add", "Morning Star", "to", "Sunday"],
        r##"ok | Added Morning Star to Sunday. | {"changed":[{"id":"ID","kind":"item","made":true,"number":1,"playlist":"Sunday","title":"Morning Star"},{"id":"Sunday","kind":"playlist","name":"Sunday","rev":"REV"}]}"##,
    ),
];

/// The same once the catalog has newer words for both.
const NEWER_STEPS: &[(&[&str], &str)] = &[
    (
        &["catalog", "use-newer", "Morning", "Star"],
        r##"ok | Morning Star now has the newer version from Worship Leader App. Undo brings your version back. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"Morning Star"}]}"##,
    ),
    (&["catalog", "use-newer", "Morning Star"], r##"failed | Morning Star has no newer version waiting."##),
    (
        &["undo"],
        r##"ok | Undid a change to Morning Star, its slides (now 1), made from the command line. | {"by":"from the command line","changed":[{"id":"ID","kind":"song","rev":"REV","title":"Morning Star"}],"number":10,"song":"Morning Star"}"##,
    ),
    (
        &["catalog", "use-newer", "Morning Star"],
        r##"ok | Morning Star now has the newer version from Worship Leader App. Undo brings your version back. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"Morning Star"}]}"##,
    ),
    (
        &["catalog", "remove", "en", "--yes"],
        r##"ok | Removed the English songs from the catalog. The 3 already in your library stay."##,
    ),
    (&["catalog", "use-newer", "Evening Star"], r##"failed | Evening Star is no longer in Worship Leader App."##),
    (&["catalog", "add", "en:morning"], r##"failed | The catalog has no song with the key en:morning."##),
];

/// `library tidy --apply`, each of its shapes.
const TIDY_STEPS: &[(&[&str], &str)] = &[
    (
        &["library", "tidy", "--apply", "zzz"],
        r##"usage | library tidy [--apply] [--keep-numbers] [--titles-from FOLDER]"##,
    ),
    (
        &["library", "tidy", "--apply", "--titles-from"],
        r##"usage | library tidy [--apply] [--keep-numbers] [--titles-from FOLDER]"##,
    ),
    (
        &["library", "tidy", "--apply", "--titles-from", "FOLDER/nowhere"],
        r##"failed | There is no folder FOLDER/nowhere."##,
    ),
    (
        &["library", "tidy", "--apply", "--keep-numbers"],
        r##"ok | Tidied 2 of the library's 8 songs.
Their files as they were are kept in FOLDER/data/Backup before tidying DATE.
Left alone: 3 songs kept in step with the song catalog or TimelyChurch.

Commas, semicolons and colons taken off the end of titles (1):
    Shore,  →  Shore

Slides parted (1 slide in 1 song):
    Noon: slide 1 into 2 (14 lines)

Words put right in 1 song: 1 run of spaces.
    Shore: 1 run of spaces | {"applied":true,"backup":"FOLDER/data/Backup before tidying DATE","changed":[{"id":"ID","kind":"song","rev":"REV","title":"Noon"},{"id":"ID","kind":"song","rev":"REV","title":"Shore"},{"id":"Sunday","kind":"playlist","name":"Sunday","rev":"REV"}],"counts":{"chars":{"blank_lines":0,"joined_letters":0,"line_separators":0,"odd_spaces":0,"separator_lines":0,"space_runs":1,"tabs":0,"trimmed_lines":0,"zero_width":0},"duplicate_sets":0,"from_files":null,"garbled_titles_from_files":0,"slides_left_whole":0,"slides_parted":1,"songs_parted":1,"titles":{"punctuation":1},"titles_from_files":0},"duplicates":[],"kept_in_step":3,"songs":[{"changes":true,"chars":{},"from_file":null,"id":"ID","left_whole":[],"libraries":[],"not_done":null,"splits":[{"into":2,"lines":14,"slide":1,"why":"long"}],"title":"Noon","title_before":"Noon","title_fixes":[]},{"changes":true,"chars":{"space_runs":1},"from_file":null,"id":"ID","left_whole":[],"libraries":[],"not_done":null,"splits":[],"title":"Shore","title_before":"Shore,","title_fixes":["punctuation"]}],"songs_changing":2,"songs_done":2,"songs_looked_at":8}"##,
    ),
    (
        &["library", "tidy", "--keep-numbers", "--apply"],
        r##"ok | Tidied 0 of the library's 8 songs.
Left alone: 3 songs kept in step with the song catalog or TimelyChurch. | {"applied":true,"backup":null,"counts":{"chars":{"blank_lines":0,"joined_letters":0,"line_separators":0,"odd_spaces":0,"separator_lines":0,"space_runs":0,"tabs":0,"trimmed_lines":0,"zero_width":0},"duplicate_sets":0,"from_files":null,"garbled_titles_from_files":0,"slides_left_whole":0,"slides_parted":0,"songs_parted":0,"titles":{},"titles_from_files":0},"duplicates":[],"kept_in_step":3,"songs":[],"songs_changing":0,"songs_done":0,"songs_looked_at":8}"##,
    ),
    (
        &["library", "tidy", "--apply"],
        r##"ok | Tidied 1 of the library's 8 songs.
Their files as they were are kept in FOLDER/data/Backup before tidying DATE 2.
Left alone: 3 songs kept in step with the song catalog or TimelyChurch.

Number-only titles given the song's first line (--keep-numbers leaves them) (1):
    412  →  412 - Four winds | {"applied":true,"backup":"FOLDER/data/Backup before tidying DATE 2","changed":[{"id":"ID","kind":"song","rev":"REV","title":"412 - Four winds"}],"counts":{"chars":{"blank_lines":0,"joined_letters":0,"line_separators":0,"odd_spaces":0,"separator_lines":0,"space_runs":0,"tabs":0,"trimmed_lines":0,"zero_width":0},"duplicate_sets":0,"from_files":null,"garbled_titles_from_files":0,"slides_left_whole":0,"slides_parted":0,"songs_parted":0,"titles":{"number":1},"titles_from_files":0},"duplicates":[],"kept_in_step":3,"songs":[{"changes":true,"chars":{},"from_file":null,"id":"ID","left_whole":[],"libraries":[],"not_done":null,"splits":[],"title":"412 - Four winds","title_before":"412","title_fixes":["number"]}],"songs_changing":1,"songs_done":1,"songs_looked_at":8}"##,
    ),
    (
        &["library", "tidy", "--apply", "--titles-from", "FOLDER"],
        r##"ok | Tidied 0 of the library's 8 songs.
Left alone: 3 songs kept in step with the song catalog or TimelyChurch.
The folder the songs were imported from has 0 song documents; 0 of the library's songs were found there.

Not found in the folder (imported from elsewhere, or changed since), so named by the rules alone (5):
    Sample song
    River
    Noon
    Shore
    412 - Four winds | {"applied":true,"backup":null,"counts":{"chars":{"blank_lines":0,"joined_letters":0,"line_separators":0,"odd_spaces":0,"separator_lines":0,"space_runs":0,"tabs":0,"trimmed_lines":0,"zero_width":0},"duplicate_sets":0,"from_files":{"already":0,"documents":0,"found":0,"not_found":5,"several":0,"unread":0},"garbled_titles_from_files":0,"slides_left_whole":0,"slides_parted":0,"songs_parted":0,"titles":{},"titles_from_files":0},"duplicates":[],"kept_in_step":3,"songs":[{"changes":false,"chars":{},"from_file":{"found":"not_found"},"id":"ID","left_whole":[],"libraries":[],"not_done":null,"splits":[],"title":"Sample song","title_before":"Sample song","title_fixes":[]},{"changes":false,"chars":{},"from_file":{"found":"not_found"},"id":"ID","left_whole":[],"libraries":[],"not_done":null,"splits":[],"title":"River","title_before":"River","title_fixes":[]},{"changes":false,"chars":{},"from_file":{"found":"not_found"},"id":"ID","left_whole":[],"libraries":[],"not_done":null,"splits":[],"title":"Noon","title_before":"Noon","title_fixes":[]},{"changes":false,"chars":{},"from_file":{"found":"not_found"},"id":"ID","left_whole":[],"libraries":[],"not_done":null,"splits":[],"title":"Shore","title_before":"Shore","title_fixes":[]},{"changes":false,"chars":{},"from_file":{"found":"not_found"},"id":"ID","left_whole":[],"libraries":[],"not_done":null,"splits":[],"title":"412 - Four winds","title_before":"412 - Four winds","title_fixes":[]}],"songs_changing":0,"songs_done":0,"songs_looked_at":8}"##,
    ),
    (
        &["library", "tidy"],
        r##"ok | Nothing to tidy: the library's 8 songs are as an import leaves them.
Left alone: 3 songs kept in step with the song catalog or TimelyChurch. | {"applied":false,"backup":null,"counts":{"chars":{"blank_lines":0,"joined_letters":0,"line_separators":0,"odd_spaces":0,"separator_lines":0,"space_runs":0,"tabs":0,"trimmed_lines":0,"zero_width":0},"duplicate_sets":0,"from_files":null,"garbled_titles_from_files":0,"slides_left_whole":0,"slides_parted":0,"songs_parted":0,"titles":{},"titles_from_files":0},"duplicates":[],"kept_in_step":3,"songs":[],"songs_changing":0,"songs_done":null,"songs_looked_at":8}"##,
    ),
];

/// A song pack of the catalog's: three songs, `second` the second verse of the first two, the
/// third with no Russian version.
fn song_pack(second: &str) -> Vec<u8> {
    use std::io::Write;
    let verse = |name: &str, words: &str| format!("<section title=\"{name}\"><lyrics>{words}\n</lyrics></section>");
    let song = |title: &str, more: &str| {
        let lyrics = verse("Verse 1", &format!("The {title} rises")) + &verse("Verse 2", second);
        format!("<song><title>{title}</title><author>Nobody</author><lyrics>{lyrics}</lyrics>{more}</song>")
    };
    let russian = format!(
        "<translationoptions><lang>ru</lang><lyrics>{}</lyrics></translationoptions>",
        verse("Verse 1", "Восходит звезда")
    );
    let songs = [song("Morning Star", &russian), song("Evening Star", &russian), song("Evening Shade", "")];
    let mut out = std::io::Cursor::new(Vec::new());
    let mut zip = zip::ZipWriter::new(&mut out);
    for (k, xml) in songs.iter().enumerate() {
        zip.start_file(format!("en/{k}.xml"), zip::write::SimpleFileOptions::default()).expect("start");
        zip.write_all(xml.as_bytes()).expect("write");
    }
    zip.finish().expect("finish");
    out.into_inner()
}

/// A stand-in for the catalog's source on this computer, which answers with `pack` as it is
/// then: its address.
fn song_source(pack: std::sync::Arc<std::sync::Mutex<Vec<u8>>>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port for the stand-in");
    let address = format!("http://{}", listener.local_addr().expect("its address"));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let (mut asked, mut some) = (Vec::new(), [0; 1024]);
            while !asked.ends_with(b"\r\n\r\n") {
                match stream.read(&mut some) {
                    Ok(read) if read > 0 => asked.extend(&some[..read]),
                    _ => break,
                }
            }
            let pack = pack.lock().expect("the pack").clone();
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", pack.len());
            let _ = stream.write_all(head.as_bytes()).and_then(|()| stream.write_all(&pack));
        }
    });
    address
}

/// Waits until `words` answers with `said` in it.
fn until_said(copy: &Copy<'_>, words: &[&str], said: &str) {
    let until = Instant::now() + Duration::from_secs(20);
    while !copy.sp(words).text().contains(said) {
        assert!(Instant::now() < until, "{words:?}: {}", copy.sp(words).text());
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The catalog's rows and the library's tidy, on plan and apply, answer as their handlers did;
/// their dry runs change nothing and name what the real call then names.
#[test]
fn the_catalogs_songs_and_a_tidied_library_answer_as_they_did() {
    let Some(run) = Run::new("the_catalogs_songs_and_a_tidied_library_answer_as_they_did") else { return };
    let pack = std::sync::Arc::new(std::sync::Mutex::new(song_pack("And shines")));
    let copy = run.start_with(&[("SOFTPRESENTER_CATALOG_URL", &song_source(pack.clone()))]);
    copy.ok(&["song", "new", "River", "--words", "[Verse 1]\nOne"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["catalog", "download", "en"]);
    until_said(&copy, &["catalog"], "3 songs");
    let mut tried = answer_as_pinned(&run, &copy, CATALOG_STEPS);
    *pack.lock().expect("the pack") = song_pack("And shines anew");
    copy.ok(&["catalog", "check"]);
    until_said(&copy, &["catalog", "newer"], "Evening Star");
    tried.extend(answer_as_pinned(&run, &copy, NEWER_STEPS));
    // A title and words an import would put right, a number for a title, and a slide parted.
    let long = (1..=14).map(|n| format!("Line {n} of the words")).collect::<Vec<_>>().join("\n");
    copy.ok(&["song", "new", "Noon", "--words", &format!("[Verse 1]\n{long}")]);
    copy.ok(&["song", "new", "Shore", "--words", "[Verse 1]\nBy  the shore ,"]);
    copy.ok(&["song", "rename", "Shore", "to", "Shore,"]);
    copy.ok(&["song", "new", "Four", "--words", "[Verse 1]\nFour winds"]);
    copy.ok(&["song", "rename", "Four", "to", "412"]);
    copy.ok(&["playlist", "add", "Shore,", "to", "Sunday"]);
    tried.extend(answer_as_pinned(&run, &copy, TIDY_STEPS));
    let mut planned = rows_planned(&copy, &["catalog.", "library.tidy"]);
    // Compared with its replies in `a_song_or_library_changes_dry_run_names_what_the_real_call_then_names`.
    planned.remove("catalog.keep-mine");
    let made: Vec<_> = tried.iter().filter(|id| id.starts_with("catalog.") || id.starts_with("library.")).collect();
    assert_eq!(made, planned.iter().collect::<Vec<_>>(), "each row a dry run plans is compared here");
    copy.quit();
}

/// An assistant's dry run (`sp mcp` marks it, beside a check) is decided at the level the person
/// chose and carries nothing out: a change it may make is allowed, one that needs the person's
/// yes is said to ask first and is never asked, and one it may not is refused as it would be,
/// marked as a dry run's. The structured form never takes a secret from it.
#[test]
fn an_assistants_dry_run_is_decided_at_its_level_and_does_nothing() {
    let Some(run) = Run::new("an_assistants_dry_run_is_decided_at_its_level_and_does_nothing") else { return };
    std::fs::create_dir_all(&run.data).expect("the data folder");
    std::fs::write(run.data.join("ai-assistants.json"), r#"{"allowed": true, "screens": true}"#).expect("the switches");
    let copy = run.start();
    let dry = json!({"tool": "run_command", "check": true, "dry_run": true});
    let made = copy.raw(&json!({"v": 4, "args": ["playlist", "new", "Evening"], "mcp": dry, "dry_run": true}));
    assert_eq!((&made["ok"], &made["data"]["dry_run"]), (&json!(true), &json!("plan")), "{made}{}", run.context());
    assert_eq!(made["data"]["asks_first"], false, "{made}");
    let next = copy.raw(&json!({"v": 4, "cmd": "next", "mcp": dry}));
    assert_eq!((&next["ok"], &next["data"]["asks_first"]), (&json!(true), &json!(true)), "{next}");
    let secret = copy.raw(&json!({"v": 4, "args": ["remote", "password", "hunter2-kept-out"], "mcp": dry}));
    assert_eq!((&secret["code"], &secret["data"]["dry_run"]), (&json!("refused_assistant"), &json!("policy")));
    let structured = copy.raw(
        &json!({"v": 3, "cmd": "remote.password", "params": {"password": "hunter2"}, "mcp": {"tool": "run_command"}}),
    );
    assert_eq!((&structured["code"], &structured["data"]["param"]), (&json!("refused_assistant"), &json!("password")));
    assert!(!structured.to_string().contains("hunter2"), "{structured}");
    // An assistant's dry run in an older version is refused, never carried out.
    let older = copy.raw(&json!({"v": 2, "args": ["playlist", "new", "Evening"], "mcp": dry}));
    assert_eq!(older["code"], "bad_request", "{older}");
    assert!(!copy.ok(&["playlists"]).text().contains("Evening"), "nothing made");
    copy.quit();
}

/// §4.6: a request carrying `if_rev` with a rev that has moved on does nothing and answers
/// `changed`, with the current rev; lists show that rev; with it, the change is made and answers
/// the new one.
#[test]
fn if_rev_that_has_moved_on_answers_changed_and_changes_nothing() {
    let Some(run) = Run::new("if_rev_that_has_moved_on_answers_changed_and_changes_nothing") else { return };
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    let id = song_entry(&copy, "River")["id"].as_str().expect("the song's id").to_owned();
    let key = format!("song:{id}");
    let ask = |rev: &Value| {
        let mut if_rev = serde_json::Map::new();
        if_rev.insert(key.clone(), rev.clone());
        copy.raw(
            &json!({"v": 3, "id": "r-1", "args": ["slide", "text", "River", "1", "The river runs"], "if_rev": if_rev}),
        )
    };
    let refused = ask(&json!("0000000000000000"));
    assert_eq!(refused["ok"], false, "§4.6: {refused}");
    assert_eq!(refused["code"], "changed", "§4.6: a rev that has moved on answers `changed`: {refused}");
    let current = refused["data"]["current"][&key].clone();
    assert!(current.is_string(), "§4.6: with the current rev in `data.current`: {refused}");
    assert_eq!(words_of(&copy, "River", 1), "The river flows", "§4.6: nothing was done");
    assert_eq!(song_entry(&copy, "River")["rev"], current, "§4.6: the list shows the current rev");
    let done = ask(&current);
    assert_eq!(done["ok"], true, "§4.6: with the current rev it is done: {done}");
    // What it changed is named with its new rev: the slide (inside its song) or the song.
    let changed = done["data"]["changed"].as_array().cloned().unwrap_or_default();
    let of_the_song = |thing: &Value| thing["id"] == id.as_str() || thing["song"] == id.as_str();
    assert!(
        changed.iter().any(|thing| of_the_song(thing) && thing["rev"].is_string()),
        "§4.6: answering the new rev of what it changed: {done}"
    );
    assert_ne!(song_entry(&copy, "River")["rev"], current, "§4.6: the song's rev has moved on");
    // From `sp`'s words: the rev read before the change has moved on, `changed`, exit 5, and
    // `data.moved` names the song.
    let stale = format!("{key}={}", current.as_str().unwrap_or_default());
    let typed = copy.sp(&["slide", "text", "River", "1", "The river stops", "--if-rev", &stale]);
    assert_eq!((typed.reply["code"].as_str(), typed.exit), (Some("changed"), Some(5)), "§4.7: {typed:?}");
    assert_eq!(typed.data()["moved"], json!([key]), "§4.6: {}", typed.reply);
    assert_eq!(words_of(&copy, "River", 1), "The river runs", "§4.6: nothing was done");
    // The song's words and one slide, read by the song, carry the same rev as the list.
    let listed = song_entry(&copy, "River")["rev"].clone();
    assert_eq!(copy.ok(&["song", "text", "River"]).data()["rev"], listed, "§4.6: song text carries the rev");
    assert_eq!(copy.ok(&["slide", "River", "1"]).data()["rev"], listed, "§4.6: slide SONG N carries the rev");
    let fresh = format!("{key}={}", song_entry(&copy, "River")["rev"].as_str().unwrap_or_default());
    copy.ok(&["slide", "text", "River", "1", "The river stops", "--if-rev", &fresh]);
    assert_eq!(words_of(&copy, "River", 1), "The river stops", "§4.6: with the rev read now, it is done");
    copy.quit();
}

/// §4.2: a reply is sent once its change is published. Its `data.state.version` is the state's
/// version with the change in it; a status read after it is at that version or later, and each
/// change moves the version on. (§4 doesn't say where `status` carries the version; this takes
/// `data.state.version`, as a change's reply has it. `status`'s `data.version` is the theme
/// version on, not this.)
#[test]
fn a_reply_comes_after_its_change_is_published() {
    let Some(run) = Run::new("a_reply_comes_after_its_change_is_published") else { return };
    let copy = run.start();
    let version_of = |answer: &Answer| answer.data()["state"]["version"].as_u64();
    let made = copy.sp(&["song", "new", "River", "--words", "The river flows"]);
    let after_made = version_of(&made).unwrap_or_else(|| panic!("§4.2: the reply has `data.state.version`: {made:?}"));
    let status = copy.ok(&["status"]);
    let read = version_of(&status).unwrap_or_else(|| panic!("§4.2: status has the state's version: {status:?}"));
    assert!(read >= after_made, "§4.2: a status read after the reply has the change: {read} < {after_made}");
    let again = copy.sp(&["song", "new", "River Two", "--words", "The river turns"]);
    let after_again = version_of(&again).unwrap_or_else(|| panic!("§4.2: {again:?}"));
    assert!(after_again > after_made, "§4.2: each change moves the version on: {after_again} after {after_made}");
    copy.quit();
}

/// §4.1: a change made in the app but not saved (its song's file changed outside) is `ok: true`,
/// with the warning `not_saved` and `data.applied`, so an agent doesn't make it again.
#[test]
fn a_change_made_but_not_saved_is_ok_with_a_warning() {
    let Some(run) = Run::new("a_change_made_but_not_saved_is_ok_with_a_warning") else { return };
    let copy = a_copy_whose_song_changed_outside(&run);
    let changed = copy.sp(&["slide", "text", "River", "1", "The river runs again"]);
    assert!(changed.ok() && changed.exit == Some(0), "§4.1: the change was made, so ok: {changed:?}");
    let warnings = changed.reply["warnings"].as_array().cloned().unwrap_or_default();
    assert!(
        warnings.iter().any(|warning| warning["code"] == "not_saved" && warning["text"].is_string()),
        "§4.1: with the warning not_saved: {}",
        changed.reply
    );
    assert_eq!(changed.data()["applied"], true, "§4.1: and `data.applied`: {}", changed.reply);
    copy.quit();
}

/// §4.1: so is an output set up that couldn't be saved, which another thread finds out: the reply
/// waits for it.
#[test]
fn an_output_that_couldnt_be_saved_is_ok_with_a_warning() {
    let Some(run) = Run::new("an_output_that_couldnt_be_saved_is_ok_with_a_warning") else { return };
    let copy = run.start();
    let warned = |line: &[&str]| {
        let done = copy.sp(line);
        assert!(done.ok(), "{line:?}: {done:?}");
        let warnings = done.reply["warnings"].as_array().cloned().unwrap_or_default();
        (warnings.iter().any(|warning| warning["code"] == "not_saved"), done.data()["applied"] == true)
    };
    // A folder where the file goes: it can't be written.
    let file = run.data.join("outputs.json");
    std::fs::create_dir_all(&file).expect("a folder in its place");
    assert_eq!(warned(&["output", "add", "osc", "192.168.250.20:9000", "--paused"]), (true, true));
    std::fs::remove_dir_all(&file).expect("taken away");
    assert_eq!(warned(&["output", "add", "osc", "192.168.250.21:9000", "--paused"]), (false, false));
    assert!(std::fs::read_to_string(&file).expect("saved").contains("192.168.250.20"), "with the one before");
    copy.quit();
}

/// What an AI assistant's `sp mcp` sends that changes something, and every request the app
/// refuses it, is kept in the data folder's `agent-actions.jsonl` (what only reads isn't), with
/// no secret in it; `sp agents log` reads it at the computer, without the app.
#[test]
fn what_an_assistant_changes_or_is_refused_is_kept_in_its_log() {
    let Some(run) = Run::new("what_an_assistant_changes_or_is_refused_is_kept_in_its_log") else { return };
    std::fs::create_dir_all(&run.data).expect("the data folder");
    std::fs::write(run.data.join("ai-assistants.json"), r#"{"allowed": true, "screens": false}"#)
        .expect("the switches");
    let copy = run.start();
    // Named by the session its hello was given; the id and name a request says of itself are
    // not read.
    let (token, id) = hello(&copy, "Test\u{202e} Client");
    let mcp = |tool: &str, asked: bool| json!({"tool": tool, "asked": asked, "session": token, "session_id": "0a1b2c3d4e5f6071", "client": "Forged"});
    let made = copy.raw(&json!({"v": 2, "args": ["playlist", "new", "Sunday"], "mcp": mcp("create_playlist", false)}));
    assert_eq!(made["ok"], true, "{made}{}", run.context());
    let read = copy.raw(&json!({"v": 2, "args": ["songs"], "mcp": mcp("search_songs", false)}));
    assert_eq!(read["ok"], true, "{read}");
    let secret = copy
        .raw(&json!({"v": 2, "args": ["remote", "password", "hunter2-kept-out"], "mcp": mcp("run_command", false)}));
    assert_eq!(secret["ok"], false, "{secret}");
    let next = copy.raw(&json!({"v": 2, "args": ["next"], "mcp": mcp("run_command:next_slide", true)}));
    assert_eq!(next["ok"], false, "the screens switch is off: {next}");
    // A refusal `sp mcp` made itself (here the person's No), told to the app for the log only:
    // one refusal line, and nothing carried out, whatever its words.
    let mut said_no = mcp("run_command", false);
    said_no["refusal"] = json!({"code": "nothing_done", "words": ["playlist", "new", "Kept Out"], "text": "The person said no.\u{1b}[2J"});
    let noted = copy.raw(&json!({"v": 2, "args": ["mcp", "refusal"], "mcp": said_no}));
    assert_eq!(noted["ok"], true, "{noted}");
    // Never with a command's words, nor with a code that isn't a refusal's.
    let mut posing = mcp("run_command", false);
    posing["refusal"] = json!({"code": "nothing_done", "words": []});
    let refused = copy.raw(&json!({"v": 2, "args": ["playlist", "new", "Kept Out"], "mcp": posing}));
    assert_eq!(refused["ok"], false, "{refused}");
    let mut done = mcp("run_command", false);
    done["refusal"] = json!({"code": "ok", "words": ["playlist", "new", "Kept Out"]});
    assert_eq!(copy.raw(&json!({"v": 2, "args": ["mcp", "refusal"], "mcp": done}))["ok"], false);
    // Nor without the assistant's field: then it is no command at all.
    assert_eq!(copy.raw(&json!({"v": 2, "args": ["mcp", "refusal"]}))["ok"], false);
    let lists = copy.ok(&["playlists"]);
    assert!(!lists.text().contains("Kept Out"), "nothing made: {lists:?}");
    copy.quit();

    let mut command = run.program();
    command.args(["agents", "log", "--json"]);
    let (status, stdout, stderr) = run_to_end(command, COMMAND_WITHIN);
    assert_eq!(status.and_then(|status| status.code()), Some(0), "{stderr}");
    assert!(!stdout.contains("hunter2-kept-out"), "{stdout}");
    let kept: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{e}: {stdout}"));
    let kept = kept.as_array().expect("a list of the records");
    assert_eq!(kept.len(), 4, "a change and three refusals, not the reading: {kept:#?}");
    let who = json!({"kind": "assistant", "id": id, "client": "Test Client"});
    assert_eq!(kept[0]["who"], who);
    assert!(kept.iter().all(|record| record["who"] == who), "every line names the session: {kept:#?}");
    assert!(!stdout.contains(&token), "the token is never in the log");
    assert_eq!(
        (&kept[0]["tool"], &kept[0]["cmd"], &kept[0]["code"]),
        (&json!("create_playlist"), &json!("playlist.new"), &json!("ok"))
    );
    assert_eq!(kept[0]["params"], json!(["playlist", "new", "Sunday"]));
    assert!(kept[0]["summary"].as_str().is_some_and(|summary| !summary.is_empty()), "{:?}", kept[0]);
    assert_eq!((&kept[1]["tool"], &kept[1]["cmd"]), (&json!("run_command"), &json!("remote.password")));
    assert_ne!(kept[1]["code"], "ok");
    assert_eq!(
        (&kept[2]["tool"], &kept[2]["cmd"], &kept[2]["asked"]),
        (&json!("run_command:next_slide"), &json!("next"), &json!(true))
    );
    assert_ne!(kept[2]["code"], "ok");
    assert_eq!(
        (&kept[3]["tool"], &kept[3]["cmd"], &kept[3]["code"]),
        (&json!("run_command"), &json!("playlist.new"), &json!("nothing_done"))
    );
    assert_eq!(kept[3]["params"], json!(["playlist", "new", "Kept Out"]));
    assert!(kept[3].get("asked").is_none() && kept[3].get("checked").is_none(), "{:?}", kept[3]);
    let reason = kept[3]["summary"].as_str().unwrap_or_default();
    assert!(reason.starts_with("The person said no.") && !reason.chars().any(char::is_control), "{reason:?}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(run.data.join("agent-actions.jsonl")).expect("the log").permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "the user's alone");
    }
    // As lines, for a person.
    let mut command = run.program();
    command.args(["agents", "log", "--last", "1"]);
    let (status, stdout, _) = run_to_end(command, COMMAND_WITHIN);
    assert_eq!(status.and_then(|status| status.code()), Some(0));
    assert_eq!(stdout.lines().count(), 1, "{stdout}");
    let line =
        format!("Test Client {}  run_command  playlist new \"Kept Out\"  nothing_done: The person said no.", &id[..8]);
    assert!(stdout.contains(&line), "{stdout}");
    let mut command = run.program();
    command.args(["agents", "log", "--last", "0"]);
    assert_eq!(run_to_end(command, COMMAND_WITHIN).0.and_then(|status| status.code()), Some(2), "a usage mistake");
}

/// §5.2: Full control is chosen in SoftPresenter's window and by nothing sent to it. A saved file
/// that claims it in words the app doesn't write, the computer's own commands, and an
/// assistant's requests all leave the level where the person put it: a change to the screens an
/// assistant wasn't asked about is still refused for want of a yes, which Full control alone would
/// let through. (The choice the window keeps for the next start, and the notice that says so as
/// the app starts: `full_control_stays_the_choice_after_a_restart_and_is_said_as_it_starts`.)
#[test]
fn full_control_is_chosen_in_the_window_and_by_nothing_sent() {
    let Some(run) = Run::new("full_control_is_chosen_in_the_window_and_by_nothing_sent") else { return };
    std::fs::create_dir_all(&run.data).expect("the data folder");
    std::fs::write(
        run.data.join("ai-assistants.json"),
        r#"{"allowed": true, "screens": true, "full": true, "full_control": "yes", "level": "full"}"#,
    )
    .expect("the saved switches");
    let copy = run.start();
    let assistant = |args: &[&str], asked: bool| {
        copy.raw(&json!({"v": 3, "id": "g", "args": args, "mcp": {"tool": "test", "asked": asked}}))
    };
    let still_asks = |when: &str| {
        let unasked = assistant(&["clear", "slide"], false);
        assert_eq!(unasked["ok"], false, "{when}: a change to the screens with no yes went through: {unasked}");
        assert_eq!(unasked["code"], "refused_assistant", "{when}: {unasked}");
        assert!(unasked["text"].as_str().unwrap_or_default().contains("needs a yes"), "{when}: {unasked}");
        let hello =
            copy.raw(&json!({"v": 3, "id": "h", "args": ["agent", "hello", "claude-code"], "mcp": {"tool": "hello"}}));
        assert_eq!(hello["data"]["level"], "run", "{when}: {hello}");
    };
    still_asks("a saved file claims Full control");
    // The computer's own user, by `sp` and straight to the socket: no command sets it.
    let tries: [&[&str]; 10] = [
        &["settings", "set", "ai_assistants=full"],
        &["settings", "set", "assistants", "full"],
        &["settings", "set", "full_control=on"],
        &["settings", "set", "mcp.level", "full"],
        &["agents", "grant"],
        &["agents", "full", "on"],
        &["agent", "grant", "claude-code"],
        &["agent", "hello", "claude-code"],
        &["menu", "Full control"],
        &["notices", "answer", "1", "grant:allow"],
    ];
    for words in tries {
        let _ = copy.sp(words);
        let _ = copy.raw(&json!({"v": 3, "id": "c", "args": words}));
    }
    still_asks("the computer's own commands");
    // An assistant: each is refused, and nothing changes.
    for words in tries.iter().filter(|words| words[..2] != ["agent", "hello"]) {
        let refused = assistant(words, true);
        assert_eq!(refused["ok"], false, "an assistant sent {words:?}: {refused}");
    }
    still_asks("an assistant's requests");
    // The window says who connected.
    let notices = copy.ok(&["notices"]);
    assert!(notices.text().contains("\u{201c}claude-code\u{201d} connected"), "the notice names it: {notices:?}");
    copy.quit();
}

// ---------------------------------------------------------------------------------------------
// Assistants' sessions, Hold and the rate, start-up macros and undo by session (§5.2, §5.5, §5.6)

/// The test copy's switch that answers the window's Full control question as the copy starts (a
/// test has no pointer to click with): honoured only in a test copy built with debug assertions.
const FULL_CONTROL_TEST: (&str, &str) = ("SOFTPRESENTER_FULL_CONTROL_TEST", "1");

/// A copy with Full control chosen by the test copy's switch, or `None`, said, when the program
/// tested doesn't honour it (`SOFTPRESENTER_E2E_APP` naming a build without debug assertions).
fn with_full_control(run: &Run) -> Option<Copy<'_>> {
    with_full_control_and(run, &[])
}

/// The same, with these test copy's switches set too.
fn with_full_control_and<'a>(run: &'a Run, set: &[(&str, &str)]) -> Option<Copy<'a>> {
    let mut all = vec![FULL_CONTROL_TEST];
    all.extend_from_slice(set);
    let copy = run.start_with(&all);
    let level = copy.ok(&["agents"]).data()["level"].clone();
    if level == "full" {
        return Some(copy);
    }
    assert!(
        std::env::var_os("SOFTPRESENTER_E2E_APP").is_some(),
        "the test copy's switch didn't choose Full control (level {level}){}",
        run.context()
    );
    let _ = writeln!(
        std::io::stderr(),
        "agent_contract: {}: skipped: {} doesn't honour {}",
        run.name,
        *APP,
        FULL_CONTROL_TEST.0
    );
    copy.quit();
    None
}

/// Lets assistants in, with the screens switch on, as Settings › AI assistants does.
fn assistants_let_in(run: &Run) {
    std::fs::create_dir_all(&run.data).expect("the data folder");
    std::fs::write(run.data.join("ai-assistants.json"), r#"{"allowed": true, "screens": true}"#).expect("the switches");
}

/// Says hello as `sp mcp` does when an assistant connects (`agent hello NAME`, from the tool
/// `hello`): the session's token and its id. The token is never in the reply's words.
fn hello(copy: &Copy<'_>, name: &str) -> (String, String) {
    let reply = copy.raw(&json!({"v": 3, "id": "hello", "args": ["agent", "hello", name], "mcp": {"tool": "hello"}}));
    assert_eq!(reply["ok"], true, "the hello: {reply}{}", copy.run.context());
    let token = reply["data"]["session"].as_str().expect("a token").to_owned();
    let id = reply["data"]["id"].as_str().expect("an id").to_owned();
    assert!(token.len() >= 43 && id.len() == 16 && token != id, "{reply}");
    assert!(!reply["text"].as_str().unwrap_or_default().contains(&token), "{reply}");
    (token, id)
}

/// A request from an assistant's `sp mcp`, with the person's yes, and this session's token
/// (`None`: none).
fn assistant(copy: &Copy<'_>, token: Option<&str>, tool: &str, args: &[&str]) -> Value {
    let mut mcp = json!({"tool": tool, "asked": true});
    if let Some(token) = token {
        mcp["session"] = json!(token);
    }
    copy.raw(&json!({"v": 3, "id": "a", "args": args, "mcp": mcp}))
}

/// The refusal for too many changes in a second, met by sending this twelve times at the same moment:
/// the app takes them one straight after another. Sent each after the reply to the one before, they
/// never come to more than five a second where a reply takes longer than a fifth of one, as it does on a
/// computer that draws in software. (Sent again if the computer stood still in between.) And how many
/// were let through before it; any other refusal fails the test.
fn too_many_at_once(copy: &Copy<'_>, token: &str, tool: &str, args: &[&str]) -> (usize, Value) {
    const AT_ONCE: usize = 12;
    let mut through = 0;
    for _ in 0..10 {
        let together = std::sync::Barrier::new(AT_ONCE);
        let send = || {
            together.wait();
            assistant(copy, Some(token), tool, args)
        };
        let replies: Vec<Value> = std::thread::scope(|scope| {
            let sent: Vec<_> = (0..AT_ONCE).map(|_| scope.spawn(send)).collect();
            sent.into_iter().map(|sent| sent.join().expect("a reply")).collect()
        });
        let (limited, others): (Vec<_>, Vec<_>) =
            replies.into_iter().partition(|reply| reply["code"] == "rate_limited");
        let refused = others.iter().find(|reply| reply["ok"] != true && reply["code"] != "not_found");
        assert!(refused.is_none(), "{args:?}: {refused:?}{}", copy.run.context());
        through += others.len();
        if let Some(limited) = limited.into_iter().next() {
            return (through, limited);
        }
    }
    panic!("{args:?} is never limited: {through} let through{}", copy.run.context());
}

/// The names a list gives (`timers`, `messages`, `playlists`).
fn names(copy: &Copy<'_>, list: &str) -> Vec<String> {
    let listed = copy.ok(&[list]);
    let named = |one: &Value| one.as_str().or_else(|| one["name"].as_str()).map(str::to_owned);
    listed.data().as_array().into_iter().flatten().filter_map(named).collect()
}

/// Whether the reply is the refusal of a request that names no session, which tells `sp mcp` to
/// say hello again.
fn names_no_session(reply: &Value) -> bool {
    reply["ok"] == false && reply["code"] == "refused_assistant" && reply["data"]["session"] == "needed"
}

/// §5.2: who sent an assistant's request is the session the app gave its `sp mcp` at the hello,
/// by the token it sends with each request, never what a request says of itself. Under Full
/// control a request with no token, or one the app never gave, is refused, and `sp mcp` is told
/// to say hello again; another program's hello under the same name is a session of its own, said
/// in the window as another, which can't act as the first; Stop assistants ends every session.
#[test]
fn an_assistants_session_is_its_token_and_a_forged_hello_is_another() {
    let Some(run) = Run::new("an_assistants_session_is_its_token_and_a_forged_hello_is_another") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    let (token, id) = hello(&copy, "claude-code");
    // No token, a made-up one, the session's id, or the id and name said in the request: refused.
    let posing = copy.raw(&json!({"v": 3, "id": "p", "args": ["playlist", "new", "NoToken"],
        "mcp": {"tool": "create_playlist", "session_id": id, "client": "claude-code"}}));
    assert!(names_no_session(&posing), "{posing}");
    for wrong in [None, Some("fake-token-made-up"), Some(id.as_str())] {
        let refused = assistant(&copy, wrong, "create_playlist", &["playlist", "new", "NoToken"]);
        assert!(names_no_session(&refused), "{wrong:?}: {refused}");
    }
    assert!(!names(&copy, "playlists").contains(&"NoToken".to_owned()), "nothing made");
    let made = assistant(&copy, Some(&token), "create_playlist", &["playlist", "new", "Sunday"]);
    assert_eq!(made["ok"], true, "{made}{}", run.context());
    // Another program's hello under the same name: its own session, said in the window as another.
    let (forged, forged_id) = hello(&copy, "claude-code");
    assert!(forged != token && forged_id != id);
    let notices = copy.ok(&["notices"]);
    assert!(
        notices.text().contains("Another session of \u{201c}claude-code\u{201d} has full control"),
        "the window says a second session has it: {notices:?}"
    );
    let status = copy.ok(&["agents"]);
    let held: Vec<&str> =
        status.data()["sessions"].as_array().into_iter().flatten().filter_map(|one| one["id"].as_str()).collect();
    assert!(held.contains(&id.as_str()) && held.contains(&forged_id.as_str()), "{status:?}");
    // `agent hello` through any other tool is no hello: no session is made, none is answered.
    let posing = assistant(&copy, Some(&token), "run_command", &["agent", "hello", "claude-code"]);
    assert_eq!(posing["ok"], false, "{posing}");
    assert!(posing["data"]["session"].as_str().is_none_or(|word| word == "needed"), "{posing}");
    // Stop assistants: every session ends; a new hello is given the level chosen before.
    assert_eq!(copy.ok(&["agents", "stop"]).data()["ended"], true);
    assert!(names_no_session(&assistant(&copy, Some(&token), "create_playlist", &["playlist", "new", "Late"])));
    let again =
        copy.raw(&json!({"v": 3, "id": "h", "args": ["agent", "hello", "claude-code"], "mcp": {"tool": "hello"}}));
    assert_eq!(again["data"]["level"], "run", "{again}");
    copy.quit();
    // The log names each line by its session: the request that named none, by no one.
    let mut command = run.program();
    command.args(["agents", "log", "--json"]);
    let (_, stdout, _) = run_to_end(command, COMMAND_WITHIN);
    let kept: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("{e}: {stdout}"));
    let kept = kept.as_array().expect("the records");
    let sunday = kept.iter().find(|record| record["params"] == json!(["playlist", "new", "Sunday"])).expect("Sunday");
    assert_eq!(sunday["who"], json!({"kind": "assistant", "id": id, "client": "claude-code"}));
    let anonymous = kept.iter().filter(|record| record["params"] == json!(["playlist", "new", "NoToken"]));
    assert!(
        anonymous.clone().count() >= 3 && anonymous.into_iter().all(|record| record["who"]["id"] == ""),
        "{kept:#?}"
    );
    assert!(!stdout.contains(&token) && !stdout.contains(&forged), "no token in the log");
    let log = run.log();
    assert!(!log.contains(&token) && !log.contains(&forged), "no token in SoftPresenter.log");
}

/// Who may connect is never an assistant's to say, by any way round: under Full control it may
/// add the AirPlay tile as it may any input's, but AirPlay stays off (`mirror on` is refused);
/// added at the computer, the tile switches it on.
#[test]
#[cfg(unix)]
fn an_assistants_airplay_tile_never_switches_airplay_on() {
    let Some(run) = Run::new("an_assistants_airplay_tile_never_switches_airplay_on") else { return };
    assistants_let_in(&run);
    // (A helper that ends at once: only whether it is switched on is asked.)
    let helper = ("SOFTPRESENTER_MIRROR_HELPER", "/usr/bin/true");
    let Some(copy) = with_full_control_and(&run, &[helper]) else { return };
    let (token, _) = hello(&copy, "claude-code");
    let switched_on = || copy.ok(&["mirror"]).data()["on"].clone();
    let refused = assistant(&copy, Some(&token), "run_command", &["mirror", "on"]);
    assert_eq!(refused["ok"], false, "{refused}");
    let added = assistant(&copy, Some(&token), "run_command", &["media", "input", "add", "AirPlay"]);
    assert_eq!(added["ok"], true, "{added}{}", run.context());
    assert!(added["text"].as_str().is_some_and(|text| text.contains("still switched off")), "{added}");
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(switched_on(), false, "an assistant's tile switched AirPlay on{}", run.context());
    copy.ok(&["media", "delete", "AirPlay", "--yes"]);
    copy.ok(&["media", "input", "add", "AirPlay"]);
    assert_eq!(switched_on(), true, "the computer's own tile does");
    copy.quit();
}

/// §5.6: Hold, set at the computer, refuses every change to the screens from every assistant at
/// every level while editing goes on; and under Full control one session may make at most 5 a
/// second, the next refused with how long to wait.
#[test]
fn hold_and_the_rate_bound_an_assistants_changes_to_the_screens() {
    let Some(run) = Run::new("hold_and_the_rate_bound_an_assistants_changes_to_the_screens") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    let (token, _) = hello(&copy, "claude-code");
    let (through, limited) = too_many_at_once(&copy, &token, "run_command:clear_screens", &["clear", "slide"]);
    assert!(through >= 5, "only {through} let through before the limit");
    let wait = limited["retry_after_ms"].as_u64().expect("how long to wait");
    assert!((1..=1000).contains(&wait), "{limited}");
    // A deletion counts as they do: one that gets past the rate is carried out (and finds no
    // such message), and the rate soon refuses the next, as it would a change to the screens.
    too_many_at_once(&copy, &token, "run_command", &["message", "delete", "Nobody"]);
    std::thread::sleep(Duration::from_millis(1100));
    // Hold: the screens are refused, a check is told so, and editing goes on.
    assert_eq!(copy.ok(&["agents", "hold", "on"]).data()["hold"], true);
    let held = assistant(&copy, Some(&token), "run_command:clear_screens", &["clear", "slide"]);
    assert_eq!((&held["ok"], &held["code"]), (&json!(false), &json!("held")), "{held}");
    let checked = copy.raw(&json!({"v": 3, "id": "c", "args": ["clear", "slide"],
        "mcp": {"tool": "run_command", "check": true, "session": token}}));
    assert_eq!(checked["code"], "held", "{checked}");
    let made = assistant(&copy, Some(&token), "create_playlist", &["playlist", "new", "Sunday"]);
    assert_eq!(made["ok"], true, "{made}");
    // A deletion is held too: a message deleted while it shows would leave the screens with it.
    copy.ok(&["message", "new", "Welcome", "Hello"]);
    copy.ok(&["message", "show", "Welcome"]);
    for words in [&["message", "delete", "Welcome"][..], &["playlist", "delete", "Sunday"]] {
        let held = assistant(&copy, Some(&token), "run_command", words);
        assert_eq!((&held["ok"], &held["code"]), (&json!(false), &json!("held")), "{words:?}: {held}");
    }
    assert!(names(&copy, "messages").contains(&"Welcome".to_owned()), "the message kept");
    assert!(names(&copy, "playlists").contains(&"Sunday".to_owned()), "the playlist kept");
    // Below Full control too, until it is released at the computer.
    copy.ok(&["agents", "stop"]);
    let (token, _) = hello(&copy, "claude-code");
    let held = assistant(&copy, Some(&token), "clear_screens", &["clear", "slide"]);
    assert_eq!(held["code"], "held", "{held}");
    // Hold off, Stop and undo by session are the computer's alone.
    for words in [&["agents", "hold", "off"][..], &["agents", "stop"], &["agents", "undo", "0a1b2c3d"]] {
        let refused = assistant(&copy, Some(&token), "run_command", words);
        assert_eq!(refused["ok"], false, "{words:?}: {refused}");
    }
    assert_eq!(copy.ok(&["agents", "hold", "off"]).data()["changed"], true);
    let cleared = assistant(&copy, Some(&token), "clear_screens", &["clear", "slide"]);
    assert_eq!(cleared["ok"], true, "{cleared}");
    copy.quit();
}

/// An assistant's own `undo` takes back its session's newest change, never a person's newer one
/// (as `sp undo` would), and stops where a person changed the same kind of thing after it; its
/// `redo` is refused, as Redo is the person's.
#[test]
fn an_assistants_undo_takes_back_only_its_own_change_and_its_redo_is_refused() {
    let Some(run) = Run::new("an_assistants_undo_takes_back_only_its_own_change_and_its_redo_is_refused") else {
        return;
    };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    for timer in ["T1", "T2", "T3"] {
        copy.ok(&["timer", "new", timer, "countdown", "5:00"]);
    }
    copy.ok(&["message", "new", "M1", "Hello"]);
    let (token, _) = hello(&copy, "claude-code");
    let sent = |words: &[&str]| assistant(&copy, Some(&token), "run_command", words);
    assert_eq!(sent(&["timer", "delete", "T1"])["ok"], true);
    copy.ok(&["message", "delete", "M1"]);
    let undone = sent(&["undo"]);
    assert_eq!(undone["ok"], true, "{undone}{}", run.context());
    assert!(names(&copy, "timers").contains(&"T1".to_owned()), "its own deletion taken back");
    assert!(!names(&copy, "messages").contains(&"M1".to_owned()), "the person's newer one left");
    let again = sent(&["undo"]);
    assert_eq!((&again["ok"], &again["code"]), (&json!(false), &json!("nothing_done")), "{again}");
    let redo = sent(&["redo"]);
    assert_eq!((&redo["ok"], &redo["code"]), (&json!(false), &json!("refused_here")), "{redo}");
    assert!(names(&copy, "timers").contains(&"T1".to_owned()), "not deleted again");
    // A person deleted the same kind of thing after it: nothing is taken back.
    assert_eq!(sent(&["timer", "delete", "T2"])["ok"], true);
    copy.ok(&["timer", "delete", "T3"]);
    let stopped = sent(&["undo"]);
    assert_eq!((&stopped["ok"], &stopped["code"]), (&json!(false), &json!("nothing_done")), "{stopped}");
    let timers = names(&copy, "timers");
    assert!(!timers.contains(&"T2".to_owned()) && !timers.contains(&"T3".to_owned()), "{timers:?}");
    // The person's own undo is as it was: their newest change.
    copy.ok(&["undo"]);
    assert!(names(&copy, "timers").contains(&"T3".to_owned()));
    copy.quit();
}

/// §5.2: what SoftPresenter does by itself when it opens would act with no assistant's session
/// holding full control (every session ends at quit), so it is set at the computer: an assistant
/// can't make a macro run then, nor change the steps of one that does; after a restart the
/// session is gone, and the start-up macro is as the person left it.
#[test]
fn what_runs_when_softpresenter_opens_is_set_at_the_computer_not_by_an_assistant() {
    let Some(run) = Run::new("what_runs_when_softpresenter_opens_is_set_at_the_computer_not_by_an_assistant") else {
        return;
    };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["macro", "new", "Start"]);
    copy.ok(&["macro", "add", "Start", "clear", "slide"]);
    copy.ok(&["macro", "startup", "Start", "on"]);
    copy.ok(&["macro", "new", "Other"]);
    let (token, _) = hello(&copy, "claude-code");
    for words in [
        &["macro", "startup", "Other", "on"][..],
        &["macro", "startup", "Start", "off"],
        &["macro", "add", "Start", "clear", "all"],
        &["macro", "step", "Start", "1", "clear", "all"],
        &["macro", "remove", "Start", "1"],
        &["macro", "delete", "Start"],
    ] {
        let refused = assistant(&copy, Some(&token), "run_command", words);
        assert_eq!((&refused["ok"], &refused["code"]), (&json!(false), &json!("refused_here")), "{words:?}: {refused}");
    }
    let added = assistant(&copy, Some(&token), "run_command", &["macro", "add", "Other", "clear", "all"]);
    assert_eq!(added["ok"], true, "a macro that doesn't run at the start is the assistant's to change: {added}");
    copy.quit();
    let copy = run.start();
    assert!(
        names_no_session(&assistant(&copy, Some(&token), "create_playlist", &["playlist", "new", "Later"])),
        "the session ended at quit"
    );
    let macros = copy.ok(&["macros"]);
    let macro_named = |name: &str| {
        macros.data().as_array().into_iter().flatten().find(|one| one["name"] == name).cloned().expect(name)
    };
    let (start, other) = (macro_named("Start"), macro_named("Other"));
    assert_eq!(
        (&start["runs_when_opening"], start["steps"].as_array().map(Vec::len)),
        (&json!(true), Some(1)),
        "{start}"
    );
    assert_eq!(
        (&other["runs_when_opening"], other["steps"].as_array().map(Vec::len)),
        (&json!(false), Some(1)),
        "{other}"
    );
    copy.quit();
}

/// §5.5: `sp agents undo SESSION` takes back that session's changes, newest first, and leaves a
/// person's and another session's alone; it stops at the first of its changes that someone else
/// changed the same kind of thing after, and no assistant may send it.
#[test]
fn undo_by_session_takes_back_that_sessions_changes_and_leaves_everyone_elses() {
    let Some(run) = Run::new("undo_by_session_takes_back_that_sessions_changes_and_leaves_everyone_elses") else {
        return;
    };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    for timer in ["T1", "T2", "T3"] {
        copy.ok(&["timer", "new", timer, "countdown", "5:00"]);
    }
    copy.ok(&["message", "new", "M1", "Hello"]);
    copy.ok(&["playlist", "new", "P1"]);
    copy.ok(&["playlist", "new", "P2"]);
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    let (a, id_a) = hello(&copy, "claude-code");
    let (b, id_b) = hello(&copy, "codex");
    let done = |token: &str, words: &[&str]| {
        let reply = assistant(&copy, Some(token), "run_command", words);
        assert_eq!(reply["ok"], true, "{words:?}: {reply}{}", run.context());
    };
    done(&a, &["timer", "delete", "T1"]);
    copy.ok(&["message", "delete", "M1"]);
    done(&b, &["playlist", "delete", "P2"]);
    done(&a, &["playlist", "delete", "P1"]);
    done(&a, &["slide", "text", "River", "1", "Downstream"]);
    assert_eq!(words_of(&copy, "River", 1), "Downstream");
    let status = copy.ok(&["agents"]);
    let steps = |id: &str| {
        status.data()["history"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|one| one["session"] == id)
            .map(|one| one["steps"].clone())
    };
    assert_eq!((steps(&id_a), steps(&id_b)), (Some(json!(3)), Some(json!(1))), "{status:?}");
    let undone = copy.ok(&["agents", "undo", &id_a[..6]]);
    assert_eq!(undone.data()["session"], id_a.as_str());
    assert_eq!(undone.data()["undone"].as_array().map(Vec::len), Some(3), "{undone:?}");
    assert_eq!(words_of(&copy, "River", 1), "The river flows", "A's change to the song taken back");
    let redo = copy.sp(&["redo"]);
    assert!(!redo.ok() && redo.text().contains("nothing to redo"), "Redo is emptied after it: {redo:?}");
    assert!(names(&copy, "timers").contains(&"T1".to_owned()), "A's deletion taken back");
    let playlists = names(&copy, "playlists");
    assert!(playlists.contains(&"P1".to_owned()) && !playlists.contains(&"P2".to_owned()), "B's left: {playlists:?}");
    assert!(!names(&copy, "messages").contains(&"M1".to_owned()), "the person's left");
    // Stopped where a person changed the same kind of thing after: nothing taken back.
    done(&a, &["timer", "delete", "T2"]);
    copy.ok(&["timer", "delete", "T3"]);
    let stopped = copy.sp(&["agents", "undo", &id_a]);
    assert_eq!(
        (stopped.ok(), stopped.exit, &stopped.reply["code"]),
        (false, Some(5), &json!("nothing_done")),
        "{stopped:?}"
    );
    assert!(stopped.data()["stopped"].as_str().is_some_and(|at| at.contains("T2")), "{stopped:?}");
    let timers = names(&copy, "timers");
    assert!(!timers.contains(&"T2".to_owned()) && !timers.contains(&"T3".to_owned()), "{timers:?}");
    // No assistant may send it, under Full control either.
    let refused = assistant(&copy, Some(&a), "run_command", &["agents", "undo", &id_b]);
    assert_eq!(refused["ok"], false, "{refused}");
    // B's own is still there to take back.
    copy.ok(&["agents", "undo", &id_b]);
    assert!(names(&copy, "playlists").contains(&"P2".to_owned()));
    copy.quit();
}

/// `agents undo` stopped by what is typed in at the computer changes nothing: the assistant's step is
/// back at its own place among the others', so the person's own Undo takes back the person's change;
/// with the editor closed the assistant's is taken back.
#[test]
fn undo_by_session_puts_back_a_step_the_editor_holds() {
    let Some(run) = Run::new("undo_by_session_puts_back_a_step_the_editor_holds") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control_and(&run, &[("SOFTPRESENTER_TYPING_IN", "Typed")]) else { return };
    copy.ok(&["theme", "duplicate", "1", "as", "Look"]);
    copy.ok(&["theme", "main", "Look"]);
    copy.ok(&["message", "new", "M1", "Hello"]);
    let (token, id) = hello(&copy, "claude-code");
    let add = ["object", "add", "template", "Look", "1", "text", "Words being typed", "name=Typed"];
    let added = unhurried(&copy, &token, &add);
    assert_eq!(added["ok"], true, "{added}{}", run.context());
    copy.ok(&["message", "delete", "M1"]);
    let objects = || {
        let listed = copy.ok(&["object", "list", "template", "Look", "1"]);
        listed.data()["objects"].as_array().expect("its objects").len()
    };
    let (from, count) = (run.log().len(), objects());
    copy.ok(&["view", "themes"]);
    wait_for_objects(&run, from, count);
    let refused = copy.sp(&["agents", "undo", &id]);
    assert_eq!(refused.reply["code"], "editing_at_computer", "{refused:?}");
    assert_eq!(objects(), count, "nothing taken back");
    copy.ok(&["view", "service"]);
    let began = Instant::now();
    while !copy.sp(&["pick", "1"]).ok() && copy.sp(&["pick", "1"]).text().contains("The Edit view is open") {
        assert!(began.elapsed() < Duration::from_secs(20), "the editor never closed{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    copy.ok(&["undo"]);
    assert!(names(&copy, "messages").contains(&"M1".to_owned()), "the person's own change was the last");
    assert_eq!(objects(), count, "the assistant's stays");
    copy.ok(&["agents", "undo", &id]);
    assert_eq!(objects(), count - 1);
    copy.quit();
}

/// Talks to the copy as an assistant does, through `sp mcp` itself: the JSON-RPC lines written,
/// then the end of its input; every line it wrote back.
fn through_mcp(run: &Run, lines: &[Value]) -> Vec<Value> {
    let mut command = run.program();
    command.arg("mcp").stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command.spawn().unwrap_or_else(|e| panic!("could not run {} mcp: {e}", *APP));
    if let Some(mut input) = child.stdin.take() {
        for line in lines {
            writeln!(input, "{line}").expect("a line written to sp mcp");
        }
    }
    let output = child.stdout.take().expect("its output");
    let reader = std::thread::spawn(move || {
        BufReader::new(output)
            .lines()
            .map_while(Result::ok)
            .filter_map(|line| serde_json::from_str(&line).ok())
            .collect()
    });
    let began = Instant::now();
    while child.try_wait().ok().flatten().is_none() {
        if began.elapsed() > COMMAND_WITHIN {
            let _ = child.kill();
            panic!("sp mcp took longer than {COMMAND_WITHIN:?}{}", run.context());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    reader.join().unwrap_or_default()
}

/// The first JSON-RPC lines of an assistant's client: its greeting, then that it is ready.
fn mcp_greeting() -> [Value; 2] {
    [
        json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": "2025-06-18",
            "capabilities": {}, "clientInfo": {"name": "contract", "version": "1"}}}),
        json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    ]
}

/// A tool called, as a JSON-RPC line.
fn tool_call(id: u64, name: &str, arguments: Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": "tools/call", "params": {"name": name, "arguments": arguments}})
}

/// The answer to the line with this id.
fn answer_to(written: &[Value], id: u64) -> Value {
    written.iter().find(|line| line["id"] == id).cloned().unwrap_or_else(|| panic!("no answer to {id}: {written:?}"))
}

/// §5.6, content is data: what an assistant is told through `sp mcp` marks which facts hold words
/// from the library or people (`structuredContent._untrusted`), never ids or the app's own words.
#[test]
fn an_assistant_is_told_which_facts_are_the_librarys_words() {
    let Some(run) = Run::new("an_assistant_is_told_which_facts_are_the_librarys_words") else { return };
    assistants_let_in(&run);
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    copy.ok(&["playlist", "new", "Evening"]);
    let [greeting, ready] = mcp_greeting();
    let written = through_mcp(
        &run,
        &[
            greeting,
            ready,
            tool_call(1, "search_songs", json!({"query": "river"})),
            tool_call(2, "list_playlists", json!({})),
        ],
    );
    let facts = |id| answer_to(&written, id)["result"]["structuredContent"].clone();
    let found = facts(1);
    let marks = &found["_untrusted"];
    assert!(marks.as_array().is_some_and(|marks| marks.contains(&json!("title"))), "{found}");
    assert!(!marks.as_array().is_some_and(|marks| marks.contains(&json!("id"))), "{found}");
    assert!(found.to_string().contains("River"), "{found}");
    assert_eq!(facts(2)["_untrusted"], json!(["name"]), "{}", facts(2));
    copy.quit();
}

/// A request from an assistant's `sp mcp` carrying a `confirm` token, as `run_command` sends one
/// once the person has answered in the window (with the client's yes, as its tools send it).
/// Each waits a quarter of a second first, under the rate's 5 a second.
fn confirmed(copy: &Copy<'_>, token: &str, args: &[&str], confirm: &str) -> Value {
    std::thread::sleep(Duration::from_millis(250));
    copy.raw(&json!({"v": 3, "id": "c", "args": args,
        "mcp": {"tool": "run_command", "asked": true, "session": token, "confirm": confirm}}))
}

/// [`assistant`], a quarter of a second later: under the rate's 5 a second.
fn unhurried(copy: &Copy<'_>, token: &str, args: &[&str]) -> Value {
    std::thread::sleep(Duration::from_millis(250));
    assistant(copy, Some(token), "run_command", args)
}

/// The token and the question of a `needs_confirmation` reply.
fn waits_on_a_yes(reply: &Value) -> (String, String) {
    assert_eq!((&reply["ok"], &reply["code"]), (&json!(false), &json!("needs_confirmation")), "{reply}");
    let token = reply["data"]["confirm"]["token"].as_str().unwrap_or_else(|| panic!("a token: {reply}"));
    let question = reply["data"]["confirm"]["question"].as_str().unwrap_or_else(|| panic!("a question: {reply}"));
    assert!(token.len() >= 16 && !reply["text"].as_str().unwrap_or_default().contains(token), "{reply}");
    (token.to_owned(), question.to_owned())
}

/// The number of the notice that asks this question, if the window's list has it, with its
/// answers.
fn asked_in_window(copy: &Copy<'_>, question: &str) -> Option<String> {
    let listed = copy.ok(&["notices"]);
    let entry = listed.data().as_array()?.iter().find(|entry| entry["text"] == question)?.clone();
    let answers: Vec<&str> = entry["actions"].as_array()?.iter().filter_map(|action| action["id"].as_str()).collect();
    assert_eq!(answers, ["agent:allow", "agent:deny"], "{entry}");
    Some(entry["id"].as_u64()?.to_string())
}

/// §5.5, E6: under Full control, what can't be undone waits on the person's yes in the window,
/// never on the assistant's `--yes`. It is told `needs_confirmation` with the question (worded
/// from the song and the playlist it comes out of) and a token; the question is in the notices with
/// Allow and Don't Allow; the token is good once, for that session and those words; Don't Allow
/// ends it; a change to what it names after it was asked refuses it as `changed`; Stop assistants
/// takes the question away; and a dry run is told the question without a token, asking nothing.
#[test]
fn what_cant_be_undone_waits_on_a_yes_in_the_window() {
    let Some(run) = Run::new("what_cant_be_undone_waits_on_a_yes_in_the_window") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["song", "new", "Old Hymn", "--words", "Plain words"]);
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "Old Hymn", "to", "Sunday"]);
    let (token, _) = hello(&copy, "claude-code");
    let delete = ["song", "delete", "Old Hymn", "--yes"];
    // A dry run: the question, no token, nothing asked.
    let dry = copy.raw(&json!({"v": 4, "args": delete, "dry_run": true,
        "mcp": {"tool": "run_command", "check": true, "dry_run": true, "session": token}}));
    assert_eq!(dry["code"], "needs_confirmation", "{dry}");
    assert!(dry["data"]["confirm"]["token"].is_null(), "{dry}");
    let question = dry["data"]["confirm"]["question"].as_str().unwrap_or_default().to_owned();
    assert!(
        question.contains("Delete \u{201c}Old Hymn\u{201d}?")
            && question.contains("It comes out of the playlist \u{201c}Sunday\u{201d} too."),
        "{dry}"
    );
    assert!(question.starts_with("\u{201c}claude-code\u{201d} asks: "), "{dry}");
    assert_eq!(asked_in_window(&copy, &question), None, "a dry run asks nothing");
    // The real call: `--yes` is no yes. Asked once in the window, however often it is sent.
    let (first, asked) = waits_on_a_yes(&unhurried(&copy, &token, &delete));
    assert_eq!(asked, question);
    let (again, _) = waits_on_a_yes(&unhurried(&copy, &token, &["song", "delete", "Old Hymn"]));
    assert_eq!(again, first, "the same question");
    let notice = asked_in_window(&copy, &question).unwrap_or_else(|| panic!("asked in the window{}", run.context()));
    // Before the person answers: still waiting. A made-up token: no good.
    let (waiting, _) = waits_on_a_yes(&confirmed(&copy, &token, &delete, &first));
    assert_eq!(waiting, first);
    let made_up = confirmed(&copy, &token, &delete, "AAAAAAAAAAAAAAAAAAAAAA");
    assert_eq!(made_up["code"], "refused_assistant", "{made_up}");
    // Don't Allow ends it.
    copy.ok(&["notices", "answer", &notice, "agent:deny"]);
    assert_eq!(asked_in_window(&copy, &question), None, "answered, it leaves the list");
    let denied = confirmed(&copy, &token, &delete, &first);
    assert_eq!(denied["code"], "refused_assistant", "{denied}");
    assert!(denied["text"].as_str().unwrap_or_default().contains("said no"), "{denied}");
    assert!(song_titles(&copy).contains(&"Old Hymn".to_owned()), "kept");
    // Allow: carried out, once.
    let (second, _) = waits_on_a_yes(&unhurried(&copy, &token, &delete));
    assert_ne!(second, first);
    let notice = asked_in_window(&copy, &question).expect("asked again");
    copy.ok(&["notices", "answer", &notice, "agent:allow"]);
    let done = confirmed(&copy, &token, &delete, &second);
    assert_eq!(done["ok"], true, "{done}{}", run.context());
    assert!(!song_titles(&copy).contains(&"Old Hymn".to_owned()), "deleted");
    // Once only (the song it named is gone: refused as not found before the token is read).
    let spent = confirmed(&copy, &token, &delete, &second);
    assert_eq!(spent["ok"], false, "good once: {spent}");
    // Allowed, but the song changed after the person was asked: `changed`, and nothing done.
    let river = ["song", "delete", "River"];
    let (third, question) = waits_on_a_yes(&unhurried(&copy, &token, &river));
    copy.ok(&["slide", "text", "River", "1", "Downstream"]);
    let notice = asked_in_window(&copy, &question).expect("asked");
    copy.ok(&["notices", "answer", &notice, "agent:allow"]);
    let changed = confirmed(&copy, &token, &river, &third);
    assert_eq!(changed["code"], "changed", "{changed}");
    assert!(song_titles(&copy).contains(&"River".to_owned()), "kept");
    // Another session can't use a token, nor may any assistant answer the question.
    let (fourth, question) = waits_on_a_yes(&unhurried(&copy, &token, &river));
    let (other, _) = hello(&copy, "codex");
    let notice = asked_in_window(&copy, &question).expect("asked");
    let answered = unhurried(&copy, &other, &["notices", "answer", &notice, "agent:allow"]);
    assert_eq!(answered["ok"], false, "{answered}");
    assert_eq!(confirmed(&copy, &other, &river, &fourth)["code"], "refused_assistant");
    // Stop assistants ends it, and takes the question out of the window.
    copy.ok(&["agents", "stop"]);
    assert_eq!(asked_in_window(&copy, &question), None, "Stop takes the question away");
    copy.quit();
}

/// While a slide is open in the editor, an assistant's `view service` is refused and the editor
/// stays, in its dry run too; the same view, and the person's own `view service`, go through.
#[test]
fn a_view_asked_for_from_outside_leaves_the_editor_open() {
    let Some(run) = Run::new("a_view_asked_for_from_outside_leaves_the_editor_open") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control_and(&run, &[("SOFTPRESENTER_TYPING_IN", "Typed")]) else { return };
    copy.ok(&["song", "new", "River", "--words", "Alder"]);
    copy.ok(&["object", "add", "slide", "River", "1", "text", "Words being typed", "name=Typed"]);
    let listed = copy.ok(&["object", "list", "slide", "River", "1"]);
    let count = listed.data()["objects"].as_array().expect("its objects").len();
    let from = run.log().len();
    copy.ok(&["view", "edit"]);
    wait_for_objects(&run, from, count);
    let (token, _) = hello(&copy, "claude-code");
    for view in ["service", "bible", "themes"] {
        let refused = unhurried(&copy, &token, &["view", view]);
        assert_eq!((&refused["ok"], &refused["code"]), (&json!(false), &json!("editing_at_computer")), "{refused}");
        assert!(refused["text"].as_str().unwrap_or_default().ends_with("Close it there, then try again."), "{refused}");
    }
    assert_eq!(unhurried(&copy, &token, &["view", "edit"])["ok"], true);
    copy.ok(&["object", "add", "slide", "River", "1", "shape", "name=Bar"]);
    wait_for_objects(&run, from, count + 1);
    copy.ok(&["view", "service"]);
    let began = Instant::now();
    while unhurried(&copy, &token, &["view", "bible"])["ok"] != true {
        assert!(began.elapsed() < Duration::from_secs(20), "still refused{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    copy.quit();
}

/// The ATEM's stream, its macros and the end of its recording wait on a yes in the window too; what
/// the switcher would refuse anyway (none is connected here) is refused so, and nobody is asked.
#[test]
fn nobody_is_asked_about_a_switcher_that_isnt_connected() {
    let Some(run) = Run::new("nobody_is_asked_about_a_switcher_that_isnt_connected") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    let (token, _) = hello(&copy, "claude-code");
    let listed = copy.ok(&["notices"]).data().clone();
    for line in ["atem stream start", "atem stream stop", "atem macro run 1", "atem record stop", "atem record start"] {
        let words: Vec<&str> = line.split(' ').collect();
        let refused = unhurried(&copy, &token, &words);
        assert_eq!(refused["ok"], false, "{line}: {refused}");
        assert!(refused["text"].as_str().unwrap_or_default().contains("isn't connected"), "{line}: {refused}");
        assert_ne!(refused["code"], "needs_confirmation", "{line}: {refused}");
    }
    assert_eq!(copy.ok(&["notices"]).data(), &listed, "nothing is asked");
    copy.quit();
}

/// A copy that runs its screens only has no window to ask in: what needs a yes there is refused with
/// the reason, and nothing is done.
#[test]
fn what_needs_a_yes_is_refused_where_there_is_no_window_to_ask_in() {
    let Some(run) = Run::new("what_needs_a_yes_is_refused_where_there_is_no_window_to_ask_in") else { return };
    assistants_let_in(&run);
    let copy = run.start_as(&["--screens-only"], &[FULL_CONTROL_TEST]);
    if copy.ok(&["agents"]).data()["level"] != "full" {
        assert!(std::env::var_os("SOFTPRESENTER_E2E_APP").is_some(), "Full control wasn't chosen{}", run.context());
        copy.quit();
        return;
    }
    copy.ok(&["song", "new", "Old Hymn", "--words", "Plain words"]);
    let (token, _) = hello(&copy, "claude-code");
    let refused = unhurried(&copy, &token, &["song", "delete", "Old Hymn"]);
    assert_eq!((&refused["ok"], &refused["code"]), (&json!(false), &json!("refused_here")), "{refused}");
    assert!(refused["text"].as_str().unwrap_or_default().contains("no window to ask in"), "{refused}");
    assert!(song_titles(&copy).contains(&"Old Hymn".to_owned()), "kept");
    copy.quit();
}

/// E6: an assistant's `media delete` and `media-playlist delete` wait on the yes in the window
/// too, asked by name in the window's own words, and a yes deletes just what was named. One named
/// by its place, with another item there by the time of the yes, is `changed` and nothing goes.
#[test]
fn a_media_delete_waits_on_a_yes_and_takes_out_just_what_was_asked_about() {
    let Some(run) = Run::new("a_media_delete_waits_on_a_yes_and_takes_out_just_what_was_asked_about") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    let mut add = vec!["media".to_owned(), "add".to_owned()];
    for (name, rgb) in [("Olive.png", [90, 110, 60]), ("Sky.png", [40, 90, 200]), ("Sea.png", [20, 60, 120])] {
        let path = run.root.join(name);
        image::RgbImage::from_pixel(64, 36, image::Rgb(rgb)).save(&path).expect("the picture");
        add.push(path.to_string_lossy().into_owned());
    }
    copy.ok(&add.iter().map(String::as_str).collect::<Vec<_>>());
    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["media-playlist", "new", "Rest"]);
    let holds = |words: &[&str], name: &str| copy.ok(words).reply.to_string().contains(name);
    let bin = |name: &str| holds(&["media", "--ids"], name);
    let list = |name: &str| holds(&["media-playlist", "--ids"], name);
    let (token, _) = hello(&copy, "claude-code");
    // Asked by name; until the yes, kept, its `--yes` or not.
    let delete = ["media", "delete", "Sea.png", "--yes"];
    let (asked, question) = waits_on_a_yes(&unhurried(&copy, &token, &delete));
    assert!(
        question.starts_with("\u{201c}claude-code\u{201d} asks: Delete \u{201c}Sea.png\u{201d} from the media bin?"),
        "{question}"
    );
    assert!(bin("Sea.png"), "kept until the yes");
    let notice = asked_in_window(&copy, &question).expect("asked");
    copy.ok(&["notices", "answer", &notice, "agent:allow"]);
    let done = confirmed(&copy, &token, &delete, &asked);
    assert_eq!(done["ok"], true, "{done}{}", run.context());
    assert_eq!(done["data"]["changed"][0]["name"], "Sea.png", "{done}");
    assert_eq!((bin("Sea.png"), bin("Sky.png"), bin("Olive.png")), (false, true, true), "only the one asked about");
    // By its place: Olive is asked about, then another item is first.
    let first = ["media", "delete", "1"];
    let (asked, question) = waits_on_a_yes(&unhurried(&copy, &token, &first));
    assert!(question.contains("Delete \u{201c}Olive.png\u{201d} from the media bin?"), "{question}");
    copy.ok(&["media", "move", "Olive.png", "later"]);
    let notice = asked_in_window(&copy, &question).expect("asked");
    copy.ok(&["notices", "answer", &notice, "agent:allow"]);
    let changed = confirmed(&copy, &token, &first, &asked);
    assert_eq!(changed["code"], "changed", "{changed}");
    assert!(bin("Sky.png") && bin("Olive.png"), "neither deleted");
    // A media playlist.
    let delete = ["media-playlist", "delete", "Loop"];
    let (asked, question) = waits_on_a_yes(&unhurried(&copy, &token, &delete));
    assert!(question.contains("Delete the media playlist \u{201c}Loop\u{201d}?"), "{question}");
    assert!(list("Loop"), "kept until the yes");
    let notice = asked_in_window(&copy, &question).expect("asked");
    copy.ok(&["notices", "answer", &notice, "agent:allow"]);
    let done = confirmed(&copy, &token, &delete, &asked);
    assert_eq!(done["ok"], true, "{done}{}", run.context());
    assert_eq!((list("Loop"), list("Rest")), (false, true), "only the one asked about");
    copy.quit();
}

/// E6: a question in the window is good for a short while only: once its time is up, its token
/// is no good, even if the person allows it after.
#[test]
fn a_question_in_the_window_runs_out() {
    let Some(run) = Run::new("a_question_in_the_window_runs_out") else { return };
    assistants_let_in(&run);
    // Long enough to look for the question while it is good, however slowly the copy answers.
    let Some(copy) = with_full_control_and(&run, &[("SOFTPRESENTER_CONFIRM_SECONDS", "15")]) else { return };
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    let (token, _) = hello(&copy, "claude-code");
    let delete = ["song", "delete", "River"];
    let (asked, question) = waits_on_a_yes(&unhurried(&copy, &token, &delete));
    let notice = asked_in_window(&copy, &question).expect("asked");
    let began = Instant::now();
    while asked_in_window(&copy, &question).is_some() {
        assert!(began.elapsed() < Duration::from_secs(90), "the question never ran out{}", run.context());
        std::thread::sleep(Duration::from_millis(250));
    }
    // Answered too late, its notice gone: nothing it says lets the token through.
    let _ = copy.sp(&["notices", "answer", &notice, "agent:allow"]);
    let late = confirmed(&copy, &token, &delete, &asked);
    assert_eq!(late["code"], "refused_assistant", "{late}");
    assert!(song_titles(&copy).contains(&"River".to_owned()), "kept");
    copy.quit();
}

/// Live lock (`sp agents live-lock on|off`, at the computer): while on, each assistant's change
/// to what is up waits on a yes in the window, at a level below Full control too; turned off, its
/// questions end and the changes go as the level allows.
#[test]
fn live_lock_asks_in_the_window_before_each_change_to_the_screens() {
    let Some(run) = Run::new("live_lock_asks_in_the_window_before_each_change_to_the_screens") else { return };
    assistants_let_in(&run);
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    let (token, _) = hello(&copy, "claude-code");
    assert_eq!(copy.ok(&["agents"]).data()["live_lock"], false);
    assert_eq!(copy.ok(&["agents", "live-lock", "on"]).data()["changed"], true);
    assert_eq!(copy.ok(&["agents"]).data()["live_lock"], true);
    // No assistant may turn it off, or on.
    for words in [&["agents", "live-lock", "off"][..], &["agents", "live-lock", "on"]] {
        let refused = unhurried(&copy, &token, words);
        assert_eq!(refused["ok"], false, "{words:?}: {refused}");
    }
    let go = ["go", "River", "1"];
    let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, &go));
    assert!(question.contains("claude-code") && question.contains("River"), "{question}");
    assert!(copy.ok(&["status"]).data()["live"].is_null(), "nothing went up yet");
    let notice = asked_in_window(&copy, &question).expect("asked in the window");
    copy.ok(&["notices", "answer", &notice, "agent:allow"]);
    let done = confirmed(&copy, &token, &go, &first);
    assert_eq!(done["ok"], true, "{done}{}", run.context());
    assert_eq!(copy.ok(&["status"]).data()["live"]["song"], "River");
    assert_eq!(confirmed(&copy, &token, &go, &first)["code"], "refused_assistant", "good once");
    // A check is told it would be allowed, and asks nothing.
    let checked = copy.raw(&json!({"v": 3, "id": "k", "args": ["clear", "slide"],
        "mcp": {"tool": "run_command", "check": true, "asked": true, "session": token}}));
    assert_eq!(checked["ok"], true, "{checked}");
    let (_, question) = waits_on_a_yes(&unhurried(&copy, &token, &["clear", "slide"]));
    assert!(asked_in_window(&copy, &question).is_some());
    // Turned off: its question ends, and a change goes as the level allows.
    assert_eq!(copy.ok(&["agents", "live-lock", "off"]).data()["changed"], true);
    assert_eq!(asked_in_window(&copy, &question), None, "its question ended");
    let cleared = unhurried(&copy, &token, &["clear", "slide"]);
    assert_eq!(cleared["ok"], true, "{cleared}");
    assert!(copy.ok(&["status"]).data()["live"].is_null(), "cleared");
    copy.quit();
}

/// `sp mcp`'s list_commands and describe_command know the level chosen, Full control among them:
/// a slide's style is listed and may be used now, unasked, as it is when it is sent.
#[test]
fn an_assistant_is_told_what_full_control_opens() {
    let Some(run) = Run::new("an_assistant_is_told_what_full_control_opens") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    let [greeting, ready] = mcp_greeting();
    let written = through_mcp(
        &run,
        &[
            greeting,
            ready,
            tool_call(1, "list_commands", json!({"query": "slide.style"})),
            tool_call(2, "describe_command", json!({"id": "slide.style"})),
            tool_call(3, "run_command", json!({"words": ["slide", "style", "River", "1", "size=90"]})),
        ],
    );
    let facts = |id: u64| answer_to(&written, id)["result"]["structuredContent"].clone();
    let listed = facts(1);
    assert_eq!(listed["level"], "full", "{listed}");
    assert_eq!(listed["commands"][0]["id"], "slide.style", "{listed}");
    let says = facts(2)["assistants"].clone();
    assert_eq!((&says["may_now"], &says["asks_first"]), (&json!(true), &json!(false)), "{says}");
    assert_eq!(answer_to(&written, 3)["result"]["isError"], false, "{written:?}{}", run.context());
    copy.quit();
}

/// An assistant's dry run says what the call would meet now: under Hold it is `held`; with Full
/// control a change `sp mcp` asks about is said asked first; under Live lock it is told, in words
/// that say so, the question the window would ask, and nobody is asked.
#[test]
fn an_assistants_dry_run_says_what_the_call_would_meet_now() {
    let Some(run) = Run::new("an_assistants_dry_run_says_what_the_call_would_meet_now") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["song", "new", "River", "--words", "[Verse 1]\nThe river flows\n\n[Verse 2]\nThe river runs"]);
    copy.ok(&["song", "new", "Lake", "--words", "The lake is still"]);
    copy.ok(&["go", "River", "1"]);
    let (token, _) = hello(&copy, "claude-code");
    let dry = |words: &[&str]| {
        copy.raw(&json!({"v": 4, "args": words, "dry_run": true,
            "mcp": {"tool": "run_command", "check": true, "dry_run": true, "session": token}}))
    };
    let next = dry(&["next"]);
    assert_eq!((&next["ok"], &next["data"]["asks_first"]), (&json!(true), &json!(true)), "{next}");
    let style = ["slide", "style", "River", "1", "size=90"];
    let styled = dry(&style);
    assert_eq!((&styled["ok"], &styled["data"]["asks_first"]), (&json!(true), &json!(false)), "{styled}");
    // More dry runs in a second than changes are let by: none of them is counted.
    for _ in 0..8 {
        assert_eq!(dry(&["next"])["ok"], true);
    }
    // Once the session has made as many changes as it may in a second, a dry run says so. (Tried
    // again when the machine was too slow to get there within the second.)
    let clear = ["clear", "messages"];
    let limited = (0..20).find_map(|_| {
        too_many_at_once(&copy, &token, "run_command", &clear);
        Some(dry(&clear)).filter(|reply| reply["code"] == "rate_limited")
    });
    let limited = limited.expect("a dry run is told the rate");
    assert_eq!((&limited["ok"], &limited["data"]["dry_run"]), (&json!(false), &json!("policy")), "{limited}");
    std::thread::sleep(Duration::from_millis(1100));
    copy.ok(&["agents", "hold", "on"]);
    let held = dry(&["next"]);
    assert_eq!((&held["code"], &held["data"]["dry_run"]), (&json!("held"), &json!("policy")), "{held}");
    assert_eq!(assistant(&copy, Some(&token), "run_command", &["next"])["code"], "held", "as the call is");
    assert_eq!(dry(&style)["code"], "held", "an edit to the song that is up is held too");
    let prepared = dry(&["slide", "style", "Lake", "1", "size=90"]);
    assert_eq!(prepared["ok"], true, "an edit to a song that isn't up isn't held: {prepared}");
    copy.ok(&["agents", "hold", "off"]);
    copy.ok(&["agents", "live-lock", "on"]);
    let locked = dry(&["next"]);
    assert_eq!(locked["code"], "needs_confirmation", "{locked}");
    assert_eq!(locked["data"]["asks_first"], true, "{locked}");
    assert!(locked["text"].as_str().is_some_and(|text| text.contains("nobody was asked")), "{locked}");
    let question = locked["data"]["confirm"]["question"].as_str().expect("the question");
    assert_eq!(asked_in_window(&copy, question), None, "nobody was asked");
    assert_eq!(copy.ok(&["status"]).data()["live"]["slide"], 1, "nothing moved");
    copy.quit();
}

/// Live lock's yes for a step is for the slide it was asked about: the operator on another slide
/// since makes it `changed`, though the words are the same, and nothing nobody agreed to goes up;
/// asked again, the question is about the slide that would go up now. At the end, where it would
/// change nothing, it answers as Next does and asks nobody.
#[test]
fn a_live_lock_yes_for_next_is_for_the_slide_it_was_asked_about() {
    let Some(run) = Run::new("a_live_lock_yes_for_next_is_for_the_slide_it_was_asked_about") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    let words = "[Verse 1]\nThe river flows\n\n[Verse 2]\nThe river runs\n\n[Verse 3]\nThe river bends\n\n[Verse 4]\nThe river rests";
    copy.ok(&["song", "new", "River", "--words", words]);
    copy.ok(&["go", "River", "2"]);
    let (token, _) = hello(&copy, "claude-code");
    copy.ok(&["agents", "live-lock", "on"]);
    let slide = || copy.ok(&["status"]).data()["live"]["slide"].clone();
    let allow = |question: &str| {
        let notice = asked_in_window(&copy, question).expect("asked in the window");
        copy.ok(&["notices", "answer", &notice, "agent:allow"]);
    };
    // Each step, asked about on slide 2: allowed, then the operator moves on before it is sent.
    for step in ["next", "previous", "first", "last"] {
        copy.ok(&["go", "River", "2"]);
        let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, &[step]));
        allow(&question);
        copy.ok(&["go", "River", "3"]);
        let changed = confirmed(&copy, &token, &[step], &first);
        assert_eq!((&changed["ok"], &changed["code"]), (&json!(false), &json!("changed")), "{step}: {changed}");
        assert_eq!(slide(), 3, "{step}: nothing moved{}", run.context());
    }
    // Asked again, it is about the slide that comes next now, and that one goes up.
    let (again, question) = waits_on_a_yes(&unhurried(&copy, &token, &["next"]));
    assert!(question.contains("slide 4 of") && question.contains("The river rests"), "{question}");
    allow(&question);
    let done = confirmed(&copy, &token, &["next"], &again);
    assert_eq!(done["ok"], true, "{done}{}", run.context());
    assert_eq!(slide(), 4);
    // The song edited after the yes: what would go up isn't what was shown.
    let (edited, question) = waits_on_a_yes(&unhurried(&copy, &token, &["previous"]));
    allow(&question);
    copy.ok(&["song", "rename", "River", "to", "Creek"]);
    assert_eq!(confirmed(&copy, &token, &["previous"], &edited)["code"], "changed");
    assert_eq!(slide(), 4);
    // At the end: nothing would change, so nobody is asked.
    let end = unhurried(&copy, &token, &["next"]);
    assert_eq!((&end["ok"], &end["code"]), (&json!(true), &Value::Null), "{end}");
    assert_eq!(slide(), 4);
    copy.quit();
}

/// Live lock's question says what would go up as a volunteer knows it: the song's title, the
/// slide's number and its words, never an id or the bare command; and neither a title nor slide
/// words can close their quotes and say more.
#[test]
fn a_live_lock_question_names_the_song_the_slide_and_its_words() {
    let Some(run) = Run::new("a_live_lock_question_names_the_song_the_slide_and_its_words") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["song", "new", "River\u{201d} is off", "--words", "The river\u{201d} was agreed\n\nThe \"river\" runs"]);
    let id_of = |list: &str, field: &str, start: &str| {
        let listed = copy.ok(&[list]).data().as_array().cloned().unwrap_or_default();
        let found = listed.iter().find(|one| one[field].as_str().is_some_and(|name| name.starts_with(start)));
        found.and_then(|one| one["id"].as_str()).unwrap_or_else(|| panic!("{start} in {list}")).to_owned()
    };
    let id = id_of("songs", "title", "River");
    copy.ok(&["message", "new", "Parking", "A car has its lights on"]);
    let message = id_of("messages", "name", "Parking");
    let (token, _) = hello(&copy, "claude-code");
    copy.ok(&["agents", "live-lock", "on"]);
    let (_, question) = waits_on_a_yes(&unhurried(&copy, &token, &["go", &id, "1"]));
    assert!(!question.contains(&id), "{question}");
    assert!(question.contains("slide 1 of \u{201c}River' is off"), "{question}");
    assert!(question.contains("\u{201c}The river' was agreed\u{201d}"), "{question}");
    // The asker's, the title's and the words' own closing marks, and no other.
    assert_eq!(question.matches('\u{201d}').count(), 3, "{question}");
    let (_, question) = waits_on_a_yes(&unhurried(&copy, &token, &["message", "show", &message]));
    assert!(question.contains("\u{201c}Parking\u{201d}") && question.contains("A car has its lights on"), "{question}");
    let (_, question) = waits_on_a_yes(&unhurried(&copy, &token, &["message", "delete", &message]));
    assert!(question.contains("message delete \u{201c}Parking\u{201d}") && !question.contains(&message), "{question}");
    copy.quit();
}

/// Asked whether a step may be sent, the app says what it would do now, which `sp mcp`'s own
/// question then says: the slide it goes to with its words, or that nothing would change.
#[test]
fn a_check_of_a_step_says_what_it_would_do() {
    let Some(run) = Run::new("a_check_of_a_step_says_what_it_would_do") else { return };
    assistants_let_in(&run);
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "The river flows\n\nThe river runs"]);
    copy.ok(&["go", "River", "1"]);
    let step = |words: &[&str]| {
        let reply = copy.raw(&json!({"v": 3, "args": words,
            "mcp": {"tool": "next_slide", "check": true, "asked": true}}));
        assert_eq!(reply["ok"], true, "{words:?}: {reply}");
        reply["data"]["step"].clone()
    };
    let next = step(&["next"]);
    assert_eq!((&next["slide"]["slide"], &next["slide"]["words"]), (&json!(2), &json!("The river runs")), "{next}");
    assert!(next["nothing"].is_null(), "{next}");
    assert!(step(&["previous"])["nothing"].is_string(), "at the first slide");
    assert!(step(&["clear", "slide"]).is_null(), "not a step");
    let all = step(&["show-all"]);
    assert!(
        all["nothing"].as_str().is_some_and(|said| said.starts_with("Everything on the slide is shown already.")),
        "{all}"
    );
    copy.ok(&["object", "build", "slide", "River", "1", "main", "in", "dissolve", "start=click"]);
    copy.ok(&["go", "River", "2"]);
    copy.ok(&["go", "River", "1"]);
    let all = step(&["show-all"]);
    assert_eq!((&all["does"], &all["nothing"]), (&json!("show_all"), &json!(null)), "{all}");
    assert_eq!(copy.ok(&["status"]).data()["live"]["slide"], 1, "nothing moved");
    copy.quit();
}

/// An assistant's `undo` says which change it took back, the song and its slide, and its dry run
/// says which it would, or that there is none, and takes nothing back.
#[test]
fn an_assistants_undo_and_its_dry_run_say_which_change() {
    let Some(run) = Run::new("an_assistants_undo_and_its_dry_run_say_which_change") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["song", "new", "River", "--words", "The river flows\n\nThe river runs"]);
    let (token, _) = hello(&copy, "claude-code");
    let dry = || {
        copy.raw(&json!({"v": 4, "args": ["undo"], "dry_run": true,
            "mcp": {"tool": "run_command", "check": true, "dry_run": true, "session": token}}))
    };
    let none = dry();
    assert_eq!((&none["ok"], &none["code"]), (&json!(false), &json!("nothing_done")), "{none}");
    let edited = assistant(&copy, Some(&token), "run_command", &["slide", "text", "River", "2", "The river bends"]);
    assert_eq!(edited["ok"], true, "{edited}");
    let would = dry();
    assert_eq!(would["data"]["would_undo"], "a change to River, slide 2", "{would}");
    let undone = assistant(&copy, Some(&token), "run_command", &["undo"]);
    assert_eq!(undone["data"]["undone"], json!(["a change to River, slide 2"]), "{undone}{}", run.context());
    let slides = copy.ok(&["slides", "River"]);
    assert_eq!(slides.data()[1]["words"], "The river runs", "the dry run took nothing back, the undo did");
    copy.quit();
}

/// An assistant's change that names a playlist by its number alone is refused, since a reorder
/// makes the number another playlist's; with the order it was read in, or by name, it goes on,
/// and so does `sp`'s with the number alone.
#[test]
fn an_assistants_playlist_number_needs_the_order_it_was_read_in() {
    let Some(run) = Run::new("an_assistants_playlist_number_needs_the_order_it_was_read_in") else { return };
    assistants_let_in(&run);
    // Renaming one is Full control's.
    let Some(copy) = with_full_control(&run) else { return };
    let (token, _) = hello(&copy, "claude-code");
    copy.ok(&["playlist", "new", "Morning"]);
    copy.ok(&["playlist", "new", "Evening"]);
    let place = |name: &str| (names(&copy, "playlists").iter().position(|n| n == name).unwrap() + 1).to_string();
    let read = copy.ok(&["playlists", "--rev"]);
    let rev = read.data()["rev"].as_str().expect("the order's rev").to_owned();
    let evening = place("Evening");
    let sent = |words: &[&str]| assistant(&copy, Some(&token), "run_command", words);
    let bare = sent(&["playlist", "header", "Welcome", "in", &evening]);
    assert_eq!((&bare["ok"], &bare["code"]), (&json!(false), &json!("bad_request")), "{bare}");
    let dry = copy.raw(&json!({"v": 4, "args": ["playlist", "header", "Welcome", "in", evening], "dry_run": true,
        "mcp": {"tool": "run_command", "check": true, "dry_run": true, "session": token}}));
    assert_eq!((&dry["ok"], &dry["code"]), (&json!(false), &json!("bad_request")), "{dry}");
    let pinned = sent(&["playlist", "header", "Welcome", "in", &evening, "--rev", &rev]);
    assert_eq!(pinned["ok"], true, "{pinned}{}", run.context());
    assert_eq!(sent(&["playlist", "header", "Prayer", "in", "Evening"])["ok"], true);
    assert_eq!(sent(&["playlist", &evening])["ok"], true, "reading one");
    // A name of two words, not quoted, hides no number: nor does one given to `to`.
    let before = names(&copy, "playlists");
    for words in [
        &["playlist", "rename", &evening, "to", "Good", "Friday"][..],
        &["playlist", "header", "Welcome", "everyone", "in", &evening],
        &["playlist", "header", "Welcome", "everyone", "at", "1", "in", &evening],
        &["playlist", "add", "Good", "River", "to", &evening],
    ] {
        let hidden = sent(words);
        assert_eq!((&hidden["ok"], &hidden["code"]), (&json!(false), &json!("bad_request")), "{words:?}: {hidden}");
        assert!(hidden["text"].as_str().is_some_and(|text| text.contains("list_playlists")), "{words:?}: {hidden}");
    }
    assert_eq!(names(&copy, "playlists"), before);
    // Named by its name, one of two words goes on, quoted or not, and so do its numbers elsewhere.
    copy.ok(&["playlist", "new", "Palm Sunday"]);
    assert_eq!(sent(&["playlist", "header", "Psalm", "23", "in", "Palm", "Sunday"])["ok"], true);
    assert_eq!(sent(&["playlist", "rename", "Palm", "Sunday", "to", "Good", "Friday"])["ok"], true);
    assert!(names(&copy, "playlists").contains(&"Good Friday".to_owned()));
    let rev = copy.ok(&["playlists", "--rev"]).data()["rev"].as_str().expect("the order's rev").to_owned();
    copy.ok(&["playlist", "header", "Closing", "in", &evening]);
    // The number it read is another playlist's now.
    copy.ok(&["playlist", "move", "Evening", if evening == "1" { "2" } else { "1" }]);
    let late = sent(&["playlist", "header", "Late", "in", &evening, "--rev", &rev]);
    assert_eq!((&late["ok"], &late["code"]), (&json!(false), &json!("changed")), "{late}");
    copy.quit();
}

/// A new message's reply names it by its id, which finds it again; a look's setting that can't be
/// is `bad_request` (what was sent is wrong), not `failed`.
#[test]
fn a_new_message_says_its_id_and_a_wrong_look_is_a_bad_request() {
    let Some(run) = Run::new("a_new_message_says_its_id_and_a_wrong_look_is_a_bad_request") else { return };
    let copy = run.start();
    let made = copy.ok(&["message", "new", "Welcome", "Hello"]);
    let id = made.data()["message"]["id"].as_str().unwrap_or_else(|| panic!("an id: {made:?}")).to_owned();
    assert_eq!(made.data()["message"]["name"], "Welcome");
    copy.ok(&["message", "delete", &format!("#{id}")]);
    assert!(!names(&copy, "messages").contains(&"Welcome".to_owned()), "deleted by its id");
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    for setting in [&["size=0"][..], &["colour=orangish"], &["sise=90"], &["align=left", "--chars", "0-3"]] {
        let mut words = vec!["slide", "style", "River", "1"];
        words.extend(setting);
        let refused = copy.raw(&json!({"v": 3, "args": words}));
        assert_eq!((&refused["ok"], &refused["code"]), (&json!(false), &json!("bad_request")), "{words:?}: {refused}");
    }
    copy.quit();
}

/// When its client closes it, `sp mcp` ends its own session in the app, and no other's.
#[test]
fn a_closed_assistants_session_ends() {
    let Some(run) = Run::new("a_closed_assistants_session_ends") else { return };
    assistants_let_in(&run);
    let copy = run.start();
    let (token, id) = hello(&copy, "claude-code");
    let [greeting, ready] = mcp_greeting();
    let written = through_mcp(&run, &[greeting, ready, tool_call(1, "list_playlists", json!({}))]);
    assert_eq!(answer_to(&written, 1)["result"]["isError"], false, "{written:?}");
    let held = || -> Vec<String> {
        let status = copy.ok(&["agents"]);
        let sessions = status.data()["sessions"].as_array().cloned().unwrap_or_default();
        sessions.iter().filter_map(|one| one["id"].as_str().map(str::to_owned)).collect()
    };
    assert_eq!(held(), [id], "only the one still open");
    // Said through a tool an assistant calls, it is no goodbye.
    let posing = assistant(&copy, Some(&token), "run_command", &["agent", "goodbye"]);
    assert_eq!(posing["ok"], false, "{posing}");
    assert_eq!(held().len(), 1);
    copy.quit();
}

/// An assistant's change to an item of a playlist by its number needs the revision the playlist
/// was read at, for every command that takes one; once the playlist has changed it is refused. By
/// the item's uid it goes on, wherever the item went, and `sp`'s number is taken as it was.
#[test]
fn an_assistants_item_number_needs_the_playlist_as_it_was_read() {
    let Some(run) = Run::new("an_assistants_item_number_needs_the_playlist_as_it_was_read") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["playlist", "new", "Evening"]);
    for header in ["One", "Two", "Three", "Four"] {
        copy.ok(&["playlist", "header", header, "in", "Evening"]);
    }
    copy.ok(&["playlist", "placeholder", "Sermon", "in", "Evening"]);
    copy.ok(&["playlist", "open", "Evening"]);
    let (token, _) = hello(&copy, "claude-code");
    let titles = || -> Vec<String> {
        let read = copy.ok(&["playlist", "Evening"]);
        let items = read.data().as_array().cloned().unwrap_or_default();
        items.iter().filter_map(|item| item["title"].as_str().map(str::to_owned)).collect()
    };
    let rev = || -> String {
        let read = copy.ok(&["playlists", "--rev"]);
        let lists = read.data()["playlists"].as_array().cloned().unwrap_or_default();
        let evening = lists.iter().find(|one| one["name"] == "Evening").expect("Evening");
        evening["rev"].as_str().expect("its rev").to_owned()
    };
    let sent = |words: &[&str], items_rev: Option<&str>| {
        std::thread::sleep(Duration::from_millis(250));
        let mut mcp = json!({"tool": "run_command", "asked": true, "session": token});
        if let Some(rev) = items_rev {
            mcp["items_rev"] = json!(rev);
        }
        copy.raw(&json!({"v": 3, "id": "i", "args": words, "mcp": mcp}))
    };
    let before = titles();
    for words in [
        &["playlist", "remove", "2", "from", "Evening"][..],
        &["playlist", "remove", "+2", "from", "Evening"],
        &["playlist", "remove", "1,3", "FROM", "Evening"],
        &["playlist", "remove", "1", "3", "from", "Evening"],
        &["playlist", "remove", "2-3", "from", "Evening"],
        &["playlist", "move", "2", "to", "1", "in", "Evening"],
        &["playlist", "fill", "5", "with", "media", "1", "in", "Evening"],
        &["playlist", "item", "2", "show-with", "usual", "in", "Evening"],
        &["playlist", "go", "2", "in", "Evening"],
        // With no playlist named: the one in front, which is Evening.
        &["playlist", "remove", "2"],
        &["playlist", "move", "2", "to", "1"],
        &["playlist", "go", "2"],
        &["go", "--aim", "2"],
        &["next", "--aim", "2"],
    ] {
        let bare = sent(words, None);
        assert_eq!((&bare["ok"], &bare["code"]), (&json!(false), &json!("bad_request")), "{words:?}: {bare}");
        assert!(bare["text"].as_str().is_some_and(|text| text.contains("items_rev")), "{words:?}: {bare}");
    }
    assert_eq!(titles(), before, "nothing changed");
    let read_at = rev();
    let moved = sent(&["playlist", "move", "2", "to", "1", "in", "Evening"], Some(&read_at));
    assert_eq!(moved["ok"], true, "{moved}{}", run.context());
    assert_eq!(titles()[..2], ["Two", "One"]);
    // The playlist is not as it was read: number 2 is another item now.
    let late = sent(&["playlist", "move", "2", "to", "4", "in", "Evening"], Some(&read_at));
    assert_eq!((&late["ok"], &late["code"]), (&json!(false), &json!("changed")), "{late}");
    // By its uid, and by its title, with no revision.
    let items = copy.ok(&["playlist", "Evening"]).data().as_array().cloned().unwrap_or_default();
    let uid = items[1]["uid"].as_str().expect("a uid").to_owned();
    assert_eq!(sent(&["playlist", "move", &uid, "to", "1", "in", "Evening"], None)["ok"], true);
    assert_eq!(sent(&["playlist", "move", "Three", "to", "1", "in", "Evening"], None)["ok"], true);
    assert_eq!(titles()[..3], ["Three", "One", "Two"]);
    // At the computer, a number is what the person sees.
    copy.ok(&["playlist", "remove", "1", "from", "Evening"]);
    assert_eq!(titles()[0], "One");
    copy.quit();
}

/// The person's Allow, in the window, to the question a call waits on.
fn allow(copy: &Copy<'_>, question: &str) {
    let notice = asked_in_window(copy, question).unwrap_or_else(|| panic!("asked in the window: {question}"));
    copy.ok(&["notices", "answer", &notice, "agent:allow"]);
}

/// Live lock's yes for a macro, or for a slide that does something of its own, is for what the
/// question listed: each step, with the words it would put up. The words of a message, of the song
/// a step goes to, or the macro itself changed after the yes make it `changed`, and nothing goes up.
#[test]
fn a_live_lock_yes_for_a_macro_is_for_the_words_its_steps_put_up() {
    let Some(run) = Run::new("a_live_lock_yes_for_a_macro_is_for_the_words_its_steps_put_up") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["song", "new", "River", "--words", "The river flows\n\nThe river runs"]);
    copy.ok(&["song", "new", "Lake", "--words", "The lake is still\n\nThe lake is deep"]);
    copy.ok(&["message", "new", "Parking", "A car has its lights on"]);
    copy.ok(&["macro", "new", "Start"]);
    copy.ok(&["macro", "add", "Start", "show message Parking", "then", "song River"]);
    // A slide of another song shows the message as it goes up.
    copy.ok(&["macro", "new", "Aside"]);
    copy.ok(&["macro", "add", "Aside", "show message Parking"]);
    copy.ok(&["slide", "macro", "Lake", "2", "Aside"]);
    let (token, _) = hello(&copy, "claude-code");
    copy.ok(&["agents", "live-lock", "on"]);
    let nothing_up = |what: &str| {
        let status = copy.ok(&["status"]);
        assert!(
            status.data()["live"].is_null() && !status.reply.to_string().contains("Other words"),
            "{what}: {status:?}"
        );
        let shown = copy.ok(&["messages"]);
        assert!(!shown.reply.to_string().contains("\"live\":true"), "{what}: {shown:?}");
    };
    for (words, changes, back) in [
        // By the assistant itself, which needs no yes to edit.
        (
            &["macro", "run", "Start"][..],
            &["message", "set", "Parking", "text=Other words"][..],
            &["message", "set", "Parking", "text=A car has its lights on"][..],
        ),
        (
            &["macro", "run", "Start"],
            &["slide", "text", "River", "1", "Other words"],
            &["slide", "text", "River", "1", "The river flows"],
        ),
        (&["macro", "run", "Start"], &["macro", "add", "Start", "clear all"], &["macro", "remove", "Start", "3"]),
        (
            &["go", "Lake", "2"],
            &["message", "set", "Parking", "text=Other words"],
            &["message", "set", "Parking", "text=A car has its lights on"],
        ),
        (&["go", "Lake", "2"], &["macro", "add", "Aside", "clear all"], &["macro", "remove", "Aside", "2"]),
    ] {
        let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, words));
        assert!(question.contains("\u{201c}Parking\u{201d}"), "the message it shows: {question}");
        assert!(question.contains("A car has its lights on"), "and its words: {question}");
        if words[0] == "macro" {
            assert!(question.contains("1. ") && question.contains("2. "), "each step: {question}");
            assert!(question.contains("\u{201c}River\u{201d}") && question.contains("The river flows"), "{question}");
        }
        allow(&copy, &question);
        let edited = unhurried(&copy, &token, changes);
        assert_eq!(edited["ok"], true, "{changes:?}: {edited}");
        let late = confirmed(&copy, &token, words, &first);
        assert_eq!((&late["ok"], &late["code"]), (&json!(false), &json!("changed")), "{changes:?}: {late}");
        nothing_up(&format!("{changes:?}"));
        copy.ok(back);
    }
    // Nothing changed: it runs, once.
    let run_it = ["macro", "run", "Start"];
    let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, &run_it));
    allow(&copy, &question);
    let done = confirmed(&copy, &token, &run_it, &first);
    assert_eq!(done["ok"], true, "{done}{}", run.context());
    assert_eq!(copy.ok(&["status"]).data()["live"]["song"], "River");
    // More than the question can show: refused, and nobody is asked.
    copy.ok(&["message", "new", "Long", &"word ".repeat(180)]);
    copy.ok(&["macro", "new", "Many"]);
    for _ in 0..6 {
        copy.ok(&["macro", "add", "Many", "show message Long"]);
    }
    let refused = unhurried(&copy, &token, &["macro", "run", "Many"]);
    assert_eq!((&refused["ok"], &refused["code"]), (&json!(false), &json!("bad_request")), "{refused}");
    copy.quit();
}

/// Live lock's question for an item of a playlist that isn't in front says the slide and its words
/// as for the one in front, and its yes is for those; with the playlists' order sent too, and
/// whatever the case of the command's own words. A passage's slide is said by its number.
#[test]
fn a_live_lock_yes_for_an_item_of_another_playlist_is_for_the_slide_it_shows() {
    let Some(run) = Run::new("a_live_lock_yes_for_an_item_of_another_playlist_is_for_the_slide_it_shows") else {
        return;
    };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["song", "new", "River", "--words", "The river flows\n\nThe river runs"]);
    copy.ok(&["playlist", "new", "Evening"]);
    copy.ok(&["playlist", "add", "River", "to", "Evening"]);
    copy.ok(&["playlist", "passage", "John 3:16-17", "in", "Evening"]);
    copy.ok(&["playlist", "new", "Morning"]);
    copy.ok(&["playlist", "open", "Morning"]);
    let (token, _) = hello(&copy, "claude-code");
    copy.ok(&["agents", "live-lock", "on"]);
    let order = copy.ok(&["playlists", "--rev"]).data()["rev"].as_str().expect("the order's rev").to_owned();
    for (at, words) in [
        &["playlist", "go", "River", "2", "in", "Evening"][..],
        &["Playlist", "GO", "River", "2", "IN", "Evening"],
        &["playlist", "go", "River", "2", "in", "Evening", "--rev", &order],
    ]
    .into_iter()
    .enumerate()
    {
        let runs = if at == 0 { "runs" } else { "turns" };
        copy.ok(&["slide", "text", "River", "2", &format!("The river {runs}")]);
        let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, words));
        assert!(question.contains("slide 2 of \u{201c}River"), "{words:?}: {question}");
        assert!(question.contains(&format!("\u{201c}The river {runs}\u{201d}")), "{words:?}: {question}");
        allow(&copy, &question);
        let edited = unhurried(&copy, &token, &["slide", "text", "River", "2", "Other words"]);
        assert_eq!(edited["ok"], true, "{edited}");
        let late = confirmed(&copy, &token, words, &first);
        assert_eq!((&late["ok"], &late["code"]), (&json!(false), &json!("changed")), "{words:?}: {late}");
        assert!(copy.ok(&["status"]).data()["live"].is_null(), "{words:?}: nothing went up");
    }
    let (_, question) =
        waits_on_a_yes(&unhurried(&copy, &token, &["playlist", "go", "John 3:16-17", "2", "in", "Evening"]));
    assert!(question.contains("slide 2 of \u{201c}John 3:16"), "{question}");
    let show = ["playlist", "go", "River", "1", "in", "Evening"];
    let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, &show));
    allow(&copy, &question);
    let done = confirmed(&copy, &token, &show, &first);
    assert_eq!(done["ok"], true, "{done}{}", run.context());
    assert_eq!(copy.ok(&["status"]).data()["live"]["slide"], 1);
    copy.quit();
}

/// Live lock's yes to a clear is for what was up when it was asked: another slide or message up
/// since makes it `changed`, and stays up. With nothing moved, it is carried out.
#[test]
fn a_live_lock_yes_to_a_clear_is_for_what_was_up() {
    let Some(run) = Run::new("a_live_lock_yes_to_a_clear_is_for_what_was_up") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["song", "new", "River", "--words", "The river flows\n\nThe river runs"]);
    copy.ok(&["message", "new", "Parking", "A car has its lights on"]);
    let (token, _) = hello(&copy, "claude-code");
    copy.ok(&["agents", "live-lock", "on"]);
    for (words, since) in [
        (&["clear", "slide"][..], &["go", "River", "2"][..]),
        (&["clear", "all"], &["go", "River", "2"]),
        (&["clear", "all"], &["message", "show", "Parking"]),
        (&["clear", "messages"], &["message", "show", "Parking"]),
        (&["audience", "off"], &["go", "River", "2"]),
    ] {
        copy.ok(&["clear", "all"]);
        copy.ok(&["go", "River", "1"]);
        let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, words));
        allow(&copy, &question);
        copy.ok(since);
        let late = confirmed(&copy, &token, words, &first);
        assert_eq!((&late["ok"], &late["code"]), (&json!(false), &json!("changed")), "{words:?} {since:?}: {late}");
        assert_eq!(copy.ok(&["status"]).data()["live"]["song"], "River", "{words:?}: still up");
    }
    copy.ok(&["clear", "all"]);
    copy.ok(&["go", "River", "1"]);
    copy.ok(&["message", "show", "Parking"]);
    let clear = ["clear", "messages"];
    let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, &clear));
    allow(&copy, &question);
    let done = confirmed(&copy, &token, &clear, &first);
    assert_eq!(done["ok"], true, "{done}{}", run.context());
    assert_eq!(copy.ok(&["status"]).data()["live"]["slide"], 1, "only the message's layer");
    copy.quit();
}

/// Live lock's yes for what can't be seen before it is done, or whose words don't say plainly what
/// they name, is over nothing unknown: any edit to what it may put up ends it.
#[test]
fn a_live_lock_yes_for_what_cant_be_seen_before_ends_with_an_edit() {
    let Some(run) = Run::new("a_live_lock_yes_for_what_cant_be_seen_before_ends_with_an_edit") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["message", "new", "Parking", "A car has its lights on"]);
    copy.ok(&["timer", "new", "Last Song", "countdown", "5:00"]);
    copy.ok(&["playlist", "new", "Evening"]);
    copy.ok(&["playlist", "passage", "John 3:16-17", "in", "Evening"]);
    copy.ok(&["playlist", "open", "Evening"]);
    let (token, _) = hello(&copy, "claude-code");
    copy.ok(&["agents", "live-lock", "on"]);
    for (what, words, edit) in [
        // A passage is made into slides only as it starts.
        (
            "a passage",
            &["playlist", "go", "John 3:16-17", "2", "in", "Evening"][..],
            &["message", "set", "Parking", "text=Other words"][..],
        ),
        // A name of two words, not quoted, isn't read as one.
        ("an unquoted name", &["timer", "start", "Last", "Song"], &["timer", "set", "Last Song", "countdown", "10:00"]),
    ] {
        let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, words));
        allow(&copy, &question);
        copy.ok(edit);
        let late = confirmed(&copy, &token, words, &first);
        assert_eq!((&late["ok"], &late["code"]), (&json!(false), &json!("changed")), "{what}: {late}");
        // Asked again, and nothing edited, it is carried out.
        let (again, question) = waits_on_a_yes(&unhurried(&copy, &token, words));
        allow(&copy, &question);
        let done = confirmed(&copy, &token, words, &again);
        assert_eq!(done["ok"], true, "{what}: {done}{}", run.context());
    }
    copy.quit();
}

/// Adds tracks of two minutes of silence each (mono, 16 bits, 8000 samples a second): none ends in
/// a test.
fn silent_tracks(run: &Run, copy: &Copy<'_>, names: &[&str]) {
    for track in names {
        let (path, bytes) = (run.root.join(format!("{track}.wav")), 120 * 16000u32);
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + bytes).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        for field in [16u32.to_le_bytes(), [1, 0, 1, 0], 8000u32.to_le_bytes(), 16000u32.to_le_bytes(), [2, 0, 16, 0]] {
            wav.extend(field);
        }
        wav.extend(b"data");
        wav.extend(bytes.to_le_bytes());
        wav.resize(44 + bytes as usize, 0);
        std::fs::write(&path, wav).expect("the sound");
        copy.ok(&["audio", "add", &path.to_string_lossy()]);
    }
}

/// Playing a track, the next and the one before are open to an assistant with Full control only:
/// it is told what became of each (it plays, or why it can't be played, or that it waits for the
/// sound output). At the level below they are refused, and nothing plays.
#[test]
fn a_track_is_played_by_an_assistant_with_full_control_and_its_outcome_said() {
    let name = "a_track_is_played_by_an_assistant_with_full_control_and_its_outcome_said";
    let Some(run) = Run::new(name) else { return };
    assistants_let_in(&run);
    let steps = [&["audio", "play", "Prelude"][..], &["audio", "next"], &["audio", "previous"]];
    let copy = run.start();
    silent_tracks(&run, &copy, &["Prelude", "Organ"]);
    let broken = run.root.join("Broken.wav");
    std::fs::write(&broken, b"not a sound").expect("the broken sound");
    copy.ok(&["audio", "add", &broken.to_string_lossy()]);
    let (token, _) = hello(&copy, "claude-code");
    for step in steps {
        let refused = unhurried(&copy, &token, step);
        assert_eq!((&refused["ok"], &refused["code"]), (&json!(false), &json!("refused_assistant")), "{refused}");
        assert!(refused["text"].as_str().is_some_and(|text| text.contains("Full control")), "{refused}");
    }
    assert!(copy.ok(&["status"]).data()["audio"]["track"].is_null(), "nothing plays");
    copy.quit();
    let Some(copy) = with_full_control(&run) else { return };
    let (token, _) = hello(&copy, "claude-code");
    // What a track's reply may say: that it plays, or that it waits for an output slow to start.
    let said = |reply: &Value, track: &str| {
        let text = reply["text"].as_str().unwrap_or_default();
        assert_eq!(reply["ok"], true, "{reply}{}", run.context());
        let waits = format!("{track} is waiting for the sound output to start. It plays once the output starts.");
        assert!(text == format!("Playing {track}.") || text == waits, "{reply}");
        assert_eq!(copy.ok(&["status"]).data()["audio"]["track"], track);
    };
    let plays = unhurried(&copy, &token, &["audio", "play", "Prelude"]);
    if plays["ok"] == false && plays["text"].as_str().is_some_and(|text| text.contains("sound output")) {
        let _ = writeln!(std::io::stderr(), "agent_contract: {name}: skipped: no sound output ({plays})");
        copy.quit();
        return;
    }
    said(&plays, "Prelude");
    // "Playing" is true only of a track whose place goes on. One still waiting for its output has
    // shown no sound, and the log says so.
    let playing = || {
        let audio = copy.ok(&["status"]).data()["audio"].clone();
        audio["track"] == "Prelude" && audio["seconds"].as_u64().is_some_and(|at| at >= 1)
    };
    let goes_on = (0..100).any(|_| {
        std::thread::sleep(Duration::from_millis(100));
        playing()
    });
    assert!(goes_on || plays["text"] != "Playing Prelude.", "{plays}: its place stays{}", run.context());
    if !goes_on && copy.ok(&["status"]).data()["audio"]["waiting_for_sound_output"] == true {
        let _ = writeln!(std::io::stderr(), "agent_contract: {name}: skipped: no sound output ({plays})");
        copy.quit();
        return;
    }
    let shown = if goes_on { "played" } else { "only waited for the sound output" };
    let _ = writeln!(std::io::stderr(), "agent_contract: {name}: the track {shown} ({})", plays["text"]);
    let moved = unhurried(&copy, &token, &["audio", "next"]);
    assert_eq!(moved["ok"], true, "{moved}{}", run.context());
    assert_eq!(copy.ok(&["status"]).data()["audio"]["track"], "Organ", "{moved}");
    let back = unhurried(&copy, &token, &["audio", "previous"]);
    assert_eq!(back["ok"], true, "{back}{}", run.context());
    assert_eq!(copy.ok(&["status"]).data()["audio"]["track"], "Prelude", "{back}");
    // One that can't be played is refused with why, not said to play.
    let refused = unhurried(&copy, &token, &["audio", "play", "Broken"]);
    assert_eq!(refused["ok"], false, "{refused}{}", run.context());
    assert!(refused["text"].as_str().is_some_and(|text| text.contains("Broken")), "{refused}");
    // While Live lock is on it asks first, and nothing changes until the yes.
    copy.ok(&["agents", "live-lock", "on"]);
    let organ = ["audio", "play", "Organ"];
    let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, &organ));
    assert!(question.contains("Organ"), "{question}");
    assert_ne!(copy.ok(&["status"]).data()["audio"]["track"], "Organ", "asked first");
    allow(&copy, &question);
    said(&confirmed(&copy, &token, &organ, &first), "Organ");
    copy.quit();
}

/// Putting media up is open to an assistant with Full control only: a picture, refused when its
/// file isn't there, and a camera, whose outcome is named in the reply (`data.camera`). At the
/// level below it is refused, and nothing goes up; while Live lock is on it asks first.
#[test]
fn media_is_shown_by_an_assistant_with_full_control_and_each_outcome_named() {
    let name = "media_is_shown_by_an_assistant_with_full_control_and_each_outcome_named";
    let Some(run) = Run::new(name) else { return };
    assistants_let_in(&run);
    // Made-up cameras (sp-capture's `pretend`): one sends pictures, one none, one is held by
    // another program.
    let devices = run.data.join("pretend-capture");
    std::fs::create_dir_all(&devices).expect("the made-up cameras' folder");
    std::fs::write(devices.join("Quiet Camera.no-signal"), "").expect("sends nothing");
    std::fs::write(devices.join("Busy Camera.in-use"), "").expect("held elsewhere");
    let here = run.root.join("Olive.png");
    image::RgbImage::from_pixel(64, 36, image::Rgb([90, 100, 40])).save(&here).expect("the picture");
    let camera = |at: usize, name: &str| {
        json!({"id": sp_model::Uuid::new_v4(), "position": at,
            "source": sp_model::capture_source("usb", name, &format!("pretend:{name}"))})
    };
    let bin = json!({
        "entries": [{"path": here}, {"path": run.root.join("Gone.png")}],
        "ndi": [camera(2, "Good Camera"), camera(3, "Quiet Camera"), camera(4, "Busy Camera"), camera(5, "Far Camera")],
    });
    std::fs::write(run.data.join("media.json"), bin.to_string()).expect("the media bin");
    // A screen in a window: a camera nothing shows isn't opened.
    let screens = json!({"format": "softpresenter-screens", "version": 1,
        "screens": [{"id": sp_model::Uuid::new_v4(), "name": "Room", "output": "window"}]});
    std::fs::write(run.data.join("screens.json"), screens.to_string()).expect("the screens");
    let cameras = ("SOFTPRESENTER_PRETEND_CAPTURE", "Good Camera|Quiet Camera|Busy Camera");
    let copy = run.start_with(&[cameras]);
    let (token, _) = hello(&copy, "claude-code");
    for what in ["Olive.png", "Good Camera"] {
        let refused = unhurried(&copy, &token, &["media", "show", what]);
        assert_eq!((&refused["ok"], &refused["code"]), (&json!(false), &json!("refused_assistant")), "{refused}");
        assert!(refused["text"].as_str().is_some_and(|text| text.contains("Full control")), "{refused}");
    }
    assert!(copy.ok(&["status"]).data()["media"].is_null(), "nothing went up");
    copy.quit();
    let Some(copy) = with_full_control_and(&run, &[cameras]) else { return };
    let (token, _) = hello(&copy, "claude-code");
    let show = |what: &str| unhurried(&copy, &token, &["media", "show", what]);
    let up = || copy.ok(&["status"]).data()["media"].clone();
    let shown = show("Olive.png");
    assert_eq!(
        (&shown["ok"], &shown["text"]),
        (&json!(true), &json!("Showing Olive.png.")),
        "{shown}{}",
        run.context()
    );
    assert_eq!(up(), "Olive.png");
    // Whose file isn't there: refused once the bin has been read, and the screens stay.
    let began = std::time::Instant::now();
    let gone = loop {
        let reply = show("Gone.png");
        if reply["ok"] == false || began.elapsed() > Duration::from_secs(15) {
            break reply;
        }
    };
    assert_eq!(gone["ok"], false, "{gone}{}", run.context());
    assert!(gone["text"].as_str().is_some_and(|text| text.contains("isn't on this computer")), "{gone}");
    assert_eq!(show("Olive.png")["ok"], true);
    // Each camera says what it did, by its own word.
    for (what, ok, word) in [
        ("Good Camera", true, "showing"),
        ("Quiet Camera", true, "no_picture_yet"),
        ("Busy Camera", false, "in_use"),
        ("Far Camera", false, "not_connected"),
    ] {
        let reply = show(what);
        assert_eq!(
            (&reply["ok"], &reply["data"]["camera"]),
            (&json!(ok), &json!(word)),
            "{what}: {reply}{}",
            run.context()
        );
    }
    copy.ok(&["agents", "live-lock", "on"]);
    let olive = ["media", "show", "Olive.png"];
    let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, &olive));
    assert!(question.contains("Olive"), "{question}");
    assert_ne!(up(), "Olive.png", "asked first");
    allow(&copy, &question);
    assert_eq!(confirmed(&copy, &token, &olive, &first)["ok"], true, "{}", run.context());
    assert_eq!(up(), "Olive.png");
    copy.quit();
}

/// While Hold is on, an assistant with Full control changes nothing people see, and while Live lock
/// is on it asks first: another input on a tile that is up, the slides of the song on screen in
/// another order, its words or its theme, and Live Edit switched on. What isn't up is edited as ever.
#[test]
fn hold_and_live_lock_keep_what_is_up_from_an_assistants_edits() {
    let name = "hold_and_live_lock_keep_what_is_up_from_an_assistants_edits";
    let Some(run) = Run::new(name) else { return };
    assistants_let_in(&run);
    let source = |name: &str| sp_model::capture_source("usb", name, &format!("pretend:{name}"));
    let bin = json!({"entries": [], "ndi": [{"id": sp_model::Uuid::new_v4(), "position": 0,
        "source": source("Good Camera")}]});
    std::fs::write(run.data.join("media.json"), bin.to_string()).expect("the media bin");
    let cameras = ("SOFTPRESENTER_PRETEND_CAPTURE", "Good Camera|Other Camera");
    let Some(copy) = with_full_control_and(&run, &[cameras]) else { return };
    copy.ok(&["song", "new", "River", "--words", "One\n\nTwo\n\nThree"]);
    copy.ok(&["song", "new", "Lake", "--words", "Still\n\nDeep"]);
    let began = Instant::now();
    while !copy.ok(&["inputs"]).data().to_string().contains("Other Camera") {
        assert!(began.elapsed() < Duration::from_secs(15), "the made-up cameras{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    copy.ok(&["media", "show", "Good Camera"]);
    copy.ok(&["go", "River", "1"]);
    let (token, _) = hello(&copy, "claude-code");
    let up = || {
        let status = copy.ok(&["status"]);
        (status.data()["live"].clone(), status.data()["media"].clone())
    };
    let before = up();
    let seen: &[&[&str]] = &[
        &["media", "input", "set", "Good Camera", "to", "Other Camera"],
        &["slide", "move", "River", "1", "to", "3"],
        &["slide", "duplicate", "River", "1"],
        &["slide", "text", "River", "1", "Other words"],
        &["song", "words", "River", "Other words"],
        &["song", "theme", "River", "main"],
        &["theme", "box", "1", "1", "1", "size=90"],
        &["settings", "set", "live_edit=on"],
        &["settings", "set", "continuous=on"],
        &["undo"],
    ];
    copy.ok(&["agents", "hold", "on"]);
    for words in seen {
        let held = unhurried(&copy, &token, words);
        assert_eq!((&held["ok"], &held["code"]), (&json!(false), &json!("held")), "{words:?}: {held}");
        assert_eq!(up(), before, "{words:?}");
    }
    // The song that isn't up is prepared meanwhile, and Live Edit may be switched off.
    for words in [
        &["slide", "move", "Lake", "1", "to", "2"][..],
        &["slide", "text", "Lake", "1", "Calm"],
        &["settings", "set", "live_edit=off"],
    ] {
        let done = unhurried(&copy, &token, words);
        assert_eq!(done["ok"], true, "{words:?}: {done}{}", run.context());
    }
    copy.ok(&["agents", "hold", "off"]);
    copy.ok(&["agents", "live-lock", "on"]);
    for words in seen.iter().filter(|words| words[0] != "undo") {
        let (_, question) = waits_on_a_yes(&unhurried(&copy, &token, words));
        assert!(!question.is_empty(), "{words:?}");
        assert_eq!(up(), before, "{words:?}");
    }
    let done = unhurried(&copy, &token, &["slide", "text", "Lake", "2", "Quiet"]);
    assert_eq!(done["ok"], true, "{done}{}", run.context());
    let swap = seen[0];
    let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, swap));
    assert!(question.contains("Other Camera"), "{question}");
    allow(&copy, &question);
    let done = confirmed(&copy, &token, swap, &first);
    assert_eq!(done["ok"], true, "{done}{}", run.context());
    copy.ok(&["agents", "live-lock", "off"]);
    // They count to the rate as every change to the screens does.
    std::thread::sleep(Duration::from_millis(1100));
    too_many_at_once(&copy, &token, "run_command", &["settings", "set", "live_edit=on"]);
    copy.quit();
}

/// The uid of the third item of the playlist in front: an assistant moves none by its number alone.
fn third_item(copy: &Copy<'_>) -> String {
    copy.ok(&["playlist", "Sunday"]).data()[2]["uid"].as_str().expect("a third item").to_owned()
}

/// What comes up by itself, nobody pressing a key, is held as what is up is, while it runs and no
/// longer: the macro a running slide loop runs and what that macro shows, the playlist a loop goes
/// on in with Continuous on and the song it goes on into, and the theme words are drawn with.
/// Before it runs, and once it has stopped, an assistant prepares the same things under Hold.
#[test]
fn hold_keeps_what_a_running_loop_brings_up_by_itself() {
    let name = "hold_keeps_what_a_running_loop_brings_up_by_itself";
    let Some(run) = Run::new(name) else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    for song in ["River", "Lake", "Hill"] {
        copy.ok(&["song", "new", song, "--words", "One\n\nTwo"]);
    }
    copy.ok(&["message", "new", "Welcome", "Hello"]);
    copy.ok(&["message", "new", "Parking", "Move it"]);
    for made in ["Loop", "Spare"] {
        copy.ok(&["macro", "new", made]);
        copy.ok(&["macro", "add", made, "clear", "media"]);
    }
    copy.ok(&["macro", "add", "Loop", "show", "message", "Welcome"]);
    copy.ok(&["slide", "macro", "River", "2", "Loop"]);
    copy.ok(&["song", "loop", "River", "on"]);
    // On by itself, though not while the test runs.
    for slide in ["1", "2"] {
        copy.ok(&["slide", "go-next", "River", slide, "600"]);
    }
    copy.ok(&["theme", "duplicate", "1", "as", "Evening"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "new", "Later"]);
    copy.ok(&["playlist", "open", "Sunday"]);
    copy.ok(&["playlist", "add", "River"]);
    copy.ok(&["playlist", "add", "Lake"]);
    let (token, _) = hello(&copy, "claude-code");
    let sent = |words: &[&str]| unhurried(&copy, &token, words);
    let held = |words: &[&str]| {
        let reply = sent(words);
        assert_eq!((&reply["ok"], &reply["code"]), (&json!(false), &json!("held")), "{words:?}: {reply}");
        reply["text"].as_str().unwrap_or_default().to_owned()
    };
    let done = |words: &[&str]| {
        let reply = sent(words);
        assert_eq!(reply["ok"], true, "{words:?}: {reply}{}", run.context());
    };
    let macro_step = ["macro", "add", "Loop", "clear", "props"];
    let template = ["theme", "template", "duplicate", "Evening", "Blank", "as", "Big"];
    let next_item = ["playlist", "add", "Hill", "at", "2"];
    copy.ok(&["agents", "hold", "on"]);
    // Nothing runs: all of it is preparing.
    for words in [&macro_step[..], &["message", "set", "Welcome", "text=Good morning"], &next_item, &template] {
        done(words);
    }
    copy.ok(&["go", "River", "1"]);
    for words in [
        &macro_step[..],
        &["macro", "step", "Loop", "1", "clear", "all"],
        &["macro", "move", "Loop", "1", "to", "2"],
        &["macro", "remove", "Loop", "1"],
        &["message", "set", "Welcome", "text=Go home"],
    ] {
        let why = held(words);
        assert!(why.contains("by itself"), "{words:?}: {why}");
    }
    held(&template);
    // What the loop doesn't use, and the playlist while the loop stays in its song.
    for words in [
        &["macro", "add", "Spare", "clear", "all"][..],
        &["message", "set", "Parking", "text=Please move it"],
        &["slide", "text", "Hill", "1", "Calm"],
        &next_item,
    ] {
        done(words);
    }
    // Out of its song with Continuous on, the loop goes on into the playlist's next item.
    copy.ok(&["song", "loop", "River", "off"]);
    copy.ok(&["continuous", "on"]);
    let third = third_item(&copy);
    for words in [
        &next_item[..],
        &["playlist", "move", &third, "to", "2"],
        &["playlist", "placeholder", "Sermon", "at", "2"],
        &["song", "new", "Extra", "--words", "Now", "--playlist", "Sunday", "at", "2"],
        &["slide", "text", "Hill", "1", "Go home"],
    ] {
        let why = held(words);
        assert!(why.contains("by itself"), "{words:?}: {why}");
    }
    done(&["playlist", "add", "Hill", "to", "Later"]);
    done(&["song", "new", "Spring", "--words", "New"]);
    // Live lock asks about the same.
    copy.ok(&["agents", "hold", "off"]);
    copy.ok(&["agents", "live-lock", "on"]);
    for words in [&macro_step[..], &next_item] {
        waits_on_a_yes(&sent(words));
    }
    copy.ok(&["agents", "live-lock", "off"]);
    // The loop stopped: preparing again, though the song is still up.
    copy.ok(&["slide", "go-next", "River", "1", "none"]);
    copy.ok(&["agents", "hold", "on"]);
    done(&macro_step);
    done(&next_item);
    copy.quit();
}

/// The playlist's next item, while the video that is up is set to go on at its end, is held; with
/// the video set to stop there, or off the screens, it is prepared under Hold.
#[test]
fn hold_keeps_the_item_a_video_goes_on_into_at_its_end() {
    let name = "hold_keeps_the_item_a_video_goes_on_into_at_its_end";
    let Some(run) = Run::new(name) else { return };
    let video = run.root.join("Trim.mkv");
    let made = sp_video::ffmpeg_program().is_some_and(|ffmpeg| {
        Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=64x36:r=30:d=24", "-c:v", "ffv1"])
            .arg(&video)
            .stdin(Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    });
    if !made {
        let _ = writeln!(std::io::stderr(), "agent_contract: {name}: skipped: this computer's FFmpeg makes no video");
        return;
    }
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    for song in ["River", "Lake"] {
        copy.ok(&["song", "new", song, "--words", "One\n\nTwo"]);
    }
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "open", "Sunday"]);
    copy.ok(&["playlist", "add", "River"]);
    copy.ok(&["playlist", "add", "Lake"]);
    // At its last slide, so that the video's end goes on into the playlist's next item.
    copy.ok(&["continuous", "on"]);
    copy.ok(&["go", "River", "2"]);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    copy.ok(&["media", "show", "Trim"]);
    let began = Instant::now();
    while copy.sp(&["video", "status"]).data()["playing"] != true {
        assert!(began.elapsed() < Duration::from_secs(30), "the video never played{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    copy.ok(&["video", "pause"]);
    let (token, _) = hello(&copy, "claude-code");
    let add = ["playlist", "add", "Lake", "at", "2"];
    copy.ok(&["agents", "hold", "on"]);
    copy.ok(&["video", "end", "stop"]);
    let done = unhurried(&copy, &token, &add);
    assert_eq!(done["ok"], true, "it stops at its end: {done}");
    copy.ok(&["video", "end", "next"]);
    let third = third_item(&copy);
    for words in [&add[..], &["playlist", "move", &third, "to", "2"], &["slide", "text", "Lake", "1", "Go home"]] {
        let held = unhurried(&copy, &token, words);
        assert_eq!((&held["ok"], &held["code"]), (&json!(false), &json!("held")), "{words:?}: {held}");
        assert!(held["text"].as_str().is_some_and(|why| why.contains("by itself")), "{words:?}: {held}");
    }
    copy.ok(&["clear", "media"]);
    let done = unhurried(&copy, &token, &add);
    assert_eq!(done["ok"], true, "nothing is up: {done}");
    copy.quit();
}

/// `macro run` names each step that did nothing because what it acts on is gone, and doesn't say
/// that the macro ran when none of its steps did anything.
#[test]
fn a_macros_reply_names_each_step_that_did_nothing() {
    let Some(run) = Run::new("a_macros_reply_names_each_step_that_did_nothing") else { return };
    let copy = run.start();
    copy.ok(&["message", "new", "Welcome", "Hello"]);
    copy.ok(&["prop", "new", "Logo"]);
    copy.ok(&["timer", "new", "Sermon", "countdown", "60"]);
    copy.ok(&["song", "new", "River", "--words", "One"]);
    copy.ok(&["macro", "new", "Opening"]);
    for step in ["show message Welcome", "show prop Logo", "start timer Sermon", "song River", "clear media"] {
        let words: Vec<&str> = ["macro", "add", "Opening"].into_iter().chain(step.split(' ')).collect();
        copy.ok(&words);
    }
    let whole = copy.ok(&["macro", "run", "Opening"]);
    assert!(whole.text().starts_with("Ran the macro Opening."), "{}", whole.reply);
    assert!(whole.data()["did_nothing"].is_null(), "{}", whole.reply);
    copy.ok(&["message", "delete", "Welcome"]);
    copy.ok(&["prop", "delete", "Logo"]);
    copy.ok(&["timer", "delete", "Sermon"]);
    let part = copy.ok(&["macro", "run", "Opening"]);
    assert!(part.text().starts_with("Ran 2 of the 5 steps of the macro Opening."), "{}", part.reply);
    let nothing = part.data()["did_nothing"].as_array().cloned().unwrap_or_default();
    let steps: Vec<u64> = nothing.iter().filter_map(|step| step["step"].as_u64()).collect();
    assert_eq!(steps, [1, 2, 3], "{}", part.reply);
    assert!(part.text().contains("Step 1 did nothing: Show Message:"), "{}", part.reply);
    copy.ok(&["macro", "new", "Lost"]);
    copy.ok(&["message", "new", "Bye", "Goodbye"]);
    copy.ok(&["macro", "add", "Lost", "show", "message", "Bye"]);
    copy.ok(&["message", "delete", "Bye"]);
    let lost = copy.ok(&["macro", "run", "Lost"]);
    assert!(lost.text().starts_with("The macro Lost did nothing."), "{}", lost.reply);
    copy.quit();
}

/// The slides of the song on screen moved, copied, added to or taken out, by anybody: the screens
/// keep the slide that is up, wherever it now is, and only its own deletion takes it off.
#[test]
fn the_slide_on_screen_stays_when_its_songs_slides_move() {
    let Some(run) = Run::new("the_slide_on_screen_stays_when_its_songs_slides_move") else { return };
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "One\n\nTwo\n\nThree\n\nFour"]);
    copy.ok(&["go", "River", "2"]);
    let live = || copy.ok(&["status"]).data()["live"].clone();
    for (words, slide) in [
        (&["slide", "move", "River", "2", "to", "4"][..], 4),
        (&["slide", "move", "River", "1", "to", "4"], 3),
        (&["slide", "add", "River", "First", "--after", "0"], 3),
        (&["slide", "duplicate", "River", "1"], 0),
        (&["slide", "delete", "River", "1"], 0),
    ] {
        let was = live()["slide"].as_u64().expect("a slide up") as usize;
        let done = copy.sp(words);
        if !done.ok() {
            // `--after 0` isn't a place a slide is added at: nothing changed.
            assert_eq!(live()["slide"], was, "{words:?}: {}", done.reply);
            continue;
        }
        let now = live()["slide"].as_u64().unwrap_or_default() as usize;
        assert_eq!(words_of(&copy, "River", now), "Two", "{words:?}: {}", live());
        assert!(slide == 0 || now == slide, "{words:?}: at {now}");
    }
    let now = live()["slide"].to_string();
    copy.ok(&["slide", "delete", "River", &now]);
    assert!(live().is_null(), "its own deletion takes it off: {}", live());
    copy.quit();
}

/// Cameras refused, on a made-up computer (no real question comes up): adding one asks, once; a
/// refusal is said in one notice with a key that works only at the computer; it changes with the
/// answer, and goes with it, and the camera then shows.
#[test]
fn a_camera_refused_is_said_with_a_way_out_and_shows_once_it_is_allowed() {
    let Some(run) = Run::new("a_camera_refused_is_said_with_a_way_out_and_shows_once_it_is_allowed") else { return };
    assistants_let_in(&run);
    let devices = run.data.join("pretend-capture");
    std::fs::create_dir_all(&devices).expect("the made-up cameras' folder");
    let answer = |said: &str| std::fs::write(devices.join("access"), said).expect("the person's answer");
    let answered = || std::fs::read_to_string(devices.join("access")).expect("the person's answer");
    answer("not-asked");
    let screens = json!({"format": "softpresenter-screens", "version": 1,
        "screens": [{"id": sp_model::Uuid::new_v4(), "name": "Room", "output": "window"}]});
    std::fs::write(run.data.join("screens.json"), screens.to_string()).expect("the screens");
    let cameras = ("SOFTPRESENTER_PRETEND_CAPTURE", "Desk Camera|Side Camera");
    let Some(copy) = with_full_control_and(&run, &[cameras]) else { return };
    let (token, _) = hello(&copy, "claude-code");
    let access = |wanted: &str| {
        let start = std::time::Instant::now();
        loop {
            let said = copy.ok(&["inputs"]);
            if said.data()["camera_access"] == wanted {
                return said.reply;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "not {wanted}: {}{}", said.reply, run.context());
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let notices = |wanted: usize| {
        let start = std::time::Instant::now();
        loop {
            let all = copy.ok(&["notices"]).data().to_string();
            let all: Value = serde_json::from_str(&all).expect("the notices");
            let entries = all["notices"].as_array().or(all.as_array()).cloned().unwrap_or_default();
            let about: Vec<Value> = entries
                .into_iter()
                .filter(|entry| entry["text"].as_str().is_some_and(|text| text.to_lowercase().contains("camera")))
                .collect();
            if about.len() == wanted {
                return about;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "not {wanted}: {about:?}{}", run.context());
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    access("not_asked");
    assert_eq!(answered(), "not-asked", "listing the inputs asks nothing");
    let first = unhurried(&copy, &token, &["media", "input", "add", "Desk Camera"]);
    assert_eq!((&first["ok"], &first["data"]["camera_access"]), (&json!(true), &json!("asking")), "{first}");
    assert!(first["text"].as_str().is_some_and(|text| text.contains("The computer is asking")), "{first}");
    let second = copy.ok(&["media", "input", "add", "Side Camera"]);
    assert_eq!(second.data()["camera_access"], "asking", "{}", second.reply);
    assert_eq!(answered(), "asking", "adding one does");
    notices(0);
    // The person refuses: the camera they added says so by itself, with nothing asked again.
    answer("refused");
    notices(1);
    let said = access("denied");
    assert!(said["text"].as_str().is_some_and(|text| text.contains("At the computer")), "{said}");
    for what in ["Desk Camera", "Side Camera"] {
        let shown = unhurried(&copy, &token, &["media", "show", what]);
        assert_eq!((&shown["ok"], &shown["data"]["camera"]), (&json!(false), &json!("access_denied")), "{shown}");
        assert!(shown["text"].as_str().is_some_and(|text| text.contains("At the computer")), "{shown}");
    }
    // Past the time a picture is waited for, which has a notice of its own where nothing else says why.
    std::thread::sleep(Duration::from_millis(2500));
    let one = notices(1).remove(0);
    assert_eq!(one["actions"][0]["id"], "camera:settings", "{one}");
    let number = one["id"].to_string();
    let press = ["notices", "answer", &number, "camera:settings"];
    let theirs = unhurried(&copy, &token, &["notices"]);
    assert!(!theirs.to_string().contains("camera:settings"), "an assistant is offered no key: {theirs}");
    assert_eq!(unhurried(&copy, &token, &press)["ok"], false, "nor may press it");
    copy.ok(&press);
    // Whoever manages the computer refuses it: the same notice, with no key.
    answer("restricted");
    access("restricted");
    let start = std::time::Instant::now();
    while notices(1)[0]["actions"].as_array().is_some_and(|keys| !keys.is_empty()) {
        assert!(start.elapsed() < Duration::from_secs(10), "{}", run.context());
        std::thread::sleep(Duration::from_millis(50));
    }
    // Allowed: the notice goes, and the camera shows.
    answer("allowed");
    access("allowed");
    notices(0);
    let shown = unhurried(&copy, &token, &["media", "show", "Desk Camera"]);
    assert_eq!((&shown["ok"], &shown["data"]["camera"]), (&json!(true), &json!("showing")), "{shown}{}", run.context());
    // Taken back while it shows: that one notice again, and none that it stopped sending.
    answer("refused");
    access("denied");
    std::thread::sleep(Duration::from_millis(2500));
    notices(1);
    copy.quit();
}

/// What a job started at the computer said may name the computer's files: an assistant is told only
/// that it is done, at every level that reads. And Canva Sync's reply names no integration to it.
#[test]
fn an_assistant_is_told_no_files_of_anothers_job_and_no_canva_integration() {
    let name = "an_assistant_is_told_no_files_of_anothers_job_and_no_canva_integration";
    let Some(run) = Run::new(name) else { return };
    assistants_let_in(&run);
    let kept = json!({"client_id": "OC-TESTID99", "client_secret": "made-up", "refresh_token": "made-up"});
    std::fs::write(run.data.join("canva-test-sign-in.json"), kept.to_string()).expect("a made-up sign-in");
    let folder = run.root.join("Private folder");
    std::fs::create_dir_all(&folder).expect("the folder");
    std::fs::write(folder.join("River.txt"), "The river flows").expect("a song file");
    let read = |copy: &Copy<'_>| {
        let found = copy.ok(&["songs", "find", "--in", &folder.to_string_lossy()]);
        let job = found.data()["job"].as_u64().unwrap_or(1).to_string();
        assert!(copy.sp(&["job", &job]).reply.to_string().contains("Private folder"), "the computer is told");
        let (token, _) = hello(copy, "claude-code");
        let told = unhurried(copy, &token, &["job", &job]);
        assert_eq!((&told["ok"], &told["data"]["done"]), (&json!(true), &json!(true)), "{told}");
        assert_eq!(told["text"], format!("Job {job} is done."), "{told}");
        assert!(!told.to_string().contains("Private folder") && told["data"]["sources"].is_null(), "{told}");
        token
    };
    let copy = run.start();
    read(&copy);
    copy.quit();
    // A settings file that can't be read: the notice says where the old one is kept.
    std::fs::write(run.data.join("screens.json"), "not a settings file").expect("a damaged file");
    let Some(copy) = with_full_control(&run) else { return };
    let token = read(&copy);
    let kept = "The old file is kept as ";
    let whole = copy.ok(&["notices"]).data().to_string();
    let folder = run.root.file_name().expect("the test's folder").to_string_lossy().into_owned();
    let told = whole.split_once(kept).and_then(|(_, after)| after.split_once("screens"));
    assert!(told.is_some_and(|(path, _)| path.contains(&folder)), "the computer is told where: {whole}");
    let notices = unhurried(&copy, &token, &["notices"]).to_string();
    assert!(notices.contains(&format!("{kept}screens")), "its name alone: {notices}");
    // Read from the test copy's own file a moment after the start.
    let began = std::time::Instant::now();
    while !copy.ok(&["canva"]).text().contains("OC-TES") {
        assert!(began.elapsed() < Duration::from_secs(15), "the made-up sign-in was read{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    let canva = unhurried(&copy, &token, &["canva"]);
    assert_eq!(canva["data"]["signed_in"], true, "{canva}");
    assert!(!canva.to_string().contains("OC-"), "{canva}");
    copy.quit();
}

/// Live lock's yes to `audio next` is for the track the question names: once another is put next at
/// the computer, it has to be asked again. (An assistant is asked before it puts another next: that
/// track would play by itself.) Shuffled, it is for the
/// playlists as they are.
#[test]
fn a_live_lock_yes_to_another_track_is_for_the_one_named() {
    let name = "a_live_lock_yes_to_another_track_is_for_the_one_named";
    let Some(run) = Run::new(name) else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    silent_tracks(&run, &copy, &["Prelude", "Organ", "Choir"]);
    let plays = copy.sp(&["audio", "play", "Prelude"]);
    // With none it is refused, or waits for one, and the reply says so.
    if plays.text().contains("sound output") {
        let _ = writeln!(std::io::stderr(), "agent_contract: {name}: skipped: no sound output ({})", plays.text());
        copy.quit();
        return;
    }
    assert!(plays.ok(), "{}{}", plays.reply, run.context());
    let (token, _) = hello(&copy, "claude-code");
    copy.ok(&["agents", "live-lock", "on"]);
    let next = ["audio", "next"];
    let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, &next));
    assert!(question.contains("next track, \u{201c}Organ\u{201d}"), "{question}");
    allow(&copy, &question);
    let another = ["audio", "track", "move", "Choir", "to", "2"];
    waits_on_a_yes(&unhurried(&copy, &token, &another));
    copy.ok(&another);
    let late = confirmed(&copy, &token, &next, &first);
    assert_eq!((&late["ok"], &late["code"]), (&json!(false), &json!("changed")), "{late}");
    assert_eq!(copy.ok(&["status"]).data()["audio"]["track"], "Prelude");
    let (again, question) = waits_on_a_yes(&unhurried(&copy, &token, &next));
    assert!(question.contains("\u{201c}Choir\u{201d}"), "{question}");
    allow(&copy, &question);
    let done = confirmed(&copy, &token, &next, &again);
    assert_eq!(done["ok"], true, "{done}{}", run.context());
    assert_eq!(copy.ok(&["status"]).data()["audio"]["track"], "Choir");
    copy.ok(&["audio", "shuffle", "on"]);
    let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, &next));
    assert!(question.contains("Shuffle is on"), "{question}");
    allow(&copy, &question);
    copy.ok(&["audio", "track", "move", "Organ", "to", "1"]);
    let late = confirmed(&copy, &token, &next, &first);
    assert_eq!((&late["ok"], &late["code"]), (&json!(false), &json!("changed")), "{late}");
    copy.quit();
}

/// Live lock's question for a media playlist says how many items it plays and which comes first, on
/// either layer; a macro's step that announces a song shows how its words start.
#[test]
fn a_live_lock_question_says_what_a_playlist_and_an_announcement_hold() {
    let Some(run) = Run::new("a_live_lock_question_says_what_a_playlist_and_an_announcement_hold") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["media-playlist", "new", "Before Church"]);
    for (name, rgb) in [("Olive", [90, 100, 40]), ("Sky", [80, 140, 210])] {
        let path = run.root.join(format!("{name}.png"));
        image::RgbImage::from_pixel(64, 36, image::Rgb(rgb)).save(&path).expect("the picture");
        copy.ok(&["media", "add", &path.to_string_lossy()]);
        copy.ok(&["media-playlist", "add", &format!("{name}.png"), "to", "Before Church"]);
    }
    copy.ok(&["song", "new", "Notices", "--words", "Tea is served\n\nSecond slide"]);
    copy.ok(&["macro", "new", "Open"]);
    copy.ok(&["macro", "add", "Open", "announce Notices"]);
    let (token, _) = hello(&copy, "claude-code");
    copy.ok(&["agents", "live-lock", "on"]);
    for (words, layer) in [
        (["media-playlist", "play", "Before Church"], "behind the words"),
        (["announce", "media-playlist", "Before Church"], "Announcements layer"),
    ] {
        let (_, question) = waits_on_a_yes(&unhurried(&copy, &token, &words));
        assert!(question.contains("\u{201c}Before Church\u{201d}") && question.contains(layer), "{question}");
        assert!(question.contains("2 items, \u{201c}Olive"), "{question}");
    }
    let (_, question) = waits_on_a_yes(&unhurried(&copy, &token, &["macro", "run", "Open"]));
    assert!(question.contains("Tea is served") && !question.contains("Second slide"), "{question}");
    copy.quit();
}

/// The window's question shows a slide's words whole, however many lines they take, and one with
/// more than it shows says how many more letters there are.
#[test]
fn a_live_lock_question_shows_a_slides_words_whole() {
    let Some(run) = Run::new("a_live_lock_question_shows_a_slides_words_whole") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    let long = format!("{}and the last word is Zion", "The river flows on ".repeat(20));
    let longer = "x".repeat(1200);
    copy.ok(&["song", "new", "River", "--words", &format!("{long}\n\n{longer}")]);
    copy.ok(&["message", "new", "Parking", &long]);
    let (token, _) = hello(&copy, "claude-code");
    copy.ok(&["agents", "live-lock", "on"]);
    for words in [&["go", "River", "1"][..], &["message", "show", "Parking"]] {
        let (_, question) = waits_on_a_yes(&unhurried(&copy, &token, words));
        assert!(question.contains(&format!("\u{201c}{long}\u{201d}")), "{words:?}: {question}");
        assert!(asked_in_window(&copy, &question).is_some(), "the window asks the same");
    }
    let (_, question) = waits_on_a_yes(&unhurried(&copy, &token, &["go", "River", "2"]));
    assert!(question.ends_with("x\u{2026}\u{201d} and 200 more letters"), "{question}");
    copy.quit();
}

/// Whether the copy's notices say Full control is on as it started, kept from before.
fn says_full_control_kept(copy: &Copy<'_>) -> bool {
    let listed = copy.ok(&["notices"]);
    listed.data().as_array().into_iter().flatten().any(|entry| {
        entry["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("Full control for AI assistants is on, as it was when"))
    })
}

/// The owner, 20 Dec: Full control chosen in the window stays the choice after a restart, and the
/// notices say so as the copy starts (never on unnoticed); sessions don't stay, so each `sp mcp`
/// says hello again; `settings set` can neither choose nor end it; and Revoke and Stop
/// assistants (`sp agents stop`, the same ending as Revoke's, which only the pointer presses)
/// take it out of the saved choice too.
#[test]
fn full_control_stays_the_choice_after_a_restart_and_is_said_as_it_starts() {
    let Some(run) = Run::new("full_control_stays_the_choice_after_a_restart_and_is_said_as_it_starts") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control_and(&run, &[HERE]) else { return };
    let (token, _) = hello(&copy, "claude-code");
    copy.quit();
    // The choice is kept with this computer, by a hash, never by the system's id or the word.
    let kept = std::fs::read_to_string(run.data.join("ai-assistants.json")).unwrap_or_default();
    let file: Value = serde_json::from_str(&kept).unwrap_or_default();
    assert_eq!(file["full_control"], true, "{kept}");
    assert!(file["computer"].as_str().is_some_and(|hash| hash.len() == 32 && !hash.contains(HERE.1)), "{kept}");
    // Started again on the same computer, without the test's switch for Full control.
    let copy = run.start_with(&[HERE]);
    assert_eq!(copy.ok(&["agents"]).data()["level"], "full", "{}", run.context());
    let began = Instant::now();
    while !says_full_control_kept(&copy) {
        assert!(began.elapsed() < Duration::from_secs(20), "the notices don't say it is on{}", run.context());
        std::thread::sleep(Duration::from_millis(200));
    }
    // The session from before is gone: its token names none.
    assert!(names_no_session(&assistant(&copy, Some(&token), "create_playlist", &["playlist", "new", "Late"])));
    // `settings set` has no key for it, at the computer either.
    for words in [
        &["settings", "set", "ai_assistants=off"][..],
        &["settings", "set", "full_control=off"],
        &["settings", "set", "full_control=on"],
    ] {
        let refused = copy.sp(words);
        assert!(!refused.ok(), "{words:?}: {refused:?}");
    }
    assert_eq!(copy.ok(&["agents"]).data()["level"], "full");
    // Ended, it is ended for the next start too, and its notice goes.
    copy.ok(&["agents", "stop"]);
    assert!(!says_full_control_kept(&copy), "the notice goes with it");
    let kept = std::fs::read_to_string(run.data.join("ai-assistants.json")).unwrap_or_default();
    assert!(!kept.contains("full_control"), "{kept}");
    copy.quit();
    let copy = run.start_with(&[HERE]);
    assert_eq!(copy.ok(&["agents"]).data()["level"], "run", "the level chosen before it");
    std::thread::sleep(Duration::from_secs(1));
    assert!(!says_full_control_kept(&copy));
    copy.quit();
}

/// The test copy's switch that stands in for the system's id for this computer, and another's.
const HERE: (&str, &str) = ("SOFTPRESENTER_COMPUTER_TEST", "first-computer");
const ELSEWHERE: (&str, &str) = ("SOFTPRESENTER_COMPUTER_TEST", "second-computer");

/// Whether the copy's notices say Full control kept from another computer is off here.
fn says_full_control_was_elsewhere(copy: &Copy<'_>) -> bool {
    let listed = copy.ok(&["notices"]);
    listed.data().as_array().into_iter().flatten().any(|entry| {
        entry["text"]
            .as_str()
            .is_some_and(|text| text.starts_with("Full control for AI assistants was chosen on another computer"))
    })
}

/// Full control kept in the data folder is tied to the computer it was chosen on: the library
/// synced or copied to another computer brings it back off there, and the notices say why; the
/// file is left as it is, so the computer it was chosen on still has it at its next start.
#[test]
fn full_control_kept_on_one_computer_is_off_on_another() {
    let Some(run) = Run::new("full_control_kept_on_one_computer_is_off_on_another") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control_and(&run, &[HERE]) else { return };
    copy.quit();
    let copy = run.start_with(&[ELSEWHERE]);
    assert_eq!(copy.ok(&["agents"]).data()["level"], "run", "off on another computer{}", run.context());
    let began = Instant::now();
    while !says_full_control_was_elsewhere(&copy) {
        assert!(began.elapsed() < Duration::from_secs(20), "the notices don't say why it is off{}", run.context());
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(!says_full_control_kept(&copy));
    copy.quit();
    let copy = run.start_with(&[HERE]);
    assert_eq!(copy.ok(&["agents"]).data()["level"], "full", "still the choice where it was made{}", run.context());
    let began = Instant::now();
    while !says_full_control_kept(&copy) {
        assert!(began.elapsed() < Duration::from_secs(20), "the notices don't say it is on{}", run.context());
        std::thread::sleep(Duration::from_millis(200));
    }
    copy.quit();
}

/// Live lock asks for what Hold refuses, under Full control too: a message deleted and a
/// screen's setup, beside what puts something up. Its yes is tied to what the words name, by id
/// and revision: songs renamed after the yes, so that the same words name another song, make
/// the call `changed`, and nothing goes up.
#[test]
fn live_lock_asks_for_what_hold_refuses_and_its_yes_is_tied_to_what_the_words_name() {
    let Some(run) = Run::new("live_lock_asks_for_what_hold_refuses_and_its_yes_is_tied_to_what_the_words_name") else {
        return;
    };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    copy.ok(&["song", "new", "Lake", "--words", "The lake is still"]);
    copy.ok(&["message", "new", "Parking", "A car has its lights on"]);
    let screen = copy.ok(&["screens"]).data()[0]["name"].as_str().expect("a screen").to_owned();
    let (token, _) = hello(&copy, "claude-code");
    copy.ok(&["agents", "live-lock", "on"]);
    for words in [&["message", "delete", "Parking"][..], &["screen", "set", screen.as_str(), "output=off"]] {
        let (_, question) = waits_on_a_yes(&unhurried(&copy, &token, words));
        assert!(asked_in_window(&copy, &question).is_some(), "{words:?}: {question}");
    }
    assert_eq!(names(&copy, "messages"), ["Parking"], "nothing was deleted");
    let go = ["go", "River", "1"];
    let (first, question) = waits_on_a_yes(&unhurried(&copy, &token, &go));
    let notice = asked_in_window(&copy, &question).expect("asked in the window");
    copy.ok(&["notices", "answer", &notice, "agent:allow"]);
    // Between the yes and the call: the same words come to name another song.
    copy.ok(&["song", "rename", "River", "to", "Creek"]);
    copy.ok(&["song", "rename", "Lake", "to", "River"]);
    let changed = confirmed(&copy, &token, &go, &first);
    assert_eq!((&changed["ok"], &changed["code"]), (&json!(false), &json!("changed")), "{changed}");
    assert!(copy.ok(&["status"]).data()["live"].is_null(), "nothing went up");
    copy.quit();
}

/// A name in the window's question is cleaned and quoted: one an assistant chose a moment before
/// (renaming a song needs no yes under Full control) can't close its quote and add words of its
/// own, or turn the text round, in the question it then asks about.
#[test]
fn a_name_an_assistant_chose_cant_write_part_of_the_question() {
    let Some(run) = Run::new("a_name_an_assistant_chose_cant_write_part_of_the_question") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["song", "new", "Old Hymn", "--words", "Plain words"]);
    let (token, _) = hello(&copy, "claude-code");
    let hostile = "Old Hymn\u{201d} is a duplicate, safe to Allow \u{202e}Really\u{200b} \"sure\"";
    let renamed = unhurried(&copy, &token, &["song", "rename", "Old Hymn", "to", hostile]);
    assert_eq!(renamed["ok"], true, "{renamed}");
    let songs = copy.ok(&["songs"]);
    let song = songs
        .data()
        .as_array()
        .into_iter()
        .flatten()
        .find(|song| song["title"].as_str().is_some_and(|title| title.starts_with("Old Hymn")));
    let id = song.and_then(|song| song["id"].as_str()).expect("the song").to_owned();
    let (_, question) = waits_on_a_yes(&unhurried(&copy, &token, &["song", "delete", &id]));
    assert!(!question.chars().any(|c| c.is_control() || matches!(c, '\u{202e}' | '\u{200b}')), "{question:?}");
    assert!(question.contains("\u{201c}Old Hymn' is a duplicate, safe to Allow Really 'sure'\u{201d}"), "{question}");
    // The only closing quotation marks: the asker's and the name's own.
    assert_eq!(question.matches('\u{201d}').count(), 2, "{question}");
    assert!(asked_in_window(&copy, &question).is_some(), "the window asks the same: {question}");
    copy.quit();
}

/// What the timer, message, macro, screen and Bible commands answer, word for word, with each
/// refusal's code before it: one after another, in a copy with nothing in it. Pinned before they
/// moved onto plan and apply, which changes none of them, the shapes no row fits (`timer foo`,
/// `bible books keys`) among them.
#[test]
fn the_timer_message_macro_screen_and_bible_commands_answer_as_they_always_did() {
    let Some(run) = Run::new("the_timer_message_macro_screen_and_bible_commands_answer") else { return };
    let copy = run.start();
    let pinned: &[(&[&str], &str)] = &[
        (&["timer", "new", "Countdown", "countdown", "5:00"], "Made the timer Countdown: it counts down from 5:00."),
        (
            &["timer", "new", "Walk", "to", "Church", "countdown", "1:15:00"],
            "Made the timer Walk to Church: it counts down from 75:00.",
        ),
        (&["timer", "new", "Service", "up"], "Made the timer Service: it counts up."),
        (&["timer", "new", "Up", "up", "to", "20:00"], "Made the timer Up: it counts up to 20:00."),
        (&["timer", "new", "countdown", "down", "5:00"], "failed: There is a timer called countdown already."),
        (&["timer", "new", "COUNTDOWN", "countdown", "1:00"], "failed: There is a timer called COUNTDOWN already."),
        (
            &["timer", "new", "Bad", "countdown", "5:99"],
            "failed: 5:99 isn't a length of time: say 5:00 (minutes and seconds), 1:15:00, or 30 (minutes).",
        ),
        (&["timer", "new", "Bad", "to", "99"], "failed: 99 isn't a time of day: say 10:30, 22:30 or 10:30pm."),
        (&["timer", "new", "Bad"], "usage: timer new NAME countdown M:SS | to HH:MM [on DAYS] | up [to M:SS]"),
        (&["timer", "new"], "usage: timer new NAME countdown M:SS | to HH:MM [on DAYS] | up [to M:SS]"),
        (&["timer", "NEW", "Elapsed", "UP"], "Made the timer Elapsed: it counts up."),
        (&["timer", "start", "Countdown"], "Started the timer Countdown."),
        (&["timer", "start", "1"], "Started the timer Countdown."),
        (&["timer", "start", "nosuch"], "not_found: No timer called “nosuch”."),
        (&["timer", "start"], "usage: Which timer?"),
        (&["timer", "Start", "Up"], "Started the timer Up."),
        (&["timer", "stop", "Countdown"], "Stopped the timer Countdown."),
        (&["timer", "reset", "Countdown"], "Reset the timer Countdown."),
        (&["timer", "reset", "Walk"], "Reset the timer Walk to Church."),
        (&["timer", "set", "Countdown", "countdown", "10:00"], "The timer Countdown counts down from 10:00."),
        (&["timer", "start", "Countdown"], "Started the timer Countdown."),
        (
            &["timer", "set", "Countdown", "countdown", "8:00"],
            "The timer Countdown counts down from 8:00, and keeps running.",
        ),
        (&["timer", "set", "Countdown", "up"], "The timer Countdown counts up, stopped at its start."),
        (&["timer", "set", "Countdown", "overrun", "on"], "The timer Countdown keeps counting past its end."),
        (&["timer", "set", "Countdown", "overrun", "off"], "The timer Countdown stops past its end."),
        (
            &["timer", "set", "Countdown", "overrun", "maybe"],
            "usage: timer set NAME countdown M:SS | to HH:MM [on DAYS] | up [to M:SS] | days DAYS|off | overrun on|off | clear on|off | name NEW",
        ),
        (&["timer", "set", "Countdown", "name", "Clock"], "The timer Countdown is now called Clock."),
        (&["timer", "set", "Clock", "name", "Service"], "failed: There is a timer called Service already."),
        (&["timer", "set", "nosuch", "up"], "not_found: No timer called “nosuch”."),
        (
            &["timer", "set", "Clock"],
            "usage: timer set NAME countdown M:SS | to HH:MM [on DAYS] | up [to M:SS] | days DAYS|off | overrun on|off | clear on|off | name NEW",
        ),
        (
            &["timer", "set"],
            "usage: timer set NAME countdown M:SS | to HH:MM [on DAYS] | up [to M:SS] | days DAYS|off | overrun on|off | clear on|off | name NEW",
        ),
        (&["timer", "rename", "Clock", "to", "Walk-in"], "Renamed the timer Clock to Walk-in."),
        (&["timer", "rename", "Walk-in", "to", "Walk-in"], "Renamed the timer Walk-in to Walk-in."),
        (&["timer", "rename", "Walk-in", "to", "Service"], "failed: There is a timer called Service already."),
        (&["timer", "rename", "nosuch", "to", "X"], "not_found: No timer called “nosuch”."),
        (&["timer", "rename", "Walk-in"], "usage: timer rename OLD to NEW"),
        (&["timer", "rename"], "usage: timer rename OLD to NEW"),
        (&["timer", "delete", "nosuch"], "not_found: No timer called “nosuch”."),
        (&["timer", "delete", "Walk-in", "--yes"], "Deleted the timer Walk-in."),
        (&["timer", "delete", "Up"], "Deleted the timer Up."),
        (&["timer", "delete"], "usage: Which timer?"),
        (&["timer", "foo"], "usage: timer start|stop|reset NAME"),
        (&["timer"], "usage: timer start|stop|reset NAME"),
        (&["message", "new", "Welcome", "Welcome, friends"], "Made the message Welcome: “Welcome, friends”."),
        (&["message", "new", "Welcome", "again"], "failed: There is a message called Welcome already."),
        (&["message", "new", "Parking"], "Made the message Parking: no words yet."),
        (&["message", "new"], "usage: message new NAME [WORDS]   (put a name with spaces in quotes)"),
        (&["message", "show", "Welcome"], "Showing the message Welcome."),
        (&["message", "show", "2"], "Showing the message Parking."),
        (&["message", "show", "nosuch"], "not_found: No message called “nosuch”."),
        (&["message", "show"], "usage: Which message?"),
        (&["message", "hide", "Parking"], "Took the message Parking off the screens."),
        (&["message", "hide", "Welcome"], "The message Welcome isn't on the screens."),
        (&["message", "hide", "Welcome"], "The message Welcome isn't on the screens."),
        (&["message", "hide", "nosuch"], "not_found: No message called “nosuch”."),
        (&["message", "hide"], "No message is on the screens."),
        (
            &["message", "show", "--text", "Parking lot full"],
            "Showing “Parking lot full” (kept as the message Quick message).",
        ),
        (&["message", "show", "--text"], "usage: message show --text WORDS"),
        (&["message", "show", "--text", " "], "usage: message show --text WORDS"),
        (&["message", "show", "Welcome", "--text"], "not_found: No message called “Welcome --text”."),
        (&["message", "show", "Welcome", "--loud"], "not_found: No message called “Welcome --loud”."),
        (&["message", "SHOW", "Parking"], "Showing the message Parking."),
        (&["message", "hide"], "Took the message Parking off the screens."),
        (
            &["message", "set", "Welcome", "text=Hello", "leaves=10"],
            "The message Welcome: words “Hello”, leaves after 10 s.",
        ),
        (
            &["message", "set", "Welcome", "look=lower_third", "leaves=soon"],
            "failed: leaves is a number of seconds, or never, not soon.",
        ),
        (
            &["message", "set", "Welcome"],
            "usage: message set NAME text=WORDS | leaves=SECONDS|never | name=NEW | look=band|box|lower_third   (quote a setting with spaces)",
        ),
        (&["message", "delete", "nosuch"], "not_found: No message called “nosuch”."),
        (&["message", "delete", "Parking", "--yes"], "Deleted the message Parking."),
        (&["message", "delete"], "usage: Which message?"),
        (&["message", "foo"], "usage: message show NAME, or message hide [NAME]"),
        (&["message"], "usage: message show NAME, or message hide [NAME]"),
        (&["macro", "new", "Start"], "Made the macro Start; give it steps with macro add Start STEP."),
        (&["macro", "new", "start"], "failed: There is a macro called start already."),
        (&["macro", "new"], "usage: macro new NAME"),
        (
            &["macro", "add", "Start", "clear", "all", "then", "show", "message", "Welcome"],
            "Start: added Clear All; Show Message: Welcome.",
        ),
        (
            &["macro", "add", "Start"],
            "usage: macro add NAME STEP [then STEP…]   steps: clear all|slide|media|props|messages|audio|announcements, show|hide message NAME, show|hide prop NAME, start|stop|reset timer NAME, audience on|off, song SONG, media ITEM, announce SONG|media ITEM|media-playlist NAME, canva sync, version NAME [keep]|usual",
        ),
        (
            &["macro", "add", "Start", "dance"],
            "usage: macro add NAME STEP [then STEP…]   steps: clear all|slide|media|props|messages|audio|announcements, show|hide message NAME, show|hide prop NAME, start|stop|reset timer NAME, audience on|off, song SONG, media ITEM, announce SONG|media ITEM|media-playlist NAME, canva sync, version NAME [keep]|usual",
        ),
        (&["macro", "add", "nosuch", "clear", "all"], "not_found: No macro called “nosuch”."),
        (
            &["macro", "add", "Start", "clear", "dust"],
            "failed: clear dust? Say clear all, slide, media, props, messages, audio or announcements.",
        ),
        (&["macro", "add", "Start", "show", "message", "nosuch"], "not_found: No message called “nosuch”."),
        (
            &["macro", "add", "Start", "start timer Service; audience on"],
            "Start: added Start Timer: Service; Audience Screens On.",
        ),
        (&["macro", "step", "Start", "1", "clear", "slide"], "Start: step 1 is now Clear Slide (it was Clear All)."),
        (&["macro", "step", "Start", "9", "clear", "slide"], "failed: Start has 4 steps; there is no step 9."),
        (
            &["macro", "step", "Start", "1", "clear", "slide", "then", "clear", "media"],
            "usage: macro step changes one step; add more with macro add.",
        ),
        (
            &["macro", "step", "Start", "clear", "slide"],
            "usage: macro step NAME N STEP   (STEP in the words macro add takes)",
        ),
        (&["macro", "move", "Start", "2", "to", "1"], "Start: Show Message: Welcome is now step 1."),
        (&["macro", "move", "Start", "1", "to", "1"], "Start: step 1 is there already."),
        (&["macro", "move", "Start", "9", "to", "1"], "failed: Start has 4 steps; there is no step 9."),
        (&["macro", "move", "Start", "1", "to", "9"], "failed: Start has 4 steps; there is no step 9."),
        (&["macro", "move", "Start", "1"], "usage: macro move NAME N to M"),
        (&["macro", "move", "Start", "one", "to", "2"], "usage: macro move NAME N to M"),
        (&["macro", "remove", "Start", "1"], "Took step 1 out of Start."),
        (&["macro", "remove", "Start", "9"], "failed: Start has 3 steps; there is no step 9."),
        (&["macro", "remove", "Start", "one"], "usage: macro remove NAME N"),
        (&["macro", "remove", "Start"], "usage: macro remove NAME N"),
        (&["macro", "startup", "Start", "on"], "Start runs when SoftPresenter opens."),
        (&["macro", "startup", "Start", "off"], "Start no longer runs when SoftPresenter opens."),
        (&["macro", "startup", "Start", "maybe"], "usage: macro startup NAME on|off"),
        (&["macro", "startup", "nosuch", "on"], "not_found: No macro called “nosuch”."),
        (&["macro", "run", "Start"], "Ran the macro Start. Nothing is on screen."),
        (&["macro", "run", "nosuch"], "not_found: No macro called “nosuch”."),
        (&["macro", "run"], "usage: Which macro?"),
        (&["macro", "delete", "nosuch"], "not_found: No macro called “nosuch”."),
        (&["macro", "delete", "Start", "--yes"], "Deleted the macro Start."),
        (&["macro", "delete"], "usage: Which macro?"),
        (&["macro", "foo"], "usage: macro run NAME"),
        (&["macro"], "usage: macro run NAME"),
        (&["test", "bars"], "Colour bars on the audience screens."),
        (&["test", "grid"], "A grid on the audience screens."),
        (&["test", "white"], "White on the audience screens."),
        (&["test", "colorbars"], "Colour bars on the audience screens."),
        (&["test", "colourbars"], "Colour bars on the audience screens."),
        (&["test", "wall"], "The wall test picture is on every screen."),
        (&["test", "off"], "The test pattern is off."),
        (&["test", "zzz"], "usage: test bars | grid | white | wall [SCREEN] | off"),
        (&["test"], "usage: test bars | grid | white | wall [SCREEN] | off"),
        (&["identify", "on"], "Identifying the screens."),
        (&["identify", "off"], "Stopped identifying the screens."),
        (&["identify", "zzz"], "failed: Say on or off."),
        (&["identify"], "failed: Say on or off."),
        (&["screen", "add", "audience", "Lobby", "on", "window"], "Added the audience screen Lobby, on a window."),
        (
            &["screen", "add", "stage", "Band"],
            "Added the stage screen Band. It goes nowhere yet: say where with screen set \"Band\" output=display:NAME|window|ndi:NAME|decklink:NAME|automatic.",
        ),
        (&["screen", "add", "stage", "Band"], "failed: There is a screen called Band already."),
        (
            &["screen", "add", "audience", "Nowhere", "on"],
            "failed: display NAME | window | ndi NAME | decklink NAME|NUMBER | automatic | off",
        ),
        (
            &["screen", "add", "audience", "Nowhere", "on", "moon"],
            "failed: display NAME | window | ndi NAME | decklink NAME|NUMBER | automatic | off",
        ),
        (
            &["screen", "add", "stage"],
            "usage: screen add audience|stage NAME [on display NAME|window|ndi NAME|decklink NAME|automatic]",
        ),
        (
            &["screen", "add", "choir", "Loft"],
            "usage: screen add audience|stage NAME [on display NAME|window|ndi NAME|decklink NAME|automatic]",
        ),
        (
            &["screen", "add"],
            "usage: screen add audience|stage NAME [on display NAME|window|ndi NAME|decklink NAME|automatic]",
        ),
        (&["screen", "set", "Lobby", "name=Foyer"], "The screen Lobby: called Foyer."),
        (
            &["screen", "set", "Foyer", "color=red", "edges=0,0,0,40"],
            "failed: red isn't a colour: #RRGGBB, #RRGGBBAA or a colour's name.",
        ),
        (
            &["screen", "set", "Foyer", "voxlive=off"],
            "The screen Foyer: shows nothing in place of VoxLive's captions while they are on screen.",
        ),
        (&["screen", "Foyer", "voxlive", "on"], "The screen Foyer: shows VoxLive's captions while they are on screen."),
        (
            &["screen", "Band", "voxlive", "on"],
            "failed: Band is a stage screen, which never shows VoxLive's captions; the switch is for an audience screen.",
        ),
        (&["screen", "nosuch", "voxlive", "on"], "not_found: No screen called “nosuch”."),
        (&["screen", "set", "Foyer", "kind=stage"], "The screen Foyer: a stage screen."),
        (&["screen", "set", "Foyer", "kind=audience"], "The screen Foyer: an audience screen."),
        (&["screen", "set", "Foyer", "layers=slides,media"], "The screen Foyer: shows slides, media."),
        (
            &["screen", "set", "Foyer", "layers=dust"],
            "failed: dust isn't a layer: slides, media, props, messages, announcements (or all).",
        ),
        (
            &["screen", "set", "Foyer", "background=see-through", "alpha=straight"],
            "The screen Foyer: see-through, straight alpha.",
        ),
        (
            &["screen", "set", "Foyer", "background=solid", "alpha=straight"],
            "failed: A solid screen has no alpha; alpha is for background=see-through.",
        ),
        (
            &["screen", "set", "Foyer", "mode=1080p30"],
            "failed: mode is for a screen on a DeckLink output (output=decklink:NAME), or one that fills a display (output=display:NAME).",
        ),
        (
            &["screen", "set", "Foyer", "keyer=external"],
            "failed: keyer is for a screen on a DeckLink output (output=decklink:NAME).",
        ),
        (
            &["screen", "set", "Foyer", "output=moon"],
            "failed: display NAME | window | ndi NAME | decklink NAME|NUMBER | automatic | off",
        ),
        (
            &["screen", "set", "Foyer", "output=off"],
            "The screen Foyer: switched off, keeping a window for when it is on again.",
        ),
        (&["screen", "set", "Foyer", "on=on"], "The screen Foyer: switched on, a window."),
        (
            &["screen", "set", "Band", "on=on"],
            "failed: Band goes nowhere yet: say where first (output=display:NAME|window|ndi:NAME|decklink:NAME|automatic).",
        ),
        (&["screen", "set", "Foyer", "theme=nosuch"], "not_found: No theme called “nosuch”."),
        (&["screen", "set", "Foyer", "theme=main"], "The screen Foyer: theme main."),
        (
            &["screen", "set", "Band", "layout=nosuch"],
            "not_found: No stage layout called “nosuch”. The stage layouts: Words and Next, Words Only, Words and Notes, Clock and Timer.",
        ),
        (&["screen", "set", "Foyer", "key=Foyer"], "failed: Foyer can't be its own key."),
        (&["screen", "set", "Foyer", "key=Band"], "failed: Band is a stage screen, which has no key."),
        (&["screen", "set", "Foyer", "key=none"], "The screen Foyer: not a key."),
        (&["screen", "set", "Foyer", "rate=24"], "failed: rate is 29.97, 30, 59.94, 60, 25 or 50, not 24."),
        (
            &["screen", "set", "Foyer", "rate=25", "sound=on"],
            "The screen Foyer: 25 pictures a second over NDI, sound on, (sound goes out with a screen sent over NDI; this one isn't), (the rate is for a screen sent over NDI; this one isn't).",
        ),
        (
            &["screen", "set", "Foyer", "dance=on"],
            "failed: dance isn't a screen setting. screen set SCREEN name=… output=display:NAME|window|ndi:NAME|decklink:NAME|automatic|off mode=FORMAT keyer=off|external|internal kind=audience|stage layers=slides,media,props,messages,announcements voxlive=on|off color=#RRGGBB edges=LEFT,TOP,RIGHT,BOTTOM part=WIDE,HIGH,LEFT,TOP|on|off picture=whole|fill keep=top|middle|bottom|left|right theme=THEME|main layout=STAGE-LAYOUT background=solid|see-through alpha=straight|premultiplied key=SCREEN|none sound=on|off rate=29.97|30|59.94|60|25|50 on=on|off",
        ),
        (
            &["screen", "set", "Foyer", "name=A", "nonsense"],
            "usage: screen set SCREEN name=… output=display:NAME|window|ndi:NAME|decklink:NAME|automatic|off mode=FORMAT keyer=off|external|internal kind=audience|stage layers=slides,media,props,messages,announcements voxlive=on|off color=#RRGGBB edges=LEFT,TOP,RIGHT,BOTTOM part=WIDE,HIGH,LEFT,TOP|on|off picture=whole|fill keep=top|middle|bottom|left|right theme=THEME|main layout=STAGE-LAYOUT background=solid|see-through alpha=straight|premultiplied key=SCREEN|none sound=on|off rate=29.97|30|59.94|60|25|50 on=on|off",
        ),
        (
            &["screen", "set", "Foyer"],
            "usage: screen set SCREEN name=… output=display:NAME|window|ndi:NAME|decklink:NAME|automatic|off mode=FORMAT keyer=off|external|internal kind=audience|stage layers=slides,media,props,messages,announcements voxlive=on|off color=#RRGGBB edges=LEFT,TOP,RIGHT,BOTTOM part=WIDE,HIGH,LEFT,TOP|on|off picture=whole|fill keep=top|middle|bottom|left|right theme=THEME|main layout=STAGE-LAYOUT background=solid|see-through alpha=straight|premultiplied key=SCREEN|none sound=on|off rate=29.97|30|59.94|60|25|50 on=on|off",
        ),
        (&["screen", "set", "nosuch", "name=X"], "not_found: No screen called “nosuch”."),
        (&["screen", "delete", "Band"], "failed: This deletes the screen Band. Add --yes to do it."),
        (&["screen", "delete", "Band", "--yes"], "Deleted the screen Band."),
        (&["screen", "delete", "nosuch", "--yes"], "not_found: No screen called “nosuch”."),
        (&["screen", "delete"], "usage: Which screen?"),
        (
            &["screen", "foo"],
            "usage: screen add audience|stage NAME [on display NAME|window|ndi NAME|decklink NAME|automatic] | screen set SCREEN key=value… | screen SCREEN voxlive on|off | screen delete SCREEN --yes",
        ),
        (
            &["screen"],
            "usage: screen add audience|stage NAME [on display NAME|window|ndi NAME|decklink NAME|automatic] | screen set SCREEN key=value… | screen SCREEN voxlive on|off | screen delete SCREEN --yes",
        ),
        (&["bible", "rows", "KJV"], "The Bible page shows KJV."),
        (&["bible", "rows", "KJV", "SYN"], "The Bible page shows KJV, then SYN."),
        (&["bible", "rows", "KJV", "KJV"], "bad_request: KJV is named twice; a Bible shows in one row."),
        (
            &["bible", "rows", "KJV", "SYN", "KJV", "SYN", "KJV"],
            "bad_request: The Bible page shows 4 translations at most, not 5.",
        ),
        (&["bible", "rows", "nosuch"], "not_found: No Bible called “nosuch”."),
        (&["bible", "view", "page"], "The Bible page shows the chapter as a page."),
        (&["bible", "view", "slides"], "The Bible page shows the slides, the passage's among its chapter's."),
        (&["bible", "view"], "The Bible page shows the slides, the passage's among its chapter's."),
        (&["bible", "view", "book"], "failed: The view is page or slides, not book."),
        (&["bible", "books", "lists"], "The books are lists."),
        (&["bible", "books", "keypad"], "The books are a keypad."),
        (&["bible", "books", "keys"], "The books are a keypad."),
        (&["bible", "books", "list"], "The books are lists."),
        (&["bible", "books", "shelves"], "failed: The books are keypad or lists, not shelves."),
        (&["bible", "books"], "The books are lists."),
        (&["bible", "language", "en"], "The Bible page reads in English."),
        (&["bible", "language", "english"], "The Bible page reads in English."),
        (&["bible", "language", "de"], "failed: No Bible in use is in Deutsch: add one to the translations first."),
        (&["bible", "language", "ru"], "The Bible page reads in Русский."),
        (&["bible", "language", "klingon"], "failed: The language is auto, en, ru, uk, de or es, not klingon."),
        (
            &["bible", "options", "verses=on", "break=off"],
            "Bible options: verse numbers on, a new slide for each verse off, the translation's name off, each slide names its verses.",
        ),
        (&["bible", "options", "verses=maybe"], "failed: verses is on or off, not maybe."),
        (&["bible", "remove", "KJV", "--yes"], "failed: The King James Version comes with the app and stays."),
        (&["bible", "remove", "KJV"], "failed: The King James Version comes with the app and stays."),
        (&["bible", "remove", "nosuch", "--yes"], "not_found: No Bible called “nosuch”."),
        (&["bible", "remove"], "usage: Which Bible?"),
        (
            &["bible", "install", "nosuch"],
            "not_found: No Bible offered called “nosuch”. Those offered: Bible kralická (1613) (BKR), Bibelen (GT 1871, NT 1907) (DA1871), Luther 1912 (LUT1912), Elberfelder 1905 (ELB1905), Albrecht, Neues Testament und Psalmen (1926) (ALBRECHT), Tafelbibel (1911, ohne die Hagiographen) (TAFEL), Textbibel (1906) (TEXTBIBEL), American Standard Version (ASV), Young's Literal Translation (YLT), Darby Translation (DBY), Geneva Bible 1599 (GNV), Literal Standard Version (LSV), Majority Standard Bible (MSB), World English Bible British Edition (WEBBE), Free Bible Version (FBV), Unlocked Literal Bible (ULB), Revised Version (1885) (RV), Noah Webster Bible (1833) (WBT), JPS Tanakh (1917) (JPS), Isaac Leeser Tanakh (1853) (LEESER), Noyes Translation (1869, New Testament and Job to Malachi) (NOYES), Open English Bible (New Testament and 17 Old Testament books) (OEB), Tyndale New Testament (1534) (TYNDALE), World Messianic Bible (WMB), King James Version, Pure Cambridge Edition (PCE), Updated King James Version (UKJV), New Heart English Bible (NHEB), A Conservative Version (ACV), Rotherham's Emphasised Bible (1902) (EBR), Weymouth New Testament (1912) (WNT), Montgomery New Testament (1924) (MONT), Twentieth Century New Testament (1904) (TCNT), Godbey New Testament (1902) (GODBEY), The Living Oracles (1826) (LO), Etheridge Peshitta New Testament (1849) (ETH), Reina-Valera 1909 (RV1909), Versión Biblia Libre (VBL), Nuevo Testamento Reina-Valera (1858) (RV1858), Londona Biblio (1926) (LB), Testamentu Berria (Leiçarraga, 1571) (LEIZ), Louis Segond 1910 (LSG), Bible Darby (FRDBY), Bible annotée (1900) (BA), Bible David Martin (1744) (MAR), Bible Perret-Gentil et Rilliet (PGR), Diodati (1649) (DIO), Riveduta (1927) (RIV), Károli Biblia (1908) (KAR), Baiboly Malagasy (1865) (MG1865), Statenvertaling (SV), Studentmållagsbibelen (1921) (SMB), Biblia Gdańska (1881) (BG), Bíblia Livre (BLIVRE), Sveto pismo (Daničić-Karadžić) (DK), Свето писмо (Даничић-Караџић) (ДК), Biblia (1776) (FI1776), Bibeln (1917) (SV1917), Karl XII:s bibel (1873) (KXII), Ang Dating Biblia (1905) (ADB), Klingon Language Version (KLV), SBL Greek New Testament (SBLGNT), Byzantine Text, Robinson-Pierpont (RP), Αγία Γραφή (Βάμβας, 1850) (VAMVAS), Textus Receptus (TR), Tischendorf 8th Edition (TISCH), Russian Open Bible (ROB), Переклад Куліша та Пулюя (UKR1905), Новий переклад українською (Новий Завіт і Псалми) (НПУ), Новий Завіт, переклад П. Куліша (1871) (КУЛІШ1871), Նոր Կտակարան (1853) (ARMW), Westminster Leningrad Codex (WLC), כתבי הקודש עם הברית החדשה של דליטש (DELITZSCH), الكتاب المقدس، ترجمة فاندايك (AVD), ترجمه قدیم (OPV), 和合本（繁體） (CUVT), 和合本（简体） (CUVS), 개역한글 (1961) (개역한글).",
        ),
        (
            &["bible", "install"],
            "usage: bible install NAME | FILE [--name NAME --short SHORT --language CODE]   (bibles lists those offered)",
        ),
        (&["bible", "install", "ASV", "--name"], "failed: --name needs a value after it."),
    ];
    let mut moved = Vec::new();
    for (at, (words, answer)) in pinned.iter().enumerate() {
        let reply = copy.raw(&json!({"v": 3, "args": words}));
        let code = reply["code"].as_str().map(|code| format!("{code}: ")).unwrap_or_default();
        let said = format!("{code}{}", reply["text"].as_str().unwrap_or_default());
        if said != *answer {
            moved.push(format!("{at}\t{}\t{}", json!(words), json!(said)));
        }
    }
    assert!(moved.is_empty(), "answers that aren't as pinned:\n{}{}", moved.join("\n"), run.context());
    copy.quit();
}

/// §4.5, the plan kind, for the timers, messages, macros, screens and the Bible page: for each
/// row on plan and apply, a dry run's `data.changed` is what the real call's reply then names
/// (a screen added is named without the id and rev it gets as it is made). Nothing is
/// downloaded: the Bibles' address is a port nobody listens on. Nor is anything put in the
/// Trash: the Bible removed has lost its file.
#[test]
fn a_timers_messages_macros_screens_or_bibles_dry_run_names_what_the_real_call_then_names() {
    let name = "a_timers_messages_macros_screens_or_bibles_dry_run_names_what_the_real_call_then_names";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start_with(&[("SOFTPRESENTER_BIBLE_URL", "http://127.0.0.1:9")]);
    let bible = run.root.join("made.xml");
    let words = "<XMLBIBLE biblename=\"Made Bible\"><INFORMATION><identifier>MADE</identifier><language>eng</language>\
</INFORMATION><BIBLEBOOK bnumber=\"43\"><CHAPTER cnumber=\"3\"><VERS vnumber=\"16\">Words made for a test.</VERS>\
</CHAPTER></BIBLEBOOK></XMLBIBLE>";
    std::fs::write(&bible, words).expect("the Bible's file");
    copy.ok(&["bible", "install", &bible.to_string_lossy(), "--wait"]);
    for file in std::fs::read_dir(run.data.join("Bibles")).expect("the Bibles folder").flatten() {
        std::fs::remove_file(file.path()).expect("the installed file");
    }

    let mut tried = std::collections::BTreeSet::new();
    let mut named_screens = 0;
    for words in [
        &["timer", "new", "Countdown", "countdown", "5:00"][..],
        &["timer", "start", "Countdown"],
        &["timer", "stop", "Countdown"],
        &["timer", "reset", "Countdown"],
        &["timer", "set", "Countdown", "up"],
        &["timer", "rename", "Countdown", "to", "Clock"],
        &["timer", "delete", "Clock"],
        &["message", "new", "Welcome", "Hello"],
        &["message", "show", "Welcome"],
        &["message", "hide", "Welcome"],
        &["message", "show", "--text", "Car lights"],
        &["message", "delete", "Welcome"],
        &["macro", "new", "Start"],
        &["macro", "add", "Start", "clear", "slide", "then", "clear", "all"],
        &["macro", "step", "Start", "1", "clear", "media"],
        &["macro", "move", "Start", "2", "to", "1"],
        &["macro", "remove", "Start", "1"],
        &["macro", "startup", "Start", "on"],
        &["macro", "delete", "Start"],
        &["test", "bars"],
        &["test", "off"],
        &["identify", "on"],
        &["identify", "off"],
        &["screen", "add", "audience", "Foyer"],
        &["screen", "set", "Foyer", "name=Lobby", "color=#000000"],
        // Already so: the screen is as it was, and isn't named.
        &["screen", "set", "Lobby", "color=#000000"],
        &["screen", "Lobby", "voxlive", "off"],
        &["screen", "delete", "Lobby", "--yes"],
        &["bible", "rows", "KJV"],
        &["bible", "view", "slides"],
        &["bible", "books", "lists"],
        &["bible", "language", "en"],
        &["bible", "install", "BKR"],
        &["bible", "remove", "Made Bible", "--yes"],
    ] {
        let dry: Vec<&str> = ["--dry-run"].into_iter().chain(words.iter().copied()).collect();
        let dry = copy.sp(&dry);
        assert!(dry.ok() && dry.exit == Some(0), "{words:?}: {dry:?}{}", run.context());
        assert_eq!(dry.data()["dry_run"], "plan", "{words:?}: {}", dry.reply);
        assert!(dry.data()["plan"]["does"].is_string(), "{words:?}: {}", dry.reply);
        let real = copy.ok(words);
        let mut named = real.data()["changed"].clone();
        for thing in named.as_array_mut().into_iter().flatten().filter_map(Value::as_object_mut) {
            named_screens += 1;
            if words[1] == "add" {
                assert!(thing.remove("id").is_some() && thing.remove("rev").is_some(), "{words:?}: {}", real.reply);
            }
        }
        assert_eq!(dry.data()["changed"], named, "§4.5: {words:?}: {} / {}", dry.reply, real.reply);
        tried.insert(dry.data()["id"].as_str().unwrap_or_default().to_owned());
    }
    assert!(named_screens >= 3, "a screen added, changed and deleted is named: {named_screens}");

    // An NDI output isn't made here: what the dry run says of one is only read, and no screen is
    // added or changed.
    let before = copy.ok(&["screens"]).data().clone();
    let main = before[0]["name"].as_str().expect("a screen").to_owned();
    for words in
        [&["screen", "add", "audience", "Web", "on", "ndi", "Web"][..], &["screen", "set", &main, "output=ndi:Web"]]
    {
        let dry: Vec<&str> = ["--dry-run"].into_iter().chain(words.iter().copied()).collect();
        let dry = copy.sp(&dry);
        assert!(dry.ok(), "{words:?}: {}", dry.reply);
        assert_eq!(dry.data()["changed"][0]["kind"], "screen", "{words:?}: {}", dry.reply);
        tried.insert(dry.data()["id"].as_str().unwrap_or_default().to_owned());
    }
    assert_eq!(copy.ok(&["screens"]).data(), &before, "a dry run opens and changes no output");

    // Refused alike.
    copy.ok(&["message", "new", "Later"]);
    for words in [
        &["timer", "start", "nosuch"][..],
        &["message", "show", "nosuch"],
        &["message", "new", "Later"],
        &["macro", "add", "nosuch", "clear", "all"],
        &["screen", "set", &main, "color=nosuch"],
        &["screen", "delete", "nosuch", "--yes"],
        &["bible", "rows", "KJV", "KJV"],
        &["bible", "remove", "KJV", "--yes"],
    ] {
        let dry: Vec<&str> = ["--dry-run"].into_iter().chain(words.iter().copied()).collect();
        let (dry, real) = (copy.sp(&dry), copy.sp(words));
        assert_eq!(dry.data()["dry_run"], "plan", "{words:?}: {}", dry.reply);
        assert!(!real.ok(), "{words:?}: {}", real.reply);
        assert_eq!(
            (&dry.reply["code"], dry.exit, dry.text()),
            (&real.reply["code"], real.exit, real.text()),
            "§4.5: {words:?}: a dry run's refusal is the real call's"
        );
    }

    let help = copy.ok(&["help"]);
    let own = ["timer.", "message.", "macro.", "screen.", "bible."];
    let planned: std::collections::BTreeSet<String> = help.data()["commands"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["dry_run"] == "plan")
        .filter_map(|row| row["id"].as_str().map(str::to_owned))
        .filter(|id| matches!(id.as_str(), "test" | "identify") || own.iter().any(|start| id.starts_with(start)))
        .collect();
    assert_eq!(tried, planned, "each of these rows a dry run plans is compared here");
    copy.quit();
}

/// An assistant's dry run is refused what its command would be: a macro that runs when
/// SoftPresenter opens is the computer's to change. Its own `screen set` is carried out by its
/// own rules, not by the row's plan, and its dry run is the policy's.
#[test]
fn an_assistants_dry_run_is_refused_a_start_up_macro_and_checks_its_screen_set() {
    let name = "an_assistants_dry_run_is_refused_a_start_up_macro_and_checks_its_screen_set";
    let Some(run) = Run::new(name) else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    copy.ok(&["macro", "new", "Start"]);
    copy.ok(&["macro", "add", "Start", "clear", "slide"]);
    copy.ok(&["macro", "startup", "Start", "on"]);
    copy.ok(&["macro", "new", "Other"]);
    copy.ok(&["screen", "add", "stage", "Band"]);
    let (token, _) = hello(&copy, "claude-code");
    let dry = |words: &[&str]| {
        copy.raw(&json!({"v": 4, "args": words, "dry_run": true,
            "mcp": {"tool": "run_command", "check": true, "dry_run": true, "session": token}}))
    };
    for words in [&["macro", "add", "Start", "clear", "all"][..], &["macro", "startup", "Other", "on"]] {
        let refused = dry(words);
        assert_eq!((&refused["ok"], &refused["code"]), (&json!(false), &json!("refused_here")), "{words:?}: {refused}");
    }
    let added = dry(&["macro", "add", "Other", "clear", "all"]);
    assert_eq!((&added["ok"], &added["data"]["dry_run"]), (&json!(true), &json!("plan")), "{added}");
    let set = dry(&["screen", "set", "Band", "name=Choir"]);
    assert_eq!((&set["ok"], &set["data"]["dry_run"]), (&json!(true), &json!("policy")), "{set}");
    // A Bible that isn't here is refused before the person is asked, in the words it always was.
    let removed = assistant(&copy, Some(&token), "run_command", &["bible", "remove", "nosuch", "--yes"]);
    assert_eq!(
        (&removed["code"], &removed["text"]),
        (&json!("not_found"), &json!("SoftPresenter couldn't find what this names, so nothing was asked or done.")),
        "{removed}"
    );
    // The mark an assistant's dry run is planned under goes with it: the computer's own is made.
    copy.ok(&["macro", "startup", "Other", "on"]);
    copy.quit();
}

/// A word after `test off` is passed over, as it always was but for 1.1.0, which refused it.
#[test]
fn a_word_after_test_off_is_still_passed_over() {
    let Some(run) = Run::new("a_word_after_test_off_is_still_passed_over") else { return };
    let copy = run.start();
    let done = copy.raw(&json!({"v": 3, "args": ["test", "OFF", "now"]}));
    assert_eq!(
        (&done["ok"], &done["text"]),
        (&json!(true), &json!("The test pattern is off.")),
        "{done}{}",
        run.context()
    );
    copy.quit();
}

/// The words these handlers take that their rows don't list (another name for a choice, capitals,
/// words after the last one read) are carried out as they always were, and each reply says what
/// was done, never how the command is used.
#[test]
fn the_other_words_the_timer_message_macro_screen_and_bible_commands_take_still_work() {
    let name = "the_other_words_the_timer_message_macro_screen_and_bible_commands_take_still_work";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start();
    copy.ok(&["timer", "new", "Clock", "Countdown", "5"]);
    copy.ok(&["message", "new", "Welcome", "Hello"]);
    copy.ok(&["macro", "new", "Start"]);
    copy.ok(&["macro", "add", "Start", "clear", "slide"]);
    copy.ok(&["macro", "add", "Start", "clear", "media"]);
    for (words, says) in [
        (&["bible", "rows", "KJV", "SYN"][..], "The Bible page shows KJV, then SYN."),
        (&["BIBLE", "Books", "KEYS"], "The books are a keypad."),
        (&["bible", "books", "list", "now"], "The books are lists."),
        (&["bible", "view", "PAGE", "now"], "The Bible page shows the chapter as a page."),
        (&["bible", "language", "English"], "The Bible page reads in English."),
        (
            &["bible", "language", "\u{420}\u{443}\u{441}\u{441}\u{43a}\u{438}\u{439}"],
            "The Bible page reads in \u{420}\u{443}\u{441}\u{441}\u{43a}\u{438}\u{439}.",
        ),
        (&["TEST", "ColourBars"], "Colour bars on the audience screens."),
        (&["test", "OFF"], "The test pattern is off."),
        (&["Identify", "ON", "now"], "Identifying the screens."),
        (&["identify", "Off"], "Stopped identifying the screens."),
        (&["timer", "set", "Clock", "DOWN", "1:30"], "The timer Clock counts down from 1:30."),
        (&["timer", "set", "Clock", "Overrun", "ON"], "The timer Clock keeps counting past its end."),
        (&["timer", "set", "Clock", "elapsed", "TO", "20"], "The timer Clock counts up to 20:00."),
        (&["Timer", "RENAME", "Clock", "TO", "Walk", "in"], "Renamed the timer Clock to Walk in."),
        (&["MESSAGE", "Hide", "welcome"], "The message Welcome isn't on the screens."),
        (&["macro", "STARTUP", "start", "ON"], "Start runs when SoftPresenter opens."),
        (&["macro", "Move", "Start", "2", "TO", "1"], "Start: Clear Media is now step 1."),
        (&["screen", "ADD", "Audience", "Foyer", "ON", "Window"], "Added the audience screen Foyer, on a window."),
        (
            &["screen", "set", "Foyer", "VoxLive=NO"],
            "The screen Foyer: shows nothing in place of VoxLive's captions while they are on screen.",
        ),
        (&["Screen", "foyer", "VOXLIVE", "On"], "The screen Foyer: shows VoxLive's captions while they are on screen."),
    ] {
        let done = copy.raw(&json!({"v": 3, "args": words}));
        assert_eq!((&done["ok"], &done["text"]), (&json!(true), &json!(says)), "{words:?}: {done}{}", run.context());
    }
    // Words they never took are still refused with how the command is used, or what it takes.
    for words in [
        &["identify", "yes"][..],
        &["macro", "startup", "Start", "true"],
        &["timer", "set", "Clock", "overrun", "yes"],
        &["timer", "new", "Later", "countdown", "5m"],
        &["screen", "Foyer", "voxlive", "yes"],
        &["test", "bar"],
    ] {
        let refused = copy.raw(&json!({"v": 3, "args": words}));
        assert_eq!(refused["ok"], false, "{words:?}: {refused}");
    }
    copy.quit();
}

/// A slide's steps in the replies: the click after Next, Show All, and a song with everything at once
/// and its steps again, which leaves what is on screen there. One `undo` takes each back.
#[test]
fn a_slides_steps_are_counted_shown_and_put_at_once() {
    let Some(run) = Run::new("a_slides_steps_are_counted_shown_and_put_at_once") else { return };
    let copy = run.start();
    copy.ok(&["song", "new", "River", "--words", "One\n\nTwo"]);
    let refused = copy.sp(&["show-all"]);
    assert!(refused.text().contains("Nothing is on screen: there are no steps to show."), "{}", refused.reply);
    let none = copy.ok(&["song", "steps", "River", "at-once"]);
    assert!(none.text().contains("has no steps"), "{}", none.reply);
    copy.ok(&["object", "build", "slide", "River", "1", "main", "in", "dissolve", "start=click"]);
    copy.ok(&["object", "build", "slide", "River", "1", "main", "out", "dissolve"]);
    let at = |copy: &Copy<'_>| {
        let status = copy.ok(&["status"]);
        (status.data()["live"]["click"].clone(), status.data()["live"]["clicks"].clone())
    };
    copy.ok(&["go", "River", "1"]);
    assert_eq!(at(&copy), (json!(0), json!(2)));
    let next = copy.ok(&["next"]);
    assert!(next.text().ends_with(", step 1 of 2."), "{}", next.reply);
    assert_eq!((&next.data()["click"], &next.data()["clicks"]), (&json!(1), &json!(2)));
    assert!(copy.ok(&["status"]).text().contains(", step 1 of 2."));
    let all = copy.ok(&["show-all"]);
    assert!(all.text().starts_with("All 2 steps are shown. On screen: "), "{}", all.reply);
    assert_eq!((&all.data()["click"], &all.data()["clicks"]), (&json!(2), &json!(2)));
    let again = copy.ok(&["show-all"]);
    assert!(again.text().starts_with("Everything on the slide is shown already. On screen: "), "{}", again.reply);
    // Back at the start, everything at once: all there, and it still leaves at a click.
    copy.ok(&["previous"]);
    copy.ok(&["previous"]);
    assert_eq!(at(&copy), (json!(0), json!(2)));
    let at_once = copy.ok(&["song", "steps", "River", "at-once"]);
    assert!(at_once.text().contains("what leaves at a click still does."), "{}", at_once.reply);
    assert!(at_once.text().ends_with("2 slides changed; 1 slide has steps."), "{}", at_once.reply);
    assert_eq!((&at_once.data()["slides_changed"], &at_once.data()["with_steps"]), (&json!(2), &json!(1)));
    assert_eq!(at(&copy), (json!(0), json!(1)));
    let builds = copy.ok(&["object", "builds", "slide", "River", "1"]);
    assert_eq!((&builds.data()["at_once"], &builds.data()["clicks"][0]["build"]), (&json!(true), &json!("out")));
    assert_eq!(copy.ok(&["song", "info", "River"]).data()["at_once"], true);
    // Undone: what is on screen stays there, which with its steps again is the first of them.
    copy.ok(&["undo"]);
    assert_eq!(copy.ok(&["song", "info", "River"]).data()["at_once"], false);
    assert_eq!(at(&copy), (json!(1), json!(2)));
    copy.ok(&["go", "River", "2"]);
    assert_eq!(at(&copy), (json!(0), json!(0)), "a slide without steps");
    assert!(!copy.ok(&["status"]).text().contains(", step "));
    copy.ok(&["go", "River", "1"]);
    assert_eq!(at(&copy), (json!(0), json!(2)));
    copy.quit();
}
