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

/// One copy at a time (AGENTS.md: run one instance at a time).
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// How long a copy may take to answer its first command: generous, for a cold start on a
/// computer that draws in software.
const START_WITHIN: Duration = Duration::from_secs(120);
/// How long a copy may take to close after `menu Quit` before it is killed.
const QUIT_WITHIN: Duration = Duration::from_secs(30);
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
        let number = self.started.fetch_add(1, Ordering::Relaxed);
        let out = self.root.join(format!("app-{number}.out"));
        let err = self.root.join(format!("app-{number}.err"));
        let mut program = self.program();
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
/// needs the change planned apart from made, built so far for the playlist, song and library
/// changes and the show's live moves (the plan kind, below); any other command's reply says
/// which kind of dry run it was: `"dry_run": "policy"`.
#[test]
fn dry_run_says_what_would_change_and_changes_nothing() {
    let Some(run) = Run::new("dry_run_says_what_would_change_and_changes_nothing") else { return };
    let copy = run.start();
    let tried = copy.sp(&["--dry-run", "song", "new", "River", "--words", "The river flows"]);
    assert!(tried.ok() && tried.exit == Some(0), "§4.5: a dry run answers as the real call would: {tried:?}");
    assert_eq!(tried.data()["dry_run"], "policy", "§4.5: it says it was a dry run, and which: {}", tried.reply);
    assert_eq!(tried.data()["id"], "song.new-words", "§4.5: the command it is: {}", tried.reply);
    assert!(
        tried.data()["access"].is_string() && tried.data()["undo"].is_string() && tried.data()["touches"].is_array(),
        "§4.5: what it changes, and whether undo takes it back: {}",
        tried.reply
    );
    assert!(!song_titles(&copy).iter().any(|title| title == "River"), "§4.5: nothing was made");
    // `--dry-run` anywhere among the words, as `--json` is: never sent as one of the command's.
    let after = copy.sp(&["song", "new", "Brook", "--words", "Still waters", "--dry-run"]);
    assert_eq!((after.ok(), &after.data()["dry_run"]), (true, &json!("policy")), "{after:?}");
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
        // A song a playlist uses: the plan counts it, and Sunday keeps its item as it was (the
        // real call names no playlist either), so only the song is named, removed.
        if words[..2] == ["song", "delete"] {
            let named = dry.data()["changed"].as_array().cloned().unwrap_or_default();
            assert_eq!(dry.data()["plan"]["playlists"], 1, "{}", dry.reply);
            assert!(
                named.len() == 1 && named[0]["kind"] == "song" && named[0]["removed"] == true,
                "the song is named, removed: {}",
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
    let copy = run.start();
    let file = song_file_with(&run.data, "The river flows").expect("River's file");
    let text = std::fs::read_to_string(&file).expect("River's file");
    assert!(text.contains("\"Long\"") && !text.contains("\"Short\""), "the arrangement in the file");
    std::fs::write(&file, text.replace("\"Long\"", "\"Short\"")).expect("changed outside");
    let dry = copy.sp(&["--dry-run", "song", "arrangement", "River", "use", "Short"]);
    assert_eq!((dry.ok(), dry.reply["code"].as_str()), (false, Some("not_found")), "{}", dry.reply);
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
    let copy = run.start();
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
    let said = said.replace(&*run.root.to_string_lossy(), "FOLDER");
    let is_hex = |c: char| c.is_ascii_hexdigit();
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
    (
        &["slide", "link", "Fundraiser", "1", "1", "fields"],
        r##"ok | Fundraiser, slide 1: Main follows fields. | {"changed":[{"id":"ID","kind":"song","rev":"REV","title":"Fundraiser"}]}"##,
    ),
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
        r##"usage | room | room attach ADDRESS:PORT --code NNNNNN --check XXXX-XXXX-XXXX-XXXX | room detach NAME"##,
    ),
    (&["room", "detach", "Hall"], r##"failed | No room attached is Hall."##),
    (&["room", "detach", "Main", "Hall"], r##"failed | No room attached is Main Hall."##),
    (
        &["room", "zzz"],
        r##"usage | room | room attach ADDRESS:PORT --code NNNNNN --check XXXX-XXXX-XXXX-XXXX | room detach NAME"##,
    ),
    (&["update", "agree"], r##"failed | No new version is waiting for a yes. This is version 0.9.0."##),
    (&["update", "agree", "on"], r##"failed | No new version is waiting for a yes. This is version 0.9.0."##),
    (&["update", "agree", "off"], r##"failed | No new version is waiting for a yes. This is version 0.9.0."##),
    (&["update", "agree", "yes"], r##"failed | No new version is waiting for a yes. This is version 0.9.0."##),
    (&["update", "agree", "no"], r##"failed | No new version is waiting for a yes. This is version 0.9.0."##),
    (&["update", "agree", "maybe"], r##"usage | update agree [on|off]"##),
    (
        &["update", "agree", "on", "now"],
        r##"usage | update [status] | update check | update install | update agree [on|off] | update cancel | update daily on|off"##,
    ),
    (&["update", "cancel"], r##"failed | Nothing is downloading. This is version 0.9.0."##),
    (
        &["update", "cancel", "now"],
        r##"usage | update [status] | update check | update install | update agree [on|off] | update cancel | update daily on|off"##,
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
        r##"usage | update [status] | update check | update install | update agree [on|off] | update cancel | update daily on|off"##,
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

/// The words of a step, with the test's folder where it says `FOLDER`.
fn in_folder(run: &Run, words: &[&str]) -> Vec<String> {
    words.iter().map(|word| word.replace("FOLDER", &run.root.to_string_lossy())).collect()
}

/// What the steps give away of where a source reads and an output sends, of a header and of a
/// password, which no dry run may say back.
const KEPT_BACK: &[&str] = &["hidden-1234", "k3y0123456789abcdef", "example.org", "feed.json", "192.168.250.20"];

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
                assert_eq!(dry["data"]["changed"], real["data"]["changed"], "{words:?}: {dry} / {real}");
                tried.insert(dry["data"]["id"].as_str().unwrap_or_default().to_owned());
                let said = dry.to_string();
                assert!(!KEPT_BACK.iter().any(|kept| said.contains(kept)), "{words:?}: {said}");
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

/// §5.6: Hold, set at the computer, refuses every change to the screens from every assistant at
/// every level while editing goes on; and under Full control one session may make at most 5 a
/// second, the next refused with how long to wait.
#[test]
fn hold_and_the_rate_bound_an_assistants_changes_to_the_screens() {
    let Some(run) = Run::new("hold_and_the_rate_bound_an_assistants_changes_to_the_screens") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control(&run) else { return };
    let (token, _) = hello(&copy, "claude-code");
    let began = Instant::now();
    let mut through = 0;
    let limited = loop {
        let reply = assistant(&copy, Some(&token), "run_command:clear_screens", &["clear", "slide"]);
        if reply["code"] == "rate_limited" {
            break reply;
        }
        assert_eq!(reply["ok"], true, "{reply}{}", run.context());
        through += 1;
        assert!(through < 60, "never limited, {through} in {:?}", began.elapsed());
    };
    assert!(through >= 5, "only {through} let through before the limit");
    let wait = limited["retry_after_ms"].as_u64().expect("how long to wait");
    assert!((1..=1000).contains(&wait), "{limited}");
    // A deletion counts as they do: one that gets past the rate is carried out (and finds no
    // such message), and the rate soon refuses the next, as it would a change to the screens.
    let limited_too = (0..30)
        .map(|_| assistant(&copy, Some(&token), "run_command", &["message", "delete", "Nobody"]))
        .find(|reply| reply["code"] == "rate_limited");
    assert!(limited_too.is_some(), "a deletion is never limited");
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
/// from the song and how many playlists use it) and a token; the question is in the notices with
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
    assert!(question.contains("Delete \u{201c}Old Hymn\u{201d}?") && question.contains("1 playlist uses it."), "{dry}");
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

/// E6: a question in the window is good for a short while only: once its time is up, its token
/// is no good, even if the person allows it after.
#[test]
fn a_question_in_the_window_runs_out() {
    let Some(run) = Run::new("a_question_in_the_window_runs_out") else { return };
    assistants_let_in(&run);
    let Some(copy) = with_full_control_and(&run, &[("SOFTPRESENTER_CONFIRM_SECONDS", "1")]) else { return };
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    let (token, _) = hello(&copy, "claude-code");
    let delete = ["song", "delete", "River"];
    let (asked, question) = waits_on_a_yes(&unhurried(&copy, &token, &delete));
    let notice = asked_in_window(&copy, &question).expect("asked");
    std::thread::sleep(Duration::from_millis(1500));
    // Answered too late (the notice may be gone already): nothing it says lets the token through.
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
