//! End to end: the app Cargo built, started as a quiet test copy and driven through `sp` as a
//! person or a script drives it, then quit, and its files read back from the disk.
//!
//! Each test starts a copy of its own with `SOFTPRESENTER_QUIET=1`, a data folder of its own
//! (`SOFTPRESENTER_DATA`) and a control socket of its own (`SOFTPRESENTER_CONTROL_SOCKET`), in a
//! temporary folder named `spe2e-…`. Only one copy runs at a time, whatever `--test-threads`
//! says. A copy is always quit when its test ends, passed or failed: `menu Quit` through its own
//! socket, and killed if it hasn't gone 30 seconds later. A failed test keeps its folder (the
//! path is printed), with the copy's log and what it wrote to its standard output and error.
//!
//! `SOFTPRESENTER_E2E=off` skips them all, with the reason printed; so does a Linux computer with
//! no display (CI runs them under `xvfb-run`). A part a computer can't do (sound, where it has no
//! sound output) is skipped with its reason printed, never silently.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard, Once};
use std::time::{Duration, Instant};

use serde_json::Value;

/// The program: the app, and `sp` too (the same program with a command after it). The one
/// Cargo built, unless `SOFTPRESENTER_E2E_APP` names another.
// Testing aid: SOFTPRESENTER_E2E_APP=<program> runs the tests against that program instead, for
// tests built on one computer and run on another, where the build's own path doesn't exist (the
// Mac's Intel build, tried on an Intel Mac).
static APP: LazyLock<String> = LazyLock::new(|| {
    std::env::var("SOFTPRESENTER_E2E_APP")
        .ok()
        .filter(|program| !program.is_empty())
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_softpresenter").to_owned())
});

/// One copy at a time (AGENTS.md: run one instance at a time), and honest timings.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// How long a copy may take to answer its first command: generous, for a cold start on a
/// computer that draws in software (CI's Linux and Windows machines).
const START_WITHIN: Duration = Duration::from_secs(120);
/// How long a copy may take to close after `menu Quit` before it is killed.
const QUIT_WITHIN: Duration = Duration::from_secs(30);
/// How long one `sp` command may take (the app answers within 15 seconds, or says it didn't).
const COMMAND_WITHIN: Duration = Duration::from_secs(45);
/// The longest a socket's path may be: the app refuses a longer one (`control::listen_at`).
const SOCKET_PATH_MOST: usize = 100;

// ---------------------------------------------------------------------------------------------
// Skipping, said out loud

/// Why every end-to-end test is skipped on this computer, if they are, and whether somebody
/// chose that (`SOFTPRESENTER_E2E=off`) or the computer simply can't (no display).
struct Skip {
    why: String,
    chosen: bool,
}

/// The skip, if there is one: `said` is `SOFTPRESENTER_E2E`, `no_display` that a Linux computer
/// has none.
fn skip_for(said: Option<&str>, no_display: bool) -> Option<Skip> {
    if let Some(said) = said
        && switched_off(said)
    {
        return Some(Skip { why: format!("SOFTPRESENTER_E2E={said}"), chosen: true });
    }
    no_display.then(|| Skip {
        why: "no display here (DISPLAY and WAYLAND_DISPLAY are unset); run them under xvfb-run".to_owned(),
        chosen: false,
    })
}

/// Why every end-to-end test is skipped on this computer, if they are.
fn skipped_here() -> Option<Skip> {
    let no_display = cfg!(all(unix, not(target_os = "macos")))
        && std::env::var_os("DISPLAY").is_none()
        && std::env::var_os("WAYLAND_DISPLAY").is_none();
    skip_for(std::env::var("SOFTPRESENTER_E2E").ok().as_deref(), no_display)
}

/// Whether a skip is a failure: on a GitHub run (`GITHUB_ACTIONS`) only a skip somebody chose, in
/// the job's own settings with its reason, is allowed. A job that lost its display would
/// otherwise pass having tested nothing.
fn skip_fails(skip: &Skip, on_github: bool) -> bool {
    on_github && !skip.chosen
}

#[test]
fn on_github_only_a_skip_the_job_chose_passes() {
    let off = skip_for(Some("off (the end-to-end jobs run them)"), true).expect("chosen");
    assert!(off.chosen && !skip_fails(&off, true) && !skip_fails(&off, false));
    let lost = skip_for(None, true).expect("no display");
    assert!(!lost.chosen && skip_fails(&lost, true) && !skip_fails(&lost, false));
    assert!(skip_for(None, false).is_none() && skip_for(Some("on"), false).is_none());
}

/// Whether `SOFTPRESENTER_E2E` says the tests are off: `off`, `0`, `no` or `false`, with the
/// reason after it if one is given (`off (why)`), which is printed with the skip. A workflow
/// once gave a reason, and as the whole value was compared the tests ran after all.
fn switched_off(said: &str) -> bool {
    let first = said.split(|c: char| c.is_whitespace() || c == '(' || c == ':').find(|word| !word.is_empty());
    first.is_some_and(|word| matches!(word.to_ascii_lowercase().as_str(), "off" | "0" | "no" | "false"))
}

#[test]
fn the_switch_that_turns_these_tests_off_may_carry_its_reason() {
    for off in ["off", " OFF ", "0", "no", "false", "off (the app crashes on WARP)", "off: being fixed", "off(why)"] {
        assert!(switched_off(off), "{off:?}");
    }
    for on in ["", "on", "1", "yes", "offline", "official (for now)"] {
        assert!(!switched_off(on), "{on:?}");
    }
}

/// Says that something was skipped and why, where it is seen: written straight to the process's
/// standard error, which the test harness doesn't hold back as it holds back `eprintln!` from a
/// test that passes; and on GitHub as a notice on the run.
fn say_skipped(what: &str, why: &str) {
    let _ = writeln!(std::io::stderr(), "e2e: skipped {what}: {why}");
    if std::env::var_os("GITHUB_ACTIONS").is_some() {
        let _ = writeln!(std::io::stdout(), "::notice title=End-to-end test skipped::{what}: {why}");
    }
}

/// Whether a copy draws in software, the processor working out every picture: from its log's
/// `[gpu]` line, waited for (it is written before the copy first answers, so it is there at
/// once unless something is wrong; a copy whose log never names its graphics fails the test).
/// Such a computer draws a picture in seconds where a graphics card takes milliseconds
/// (GitHub's Windows runners: a fade of two seconds drew one picture in 7.6), so a test that
/// times the screens' work skips there, and says so.
fn draws_in_software(copy: &Copy<'_>) -> bool {
    let began = Instant::now();
    loop {
        // (This start's part of the log: a copy started again in the same folder writes on.)
        let log = copy.run.log();
        let this_start = log.rsplit("[start] SoftPresenter").next().unwrap_or_default();
        if let Some(line) = this_start.lines().find(|line| line.contains("[gpu] ")) {
            return software_graphics(line);
        }
        assert!(
            began.elapsed() < Duration::from_secs(20),
            "the copy's log never named the graphics it draws with{}",
            copy.run.context()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Whether the log's line naming the graphics (`[gpu] NAME (Backend, DeviceType, driver …)`)
/// names graphics that draw in software: any the graphics library says are the processor
/// (`Cpu`: Windows' WARP on DirectX 12, Mesa's llvmpipe on Vulkan and OpenGL, SwiftShader), or
/// one known by its name however it is reported (WARP behind OpenGL, or Mesa's own software
/// drivers), or the app's own words for drawing so.
fn software_graphics(gpu_line: &str) -> bool {
    const NAMES: [&str; 5] = ["microsoft basic render driver", "llvmpipe", "lavapipe", "softpipe", "swiftshader"];
    let lower = gpu_line.to_lowercase();
    gpu_line.contains(", Cpu, driver ")
        || gpu_line.contains("software graphics")
        || NAMES.iter().any(|name| lower.contains(name))
}

#[test]
fn graphics_that_draw_in_software_are_known_on_every_system() {
    let software = [
        // GitHub's Windows runner, as its log said.
        "[gpu] Microsoft Basic Render Driver (Dx12, Cpu, driver 10.0.26100.33648 ; memory Performance; software \
         graphics: pictures are worked out on the processor)",
        "[gpu] Microsoft Basic Render Driver (Dx12, Cpu, driver 10.0.26100.33648 ; memory Performance)",
        // GitHub's Linux runner, as its log said.
        "[gpu] llvmpipe (LLVM 21.1.8, 256 bits) (Vulkan, Cpu, driver llvmpipe Mesa 26.0.8-1ubuntu0.3 (LLVM 21.1.8); \
         memory Performance)",
        "[gpu] llvmpipe (LLVM 15.0.7, 256 bits) (Gl, Cpu, driver  ; memory Performance)",
        "[gpu] llvmpipe (LLVM 15.0.7, 256 bits) (Gl, Other, driver  ; memory Performance)",
        "[gpu] SwiftShader Device (Subzero) (Vulkan, Cpu, driver SwiftShader driver 5.0.0; memory Performance)",
        "[gpu] D3D12 (Microsoft Basic Render Driver) (Gl, Other, driver  ; memory Performance)",
        "[gpu] ANGLE (Microsoft, Microsoft Basic Render Driver Direct3D11 vs_5_0 ps_5_0, D3D11) (Gl, Other, driver  ; \
         memory Performance)",
        "[gpu] softpipe (Gl, Other, driver  ; memory Performance)",
        "[gpu] Some Future Device (Vulkan, Cpu, driver 1.0 ; memory Performance)",
    ];
    for line in software {
        assert!(software_graphics(line), "{line}");
    }
    let hardware = [
        // GitHub's Mac runner, as its log said: a virtual machine's, drawn by the real GPU.
        "[gpu] Apple Paravirtual device (Metal, IntegratedGpu, driver  ; memory Performance)",
        "[gpu] Apple M4 Pro (Metal, IntegratedGpu, driver  ; memory Performance)",
        "[gpu] AMD Radeon R9 M395 (Metal, DiscreteGpu, driver  ; memory Performance; an Intel Mac's graphics: \
         pictures are worked out on the processor and filled in by the GPU)",
        "[gpu] NVIDIA GeForce RTX 3060 (Dx12, DiscreteGpu, driver 32.0.15.6094 ; memory Performance)",
        "[gpu] Intel(R) UHD Graphics 770 (Vulkan, IntegratedGpu, driver Intel open-source Mesa driver Mesa 24.0.9; \
         memory Performance)",
        "[gpu] AMD Radeon Graphics (RADV RAPHAEL_MENDOCINO) (Vulkan, IntegratedGpu, driver radv Mesa 24.0.9; memory \
         Performance)",
    ];
    for line in hardware {
        assert!(!software_graphics(line), "{line}");
    }
}

/// Says something worth seeing in the output of a test that passes (timings).
fn say(line: &str) {
    let _ = writeln!(std::io::stderr(), "e2e: {line}");
}

// ---------------------------------------------------------------------------------------------
// A run: a test's folder, and its turn

/// One test's folder (its copy's data folder, socket and files) and its turn: no other test's
/// copy runs while it is held. The folder is removed when the test passes and kept, with its
/// path printed, when it fails.
struct Run {
    name: &'static str,
    root: PathBuf,
    data: PathBuf,
    socket: PathBuf,
    /// Copies started so far in this run (a test may start a second on the same data).
    started: AtomicUsize,
    /// None for a folder beside another run's, which has the turn.
    _turn: Option<MutexGuard<'static, ()>>,
}

impl Run {
    /// A run for the test `name`, or `None` (said) when the tests are skipped here.
    fn new(name: &'static str) -> Option<Run> {
        if let Some(skip) = skipped_here() {
            let why = &skip.why;
            assert!(
                !skip_fails(&skip, std::env::var_os("GITHUB_ACTIONS").is_some()),
                "{name}: end-to-end tests can't run here, and on GitHub a skip is a failure unless the job \
                 sets SOFTPRESENTER_E2E=off (why): {why}"
            );
            static SAID: Once = Once::new();
            SAID.call_once(|| say_skipped("every end-to-end test", why));
            let _ = writeln!(std::io::stderr(), "e2e: skipped {name} (see above)");
            return None;
        }
        let turn = ONE_AT_A_TIME.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        // A short path, so the socket's stays under the limit: /tmp on a Mac and Linux (a Mac's
        // own temporary folder is long), the user's temporary folder on Windows.
        // Testing aid: SOFTPRESENTER_E2E_FOLDER=<folder> puts the tests' folders in that one
        // instead, on a computer that isn't ours to write all over.
        let base = match std::env::var_os("SOFTPRESENTER_E2E_FOLDER").filter(|folder| !folder.is_empty()) {
            Some(folder) => PathBuf::from(folder),
            None if cfg!(unix) => PathBuf::from("/tmp"),
            None => std::env::temp_dir(),
        };
        let root = base.join(format!("spe2e-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("files")).expect("the test's folder");
        // The socket's own folder is left for the app to make: it makes it for this user only,
        // and on Windows it looks hard at one that was there already.
        let socket = root.join("s").join("ctl.sock");
        assert!(
            socket.as_os_str().len() <= SOCKET_PATH_MOST,
            "the socket's path is too long for the app: {}",
            socket.display()
        );
        Some(Run { name, data: root.join("data"), root, socket, started: AtomicUsize::new(0), _turn: Some(turn) })
    }

    /// Another folder, inside this run's and in its turn: a data folder and socket of its own,
    /// for a copy that runs beside this run's.
    fn beside(&self) -> Run {
        let root = self.root.join("b");
        std::fs::create_dir_all(root.join("files")).expect("the other folder");
        let socket = root.join("s").join("ctl.sock");
        assert!(socket.as_os_str().len() <= SOCKET_PATH_MOST, "the socket's path is too long: {}", socket.display());
        Run { name: self.name, data: root.join("data"), root, socket, started: AtomicUsize::new(0), _turn: None }
    }

    /// A file of the test's own, outside the copy's data folder.
    fn file(&self, name: &str) -> PathBuf {
        self.root.join("files").join(name)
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

    /// Starts a copy, with any more variables given, and waits until it answers.
    fn start(&self, more: &[(&str, &str)]) -> Copy<'_> {
        let (child, err) = self.spawn(more);
        let mut copy = Copy { run: self, child, exit: None, err };
        copy.wait_until_it_answers();
        copy
    }

    /// Starts the app as `start` does, without waiting for it to answer: a later start on a
    /// folder a copy already has, which is to end by itself.
    fn launch(&self, more: &[(&str, &str)]) -> Started {
        let (child, err) = self.spawn(more);
        Started { child, exit: None, err }
    }

    /// The program started, with its standard output and error going to files of their own, and
    /// the error's.
    fn spawn(&self, more: &[(&str, &str)]) -> (Child, PathBuf) {
        self.spawn_with(&[], more)
    }

    fn spawn_with(&self, args: &[&str], more: &[(&str, &str)]) -> (Child, PathBuf) {
        let number = self.started.fetch_add(1, Ordering::Relaxed);
        let out = self.root.join(format!("app-{number}.out"));
        let err = self.root.join(format!("app-{number}.err"));
        let mut command = self.program();
        command.args(args);
        for (name, value) in more {
            command.env(name, value);
        }
        command
            .stdout(std::fs::File::create(&out).expect("the copy's output file"))
            .stderr(std::fs::File::create(&err).expect("the copy's error file"));
        let child = command.spawn().unwrap_or_else(|e| panic!("could not start {}: {e}", *APP));
        (child, err)
    }

    /// The copy's log, as far as it has been written.
    fn log(&self) -> String {
        std::fs::read_to_string(self.data.join("SoftPresenter.log")).unwrap_or_default()
    }

    /// Runs `sp` with these words and `--json`, as a script would, and reads its reply.
    fn sp(&self, args: &[&str]) -> Reply {
        self.sp_with_input(args, None)
    }

    /// The same, with a line given on its standard input (a password).
    fn sp_with_input(&self, args: &[&str], input: Option<&str>) -> Reply {
        let mut command = self.program();
        command.args(args).arg("--json");
        let (status, stdout, stderr, took) = run_to_end(command, input, COMMAND_WITHIN);
        let words = args.join(" ");
        let Some(status) = status else {
            panic!("sp {words} took longer than {COMMAND_WITHIN:?}{}", self.context());
        };
        let reply: Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| {
            panic!("sp {words} didn't answer in JSON ({e}): {stdout:?} {stderr:?}{}", self.context())
        });
        let ok = reply["ok"].as_bool().unwrap_or_else(|| panic!("sp {words}: no ok in {reply}"));
        let text = reply["text"].as_str().unwrap_or_default().to_owned();
        // The exit code says the same as the reply: 0 done, 1 refused.
        let code = status.code();
        assert_eq!(code, Some(if ok { 0 } else { 1 }), "sp {words} exited {status} with {reply}{}", self.context());
        Reply { words, ok, text, data: reply["data"].clone(), took }
    }

    /// The end of the log and of the copy's standard error, for a failure's message.
    fn context(&self) -> String {
        let tail = |text: &str, lines: usize| {
            let all: Vec<&str> = text.lines().collect();
            all[all.len().saturating_sub(lines)..].join("\n")
        };
        let mut said = format!("\n\n--- the test's folder: {}", self.root.display());
        said.push_str(&format!("\n--- the end of the copy's log:\n{}", tail(&self.log(), 40)));
        for number in 0..self.started.load(Ordering::Relaxed) {
            let err = std::fs::read_to_string(self.root.join(format!("app-{number}.err"))).unwrap_or_default();
            if !err.trim().is_empty() {
                said.push_str(&format!("\n--- the end of copy {number}'s standard error:\n{}", tail(&err, 20)));
            }
        }
        said
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let _ =
                writeln!(std::io::stderr(), "e2e: {} failed; its folder is kept: {}", self.name, self.root.display());
        } else {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// A copy of the app, running

/// A copy that is running. However its test ends, it is quit: `menu Quit` through its own
/// socket, then killed if it hasn't gone in time.
struct Copy<'a> {
    run: &'a Run,
    child: Child,
    exit: Option<ExitStatus>,
    err: PathBuf,
}

/// What a copy left when it quit.
struct Quitted {
    status: ExitStatus,
    log: String,
    stderr: String,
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
            let (status, stdout, _, _) = run_to_end(command, None, COMMAND_WITHIN);
            if status.is_some_and(|status| status.success()) && stdout.contains("\"ok\": true") {
                say(&format!("{}: copy answered after {:.1} s", self.run.name, began.elapsed().as_secs_f64()));
                return;
            }
            if began.elapsed() > START_WITHIN {
                self.kill();
                panic!("the copy didn't answer within {START_WITHIN:?}{}", self.run.context());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn sp(&self, args: &[&str]) -> Reply {
        self.run.sp(args)
    }

    /// `sp` with these words, which must be done.
    fn ok(&self, args: &[&str]) -> Reply {
        let reply = self.run.sp(args);
        assert!(reply.ok, "sp {} was refused: {}{}", reply.words, reply.text, self.run.context());
        reply
    }

    /// `sp` with these words, which must be refused, with words containing `why`.
    fn refused(&self, args: &[&str], why: &str) -> Reply {
        let reply = self.run.sp(args);
        assert!(!reply.ok, "sp {} was done, and should have been refused: {}", reply.words, reply.text);
        assert!(reply.text.contains(why), "sp {} was refused saying {:?}, not {why:?}", reply.words, reply.text);
        reply
    }

    /// `status --json`'s facts.
    fn status(&self) -> Value {
        self.ok(&["status"]).data
    }

    /// What is on screen: the song (or passage) and slide, or `None`.
    fn live(&self) -> Option<(String, u64)> {
        let status = self.status();
        let live = &status["live"];
        if live.is_null() {
            return None;
        }
        Some((live["song"].as_str().unwrap_or_default().to_owned(), live["slide"].as_u64().unwrap_or_default()))
    }

    /// Asserts what is on screen.
    fn assert_live(&self, song: &str, slide: u64) {
        let live = self.live();
        assert_eq!(live, Some((song.to_owned(), slide)), "on screen{}", self.run.context());
    }

    /// Waits until `ready` holds for the status, or fails after `within`.
    fn wait_for(&self, what: &str, within: Duration, ready: impl Fn(&Value) -> bool) -> Value {
        let began = Instant::now();
        loop {
            let status = self.status();
            if ready(&status) {
                return status;
            }
            assert!(began.elapsed() < within, "{what} didn't happen within {within:?}: {status}{}", self.run.context());
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Waits until keeping the display awake has given its first answer, with a screen on. It is
    /// asked as the screens come on and looked at two seconds later (`keep_awake.rs`), and each
    /// step changes `status` by itself, so a test that waits for one change with `status --wait
    /// --since` takes its token after this: on a slow computer the look came while it waited.
    fn keep_awake_settled(&self) -> Value {
        self.wait_for("keeping the display awake's first answer", Duration::from_secs(15), |status| {
            let how = status["display_kept_awake"]["how"].as_str().unwrap_or_default();
            !how.is_empty() && how != "no screen is on" && !how.ends_with("asked a moment ago")
        })
    }

    /// Quits the copy as a person would (`menu Quit`), and waits for it to go.
    fn quit(self) -> Quitted {
        self.quit_within(QUIT_WITHIN)
    }

    fn quit_within(self, within: Duration) -> Quitted {
        let reply = self.sp(&["menu", "Quit"]);
        assert!(
            reply.ok || quit_timed_out_after_starting(&reply.text, &self.run.log()),
            "sp {} was refused: {}{}",
            reply.words,
            reply.text,
            self.run.context()
        );
        self.wait_for_quit(within)
    }

    fn wait_for_quit(mut self, within: Duration) -> Quitted {
        let status = self.wait_exit(within).unwrap_or_else(|| {
            self.kill();
            panic!("the copy hadn't quit {within:?} after menu Quit; it was killed{}", self.run.context())
        });
        Quitted { status, log: self.run.log(), stderr: std::fs::read_to_string(&self.err).unwrap_or_default() }
    }

    /// Waits for a copy that ends without being asked through `sp` (the system ends it).
    #[cfg(any(target_os = "macos", windows))]
    fn ended_within(mut self, within: Duration) -> Quitted {
        let status = self.wait_exit(within).unwrap_or_else(|| {
            self.kill();
            panic!("the copy hadn't ended after {within:?}; it was killed{}", self.run.context())
        });
        Quitted { status, log: self.run.log(), stderr: std::fs::read_to_string(&self.err).unwrap_or_default() }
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

/// A slow reply can mean the copy is already closing. Look only at this run because the
/// log is appended when a test starts another copy with the same data folder.
fn quit_timed_out_after_starting(reply: &str, log: &str) -> bool {
    reply == "SoftPresenter did not answer in time."
        && log.rsplit(" [start] SoftPresenter ").next().is_some_and(|run| {
            run.lines().any(|line| line.ends_with(" [quit] quitting: saving, then letting go of everything"))
        })
}

#[test]
fn a_quit_reply_may_time_out_only_if_this_copy_started_quitting() {
    let timeout = "SoftPresenter did not answer in time.";
    let quitting = "+8.3s [quit] quitting: saving, then letting go of everything\n";
    assert!(quit_timed_out_after_starting(timeout, quitting));
    assert!(!quit_timed_out_after_starting(timeout, ""));
    assert!(!quit_timed_out_after_starting(timeout, &format!("{quitting}+0.0s [start] SoftPresenter started again\n")));
    assert!(!quit_timed_out_after_starting("The app isn't running.", quitting));
}

impl Drop for Copy<'_> {
    /// A copy still running when its test ends (a failed assertion) is quit, then killed.
    fn drop(&mut self) {
        if self.exit.is_some() {
            return;
        }
        let mut command = self.run.program();
        command.args(["menu", "Quit"]);
        let _ = run_to_end(command, None, Duration::from_secs(20));
        if self.wait_exit(QUIT_WITHIN).is_none() {
            let _ = writeln!(std::io::stderr(), "e2e: {}: the copy didn't quit; killed it", self.run.name);
            self.kill();
        }
    }
}

/// A start of the app that is neither waited for nor quit through the socket, which, on a folder
/// another copy has, reaches that copy: a later start, which is to end by itself. Killed if it is
/// still running when it is dropped.
struct Started {
    child: Child,
    exit: Option<ExitStatus>,
    err: PathBuf,
}

impl Started {
    /// How it ended, if it has.
    fn ended(&mut self) -> Option<ExitStatus> {
        if self.exit.is_none()
            && let Ok(Some(status)) = self.child.try_wait()
        {
            self.exit = Some(status);
        }
        self.exit
    }

    /// Waits for it to end by itself, for at most `within`.
    fn ended_within(&mut self, within: Duration) -> Option<ExitStatus> {
        let began = Instant::now();
        loop {
            if let Some(status) = self.ended() {
                return Some(status);
            }
            if began.elapsed() >= within {
                return None;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// What it wrote to its standard error.
    fn stderr(&self) -> String {
        std::fs::read_to_string(&self.err).unwrap_or_default()
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        if self.ended().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

impl Quitted {
    /// It closed by itself with nothing wrong: exit code 0, no crash or graphics error in its
    /// log or on its standard error, no reply to sp left unwritten. (The log has no tag of its own for a problem: a crash is
    /// `[crash]`, and every problem logged is also written to the standard error.)
    fn assert_clean(&self, run: &Run) {
        assert!(self.status.success(), "the copy exited with {}{}", self.status, run.context());
        for bad in ["[crash]", "panicked", "Graphics error"] {
            assert!(!self.log.contains(bad), "the copy's log says {bad:?}{}", run.context());
            assert!(!self.stderr.contains(bad), "the copy's standard error says {bad:?}{}", run.context());
        }
        // Every reply to sp was written before it went (`control::finish_replies`).
        assert!(!self.log.contains("still unwritten"), "the copy went with replies unwritten{}", run.context());
        // Looked at without following it: on Windows a socket is a stand-in file `exists` can't
        // follow.
        let socket = std::fs::symlink_metadata(&run.socket);
        assert!(socket.is_err(), "the copy left its socket behind: {}", run.socket.display());
        // The note that it was running, which says at the next start that it didn't quit.
        assert!(!run.data.join("running").exists(), "the copy left its running note behind{}", run.context());
    }
}

/// A reply from `sp … --json`.
#[derive(Debug)]
struct Reply {
    words: String,
    ok: bool,
    text: String,
    data: Value,
    took: Duration,
}

/// Runs a command to its end, with a line on its standard input if given; gives up (and kills
/// it) after `within`. The exit status (`None` when it took too long), what it wrote, and how
/// long it took.
fn run_to_end(
    mut command: Command,
    input: Option<&str>,
    within: Duration,
) -> (Option<ExitStatus>, String, String, Duration) {
    let began = Instant::now();
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command.spawn().unwrap_or_else(|e| panic!("could not run {}: {e}", *APP));
    if let (Some(line), Some(mut stdin)) = (input, child.stdin.take()) {
        let _ = writeln!(stdin, "{line}");
    }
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
    let took = began.elapsed();
    (status, out.join().unwrap_or_default(), err.join().unwrap_or_default(), took)
}

// ---------------------------------------------------------------------------------------------
// Files the tests make

/// Song text for a test song: its groups, a slide each, with words written for the test.
fn song_text(groups: &[(&str, &str)]) -> String {
    groups.iter().map(|(group, words)| format!("[{group}]\n{words}\n")).collect::<Vec<_>>().join("\n")
}

/// A small PNG of one colour.
fn write_png(path: &Path, rgb: [u8; 3]) {
    let picture = image::RgbImage::from_pixel(64, 36, image::Rgb(rgb));
    picture.save_with_format(path, image::ImageFormat::Png).expect("the picture");
}

/// A one-page PDF with a blue rectangle.
#[cfg(any(target_os = "macos", windows))]
fn write_import_pdf(path: &Path) {
    let drawing = "0.2 0.4 0.8 rg 10 10 180 100 re f";
    let mut bytes = b"%PDF-1.4\n".to_vec();
    let stream = format!("<< /Length {} >>\nstream\n{drawing}\nendstream", drawing.len());
    let mut offsets = Vec::new();
    for (at, object) in [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 320 180] /Resources << >> /Contents 4 0 R >>",
        &stream,
    ]
    .iter()
    .enumerate()
    {
        offsets.push(bytes.len());
        bytes.extend(format!("{} 0 obj\n{object}\nendobj\n", at + 1).bytes());
    }
    let xref = bytes.len();
    bytes.extend(b"xref\n0 5\n0000000000 65535 f \n");
    for offset in offsets {
        bytes.extend(format!("{offset:010} 00000 n \n").bytes());
    }
    bytes.extend(format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").bytes());
    std::fs::write(path, bytes).expect("the PDF");
}

/// A WAV file of `seconds` of silence (mono, 16 bits, 8000 samples a second).
fn write_wav(path: &Path, seconds: u32) {
    let rate = 8000u32;
    let bytes = rate * seconds * 2;
    let mut wav = Vec::with_capacity(44 + bytes as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + bytes).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // one channel
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&bytes.to_le_bytes());
    wav.resize(44 + bytes as usize, 0);
    std::fs::write(path, wav).expect("the sound file");
}

/// The song files in a data folder's Songs folder, and any half-written files beside them.
fn song_files(data: &Path) -> (usize, Vec<String>) {
    let mut songs = 0;
    let mut half = Vec::new();
    for folder in [data.to_path_buf(), data.join("Songs")] {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".saving") || name.ends_with(".part") {
                half.push(name);
            } else if name.ends_with(".sppres") {
                songs += 1;
            }
        }
    }
    (songs, half)
}

/// A song file's text, found by its title in the copy's Songs folder.
fn song_file_with(data: &Path, words: &str) -> Option<String> {
    std::fs::read_dir(data.join("Songs"))
        .ok()?
        .flatten()
        .filter_map(|entry| std::fs::read_to_string(entry.path()).ok())
        .find(|text| text.contains(words))
}

// ---------------------------------------------------------------------------------------------
// The tests

#[test]
fn starts_answers_and_quits_cleanly() {
    let Some(run) = Run::new("starts_answers_and_quits_cleanly") else { return };
    let copy = run.start(&[]);
    let status = copy.status();
    assert!(status["live"].is_null(), "nothing on screen at the start: {status}");
    assert_eq!(status["playlist"]["name"], "Service", "the first playlist");
    assert_eq!(status["selected_song"], "Sample song", "the sample song is chosen");
    assert!(status["token"].as_str().is_some_and(|token| token.split('-').count() == 3), "a token: {status}");
    let songs = copy.ok(&["songs"]).data;
    assert_eq!(songs.as_array().map(Vec::len), Some(1), "the sample song alone: {songs}");
    // Refusals carry exit code 1 (`sp` checks every reply's exit code against `ok`).
    copy.refused(&["go", "nosuch"], "No song called");
    // A first word that is neither a command nor a file is a mistake, exit code 2, said by sp.
    let mut mistake = run.program();
    mistake.arg("nosuch");
    let (code, _, stderr, _) = run_to_end(mistake, None, COMMAND_WITHIN);
    assert_eq!(code.and_then(|c| c.code()), Some(2), "{stderr}");
    let quitted = copy.quit();
    quitted.assert_clean(&run);
    assert!(quitted.log.contains("[control] listening for commands"), "{}", quitted.log);
    // On a Wayland desktop the window library says nothing of files dragged onto the window, so
    // the app hears of them itself, through its windows' clipboard (and has stopped, without a
    // crash, by the time it has quit). Anywhere else it leaves them to the library.
    // Which of the two the window is on is the window library's choice (it takes X11 when a
    // Wayland desktop is named but can't be reached), so the copy's own log is asked, not the
    // environment: on Linux it says one or the other.
    let listened = quitted.log.contains("[drop] listening for files dragged in on Wayland");
    let not_wayland = quitted.log.contains("[drop] the window is not on Wayland");
    let one = cfg!(target_os = "linux") && (listened != not_wayland);
    let neither = !cfg!(target_os = "linux") && !listened && !not_wayland;
    assert!(one || neither, "listening for dragged files on Wayland, and only there{}", run.context());
    if listened {
        say("the copy listened for files dragged in on Wayland");
    } else if not_wayland {
        say("the copy's window was not on Wayland: listening for dragged files was not checked");
    }
    let gpu = quitted.log.lines().find_map(|line| line.split_once("[gpu] ").map(|(_, said)| said.to_owned()));
    let gpu = gpu.unwrap_or_else(|| panic!("the log names the graphics it drew with{}", run.context()));
    // Said in the output, so a CI run shows what it drew with (WARP, Mesa's lavapipe…).
    say(&format!("the copy drew with {gpu}"));
    // After that line, for a tester's log: the adapters the choice was made among with the one
    // chosen marked, and the present modes the window's surface offers with the one it is given.
    let after_gpu = |words: &str| {
        quitted
            .log
            .lines()
            .find_map(|line| line.split_once("[gpu] ").map(|(_, said)| said).filter(|said| said.contains(words)))
    };
    let listed = after_gpu("<- chosen").unwrap_or_else(|| panic!("the log marks the adapter chosen{}", run.context()));
    say(&format!("the copy's log: {listed}"));
    let modes = after_gpu("the operator's window: the surface offers the present modes")
        .unwrap_or_else(|| panic!("the log says the window's present modes{}", run.context()));
    // A Mac's operator window waits for no display (`surface_setup::operator_present_mode`).
    let given = if cfg!(target_os = "macos") { "Immediate is asked for" } else { "which works out to Fifo" };
    assert!(modes.contains(given), "the mode given is said: {modes}{}", run.context());
    say(&format!("the copy's log: {modes}"));
    // Said only by a copy whose window was shown a picture (a covered one may never be).
    match quitted.log.lines().find_map(|line| line.split_once("[start] steps after the window: ")) {
        Some((_, steps)) => say(&format!("the copy's steps after the window: {steps}")),
        None => say("the copy's window was shown no picture: its steps after the window were not said"),
    }
    // With the copy gone, sp says so (exit code 1) and starts nothing.
    run.sp(&["status"]).ok.then(|| panic!("a copy still answers after quitting{}", run.context()));
}

/// The operator's window's surface is set up again at the window's size whenever the two differ,
/// which waits for the GPU to come idle and is lost when the screens' thread hands in work at
/// that moment. A lost set-up left the window drawing for its own size onto a surface of the
/// size before, which the GPU refused on every frame from then on (seen on Windows, where a
/// new window takes its size a moment after it opens). The testing aid starts the surface at
/// half the window's size and loses the next eight set-ups: more than a new window's first
/// events bring (it is told its size a few times, and each time set its surface up again, which
/// hid a lost set-up on a Mac). Each is tried again later, the wait doubling, about three
/// seconds in all.
///
/// What it shows everywhere: every lost set-up was tried again, the surface ended at the
/// window's size (not the half it began at), and nothing the GPU refused was drawn meanwhile.
/// What it shows only where the window is given pictures (not on a Mac whose quiet copy is
/// covered or whose display sleeps, which it says): frames drawn after it, at that size.
#[test]
fn a_window_whose_surface_set_up_is_lost_draws_nothing_wrong_and_follows_its_size_after() {
    let Some(run) = Run::new("a_window_whose_surface_set_up_is_lost_draws_nothing_wrong_and_follows_its_size_after")
    else {
        return;
    };
    const FOLLOWS: &str = "Testing aid: the operator's window's surface follows its window again, at ";
    const DREW: &str = "Testing aid: the operator's window was drawn at ";
    let copy = run.start(&[("SOFTPRESENTER_SURFACE_RACE", "8")]);
    // Something to draw, until the set-ups are all lost, one has worked and a frame was drawn.
    let said = |what: &str| run.log().contains(what);
    let began = Instant::now();
    let mut followed_at = None;
    let drew = loop {
        copy.ok(&["go", "Sample song"]);
        copy.ok(&["next"]);
        copy.ok(&["clear", "all"]);
        if followed_at.is_none() && said(FOLLOWS) {
            followed_at = Some(Instant::now());
        }
        // A window that is given no picture (below) still sets its surface up; its first frame
        // is waited for a little longer than that.
        let over = match followed_at {
            Some(at) => at.elapsed() > Duration::from_secs(5),
            None => began.elapsed() > Duration::from_secs(60),
        };
        if said(DREW) || over {
            break said(DREW);
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let quitted = copy.quit();
    let log = &quitted.log;
    // The switches set are named in the log as it starts, every one honoured in a test copy.
    let switches = log.lines().find(|line| line.contains("[testing] Testing switches set: ")).unwrap_or_default();
    assert!(switches.contains("SOFTPRESENTER_SURFACE_RACE"), "the log names the switch: {switches:?}");
    assert!(!switches.contains("left alone"), "a test copy honours it: {switches:?}");
    let lost = log.matches("Testing aid: a set-up of the operator's window's surface was lost").count();
    assert_eq!(lost, 8, "the eight set-ups were lost, each tried again later{}", run.context());
    // "1440x806" after `before` in the first log line that has it.
    let size_after = |before: &str| -> Option<(u32, u32)> {
        let rest = log.split_once(before)?.1;
        let (w, rest) = rest.split_once('x')?;
        let h: String = rest.chars().take_while(char::is_ascii_digit).collect();
        Some((w.parse().ok()?, h.parse().ok()?))
    };
    let began_at = size_after("Testing aid: the operator's window's surface starts at ");
    let window = size_after(", half its window's ");
    let followed = size_after(FOLLOWS);
    assert!(began_at.is_some() && window.is_some(), "the aid said the sizes it began with{}", run.context());
    assert_ne!(began_at, window, "the surface began smaller than its window{}", run.context());
    assert_eq!(followed, window, "the surface was set up at the window's size in the end{}", run.context());
    quitted.assert_clean(&run);
    if drew {
        assert_eq!(size_after(DREW), window, "the frames after were drawn at the window's size{}", run.context());
    } else {
        // A Mac gives a window covered by others no picture to draw into, and a quiet copy's
        // windows open behind everything.
        say_skipped(
            "the frames after a lost set-up",
            "the copy's window was given no picture to draw into (covered, or the display is asleep)",
        );
    }
}

/// A window a Wayland desktop shows nowhere stops nothing. On a Wayland desktop the graphics
/// drivers' shared code waited, each time a picture was shown in a window, for the desktop to
/// say it had drawn the one before, without limit, and a desktop says that only for a window
/// it shows: the second picture shown in a window that was covered never returned, with the
/// graphics library's queue held, and the screens, the operator's window, `sp` and Quit all
/// stood still behind it (see `surface_setup::present_mode`).
///
/// It needs a desktop that shows one window at a time and tells the others nothing (`cage`),
/// which the run names with SOFTPRESENTER_E2E_ONE_WINDOW_SHOWN=1: told so where there is no
/// Wayland desktop it fails, and without it it says it was skipped. A copy has two windows
/// there, the operator's and Screen 1's, so one of them is covered from the start. Then a
/// third is opened (a screen called Cover), which leaves two of the three covered; it is
/// closed again, so a window that was covered is shown again; and Screen 1's own window is
/// closed and opened again. Each time slides are stepped through with a fade each, so pictures
/// are shown in every window: every step is answered, the screens' thread draws the fades,
/// what is live is the slide the steps came to, and the copy quits with a window covered.
/// Which window the desktop shows at each point is not read here, nor what it shows in it.
#[test]
fn a_window_a_wayland_desktop_does_not_show_stops_nothing() {
    let name = "a_window_a_wayland_desktop_does_not_show_stops_nothing";
    // Testing aid: SOFTPRESENTER_E2E_ONE_WINDOW_SHOWN=1 says the desktop shows one window at a time.
    if std::env::var_os("SOFTPRESENTER_E2E_ONE_WINDOW_SHOWN").is_none() {
        say_skipped(name, "it needs a Wayland desktop that shows one window at a time (cage), and to be told so");
        return;
    }
    assert!(
        cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_some(),
        "SOFTPRESENTER_E2E_ONE_WINDOW_SHOWN is set, but there is no Wayland desktop here"
    );
    let run = Run::new(name).expect("a copy can be started where SOFTPRESENTER_E2E_ONE_WINDOW_SHOWN is set");
    let copy = run.start(&[]);
    let log = run.log();
    assert!(log.contains("this is a Wayland desktop"), "the copy's windows are a Wayland desktop's{}", run.context());
    assert!(log.contains("Screen 1: asked for a window"), "Screen 1 is a window{}", run.context());
    copy.ok(&["settings", "set", "transition=dissolve:0.2"]);
    copy.ok(&["go", "Sample song"]);
    let fades = || run.log().matches(" fade of ").count();
    let slide = || copy.status()["live"]["slide"].as_u64().unwrap_or_default();
    // Nine steps, there and back and one on, each answered, each fade drawn by the screens'
    // thread; what is live after them is the slide after the one before them.
    let stepped = |what: &str| {
        let (before, from, began) = (fades(), slide(), Instant::now());
        let mut slowest = Duration::ZERO;
        for step in ["next", "previous"].into_iter().cycle().take(9) {
            slowest = slowest.max(copy.ok(&[step]).took);
            std::thread::sleep(Duration::from_millis(400));
        }
        while fades() < before + 7 && began.elapsed() < Duration::from_secs(30) {
            std::thread::sleep(Duration::from_millis(100));
        }
        let (drawn, to) = (fades() - before, slide());
        say(&format!(
            "{name}: {what}: 9 steps answered, the slowest in {slowest:?}; {drawn} fades drawn; slide {from} to {to}"
        ));
        assert!(drawn >= 7, "{what}: the screens' thread drew {drawn} fades for 9 steps{}", run.context());
        assert!(slowest < Duration::from_secs(2), "{what}: a step was answered in {slowest:?}{}", run.context());
        assert_eq!(to, from + 1, "{what}: the slide that is live after the steps{}", run.context());
    };
    stepped("two windows, as the copy opened");
    copy.ok(&["screen", "add", "audience", "Cover", "on", "window"]);
    stepped("a third window opened");
    copy.ok(&["screen", "set", "Cover", "output=off"]);
    stepped("the third window closed again");
    copy.ok(&["screen", "set", "Screen 1", "output=off"]);
    copy.ok(&["screen", "set", "Screen 1", "output=window"]);
    stepped("Screen 1's window closed and opened again");
    copy.quit().assert_clean(&run);
}

#[test]
fn sp_is_answered_menu_quit_however_late_the_reply_is_written() {
    let Some(run) = Run::new("sp_is_answered_menu_quit_however_late_the_reply_is_written") else { return };
    // Each reply is written half a second late (SOFTPRESENTER_SLOW_REPLIES), as when the thread
    // that writes it runs late on a busy computer. `menu Quit`'s is handed over as the app begins
    // to leave, and the app had ended by then: sp read nothing ("EOF while parsing").
    let copy = run.start(&[("SOFTPRESENTER_SLOW_REPLIES", "500")]);
    copy.ok(&["menu", "Quit"]);
    copy.wait_for_quit(QUIT_WITHIN).assert_clean(&run);
}

#[test]
fn a_run_that_was_closed_from_outside_is_said_once_at_the_next_start() {
    let Some(run) = Run::new("a_run_that_was_closed_from_outside_is_said_once_at_the_next_start") else { return };
    let mut copy = run.start(&[]);
    // Killed, as Task Manager or a shutdown closes it: it leaves its note that it was running.
    copy.kill();
    assert!(run.data.join("running").exists(), "a copy that didn't quit leaves its note{}", run.context());
    let copy = run.start(&[]);
    let quitted = copy.quit();
    quitted.assert_clean(&run);
    let said: Vec<&str> = quitted.log.lines().filter(|line| line.contains("[start] the last run")).collect();
    assert_eq!(said.len(), 1, "said once, by the second copy: {said:?}{}", run.context());
    assert!(
        said[0].contains(", started ")
            && said[0].contains(") ended without quitting: it crashed, or was closed from outside ("),
        "{}",
        said[0]
    );
}

/// After two starts in a row that ended before the window was up, the next says so in the log
/// (and in a message window, in a run that isn't quiet) and tries software graphics, except on a
/// Mac, which has none; once it has started, the start after it is an ordinary one again.
#[test]
fn after_two_starts_that_never_finished_software_graphics_and_the_usual_ones_take_turns() {
    let name = "after_two_starts_that_never_finished_software_graphics_and_the_usual_ones_take_turns";
    let Some(run) = Run::new(name) else { return };
    // What the second of two starts that crashed leaves.
    std::fs::create_dir_all(&run.data).expect("the copy's data folder");
    let left = "SoftPresenter 1.0.1\nstarted 2026-12-22T10:00:00+01:00\nunfinished 1\nstarting\ncrashed\n";
    std::fs::write(run.data.join("running"), left).expect("the note of the start before");
    let this_start = |log: &str| log.rsplit("[start] SoftPresenter").next().unwrap_or_default().to_owned();
    // A copy answers before its window is up: what it notes and lets go of then is waited for.
    let finished = || {
        let note = || std::fs::read_to_string(run.data.join("running")).unwrap_or_default();
        let end = Instant::now() + Duration::from_secs(30);
        while !(note().contains("\nstarting\n") && note().contains("\nopened\n")) {
            assert!(Instant::now() < end, "the start finished: {:?}{}", note(), run.context());
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let copy = run.start(&[]);
    let log = this_start(&run.log());
    assert!(log.contains("[start] unfinished starts: the last 2 times, "), "it says so{}", run.context());
    assert_eq!(log.contains("This start tries software graphics first"), !cfg!(target_os = "macos"));
    if !cfg!(target_os = "macos") {
        let none = log.contains("[graphics] no software graphics here made a device");
        // Windows always has its own (WARP); a Linux computer may have none.
        assert!(!(none && cfg!(windows)), "Windows' software graphics made a device{}", run.context());
        assert!(none || draws_in_software(&copy), "it draws with software graphics{}", run.context());
        assert!(none || log.contains("Why: the last 2 starts ended before the window was up"), "{log}");
    }
    finished();
    copy.quit().assert_clean(&run);
    let copy = run.start(&[]);
    finished();
    let log = this_start(&run.log());
    assert!(!log.contains("unfinished start") && !log.contains("software graphics first"), "{log}");
    copy.quit().assert_clean(&run);
    // Software graphics got the last start through, and one more never finishes: they are tried
    // at once. Where they end the start as well, the usual ones get their turn.
    let crashed_after = |lines: &str| {
        let left = format!("SoftPresenter 1.0.1\nstarted 2026-12-22T10:00:00+01:00\n{lines}starting\ncrashed\n");
        std::fs::write(run.data.join("running"), left).expect("the note of the start before");
    };
    let worked = run.data.join("software-graphics");
    assert!(!worked.exists(), "the start with the usual graphics finished");
    for (lines, worked_before, software) in
        [("", true, true), ("", false, false), ("unfinished 2\nsoftware\n", true, false)]
    {
        crashed_after(lines);
        // Software graphics that got the start before through left theirs.
        let _ = std::fs::remove_file(&worked);
        if worked_before {
            std::fs::write(&worked, "").expect("the note that they worked");
        }
        let copy = run.start(&[]);
        let log = this_start(&run.log());
        let tries = software && !cfg!(target_os = "macos");
        assert_eq!(log.contains("This start tries software graphics first"), tries, "{lines:?} {worked_before}: {log}");
        finished();
        // Drawn by them, that is kept for the next start; by the usual ones, it goes. A Mac never
        // tries them, and leaves the note alone.
        let kept = if cfg!(target_os = "macos") { worked.exists() } else { software && draws_in_software(&copy) };
        let end = Instant::now() + Duration::from_secs(10);
        while worked.exists() != kept && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(worked.exists(), kept, "{lines:?} {worked_before}{}", run.context());
        copy.quit().assert_clean(&run);
    }
}

#[test]
fn a_damaged_screens_file_is_kept_aside_and_said_at_the_start() {
    let Some(run) = Run::new("a_damaged_screens_file_is_kept_aside_and_said_at_the_start") else { return };
    // Cut short part way through, as a power cut during a save leaves it.
    let damaged = br#"{"format":"softpresenter-screens","version":1,"screens":[{"id":"6f0e1c52-8d1e-4d39-9f38"#;
    std::fs::create_dir_all(&run.data).expect("the copy's data folder");
    std::fs::write(run.data.join("screens.json"), damaged).expect("the damaged file");
    let copy = run.start(&[]);
    let kept = run.data.join("screens (could not be read).json");
    assert_eq!(std::fs::read(&kept).ok().as_deref(), Some(&damaged[..]), "the bytes are kept{}", run.context());
    let reply = copy.ok(&["notices"]);
    let told: Vec<&Value> = reply
        .data
        .as_array()
        .into_iter()
        .flatten()
        .filter(|notice| notice["text"].as_str().is_some_and(|text| text.contains("screen settings")))
        .collect();
    assert_eq!(told.len(), 1, "said once: {}{}", reply.text, run.context());
    assert_eq!(told[0]["kind"], "trouble", "{}", reply.text);
    assert_eq!(
        told[0]["text"].as_str().unwrap_or_default(),
        format!(
            "SoftPresenter couldn't read its screen settings, so it started with new ones. The old file is kept as {}.",
            kept.display()
        )
    );
    // The app runs on the screens it made, and the log says why.
    assert!(!copy.ok(&["screens"]).text.is_empty());
    let quitted = copy.quit();
    quitted.assert_clean(&run);
    assert!(
        quitted.log.lines().any(|line| line.contains("[settings] screens.json") && line.contains("It was kept as")),
        "the log says why{}",
        run.context()
    );
    assert_eq!(std::fs::read(&kept).ok().as_deref(), Some(&damaged[..]), "still kept after the quit{}", run.context());
}

/// A list of the displays (`--list-displays`) may run beside the copy running on its folder and
/// opens no window: it never reads the media bin's file, so it can't keep a damaged one aside
/// with nobody told, leaving the next start an empty bin and no notice. The start that opens the
/// window keeps it aside and says so.
#[test]
fn a_list_of_the_displays_leaves_a_damaged_media_bin_to_the_start_that_opens_the_window() {
    let name = "a_list_of_the_displays_leaves_a_damaged_media_bin_to_the_start_that_opens_the_window";
    let Some(run) = Run::new(name) else { return };
    let damaged = br#"{"entries":[{"id":"0f5f6b0e-1111-4c4c-8888-0000000000"#;
    std::fs::create_dir_all(&run.data).expect("the copy's data folder");
    let media = run.data.join("media.json");
    std::fs::write(&media, damaged).expect("the damaged file");
    let mut command = run.program();
    command.arg("--list-displays");
    let (status, stdout, stderr, _) = run_to_end(command, None, COMMAND_WITHIN);
    assert!(status.is_some_and(|status| status.success()), "--list-displays: {status:?} {stdout:?} {stderr:?}");
    assert!(stdout.contains("display "), "it listed the displays: {stdout:?}");
    let kept = run.data.join("media (could not be read).json");
    assert_eq!(std::fs::read(&media).ok().as_deref(), Some(&damaged[..]), "left as it was{}", run.context());
    assert!(!kept.exists(), "nothing kept aside by a list of the displays");
    let copy = run.start(&[]);
    assert_eq!(std::fs::read(&kept).ok().as_deref(), Some(&damaged[..]), "kept by the start{}", run.context());
    let reply = copy.ok(&["notices"]);
    let told = reply.data.as_array().into_iter().flatten().filter(|notice| {
        notice["text"].as_str().is_some_and(|text| text.starts_with("SoftPresenter couldn't read its media bin"))
    });
    assert_eq!(told.count(), 1, "said once: {}{}", reply.text, run.context());
    copy.quit().assert_clean(&run);
}

/// A picture the media bin had when the app last closed whose file isn't there at the start (on
/// a drive not plugged in) stays in the bin, marked missing, is never put on screen, and comes back
/// by itself once its file is there again; the bin's file still names it.
#[test]
fn a_media_file_not_there_at_the_start_stays_in_the_bin_and_comes_back() {
    let Some(run) = Run::new("a_media_file_not_there_at_the_start_stays_in_the_bin_and_comes_back") else { return };
    std::fs::create_dir_all(&run.data).expect("the copy's data folder");
    let picture = run.file("On the drive.png");
    let id = "3c1d6a52-8f0b-4b8e-9c7a-2f1e5d4c3b2a";
    // And pictures that are there, read after the missing one is refused, as in a real bin.
    let here: Vec<PathBuf> = (0..3).map(|n| run.file(&format!("Here {n}.png"))).collect();
    for path in &here {
        write_png(path, [90, 160, 60]);
    }
    let mut entries = vec![serde_json::json!({ "id": id, "path": picture })];
    entries.extend(here.iter().map(|path| serde_json::json!({ "path": path })));
    let list = serde_json::json!({ "entries": entries, "playlists": [] });
    std::fs::write(run.data.join("media.json"), list.to_string()).expect("the media bin's file");
    let copy = run.start(&[]);
    let told = |copy: &Copy| -> usize {
        let reply = copy.ok(&["notices"]);
        reply
            .data
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|notice| notice["text"].as_str())
            .filter(|text| text.starts_with("1 picture or video in the media bin isn't on this computer"))
            .count()
    };
    // Told once the bin has been read: kept in it, marked, with Locate….
    let began = Instant::now();
    while told(&copy) == 0 {
        assert!(began.elapsed() < Duration::from_secs(15), "the notice came{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(told(&copy), 1, "said once{}", run.context());
    let bin = copy.ok(&["media"]);
    assert!(bin.text.contains("On the drive.png"), "still in the bin: {}", bin.text);
    // Never put on screen: refused, and nothing on the media layer.
    copy.refused(&["media", "show", "On the drive.png"], "isn't on this computer");
    assert!(copy.status()["media"].is_null(), "nothing on the media layer{}", run.context());
    // Nor on the Announcements layer.
    copy.refused(&["announce", "media", "On the drive.png"], "isn't on this computer");
    assert!(copy.status()["announcements"].is_null(), "nothing on the Announcements layer{}", run.context());
    // The bin changes meanwhile (a picture added), and is saved: still with it.
    let other = run.file("Other.png");
    write_png(&other, [200, 90, 30]);
    copy.ok(&["media", "add", &other.to_string_lossy()]);
    let file = run.data.join("media.json");
    let began = Instant::now();
    let saved = loop {
        let saved = std::fs::read_to_string(&file).unwrap_or_default();
        if saved.contains("Other.png") {
            break saved;
        }
        assert!(began.elapsed() < Duration::from_secs(10), "the bin was saved{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(saved.contains(id), "the bin's file still names it: {saved}");
    // The drive comes back: the file is there again, and the item with it, the notice gone.
    write_png(&picture, [30, 90, 200]);
    let began = Instant::now();
    while told(&copy) > 0 {
        assert!(began.elapsed() < Duration::from_secs(30), "it came back{}", run.context());
        std::thread::sleep(Duration::from_millis(200));
    }
    copy.ok(&["media", "show", "On the drive.png"]);
    copy.wait_for("the picture on screen", Duration::from_secs(10), |status| status["media"] == "On the drive.png");
    copy.quit().assert_clean(&run);
}

/// A song document of pictures (made up for the test) comes in as a presentation of its slides:
/// the picture behind its first slide is copied into the library's Media folder and the media bin,
/// and shows when the slide goes on screen; the one behind the second isn't on this computer, so
/// it is named and kept in the bin, marked missing; the picture in a box is copied too; the files
/// copied are left as they were. A song with words over a picture comes with its words and its
/// pictures, the same files copied once. An empty document is said to be empty.
#[test]
fn a_song_document_of_pictures_comes_in_as_slides_with_its_pictures() {
    use sp_model::pro_example::{PICTURE, field, filled_element, item, presentation_of, slide_of, typed_media_action};
    let words = |text: &str| field(1, &[field(2, b"Box"), field(13, &field(5, text.as_bytes()))].concat());
    let name = "a_song_document_of_pictures_comes_in_as_slides_with_its_pictures";
    let Some(run) = Run::new(name) else { return };
    write_png(&run.file("Sky.png"), [30, 90, 200]);
    write_png(&run.file("Badge.png"), [200, 90, 30]);
    let size = [1920.0, 1080.0];
    let badge = filled_element(&item("Badge.png", PICTURE, &[]), Some([100.0, 100.0, 400.0, 300.0]));
    let document = presentation_of(
        "Inside name",
        &[
            ("a", slide_of("a", &[badge], size, &[typed_media_action(&item("Sky.png", PICTURE, &[]))])),
            ("b", slide_of("b", &[], size, &[typed_media_action(&item("Gone.png", PICTURE, &[]))])),
        ],
    );
    let file = run.file("Harvest Day.pro");
    std::fs::write(&file, document).expect("the document");
    let empty = run.file("Spare.pro");
    std::fs::write(&empty, field(3, b"A name and nothing else")).expect("the empty document");
    // Words over the sky filling the slide, the badge in front of it.
    let whole = filled_element(&item("Sky.png", PICTURE, &[]), None);
    let badge = filled_element(&item("Badge.png", PICTURE, &[]), Some([1400.0, 60.0, 400.0, 300.0]));
    let song = presentation_of(
        "Inside name",
        &[("a", slide_of("a", &[words(r"{\rtf1 Light upon the water}"), badge, whole], size, &[]))],
    );
    let song_file = run.file("Harbour Song.pro");
    std::fs::write(&song_file, song).expect("the song document");
    let originals = (std::fs::read(run.file("Sky.png")).unwrap(), std::fs::read(run.file("Badge.png")).unwrap());
    let copy = run.start(&[]);

    let imported = copy.ok(&["song", "import", &file.to_string_lossy()]);
    assert!(imported.text.contains("Harvest Day"), "{}", imported.text);
    let notes = imported.data["notes"].to_string();
    assert!(notes.contains("Harvest Day: not on this computer: Gone.png."), "{notes}");
    assert_eq!(imported.data["pictures"], 1, "the one there, brought into the bin: {}", imported.data);
    let bin = copy.ok(&["media"]);
    assert!(bin.text.contains("Sky.png") && bin.text.contains("Gone.png"), "both in the bin: {}", bin.text);
    let copied = || -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(run.data.join("Media"))
            .map(|read| read.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        names.sort();
        names
    };
    assert_eq!(copied(), ["Badge.png", "Sky.png"], "copied into the library{}", run.context());
    // The first slide on screen: the sky behind it.
    copy.ok(&["go", "Harvest Day", "1"]);
    copy.wait_for("the picture behind the slide", Duration::from_secs(10), |status| status["media"] == "Sky.png");
    // The second's isn't on this computer: kept in the bin, marked missing once the bin has
    // looked for it, and never shown.
    let began = Instant::now();
    while !copy.ok(&["notices"]).data.to_string().contains("isn't on this computer") {
        assert!(began.elapsed() < Duration::from_secs(15), "the missing picture was told{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    copy.refused(&["media", "show", "Gone.png"], "isn't on this computer");
    copy.refused(&["song", "import", &empty.to_string_lossy()], "Spare.pro is empty: it has no slides.");
    // A song with words: its words as ever, and its pictures, the files the library has already.
    let imported = copy.ok(&["song", "import", &song_file.to_string_lossy()]);
    assert!(imported.text.contains("Harbour Song"), "{}", imported.text);
    let slides = copy.ok(&["slides", "Harbour Song"]).data;
    assert_eq!(slides[0]["words"], "Light upon the water", "{slides}");
    assert_eq!(copied(), ["Badge.png", "Sky.png"], "each file copied once{}", run.context());
    // The files of the person's own are as they were, where they were.
    let now = (std::fs::read(run.file("Sky.png")).unwrap(), std::fs::read(run.file("Badge.png")).unwrap());
    assert!(now == originals, "the originals are left as they were{}", run.context());
    copy.quit().assert_clean(&run);
}

#[test]
fn startup_repairs_styled_lyrics_once() {
    use sp_model::{ObjectKind, SpanStyle, TextSpan};

    let Some(run) = Run::new("startup_repairs_styled_lyrics_once") else { return };
    let songs = run.data.join("Songs");
    std::fs::create_dir_all(&songs).unwrap();

    let mut old = sp_model::parse_song_text(
        "12 You&#39;re Here",
        "[Verse 1]\nÉ you&#39;re my God &amp;#39;\n\n[Chorus]\nLight rises\n\n[Verse 2]\nMorning comes",
    );
    old.follow_parts_as_text("Chorus after each verse");
    let slide = &mut old.groups[0].slides[0];
    slide.notes = Some("Leave &#39; in the notes".to_owned());
    let ObjectKind::Text { spans, .. } = &mut slide.objects[0].kind else { panic!("lyric box") };
    let bold = SpanStyle { weight: Some(700), ..Default::default() };
    let italic = SpanStyle { italic: Some(true), ..Default::default() };
    *spans = vec![TextSpan::new(2, 12, bold.clone()), TextSpan::new(13, 19, italic.clone())];
    let old_path = songs.join(format!("{}.sppres", old.id));
    std::fs::write(&old_path, sp_model::to_json(&old)).unwrap();

    let clean = sp_model::parse_song_text("Clean Song", "[Verse 1]\nThe river flows");
    let clean_path = songs.join(format!("{}.sppres", clean.id));
    let clean_json = sp_model::to_json(&clean);
    std::fs::write(&clean_path, &clean_json).unwrap();
    let modified = |path: &Path| std::fs::metadata(path).unwrap().modified().unwrap();
    let backdate = |path: &Path| {
        let date = std::time::SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(date).unwrap();
        modified(path)
    };
    let clean_time = backdate(&clean_path);

    let service = serde_json::json!({
        "format": "softpresenter-services", "version": 2, "current": 0,
        "list": [{"name": "Sunday", "items": [
            {"kind": "song", "key": old.id.to_string(), "title": old.title}
        ]}]
    });
    std::fs::write(run.data.join("services.json"), service.to_string()).unwrap();

    let copy = run.start(&[]);
    let playlist = copy.ok(&["playlist", "Sunday"]).data;
    assert_eq!(playlist[0]["title"], "12 You're Here");
    assert_eq!(playlist[0]["id"], old.id.to_string());
    let quit = copy.quit();
    quit.assert_clean(&run);
    let repaired_line = "[songs] Repaired HTML references in 1 library song";
    assert_eq!(quit.log.matches(repaired_line).count(), 1);
    let repaired_json = std::fs::read_to_string(&old_path).unwrap();
    let mut expected = old;
    expected.title = "12 You're Here".to_owned();
    let ObjectKind::Text { text, spans, .. } = &mut expected.groups[0].slides[0].objects[0].kind else {
        panic!("lyric box")
    };
    *text = "É you're my God &#39;".to_owned();
    *spans = vec![TextSpan::new(2, 8, bold), TextSpan::new(9, 15, italic)];
    assert_eq!(sp_model::from_json(&repaired_json).unwrap(), expected);
    assert_eq!(modified(&clean_path), clean_time);
    assert_eq!(std::fs::read_to_string(&clean_path).unwrap(), clean_json);

    let repaired_time = backdate(&old_path);
    run.start(&[]).quit().assert_clean(&run);
    assert_eq!(modified(&old_path), repaired_time, "the repaired song is written only once");
    assert_eq!(std::fs::read_to_string(&old_path).unwrap(), repaired_json);
    assert_eq!(modified(&clean_path), clean_time);
}

#[test]
fn import_as_written_waits_for_the_screen_and_reimport_finds_both_older_readings() {
    let Some(run) = Run::new("import_as_written_waits_for_the_screen_and_reimport_finds_both_older_readings") else {
        return;
    };
    let folder = run.file("Imported songs");
    std::fs::create_dir_all(&folder).unwrap();
    let paired = folder.join("Test Rain.txt");
    let verse = "Rain in the valley\nДождь в долине\n\nThe wind has turned\nВетер переменился\n\nA star comes out\nПоявилась звезда";
    std::fs::write(&paired, format!("Verse 1\n{verse}")).unwrap();
    let legacy = folder.join("Old_Test_Song.txt");
    std::fs::write(
        &legacy,
        format!("Verse 1\n{verse}\nChorus\nBack to the lane\nVerse 2\nPast the trees\nChorus\nBack to the lane"),
    )
    .unwrap();
    // The prior build stored the raw filename, the unpaired verses and both choruses.
    let old = sp_model::parse_song_text(
        "Old_Test_Song",
        &format!(
            "[Verse 1]\n{verse}\n\n[Chorus]\nBack to the lane\n\n[Verse 2]\nPast the trees\n\n[Chorus]\nBack to the lane"
        ),
    );
    let songs = run.data.join("Songs");
    std::fs::create_dir_all(&songs).unwrap();
    let old_file = songs.join(format!("{}.sppres", old.id));
    std::fs::write(old_file, sp_model::to_json(&old)).unwrap();

    let copy = run.start(&[]);
    copy.ok(&["library", "new", "Imported songs"]);
    copy.ok(&["song", "import", &paired.to_string_lossy(), "--library", "Imported songs"]);
    copy.ok(&["playlist", "new", "Test Service"]);
    copy.ok(&["playlist", "add", "Test Rain", "to", "Test Service"]);
    let library = || copy.ok(&["library", "Imported songs"]).data;
    let playlist = || copy.ok(&["playlist", "Test Service"]).data;
    let before_library = library();
    let before_playlist = playlist();
    let id = before_library[0]["id"].as_str().expect("imported into the library");
    assert_eq!(before_playlist[0]["id"], id);
    assert_eq!(before_playlist[0]["missing"], false);
    let words = || copy.ok(&["song", "text", id]).text;
    let paired_words = words();
    assert_eq!(paired_words.matches("\n--\n").count(), 3, "{paired_words}");
    let offer = || {
        let notices = copy.ok(&["notices"]).data;
        notices
            .as_array()
            .unwrap()
            .iter()
            .find_map(|notice| (notice["actions"][0]["id"] == "import:as-written").then(|| notice["id"].to_string()))
            .expect("Import as written is offered")
    };
    copy.ok(&["go", id, "1"]);
    let live = copy.status()["live"].clone();
    copy.assert_live("Test Rain", 1);
    let skipped = copy.ok(&["notices", "answer", &offer(), "import:as-written"]);
    assert!(skipped.text.contains("Test Rain is on screen"), "{}", skipped.text);
    assert_eq!(copy.status()["live"], live);
    assert_eq!(words(), paired_words);

    copy.ok(&["clear", "slide"]);
    let retried = copy.ok(&["notices", "answer", &offer(), "import:as-written"]);
    assert!(retried.text.contains("Imported as written"), "{}", retried.text);
    let written = words();
    assert!(written.contains("Rain in the valley\nДождь в долине"), "{written}");
    assert!(!written.contains("\n--\n"), "{written}");
    assert_eq!(library(), before_library);
    assert_eq!(playlist(), before_playlist);
    copy.ok(&["playlist", "go", "1", "1", "in", "Test Service"]);
    copy.assert_live("Test Rain", 1);
    assert!(copy.status()["live"]["words"].as_str().unwrap().contains("Дождь в долине"));

    let song_ids =
        || copy.ok(&["songs"]).data.as_array().unwrap().iter().map(|song| song["id"].clone()).collect::<Vec<_>>();
    let before = song_ids();
    let duplicate = copy.refused(&["song", "import", &folder.to_string_lossy()], "already");
    assert!(duplicate.text.contains("Old Test Song") && duplicate.text.contains("Test Rain"), "{}", duplicate.text);
    assert_eq!(song_ids(), before);
    assert_eq!(words(), written);
    let found = copy.ok(&["songs", "find", "--in", &folder.to_string_lossy()]);
    let source = found.data["sources"]
        .as_array()
        .unwrap()
        .iter()
        .find(|source| source["name"] == "Imported songs")
        .expect("the folder was read");
    assert_eq!(source["songs"], 2);
    assert_eq!(source["here"], 2);
    assert_eq!(source["new"], 0);
    copy.quit().assert_clean(&run);
}

/// A song file of the library that can't be read (one a newer version wrote) stays: the start
/// says so in the notices, with its title and why, and the same song brought in again (a song file
/// with its id) is not taken in as a second copy, nor written over the file that can't be read.
#[test]
fn a_library_song_that_cant_be_read_is_told_and_never_imported_again() {
    let Some(run) = Run::new("a_library_song_that_cant_be_read_is_told_and_never_imported_again") else { return };
    let id = "6b1f8f3e-3c4a-4d2e-9a51-6f0f2b9c1a77";
    let songs = run.data.join("Songs");
    std::fs::create_dir_all(&songs).expect("the library's Songs folder");
    let newer = serde_json::json!({
        "format": "softpresenter-presentation",
        "version": 999,
        "id": id,
        "title": "Evening Hymn",
    })
    .to_string();
    let unreadable = songs.join(format!("{id}.sppres"));
    std::fs::write(&unreadable, &newer).expect("the song file a newer version wrote");
    let words = run.file("Evening Hymn.txt");
    std::fs::write(&words, "Evening Hymn\n\nThe day is done, the lamps are lit\n").expect("the words");
    let copy = run.start(&[]);
    let reply = copy.ok(&["notices"]);
    let told: Vec<&str> = reply
        .data
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|notice| notice["text"].as_str())
        .filter(|text| text.contains("can't be read") && text.contains("Evening Hymn"))
        .collect();
    assert_eq!(told.len(), 1, "said once, with its title: {}{}", reply.text, run.context());
    assert!(told[0].starts_with("1 presentation can't be read"), "{told:?}");
    assert!(run.log().contains("can't be read"), "the log says so{}", run.context());
    // The same song again, readable this time, as a song file with its id: made from one the app
    // writes for words imported, with that id put in.
    copy.ok(&["song", "import", &words.to_string_lossy()]);
    let began = Instant::now();
    let written = loop {
        let found = std::fs::read_dir(&songs)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .find(|path| *path != unreadable && path.extension().is_some_and(|ending| ending == "sppres"));
        if let Some(found) =
            found.and_then(|path| std::fs::read_to_string(path).ok()).filter(|text| text.trim_end().ends_with('}'))
        {
            break found;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "the imported song was written{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    };
    let mut same: Value = serde_json::from_str(&written).expect("the song file the app wrote");
    same["id"] = Value::from(id);
    same["title"] = Value::from("Evening Hymn (again)");
    let again = run.file("again.sppres");
    std::fs::write(&again, same.to_string()).expect("the same song again");
    let reply = copy.sp(&["song", "import", &again.to_string_lossy()]);
    assert!(reply.text.contains("in a file that can't be read"), "it said why it didn't come in: {}", reply.text);
    let titles = copy.ok(&["songs"]);
    assert!(!titles.text.contains("Evening Hymn (again)"), "no second copy: {}", titles.text);
    assert_eq!(std::fs::read_to_string(&unreadable).ok().as_deref(), Some(newer.as_str()), "its file is as it was");
    copy.quit().assert_clean(&run);
}

/// A setting changed a moment before quitting, while its save waits its turn (the small
/// settings files are written at most every 300 ms each), is on disk after the quit.
#[test]
fn settings_changed_just_before_quitting_are_saved() {
    let Some(run) = Run::new("settings_changed_just_before_quitting_are_saved") else { return };
    let copy = run.start(&[]);
    copy.ok(&["settings", "set", "columns=5"]);
    copy.ok(&["settings", "set", "columns=7"]);
    copy.ok(&["timer", "new", "Walk-in", "countdown", "5:00"]);
    copy.ok(&["timer", "set", "Walk-in", "name", "Doors open"]);
    copy.quit().assert_clean(&run);
    let prefs: Value = serde_json::from_str(&std::fs::read_to_string(run.data.join("preferences.json")).unwrap())
        .expect("the settings file reads");
    assert_eq!(prefs["columns"], 7, "the last change is on disk: {prefs}");
    let timers = std::fs::read_to_string(run.data.join("timers.json")).expect("the timers file");
    assert!(timers.contains("Doors open") && !timers.contains("Walk-in"), "the last change is on disk: {timers}");
}

/// Themes are written by the library's writer, on its thread: a theme copied and renamed a
/// moment before quitting is on disk after, whole, and one deleted straight after it was copied
/// stays deleted (its file goes after its save is written, never before).
#[test]
fn themes_changed_just_before_quitting_are_saved_and_one_deleted_stays_deleted() {
    let name = "themes_changed_just_before_quitting_are_saved_and_one_deleted_stays_deleted";
    let Some(run) = Run::new(name) else { return };
    // Each file takes a while to write, as on a slow disk, so a save is still waiting when the
    // next command comes.
    let copy = run.start(&[("SOFTPRESENTER_SLOW_WRITES", "300")]);
    copy.ok(&["theme", "duplicate", "Built-in", "as", "Evening"]);
    copy.ok(&["theme", "rename", "Evening", "to", "Night"]);
    copy.ok(&["theme", "duplicate", "Built-in", "as", "Gone Soon"]);
    copy.ok(&["theme", "delete", "Gone Soon", "--yes"]);
    copy.quit().assert_clean(&run);
    let themes = run.data.join("Themes");
    let files: Vec<String> = std::fs::read_dir(&themes)
        .map(|entries| entries.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    let read = |file: &String| std::fs::read_to_string(themes.join(file)).unwrap_or_default();
    let named = |words: &str| files.iter().filter(|file| read(file).contains(words)).count();
    assert_eq!(named("\"Night\""), 1, "the renamed theme is on disk: {files:?}");
    assert_eq!(named("\"Evening\""), 0, "under its new name: {files:?}");
    assert_eq!(named("\"Gone Soon\""), 0, "the deleted theme stays deleted: {files:?}");
    assert!(files.iter().all(|file| file.ends_with(".sptheme")), "nothing half-written: {files:?}");
    let note = std::fs::read_to_string(run.data.join("themes-in-use.txt")).unwrap_or_default();
    assert!(note.starts_with("main="), "the note of the theme in use: {note:?}");
}

/// A song whose save fails (another program holds its file for a moment; here a folder stands
/// where the save is written, which fails on every system) is said once and tried again until it
/// is written, and that is said too; one still failing at quit is kept in the library's "Not
/// saved" folder, so the change isn't lost.
#[test]
fn a_failed_save_is_tried_again_and_kept_in_not_saved_if_it_still_fails_at_quit() {
    let name = "a_failed_save_is_tried_again_and_kept_in_not_saved_if_it_still_fails_at_quit";
    let Some(run) = Run::new(name) else { return };
    let file = run.file("Harbour Lights.txt");
    std::fs::write(&file, song_text(&[("Verse 1", "Lanterns on the water"), ("Chorus", "Bring the boats home")]))
        .expect("the song's file");
    let copy = run.start(&[]);
    copy.ok(&["song", "import", &file.to_string_lossy()]);
    let wait_until = |what: &str, within: Duration, ready: &dyn Fn() -> bool| {
        let began = Instant::now();
        while !ready() {
            assert!(began.elapsed() < within, "{what} didn't happen within {within:?}{}", run.context());
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let songs = run.data.join("Songs");
    let song_path = || {
        // The song's own file, never its save under way (`.<file>.saving`).
        std::fs::read_dir(&songs).ok()?.flatten().map(|entry| entry.path()).find(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            !name.starts_with('.')
                && name.ends_with(".sppres")
                && std::fs::read_to_string(path).is_ok_and(|text| text.contains("Lanterns on the water"))
        })
    };
    wait_until("the song's file", Duration::from_secs(10), &|| song_path().is_some());
    let song = song_path().expect("the song's file");
    let saving = song.with_file_name(format!(".{}.saving", song.file_name().unwrap().to_string_lossy()));
    let on_disk = || std::fs::read_to_string(&song).unwrap_or_default();
    let told = |words: &str| {
        copy.ok(&["notices"])
            .data
            .as_array()
            .into_iter()
            .flatten()
            .filter(|notice| notice["text"].as_str().is_some_and(|text| text.contains(words)))
            .count()
    };
    const TRYING: &str = "SoftPresenter tries again in a moment";
    // The save can't be written: said once, while it is tried again.
    std::fs::create_dir_all(&saving).expect("a folder where the save is written");
    copy.ok(&["slide", "text", "Harbour Lights", "2", "Bring the boats home tonight"]);
    wait_until("the failure said", Duration::from_secs(15), &|| told(TRYING) == 1);
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(told(TRYING), 1, "said once, not at every try{}", run.context());
    assert!(!on_disk().contains("tonight"), "not written yet");
    // The other program lets go: the next try writes it, and that is said.
    std::fs::remove_dir(&saving).expect("the folder taken away");
    wait_until("the song written on a later try", Duration::from_secs(15), &|| on_disk().contains("tonight"));
    wait_until("the save said", Duration::from_secs(5), &|| told("\u{201c}Harbour Lights\u{201d} is saved now.") == 1);
    // Failing again (the notice is the same, and the list holds it once: the log has each), and
    // still failing at quit: kept in Not saved, never lost.
    let failures = || run.log().matches("[saving] could not write").count();
    let before = failures();
    std::fs::create_dir_all(&saving).expect("a folder where the save is written");
    copy.ok(&["slide", "text", "Harbour Lights", "2", "Bring the boats home at dawn"]);
    wait_until("the second failure", Duration::from_secs(15), &|| failures() > before);
    copy.quit().assert_clean(&run);
    assert!(!on_disk().contains("at dawn"), "the song's file is as the last save written left it");
    let kept: Vec<(String, String)> = std::fs::read_dir(run.data.join("Not saved"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| {
            let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
            (entry.file_name().to_string_lossy().into_owned(), text)
        })
        .collect();
    assert!(
        kept.iter().any(|(name, text)| name.starts_with("Harbour Lights ") && text.contains("at dawn")),
        "the change is kept in Not saved: {:?}{}",
        kept.iter().map(|(name, _)| name).collect::<Vec<_>>(),
        run.context()
    );
}

/// A settings file whose save fails (another program holds it for a moment; here a folder stands
/// where its save is written, which fails on every system) is said once and tried again, made
/// from what the app has then, until it is written, and that is said too; one still failing at
/// quit is kept, as the app has it, in the library's "Not saved" folder.
#[test]
fn a_settings_file_whose_save_fails_is_tried_again_and_kept_in_not_saved_at_quit() {
    let name = "a_settings_file_whose_save_fails_is_tried_again_and_kept_in_not_saved_at_quit";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[]);
    let wait_until = |what: &str, within: Duration, ready: &dyn Fn() -> bool| {
        let began = Instant::now();
        while !ready() {
            assert!(began.elapsed() < within, "{what} didn't happen within {within:?}{}", run.context());
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let told = |words: &str| {
        copy.ok(&["notices"])
            .data
            .as_array()
            .into_iter()
            .flatten()
            .filter(|notice| notice["text"].as_str().is_some_and(|text| text.contains(words)))
            .count()
    };
    let timers = run.data.join("timers.json");
    let saving = run.data.join("timers.json.part");
    let on_disk = || std::fs::read_to_string(&timers).unwrap_or_default();
    // The save can't be written: said once, while it is tried again.
    std::fs::create_dir_all(&saving).expect("a folder where the save is written");
    copy.ok(&["timer", "new", "Walk-in", "countdown", "5:00"]);
    wait_until("the failure said", Duration::from_secs(15), &|| {
        told("Could not save the timers") == 1 && told("SoftPresenter tries again in a moment") == 1
    });
    std::thread::sleep(Duration::from_millis(2500));
    assert_eq!(told("SoftPresenter tries again in a moment"), 1, "said once, not at every try{}", run.context());
    assert!(!on_disk().contains("Walk-in"), "not written yet");
    // The other program lets go: the next try writes it, and that is said.
    std::fs::remove_dir(&saving).expect("the folder taken away");
    wait_until("the timers written on a later try", Duration::from_secs(15), &|| on_disk().contains("Walk-in"));
    wait_until("the save said", Duration::from_secs(5), &|| told("\u{201c}timers.json\u{201d} is saved now.") == 1);
    // Failing again, and still failing at quit: kept in Not saved as the app has it.
    let failures = || run.log().matches("[saving] could not write").count();
    let before = failures();
    std::fs::create_dir_all(&saving).expect("a folder where the save is written");
    copy.ok(&["timer", "set", "Walk-in", "name", "Doors open"]);
    wait_until("the second failure", Duration::from_secs(15), &|| failures() > before);
    copy.quit().assert_clean(&run);
    assert!(!on_disk().contains("Doors open"), "the file is as the last save written left it");
    let kept: Vec<(String, String)> = std::fs::read_dir(run.data.join("Not saved"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| {
            let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
            (entry.file_name().to_string_lossy().into_owned(), text)
        })
        .collect();
    assert!(
        kept.iter()
            .any(|(name, text)| name.starts_with("timers ") && name.ends_with(".json") && text.contains("Doors open")),
        "the change is kept in Not saved: {:?}{}",
        kept.iter().map(|(name, _)| name).collect::<Vec<_>>(),
        run.context()
    );
}

// ---------------------------------------------------------------------------------------------
// One copy per data folder

/// What a start turned away by a copy already running on its folder says on its standard error.
const TURNED_AWAY: &str = "SoftPresenter is already open with this data folder";
/// What the copy running says in its log when a start turned away asks for it.
const ASKED_FORWARD: &str = "[start] another start of SoftPresenter";
/// What a start turned away by a copy that never answered adds to that copy's log (only the test
/// on a Mac and Linux, where it can hold the folder itself, reads it).
#[cfg(unix)]
const NO_ANSWER: &str = "[start] a start of SoftPresenter turned away by this copy got no answer";
/// How long a start turned away may take to end: it asks the copy running to come to the front,
/// for ten seconds at most if that one doesn't answer; the rest is for a slow, busy computer.
const TURNED_AWAY_WITHIN: Duration = Duration::from_secs(40);

/// How many starts opened the log (and so went on to open anything at all).
fn starts_logged(log: &str) -> usize {
    log.lines().filter(|line| line.contains("[start] SoftPresenter ")).count()
}

/// Waits for a start on a folder a copy already has to end by itself, and says how long it took.
fn turned_away(run: &Run, start: &mut Started, what: &str) -> ExitStatus {
    let began = Instant::now();
    let status = start.ended_within(TURNED_AWAY_WITHIN).unwrap_or_else(|| {
        panic!("{what} was still running {TURNED_AWAY_WITHIN:?} later: a second copy opened{}", run.context())
    });
    say(&format!("{}: {what} ended after {:.1} s", run.name, began.elapsed().as_secs_f64()));
    status
}

/// A GPU whose compiler refuses one of the painter's shaders (an Intel Iris 5100 on macOS 11.6
/// refused every compute shader, and the start stood for 13 seconds and ended saying only that no
/// graphics device was found). Testing aid: SOFTPRESENTER_SHADER_FAILS has the painters ask for
/// a pipeline the graphics must refuse.
#[test]
fn a_gpu_that_refuses_a_shader_ends_the_start_at_once_saying_which() {
    let Some(run) = Run::new("a_gpu_that_refuses_a_shader_ends_the_start_at_once_saying_which") else { return };
    let began = Instant::now();
    let mut start = run.launch(&[("SOFTPRESENTER_SHADER_FAILS", "1")]);
    let status = start
        .ended_within(Duration::from_secs(30))
        .unwrap_or_else(|| panic!("the start was still running 30 s later{}", run.context()));
    say(&format!("{}: the start ended after {:.1} s", run.name, began.elapsed().as_secs_f64()));
    assert!(!status.success(), "a start that couldn't draw ended with {status}{}", run.context());
    let said = start.stderr();
    // What happened, with the part refused by name; what may fix it on this system; where to
    // tell us.
    assert!(
        said.contains(
            "This computer's graphics can't run SoftPresenter. They refused a part it needs to draw: sp-render testing aid."
        ),
        "it said so: {said:?}"
    );
    assert!(said.contains(" may fix it"), "it said what may fix it: {said:?}");
    assert!(
        said.contains(
            "tell us which computer this is: github.com/esraell/SoftPresenter/issues and include the name above."
        ),
        "it said where to tell us: {said:?}"
    );
    // Which pipeline, and what the graphics said of it, are in the log (and on the standard error).
    let log = run.log();
    let why = log.lines().find(|line| line.contains("[gpu] The graphics (")).unwrap_or_default();
    assert!(why.contains("can't run the painter's shaders"), "the log says why{}", run.context());
    assert!(why.contains("sp-render testing aid"), "the log names the pipeline: {why:?}");
    assert!(!log.contains("panicked"), "nothing panicked{}", run.context());
}

/// What a start that couldn't make the home window's surface says (`App::start`) when the
/// graphics library started no backend at all, so that none was there to make it: wgpu-core
/// 30.0.2's `CreateSurfaceError::FailedToCreateSurfaceForAnyBackend` (`src/instance.rs`), whose
/// words end with the map of each backend's error, empty when there was none to ask. A backend
/// that started and then refused the surface (our OpenGL layer broken, say) names itself in the
/// map, and fails the test.
#[cfg(windows)]
const NO_BACKEND_FOR_THE_SURFACE: &str =
    "Could not draw to the home window: Failed to create surface for any enabled backend: {}";

/// Whether an OpenGL test that can't use OpenGL fails instead of skipping: the tests' own switch
/// `SOFTPRESENTER_E2E_REQUIRE_GL=1` (`0`, `off`, `no`, `false` or empty: skip), which runs on our
/// own Windows PCs set, where OpenGL works and a skip would hide a fault. Never read by the app.
#[cfg(windows)]
fn opengl_required() -> bool {
    std::env::var("SOFTPRESENTER_E2E_REQUIRE_GL")
        .is_ok_and(|asked| !matches!(asked.trim().to_ascii_lowercase().as_str(), "" | "0" | "off" | "no" | "false"))
}

/// A copy started through OpenGL (`WGPU_BACKEND=gl`) with these switches, once it answers and
/// its log says it draws through OpenGL. `None`, said, on a PC where OpenGL can't be used
/// (GitHub's runners have no OpenGL driver), and only by the start's own words for that: "No
/// graphics device could be used" (`App::start`), or the home window's surface not made because
/// no backend had started (`NO_BACKEND_FOR_THE_SURFACE`). A copy that ends before it answers for
/// any other reason fails, and so does every one with `SOFTPRESENTER_E2E_REQUIRE_GL` set.
#[cfg(windows)]
fn copy_through_opengl<'a>(run: &'a Run, name: &str, switches: &[(&str, &str)]) -> Option<Copy<'a>> {
    let began = Instant::now();
    let env: Vec<(&str, &str)> = [("WGPU_BACKEND", "gl")].into_iter().chain(switches.iter().copied()).collect();
    let (child, err) = run.spawn(&env);
    let mut copy = Copy { run, child, exit: None, err };
    loop {
        if let Ok(Some(status)) = copy.child.try_wait() {
            copy.exit = Some(status);
            let log = run.log();
            let no_device = |line: &&str| line.contains("No graphics device could be used");
            let no_backend = |line: &&str| line.trim_end().ends_with(NO_BACKEND_FOR_THE_SURFACE);
            if let Some(why) = log.lines().find(|line| no_device(line) || no_backend(line)) {
                let why = why.trim();
                let context = run.context();
                assert!(!opengl_required(), "OpenGL is required (SOFTPRESENTER_E2E_REQUIRE_GL): {why}{context}");
                say_skipped(name, &format!("OpenGL can't be used on this PC: {why}"));
                return None;
            }
            panic!("the copy stopped before it answered ({status}){}", run.context());
        }
        let mut command = run.program();
        command.args(["status", "--json"]);
        let (status, stdout, _, _) = run_to_end(command, None, COMMAND_WITHIN);
        if status.is_some_and(|status| status.success()) && stdout.contains("\"ok\": true") {
            break;
        }
        assert!(began.elapsed() < START_WITHIN, "the copy didn't answer within {START_WITHIN:?}{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    say(&format!("{name}: copy answered after {:.1} s", began.elapsed().as_secs_f64()));
    let log = run.log();
    let graphics = log.lines().find(|line| line.contains("[gpu] ")).unwrap_or_default();
    assert!(graphics.contains("(Gl, "), "the copy drew through OpenGL: {graphics:?}{}", run.context());
    Some(copy)
}

/// The testing aid's holds of the OpenGL context, as the copy's standard error says them.
#[cfg(windows)]
fn context_holds<'a>(stderr: &'a str, ms: &str) -> Vec<&'a str> {
    let held = format!("the OpenGL context was held {ms} ms longer");
    stderr.lines().filter(|line| line.contains(&held)).collect()
}

/// The log's events for a wait of more than a second for the OpenGL context, each with its time
/// and place (`long_context_wait`).
#[cfg(windows)]
fn long_context_waits(log: &str) -> Vec<&str> {
    log.lines().filter(|line| line.contains("for the OpenGL context, asked for in")).collect()
}

/// How long the log says one thread waited for the other's painters, from the hand-off's line
/// saying they were made (`output::wait_for_painters`); a failed test where there is none.
#[cfg(windows)]
fn painters_waited_for(run: &Run, log: &str, made: &str) -> f64 {
    let line = log.lines().find(|line| line.contains(made));
    line.and_then(|line| line.split(" waited ").nth(1))
        .and_then(|rest| rest.split(' ').next())
        .and_then(|seconds| seconds.parse().ok())
        .unwrap_or_else(|| panic!("the log says {made:?}{}", run.context()))
}

/// A PC whose graphics draw through OpenGL, with a driver slow to compile a shader (an Intel HD
/// Graphics 5500 on Windows 10, 18 December 2026): the screens' painter and the window's were
/// made at the same moment, on two threads, through the one OpenGL context the graphics library
/// shares between them, and while one compiled a shader the other waited more than a second for
/// the context, was told that meant a deadlock, and the start crashed. Now on OpenGL the
/// screens' painter is made first, alone, and the window's thread waits for it. Here the first
/// compute pipeline the screens' thread makes takes 7 s, the context held (testing aid:
/// SOFTPRESENTER_SLOW_GL_PIPELINES), longer than the 6 s a thread waits for the context before
/// it is taken for a deadlock. The start must only take longer, with no thread kept waiting.
#[cfg(windows)]
#[test]
fn a_slow_opengl_driver_holds_up_the_start_without_ending_it() {
    let name = "a_slow_opengl_driver_holds_up_the_start_without_ending_it";
    let Some(run) = Run::new(name) else { return };
    let Some(copy) = copy_through_opengl(&run, name, &[("SOFTPRESENTER_SLOW_GL_PIPELINES", "7000:1@output")]) else {
        return;
    };
    let quitted = copy.quit();
    let held = context_holds(&quitted.stderr, "7000");
    let screens = held.iter().filter(|line| line.contains("thread \"output\"")).count();
    assert_eq!((held.len(), screens), (1, 1), "the context was held once, by the screens: {held:#?}{}", run.context());
    // The window's thread waited for the screens' painter, made, not for the context.
    let waited = painters_waited_for(&run, &quitted.log, "the screens' painter was made first, alone");
    assert!(waited >= 7.0, "the window's thread waited out the screens' painter's 7 s hold: {waited} s");
    painters_waited_for(&run, &quitted.log, "the window's painters were made; the screens waited");
    let waits = long_context_waits(&quitted.log);
    assert!(waits.is_empty(), "no thread waited more than a second for the context: {waits:#?}");
    quitted.assert_clean(&run);
}

/// The other way round: the window's thread makes its painters while the screens' thread waits,
/// before it draws anything, though messages that would each start a pass queue up for it
/// meanwhile (a screen's window said to be uncovered every half second, testing aid:
/// SOFTPRESENTER_UNCOVER_EVERY; each pass asks the device to look at what is done, which takes
/// the context). The first compute pipeline the window's thread makes takes 7 s, the context
/// held: the screens' thread must wait for the window's painters, not for the context, which
/// would end it after 6 s.
#[cfg(windows)]
#[test]
fn a_slow_opengl_driver_making_the_windows_painters_holds_up_no_screen() {
    let name = "a_slow_opengl_driver_making_the_windows_painters_holds_up_no_screen";
    let Some(run) = Run::new(name) else { return };
    let switches = [("SOFTPRESENTER_SLOW_GL_PIPELINES", "7000:1@main"), ("SOFTPRESENTER_UNCOVER_EVERY", "500")];
    let Some(copy) = copy_through_opengl(&run, name, &switches) else { return };
    let quitted = copy.quit();
    let held = context_holds(&quitted.stderr, "7000");
    let window = held.iter().filter(|line| line.contains("thread \"main\"")).count();
    assert_eq!((held.len(), window), (1, 1), "the context was held once, by the window: {held:#?}{}", run.context());
    painters_waited_for(&run, &quitted.log, "the screens' painter was made first, alone");
    let waited = painters_waited_for(&run, &quitted.log, "the window's painters were made; the screens waited");
    assert!(waited >= 7.0, "the screens' thread waited out the window's 7 s hold: {waited} s");
    let waits = long_context_waits(&quitted.log);
    assert!(waits.is_empty(), "no thread waited more than a second for the context: {waits:#?}");
    quitted.assert_clean(&run);
}

/// The start that crashed on 18 December 2026, as its three reports tell it: the window's thread
/// asked for the OpenGL context to make its thumbnails' painter, waited its second in vain and
/// panicked, waited another second in vain to let go of what it had made and panicked again, and
/// the program ended, 4 s after it began. So the screens' thread held the context for more than a
/// second twice over: here its first two compute pipelines take 2.5 s each. The start must be
/// 5 s longer and nothing else: no thread asks for the context meanwhile, and nothing panics.
#[cfg(windows)]
#[test]
fn the_opengl_start_that_crashed_on_18_december_only_takes_longer() {
    let name = "the_opengl_start_that_crashed_on_18_december_only_takes_longer";
    let Some(run) = Run::new(name) else { return };
    let Some(copy) = copy_through_opengl(&run, name, &[("SOFTPRESENTER_SLOW_GL_PIPELINES", "2500:2@output")]) else {
        return;
    };
    let quitted = copy.quit();
    let held = context_holds(&quitted.stderr, "2500");
    let screens = held.iter().filter(|line| line.contains("thread \"output\"")).count();
    assert_eq!((held.len(), screens), (2, 2), "the context was held twice, by the screens: {held:#?}{}", run.context());
    let waited = painters_waited_for(&run, &quitted.log, "the screens' painter was made first, alone");
    assert!(waited >= 5.0, "the window's thread waited out both holds before it asked for the context: {waited} s");
    let waits = long_context_waits(&quitted.log);
    assert!(waits.is_empty(), "no thread waited more than a second for the context: {waits:#?}");
    quitted.assert_clean(&run);
}

/// The same driver with the two painters made at the same moment, as before (testing aid:
/// SOFTPRESENTER_PAINTERS_TOGETHER), the first six compute pipelines of the painters 1.5 s each,
/// on both threads: each thread waits for the other's holds, longer than a second but under the
/// 6 s a thread waits before it is taken for a deadlock, and each wait over a second is in the
/// log with the thread's name: as an event with its time and place, and as a problem with only
/// a range, for a report, said once for each thread and range in a run this short.
#[cfg(windows)]
#[test]
fn opengl_painters_made_at_once_wait_for_each_other_and_the_log_says_how_long() {
    let name = "opengl_painters_made_at_once_wait_for_each_other_and_the_log_says_how_long";
    let Some(run) = Run::new(name) else { return };
    let switches = [("SOFTPRESENTER_PAINTERS_TOGETHER", "1"), ("SOFTPRESENTER_SLOW_GL_PIPELINES", "1500:6")];
    let Some(copy) = copy_through_opengl(&run, name, &switches) else { return };
    let quitted = copy.quit();
    let held = context_holds(&quitted.stderr, "1500");
    assert_eq!(held.len(), 6, "the context was held six times{}", run.context());
    assert!(!quitted.log.contains("painter was made first"), "the painters were made at once");
    assert!(!quitted.log.contains("painters were made; the screens waited"), "the painters were made at once");
    let waits = long_context_waits(&quitted.log);
    assert!(!waits.is_empty(), "a wait of more than a second is in the log{}", run.context());
    for wait in &waits {
        let told = wait.contains("[gpu] The thread ") && wait.contains(" s for the OpenGL context, asked for in ");
        assert!(told, "{wait}");
    }
    let range = |line: &&str| line.contains("[gpu] The thread ") && line.contains(" waited over ");
    let gives_up = |line: &&str| line.contains(" s for the OpenGL context; the graphics library gives up at 6 s");
    fn said(line: &str) -> Option<&str> {
        line.split_once("[gpu] ").map(|(_, said)| said)
    }
    let problems: Vec<&str> = quitted.log.lines().filter(range).filter(gives_up).filter_map(said).collect();
    // Each thread and range once (`LongWaitsSaid`, once a minute), and each thread that waited.
    let mut once = problems.clone();
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), problems.len(), "each thread and range is said once: {problems:#?}");
    for wait in &waits {
        let thread = wait.split("The thread ").nth(1).and_then(|rest| rest.split(" waited ").next());
        let over = format!("The thread {} waited over ", thread.unwrap_or_default());
        assert!(problems.iter().any(|problem| problem.starts_with(&over)), "{over:?} is said: {problems:#?}");
    }
    say(&format!("{name}: {}", waits.join(" | ")));
    quitted.assert_clean(&run);
}

/// The two painters made at the same moment, with the window's first pipeline holding the context
/// for 8 s: the screens' thread waits its 6 s in vain and panics with some of its pipelines made.
/// They are let go as it unwinds, and each asked for the same context again: a second panic, which
/// ended the whole program with nothing on the screen. Now the thread unwinds, and the painter is
/// made again once the context is free.
#[cfg(windows)]
#[test]
fn a_wait_for_opengl_that_runs_out_does_not_end_the_program() {
    let name = "a_wait_for_opengl_that_runs_out_does_not_end_the_program";
    let Some(run) = Run::new(name) else { return };
    let switches = [("SOFTPRESENTER_PAINTERS_TOGETHER", "1"), ("SOFTPRESENTER_SLOW_GL_PIPELINES", "8000:1@main")];
    let Some(copy) = copy_through_opengl(&run, name, &switches) else { return };
    let quitted = copy.quit();
    assert!(quitted.status.success(), "the copy exited with {}{}", quitted.status, run.context());
    assert!(quitted.log.contains("Could not lock adapter context"), "the wait ran out{}", run.context());
    assert!(quitted.log.contains("The painter of the screens stopped on an error; it is made again"), "it says so");
    assert!(!quitted.log.contains("The screens could not be started"), "the second try made it{}", run.context());
    assert!(quitted.log.contains("The screens' painter was made in"), "the screens draw{}", run.context());
}

/// A stand-in for the reports server on this computer: answers every report with 204 and keeps
/// what each said, unpacked.
/// Like the server, it keeps a report that comes again once.
struct ReportsStandIn {
    port: u16,
    reports: std::sync::Arc<Mutex<Vec<String>>>,
    /// How many came that it had already.
    repeats: std::sync::Arc<AtomicUsize>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// While true, a report that has come isn't answered: its sending goes on.
    slow: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl ReportsStandIn {
    fn serve() -> ReportsStandIn {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port for the stand-in");
        listener.set_nonblocking(true).expect("non-blocking");
        let port = listener.local_addr().expect("its port").port();
        let reports = std::sync::Arc::new(Mutex::new(Vec::<String>::new()));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let slow = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let repeats = std::sync::Arc::new(AtomicUsize::new(0));
        let (kept, stopping, holding, again) = (reports.clone(), stop.clone(), slow.clone(), repeats.clone());
        let thread = std::thread::spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                };
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).to_lowercase();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:"))
                    .and_then(|n| n.trim().parse::<usize>().ok())
                    .unwrap_or(0);
                let mut body = vec![0u8; length.min(1 << 20)];
                if stream.read_exact(&mut body).is_ok() {
                    let mut text = String::new();
                    if flate2::read::GzDecoder::new(&body[..]).read_to_string(&mut text).is_ok()
                        && let Ok(mut reports) = kept.lock()
                    {
                        if reports.iter().any(|had| the_report(had) == the_report(&text)) {
                            again.fetch_add(1, Ordering::Relaxed);
                        } else {
                            reports.push(text);
                        }
                    }
                }
                while holding.load(Ordering::Relaxed) && !stopping.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_millis(10));
                }
                let _ = write!(stream, "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n");
            }
        });
        ReportsStandIn { port, reports, repeats, stop, slow, thread: Some(thread) }
    }

    fn reports(&self) -> Vec<String> {
        self.reports.lock().map(|reports| reports.clone()).unwrap_or_default()
    }

    fn repeats(&self) -> usize {
        self.repeats.load(Ordering::Relaxed)
    }
}

/// What the server knows a report by: all of it but what the next start may add of the computer
/// (docs/anonymous-reports.md, "Sending").
fn the_report(text: &str) -> Option<Value> {
    let mut report: Value = serde_json::from_str(text).ok()?;
    let fields = report.as_object_mut()?;
    fields.remove("cpu");
    fields.remove("ram_gb");
    fields.get_mut("os")?.as_object_mut()?.remove("version");
    Some(report)
}

impl Drop for ReportsStandIn {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A copy whose reports go to a stand-in for their server, with reports on and the person told in an
/// earlier run, and two crashes of that run waiting, which go as soon as it starts.
struct Choosing {
    run: Run,
    server: ReportsStandIn,
    address: String,
    kept: PathBuf,
}

impl Choosing {
    fn new(name: &'static str) -> Option<Choosing> {
        let run = Run::new(name)?;
        let kept = run.data.join("anonymous-reports");
        std::fs::create_dir_all(&kept).expect("the reports' folder");
        let settings = r#"{"enabled": true, "seen": true, "install_id": "0123456789abcdef0123456789abcdef"}"#;
        std::fs::write(kept.join("settings.json"), settings).expect("the reports' settings");
        for at in [1, 2] {
            let crash = r#"{"message": "", "location": "crates/sp-app/src/deck.rs:1:1", "thread": "main",
                "backtrace": "", "uptime_s": AT}"#;
            let crash = crash.replace("AT", &at.to_string());
            std::fs::write(kept.join(format!("crash-{at}.json")), crash).expect("a crash that waits");
        }
        let server = ReportsStandIn::serve();
        let address = format!("http://127.0.0.1:{}", server.port);
        Some(Choosing { run, server, address, kept })
    }

    fn start(&self) -> Copy<'_> {
        self.run.start(&[("SOFTPRESENTER_REPORTS_TEST_URL", self.address.as_str())])
    }

    /// A copy whose first report has reached the server and isn't answered.
    fn start_sending(&self) -> Copy<'_> {
        self.server.slow.store(true, Ordering::Relaxed);
        let copy = self.start();
        self.wait("the first report is on its way", || self.server.reports().len() == 1);
        copy
    }

    fn wait(&self, what: &str, so: impl Fn() -> bool) {
        let began = Instant::now();
        while !so() {
            assert!(began.elapsed() < Duration::from_secs(20), "{what}, within 20 s{}", self.run.context());
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// The choice as the file holds it.
    fn on_disk(&self) -> Option<bool> {
        let text = std::fs::read_to_string(self.kept.join("settings.json")).ok()?;
        serde_json::from_str::<Value>(&text).ok()?["enabled"].as_bool()
    }

    fn waits(&self) -> usize {
        let files = |folder: &Path| std::fs::read_dir(folder).into_iter().flatten().flatten().count();
        let crashes = std::fs::read_dir(&self.kept).into_iter().flatten().flatten();
        let crashes = crashes.filter(|entry| entry.file_name().to_string_lossy().starts_with("crash-")).count();
        files(&self.kept.join("queue")) + crashes
    }

    /// The next start has reports off, and it sends nothing more than the `came` that had come.
    fn assert_off_at_the_next_start(&self, came: usize) {
        self.server.slow.store(false, Ordering::Relaxed);
        let copy = self.start();
        assert_eq!(copy.ok(&["reports"]).data["on"], false, "off at the next start{}", self.run.context());
        std::thread::sleep(Duration::from_secs(1));
        copy.quit().assert_clean(&self.run);
        assert_eq!(self.server.reports().len(), came, "nothing more came");
        assert_eq!(self.waits(), 0, "nothing waits{}", self.run.context());
    }
}

/// Off while a report is being sent, then Quit at once: the quit waits for the choice and not for
/// the report, what waited is deleted, and the next start has reports off and sends nothing.
#[test]
fn reports_turned_off_while_one_is_sent_stay_off_after_a_quit() {
    let Some(it) = Choosing::new("reports_turned_off_while_one_is_sent_stay_off_after_a_quit") else { return };
    let copy = it.start_sending();
    assert_eq!(copy.ok(&["reports", "off"]).data["on"], false);
    copy.quit().assert_clean(&it.run);
    assert_eq!((it.on_disk(), it.waits()), (Some(false), 0), "{}", it.run.context());
    it.assert_off_at_the_next_start(1);
}

/// The same, with the app killed once Off is saved, while the report is still being sent.
#[test]
fn reports_turned_off_while_one_is_sent_stay_off_after_a_kill() {
    let Some(it) = Choosing::new("reports_turned_off_while_one_is_sent_stay_off_after_a_kill") else { return };
    let mut copy = it.start_sending();
    copy.ok(&["reports", "off"]);
    it.wait("the choice is saved", || it.on_disk() == Some(false));
    copy.kill();
    it.assert_off_at_the_next_start(1);
}

/// Off and On again while a report is being sent: the other report that waited never goes, and the
/// app counts and reports on, as its report at quit shows.
#[test]
fn reports_turned_off_and_on_while_one_is_sent_drop_what_waited_and_go_on() {
    let name = "reports_turned_off_and_on_while_one_is_sent_drop_what_waited_and_go_on";
    let Some(it) = Choosing::new(name) else { return };
    let copy = it.start_sending();
    copy.ok(&["reports", "off"]);
    copy.ok(&["reports", "on"]);
    it.wait("what waited is deleted", || it.waits() == 0);
    it.server.slow.store(false, Ordering::Relaxed);
    std::thread::sleep(Duration::from_secs(1));
    copy.quit().assert_clean(&it.run);
    let kinds: Vec<String> = it
        .server
        .reports()
        .iter()
        .map(|text| serde_json::from_str::<Value>(text).expect("JSON")["kind"].as_str().unwrap_or_default().to_owned())
        .collect();
    assert_eq!(kinds, ["crash", "report"], "{}", it.run.context());
}

/// Off where the settings can't be written: reports are off, the reply says that it couldn't be
/// saved, and it is saved once it can be.
#[test]
fn reports_turned_off_where_nothing_can_be_saved_say_so_and_are_saved_later() {
    let name = "reports_turned_off_where_nothing_can_be_saved_say_so_and_are_saved_later";
    let Some(it) = Choosing::new(name) else { return };
    let copy = it.start_sending();
    // Neither a new file nor the old one can be written: a folder has the new one's name, and the
    // old one is for reading only.
    let (settings, part) = (it.kept.join("settings.json"), it.kept.join("settings.json.part"));
    std::fs::create_dir(&part).expect("a folder in the way");
    let writable = std::fs::metadata(&settings).expect("the settings").permissions();
    let mut readonly = writable.clone();
    readonly.set_readonly(true);
    std::fs::set_permissions(&settings, readonly).expect("for reading only");
    let reply = copy.ok(&["reports", "off"]);
    assert!(reply.text.contains("couldn\u{2019}t be saved") && reply.data["saved"] == false, "{reply:?}");
    assert_eq!(it.on_disk(), Some(true), "it couldn't be written");
    it.server.slow.store(false, Ordering::Relaxed);
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(it.server.reports().len(), 1, "off all the same");
    std::fs::set_permissions(&settings, writable).expect("writable again");
    std::fs::remove_dir(&part).expect("out of the way");
    it.wait("the choice is saved", || it.on_disk() == Some(false));
    assert_eq!(copy.ok(&["reports"]).data["saved"], true);
    copy.quit().assert_clean(&it.run);
    it.assert_off_at_the_next_start(1);
}

/// Off where no new file can be made (a full disk) holds at the next start all the same.
#[test]
fn reports_turned_off_with_no_room_for_a_new_file_stay_off() {
    let Some(it) = Choosing::new("reports_turned_off_with_no_room_for_a_new_file_stay_off") else { return };
    let copy = it.start_sending();
    std::fs::create_dir(it.kept.join("settings.json.part")).expect("a folder in the way");
    copy.ok(&["reports", "off"]);
    copy.quit().assert_clean(&it.run);
    assert_eq!(it.on_disk(), Some(false), "written over the old choice{}", it.run.context());
    it.assert_off_at_the_next_start(1);
}

/// A start that fails is sent as an anonymous report where reports are on and the person was
/// told in an earlier run, once: before the program ends, or where the computer takes longer to say what
/// it is (Windows), from the next start. It has an event with its code, and its line from the log.
/// (Testing aids: SOFTPRESENTER_SHADER_FAILS, and SOFTPRESENTER_REPORTS_TEST_URL for a stand-in for
/// the reports server.)
#[test]
fn a_start_that_fails_is_sent_in_a_report_where_reports_are_on() {
    let Some(it) = Reporting::new("a_start_that_fails_is_sent_in_a_report_where_reports_are_on", true) else { return };
    let run = &it.run;
    let mut start =
        run.launch(&[("SOFTPRESENTER_SHADER_FAILS", "1"), ("SOFTPRESENTER_REPORTS_TEST_URL", it.address.as_str())]);
    let status = start
        .ended_within(Duration::from_secs(30))
        .unwrap_or_else(|| panic!("the start was still running 30 s later{}", run.context()));
    assert!(!status.success(), "a start that couldn't draw ended with {status}{}", run.context());
    assert!(run.log().contains("[start] The start failed: "), "the log says so{}", run.context());
    println!("reports sent as the start failed: {}", it.server.reports().len());
    let copy = it.start();
    let said = |it: &Reporting| it.events().iter().filter(|kind| *kind == "start_failed_shader").count();
    it.wait("the failed start's report comes", || said(&it) > 0);
    copy.quit().assert_clean(run);
    assert_eq!((said(&it), it.ends()), (1, Vec::new()), "said once, and not as an end too{}", run.context());
    let reports = it.server.reports();
    let report = reports
        .iter()
        .filter_map(|text| serde_json::from_str::<Value>(text).ok())
        .find(|report| report["events"].to_string().contains("start_failed_shader"))
        .expect("counted above");
    assert_eq!(report["kind"], "report");
    let problems: Vec<&str> = report["problems"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    assert!(
        problems.contains(
            &"[gpu] The start failed: This computer's graphics can't run SoftPresenter. They refused a part it needs to draw: sp-render testing aid."
        ),
        "its line: {problems:?}"
    );
}

/// The reports of a copy that is killed and started again, against the stand-in for their server.
struct Reporting {
    run: Run,
    server: ReportsStandIn,
    address: String,
    /// What the reporter keeps of the run that is going (`reports::this_run`).
    this_run: PathBuf,
}

impl Reporting {
    /// Reports on or off, as chosen in an earlier run.
    fn new(name: &'static str, on: bool) -> Option<Reporting> {
        let run = Run::new(name)?;
        let kept = run.data.join("anonymous-reports");
        std::fs::create_dir_all(&kept).expect("the reports' folder");
        let settings =
            format!(r#"{{"enabled": {on}, "seen": true, "install_id": "0123456789abcdef0123456789abcdef"}}"#);
        std::fs::write(kept.join("settings.json"), settings).expect("the reports' settings");
        let server = ReportsStandIn::serve();
        let address = format!("http://127.0.0.1:{}", server.port);
        Some(Reporting { this_run: kept.join("this-run"), run, server, address })
    }

    fn start(&self) -> Copy<'_> {
        self.run.start(&[("SOFTPRESENTER_REPORTS_TEST_URL", self.address.as_str())])
    }

    /// The codes of every event in every report that has come, each report checked for its kind.
    fn events(&self) -> Vec<String> {
        let reports = self.server.reports();
        let reports = reports.iter().map(|text| serde_json::from_str::<Value>(text).expect("a report is JSON"));
        reports
            .flat_map(|report| report["events"].as_array().cloned().unwrap_or_default())
            .filter_map(|event| event["kind"].as_str().map(str::to_owned))
            .collect()
    }

    /// Waits into the next second. Reports of runs that had kept nothing differ in only the second they
    /// were made in, and nobody starts the app twice in one.
    fn next_second(&self) {
        std::thread::sleep(Duration::from_millis(1100));
    }

    /// The codes that say a run ended without quitting.
    fn ends(&self) -> Vec<String> {
        self.events().into_iter().filter(|kind| kind.starts_with("ended_")).collect()
    }

    /// Waits until `so`, or fails after a minute.
    fn wait(&self, what: &str, so: impl Fn() -> bool) {
        let began = Instant::now();
        while !so() {
            assert!(began.elapsed() < Duration::from_secs(60), "{what}, within a minute{}", self.run.context());
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// A frozen window ended with Force Quit: the next start's report has the freeze, and says once that
/// the run ended frozen. (Testing aid: SOFTPRESENTER_SLOW_DRAWING holds each drawing 10 s.)
#[test]
fn a_freeze_ended_from_outside_is_in_the_next_starts_report() {
    let Some(it) = Reporting::new("a_freeze_ended_from_outside_is_in_the_next_starts_report", true) else { return };
    let frozen = it
        .run
        .launch(&[("SOFTPRESENTER_REPORTS_TEST_URL", it.address.as_str()), ("SOFTPRESENTER_SLOW_DRAWING", "10000")]);
    // Killed while a drawing holds the window: the mark is there from the freeze's third second.
    it.wait("the freeze is on disk", || {
        it.this_run.join("frozen").exists()
            && it.this_run.join("report.json.gz").exists()
            && !it.this_run.join("starting").exists()
    });
    drop(frozen);
    assert!(it.server.reports().is_empty(), "nothing had gone yet");
    let copy = it.start();
    it.wait("the frozen run's report comes", || !it.ends().is_empty());
    assert!(it.events().iter().any(|kind| kind == "freeze_window"), "its freeze: {:?}", it.events());
    assert_eq!(it.ends(), ["ended_frozen"], "{}", it.run.context());
    copy.quit().assert_clean(&it.run);
    // Said once: neither that run's own last report nor the next run says it again.
    it.start().quit().assert_clean(&it.run);
    assert_eq!(it.ends(), ["ended_frozen"], "{}", it.run.context());
    assert!(!it.this_run.exists(), "quitting leaves nothing of the run");
}

/// Killed with nothing wrong: a report says a run ended without quitting, and no more than that.
#[test]
fn a_run_killed_with_nothing_wrong_is_reported_as_ended_and_not_as_a_crash() {
    let name = "a_run_killed_with_nothing_wrong_is_reported_as_ended_and_not_as_a_crash";
    let Some(it) = Reporting::new(name, true) else { return };
    let mut copy = it.start();
    it.wait("its window is up and nothing is frozen", || {
        it.this_run.is_dir() && !it.this_run.join("starting").exists() && !it.this_run.join("frozen").exists()
    });
    copy.kill();
    let copy = it.start();
    it.wait("the killed run's report comes", || !it.ends().is_empty());
    copy.quit().assert_clean(&it.run);
    assert_eq!(it.ends(), ["ended_unknown"], "{}", it.run.context());
}

/// The watchers running for the app with this process number (`reports/watcher.rs`).
fn watchers_of(app: u32) -> usize {
    let wanted = format!("--report-watcher {app}");
    #[cfg(unix)]
    let listed = Command::new("ps").args(["-axo", "command="]).output();
    #[cfg(windows)]
    let listed = Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg("Get-CimInstance Win32_Process | ForEach-Object { $_.CommandLine }")
        .output();
    let listed = listed.expect("the list of processes");
    String::from_utf8_lossy(&listed.stdout).lines().filter(|line| line.trim_end().ends_with(&wanted)).count()
}

/// The reports of crashes that have come.
fn crashes(it: &Reporting) -> Vec<Value> {
    let reports = it.server.reports().into_iter().filter_map(|text| serde_json::from_str::<Value>(&text).ok());
    reports.filter(|report| report["kind"] == "crash").collect()
}

/// A panic that ends the app: its report comes though the app is never opened again, from the watcher,
/// which is then gone. The next start says once how the run ended, and doesn't send the crash again.
/// (Testing aid: SOFTPRESENTER_END_BADLY.)
#[test]
fn a_crash_that_ends_the_app_is_sent_though_it_is_not_opened_again() {
    let name = "a_crash_that_ends_the_app_is_sent_though_it_is_not_opened_again";
    let Some(it) = Reporting::new(name, true) else { return };
    let mut copy = it
        .run
        .launch(&[("SOFTPRESENTER_REPORTS_TEST_URL", it.address.as_str()), ("SOFTPRESENTER_END_BADLY", "panic@8")]);
    let app = copy.child.id();
    let status = copy.ended_within(Duration::from_secs(60)).expect("it ended");
    assert_eq!(status.code(), Some(101), "{}", it.run.context());
    it.wait("the crash's report comes", || !crashes(&it).is_empty());
    it.wait("the watcher is gone", || watchers_of(app) == 0);
    let crash = &crashes(&it)[0];
    assert_eq!(crash["install_id"], "0123456789abcdef0123456789abcdef");
    assert!(crash["crash"]["location"].as_str().is_some_and(|at| at.contains("watcher.rs")), "{crash:#}");
    assert_eq!(it.ends(), [""; 0], "how it ended is the next start's to say");
    // (Not `assert_clean`: the log has the panic.)
    for _ in 0..2 {
        assert!(it.start().quit().status.success(), "{}", it.run.context());
    }
    assert_eq!((crashes(&it).len(), it.ends()), (1, vec!["ended_panic".to_owned()]), "{}", it.run.context());
}

/// A crash no panic notes: the watcher sends what the system wrote of it, with no name or folder of
/// the person's. On Linux nothing says. A real crash: the system makes its own record and a Mac may show
/// its window, so this runs only where SOFTPRESENTER_E2E_CRASH=1 says it may (a test machine).
#[test]
fn a_crash_outside_rust_is_sent_as_the_system_wrote_it_down() {
    let name = "a_crash_outside_rust_is_sent_as_the_system_wrote_it_down";
    if std::env::var("SOFTPRESENTER_E2E_CRASH").as_deref() != Ok("1") {
        say_skipped(name, "a real crash is made only where SOFTPRESENTER_E2E_CRASH=1 allows it");
        return;
    }
    for how in ["abort@8", "overflow@8"] {
        let Some(it) = Reporting::new(name, true) else { return };
        let mut copy =
            it.run.launch(&[("SOFTPRESENTER_REPORTS_TEST_URL", it.address.as_str()), ("SOFTPRESENTER_END_BADLY", how)]);
        let app = copy.child.id();
        assert!(!copy.ended_within(Duration::from_secs(60)).expect("it ended").success());
        it.wait("the watcher is gone", || watchers_of(app) == 0);
        let crashes = crashes(&it);
        println!("{how}: {crashes:?}");
        assert_eq!(crashes.len(), usize::from(!cfg!(target_os = "linux")), "{how}{}", it.run.context());
        for crash in crashes {
            assert!(crash["crash"]["message"].as_str().is_some_and(|said| said.starts_with("Ended by ")), "{crash:#}");
            let whole = crash.to_string();
            assert!(!["/Users/", ":\\", "/home/"].iter().any(|folder| whole.contains(folder)), "{whole}");
        }
    }
}

/// Where the watcher may be, and that it does nothing but send a crash: it runs while the app does,
/// and is gone after a quit, after Off, and after a kill, which sends nothing. With reports off there is none.
#[test]
fn the_reports_watcher_goes_with_the_app_and_sends_nothing_without_a_crash() {
    let name = "the_reports_watcher_goes_with_the_app_and_sends_nothing_without_a_crash";
    let Some(it) = Reporting::new(name, true) else { return };
    let copy = it.start();
    let app = copy.child.id();
    it.wait("it has a watcher", || watchers_of(app) == 1);
    copy.quit().assert_clean(&it.run);
    assert_eq!(watchers_of(app), 0, "gone with an app that quit");
    let queue = it.this_run.with_file_name("queue");
    let mut copy = it.start();
    let app = copy.child.id();
    it.wait("it has a watcher", || watchers_of(app) == 1);
    it.wait("what the quit may have left has gone", || {
        !std::fs::read_dir(&queue).is_ok_and(|mut waiting| waiting.next().is_some())
    });
    let sent = it.server.reports().len();
    copy.kill();
    it.wait("the watcher is gone after a kill", || watchers_of(app) == 0);
    assert_eq!(it.server.reports().len(), sent, "a kill is no crash: the next start says it");
    assert!(it.this_run.is_dir(), "and what is kept of the run is left for it");
    let mut copy = it.start();
    let app = copy.child.id();
    it.wait("it has a watcher", || watchers_of(app) == 1);
    copy.ok(&["reports", "off"]);
    copy.ok(&["reports", "on"]);
    std::thread::sleep(Duration::from_secs(1));
    it.wait("off and on again at once, it has one again", || watchers_of(app) == 1);
    copy.ok(&["reports", "off"]);
    it.wait("the watcher is gone as reports are turned off", || watchers_of(app) == 0);
    // Written as reports were on, by a panic just before Off, say.
    let crash = it.this_run.with_file_name("crash-1.json");
    let record = r#"{"message": "", "location": "crates/a.rs:1:1", "thread": "main", "backtrace": "", "uptime_s": 1}"#;
    std::fs::write(crash, record).expect("a crash that waits");
    copy.kill();
    drop(copy);
    let copy = it.start();
    std::thread::sleep(Duration::from_secs(6));
    assert_eq!(watchers_of(copy.child.id()), 0, "none with reports off");
    copy.quit().assert_clean(&it.run);
    assert!(crashes(&it).is_empty(), "{}", it.run.context());
}

/// Killed after the server took a report and before its answer, the app can't know, and sends it
/// again: the very same report, which the server keeps once. So for a crash and for how a run ended.
#[test]
fn a_report_whose_answer_never_came_is_sent_again_as_the_same_report() {
    let Some(it) = Reporting::new("a_report_whose_answer_never_came_is_sent_again_as_the_same_report", true) else {
        return;
    };
    // Killed before it answered.
    let killed_once_taken = |reports: usize| {
        it.next_second();
        it.server.slow.store(true, Ordering::Relaxed);
        let mut copy = it.start();
        it.wait("a report is on its way", || it.server.reports().len() == reports);
        copy.kill();
        it.server.slow.store(false, Ordering::Relaxed);
    };
    let record = r#"{"message": "", "location": "crates/a.rs:1:1", "thread": "main", "backtrace": "", "uptime_s": 1}"#;
    std::fs::write(it.this_run.with_file_name("crash-1.json"), record).expect("a crash that waits");
    killed_once_taken(1);
    assert_eq!(crashes(&it).len(), 1, "{}", it.run.context());
    // The crash goes again, and then how the killed run ended.
    it.next_second();
    let mut copy = it.start();
    it.wait("the crash comes again", || it.server.repeats() == 1);
    it.wait("the run that was killed is told of", || it.ends().len() == 1);
    let queue = it.this_run.with_file_name("queue");
    let waiting = || std::fs::read_dir(&queue).map_or(0, |waiting| waiting.count());
    it.wait("both had their answers", || waiting() == 0);
    copy.kill();
    drop(copy);
    // The run just killed is told of, and killed in turn before the answer.
    let (had, again) = (it.server.reports().len(), it.server.repeats());
    killed_once_taken(had + 1);
    assert_eq!(it.ends().len(), 2, "{}", it.run.context());
    it.next_second();
    let copy = it.start();
    it.wait("that end comes again", || it.server.repeats() == again + 1);
    it.wait("and the last one", || it.ends().len() == 3);
    copy.quit().assert_clean(&it.run);
    assert_eq!((crashes(&it).len(), it.ends().len()), (1, 3), "each kept once{}", it.run.context());
}

#[test]
fn a_run_that_quits_is_never_reported_as_ended_without_quitting() {
    let Some(it) = Reporting::new("a_run_that_quits_is_never_reported_as_ended_without_quitting", true) else { return };
    for _ in 0..2 {
        let copy = it.start();
        it.wait("this run is kept", || it.this_run.is_dir());
        // A list of the displays beside it takes nothing of the run that is going.
        let mut displays = it.run.program();
        displays.arg("--list-displays").env("SOFTPRESENTER_REPORTS_TEST_URL", &it.address);
        run_to_end(displays, None, COMMAND_WITHIN);
        assert!(it.this_run.is_dir(), "the list of displays left it alone{}", it.run.context());
        copy.quit().assert_clean(&it.run);
        assert!(!it.this_run.exists(), "quitting leaves nothing of the run{}", it.run.context());
    }
    assert!(!it.server.reports().is_empty(), "each quit sent its report");
    assert_eq!(it.ends(), [""; 0], "{}", it.run.context());
}

/// A run of a few seconds, which on Windows ends before the computer has said what it is: its report
/// comes by the next start, once, with what the computer is.
#[test]
fn a_run_of_a_few_seconds_is_reported_once_by_the_next_start() {
    let Some(it) = Reporting::new("a_run_of_a_few_seconds_is_reported_once_by_the_next_start", true) else { return };
    it.start().quit().assert_clean(&it.run);
    println!("reports sent as the short run quit: {}", it.server.reports().len());
    let copy = it.start();
    it.wait("the short run's report comes", || !it.server.reports().is_empty());
    let first: Value = serde_json::from_str(&it.server.reports()[0]).expect("a report is JSON");
    assert!(first["os"]["version"].is_string() && first["session"].is_string(), "{first:#}");
    copy.quit().assert_clean(&it.run);
    it.start().quit().assert_clean(&it.run);
    let session = first["session"].as_str().expect("its run's number");
    assert_eq!(it.server.reports().iter().filter(|text| text.contains(session)).count(), 1, "sent once");
    assert_eq!(it.server.repeats(), 0, "nor again{}", it.run.context());
    assert_eq!(it.ends(), [""; 0], "it quit{}", it.run.context());
}

/// Killed while it is starting, by the mark its reporter makes before the window is up.
#[test]
fn a_run_killed_while_it_starts_is_reported_as_ended_while_starting() {
    let Some(it) = Reporting::new("a_run_killed_while_it_starts_is_reported_as_ended_while_starting", true) else {
        return;
    };
    let starting = it.run.launch(&[("SOFTPRESENTER_REPORTS_TEST_URL", it.address.as_str())]);
    let began = Instant::now();
    while !it.this_run.join("starting").exists() {
        assert!(began.elapsed() < START_WITHIN, "it said that it is starting{}", it.run.context());
        std::thread::sleep(Duration::from_millis(5));
    }
    drop(starting);
    let copy = it.start();
    it.wait("the report of the start that ended comes", || !it.ends().is_empty());
    copy.quit().assert_clean(&it.run);
    assert_eq!(it.ends(), ["ended_starting"], "{}", it.run.context());
}

/// A start that never finished is noted twice, for the person (`running`) and for the reports
/// (`this-run`): the next start says it once and reports it once. After two in a row, the start
/// that tries software graphics (where there are any) says so once and each end is reported once;
/// an ordinary start then says and reports nothing more.
#[test]
fn starts_that_never_finished_are_each_said_once_and_reported_once() {
    let Some(it) = Reporting::new("starts_that_never_finished_are_each_said_once_and_reported_once", true) else {
        return;
    };
    let running = it.run.data.join("running");
    let queue = it.this_run.with_file_name("queue");
    let waits = || std::fs::read_dir(&queue).is_ok_and(|mut waiting| waiting.next().is_some());
    // Ended while its reporter says it is starting, and once the ends before it (`ended`) are in the
    // queue or have come.
    let dies_starting = |ended: usize| {
        it.next_second();
        let starting = it.run.launch(&[("SOFTPRESENTER_REPORTS_TEST_URL", it.address.as_str())]);
        let began = Instant::now();
        while !(it.this_run.join("starting").exists() && (it.ends().len() >= ended || waits())) {
            assert!(began.elapsed() < START_WITHIN, "it said that it is starting{}", it.run.context());
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(starting);
        assert!(it.this_run.join("starting").exists(), "it ended before its window was up{}", it.run.context());
        // A quiet copy that is killed counts as no crash, so the crash is noted here; and the window
        // may have come up just before the reporter knew of it.
        let note = std::fs::read_to_string(&running).expect("the note that it was running");
        assert!(note.contains("\nstarting\n"), "{note:?}");
        std::fs::write(&running, note.replace("opened\n", "") + "crashed\n").expect("the note of a crash");
    };
    let said = |words: &str| it.run.log().matches(words).count();
    let (once, again) =
        ("[start] an unfinished start: the last time, ", "[start] unfinished starts: the last 2 times, ");
    // The start after some that ended: every end so far is reported by the time it has quit.
    let finishes = |ends: usize| {
        it.next_second();
        let copy = it.start();
        it.wait("every end is reported", || it.ends().len() >= ends);
        copy.quit().assert_clean(&it.run);
        assert_eq!(it.ends(), vec!["ended_starting"; ends], "{}", it.run.context());
    };
    dies_starting(0);
    finishes(1);
    assert_eq!((said(once), said(again)), (1, 0), "{}", it.run.context());
    dies_starting(1);
    dies_starting(2);
    finishes(3);
    // (The one before may have ended before it came to saying that the first of the two had.)
    let one = said(once);
    assert!(one <= 2 && said(again) == 1, "{}", it.run.context());
    let software = said("This start tries software graphics first");
    assert_eq!(software, usize::from(!cfg!(target_os = "macos")), "{}", it.run.context());
    finishes(3);
    assert_eq!((said(once), said(again)), (one, 1), "said once each{}", it.run.context());
}

/// Two runs killed and one that quits leave only the choice on disk, and send nothing.
fn nothing_is_kept_or_sent(it: &Reporting, more: &[(&str, &str)]) {
    let mut switches = vec![("SOFTPRESENTER_REPORTS_TEST_URL", it.address.as_str())];
    switches.extend_from_slice(more);
    for _ in 0..2 {
        let mut copy = it.run.start(&switches);
        std::thread::sleep(Duration::from_secs(3));
        copy.kill();
        let kept = std::fs::read_dir(it.this_run.parent().expect("the reports' folder")).expect("it is there");
        let kept: Vec<_> = kept.flatten().map(|entry| entry.file_name()).collect();
        assert_eq!(kept, ["settings.json"], "only the choice is kept");
    }
    it.run.start(&switches).quit().assert_clean(&it.run);
    assert!(it.server.reports().is_empty());
}

#[test]
fn with_reports_off_a_killed_run_leaves_nothing_and_sends_nothing() {
    let name = "with_reports_off_a_killed_run_leaves_nothing_and_sends_nothing";
    let Some(it) = Reporting::new(name, false) else { return };
    nothing_is_kept_or_sent(&it, &[]);
}

/// Where reports start off and no choice was made. (Testing aid: SOFTPRESENTER_REGION.)
#[test]
fn where_reports_start_off_a_killed_run_leaves_nothing_and_sends_nothing() {
    let name = "where_reports_start_off_a_killed_run_leaves_nothing_and_sends_nothing";
    let Some(it) = Reporting::new(name, true) else { return };
    let settings = r#"{"seen": true, "install_id": "0123456789abcdef0123456789abcdef"}"#;
    std::fs::write(it.this_run.with_file_name("settings.json"), settings).expect("the reports' settings");
    nothing_is_kept_or_sent(&it, &[("SOFTPRESENTER_REGION", "DE")]);
}

/// A slow drawing of the operator's window is in the report that goes as the app quits, with the
/// step it spent longest in: here the testing aid's sleep, which no step covers. The report also
/// says how the window's pictures wait for its display, and how many graphics adapters there are.
/// (Testing aids: SOFTPRESENTER_SLOW_DRAWING, SOFTPRESENTER_REPORTS_TEST_URL.)
#[cfg(not(windows))]
#[test]
fn a_slow_drawing_is_in_the_report_at_quit_with_its_slowest_step() {
    let Some(run) = Run::new("a_slow_drawing_is_in_the_report_at_quit_with_its_slowest_step") else { return };
    a_slow_drawing_is_reported(&run, "400", "other");
}

/// The same where the time goes in waiting for the window's next picture: a step of the painting.
#[cfg(not(windows))]
#[test]
fn a_slow_wait_for_the_windows_picture_is_in_the_report_as_that_step() {
    let Some(run) = Run::new("a_slow_wait_for_the_windows_picture_is_in_the_report_as_that_step") else { return };
    a_slow_drawing_is_reported(&run, "acquire:400", "acquire");
}

#[cfg(not(windows))]
fn a_slow_drawing_is_reported(run: &Run, slow_drawing: &str, step: &str) {
    let kept = run.data.join("anonymous-reports");
    std::fs::create_dir_all(&kept).expect("the reports' folder");
    let settings = r#"{"enabled": true, "seen": true, "install_id": "0123456789abcdef0123456789abcdef"}"#;
    std::fs::write(kept.join("settings.json"), settings).expect("the reports' settings");
    let server = ReportsStandIn::serve();
    let address = format!("http://127.0.0.1:{}", server.port);
    let copy = run
        .start(&[("SOFTPRESENTER_SLOW_DRAWING", slow_drawing), ("SOFTPRESENTER_REPORTS_TEST_URL", address.as_str())]);
    // Drawn a few times once the reporter counts.
    std::thread::sleep(Duration::from_secs(6));
    copy.quit().assert_clean(run);
    let reports: Vec<Value> = server.reports().iter().filter_map(|text| serde_json::from_str(text).ok()).collect();
    let events: Vec<&Value> =
        reports.iter().filter_map(|report| report["events"].as_array()).flatten().collect::<Vec<_>>();
    let slow = events
        .iter()
        .find(|event| event["kind"] == "slow_frame" && event["step"] == step)
        .unwrap_or_else(|| panic!("no slow drawing with its step: {events:?}{}", run.context()));
    assert!(slow["step_ms"].as_f64().is_some_and(|ms| ms >= 400.0), "{slow}");
    let drawing = &reports.iter().find(|report| report["kind"] == "report").expect("a report")["drawing"];
    // The mode the window was given, as the log says it.
    let log = run.log();
    let line = log.lines().find(|line| line.contains("the operator's window: the surface offers")).expect("the mode");
    let given = ["Mailbox", "Immediate"].into_iter().find(|mode| line.contains(&format!("{mode} is asked for")));
    let code = match given.or_else(|| line.split_once("works out to ")?.1.split([':', ';']).next()) {
        Some("Fifo") => "fifo",
        Some("FifoRelaxed") => "fifo_relaxed",
        Some("Mailbox") => "mailbox",
        Some("Immediate") => "immediate",
        _ => "other",
    };
    assert_eq!(drawing["window_present"], code, "{line}");
    let adapters: u64 =
        drawing["adapters"].as_object().into_iter().flatten().filter_map(|(_, count)| count.as_u64()).sum();
    assert!(adapters >= 1, "{drawing}");
}

#[test]
fn a_second_start_on_the_same_folder_brings_the_first_to_the_front_and_opens_nothing() {
    let Some(run) = Run::new("a_second_start_on_the_same_folder_brings_the_first_to_the_front_and_opens_nothing")
    else {
        return;
    };
    let first = run.start(&[]);
    let mut second = run.launch(&[]);
    let status = turned_away(&run, &mut second, "the second start");
    assert!(status.success(), "the second start ended with {status}{}", run.context());
    assert!(second.stderr().contains(TURNED_AWAY), "it said why: {:?}{}", second.stderr(), run.context());
    // The first was asked to come to the front (a quiet copy stays behind, and says so), and
    // still answers.
    first.status();
    let log = run.log();
    assert_eq!(log.matches(ASKED_FORWARD).count(), 1, "the first was asked once{}", run.context());
    // The second never opened the log, which comes before anything else it would open.
    assert_eq!(starts_logged(&log), 1, "only the first start opened the log{}", run.context());
    // Nothing of the second's was left behind: the first's quit leaves no socket and no note.
    first.quit().assert_clean(&run);
}

#[test]
fn three_starts_at_once_on_one_folder_leave_exactly_one_copy_running() {
    let Some(run) = Run::new("three_starts_at_once_on_one_folder_leave_exactly_one_copy_running") else { return };
    let mut starts: Vec<Started> = (0..3).map(|_| run.launch(&[])).collect();
    // Two end by themselves, with success; one goes on.
    let began = Instant::now();
    loop {
        let ended = starts.iter_mut().filter_map(Started::ended).count();
        if ended >= 2 {
            break;
        }
        assert!(
            began.elapsed() < Duration::from_secs(60),
            "only {ended} of the three starts had ended after a minute{}",
            run.context()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    say(&format!("{}: two starts ended after {:.1} s", run.name, began.elapsed().as_secs_f64()));
    let mut ended: Vec<ExitStatus> = Vec::new();
    let mut going: Vec<&mut Started> = Vec::new();
    for start in &mut starts {
        match start.ended() {
            Some(status) => ended.push(status),
            None => going.push(start),
        }
    }
    assert_eq!(ended.len(), 2, "two ended: {ended:?}{}", run.context());
    assert!(ended.iter().all(ExitStatus::success), "both with success: {ended:?}{}", run.context());
    assert_eq!(going.len(), 1, "one copy is running{}", run.context());
    let copy = going.pop().expect("the copy running");
    // It answers, and is the only one: quitting it ends the last of the three.
    let answers = Instant::now();
    while !run.sp(&["status"]).ok {
        assert!(answers.elapsed() < START_WITHIN, "the copy running didn't answer{}", run.context());
        assert!(copy.ended().is_none(), "the copy running stopped{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(starts_logged(&run.log()), 1, "only one start opened the log{}", run.context());
    assert!(run.sp(&["menu", "Quit"]).ok, "menu Quit{}", run.context());
    let status = copy.ended_within(QUIT_WITHIN).unwrap_or_else(|| panic!("it didn't quit{}", run.context()));
    let quitted = Quitted { status, log: run.log(), stderr: copy.stderr() };
    quitted.assert_clean(&run);
}

#[test]
fn starts_on_two_data_folders_both_run() {
    let Some(run) = Run::new("starts_on_two_data_folders_both_run") else { return };
    let other = run.beside();
    let first = run.start(&[]);
    let second = other.start(&[]);
    // Each answers on its own socket, and neither was asked to come to the front.
    first.status();
    second.status();
    assert!(!run.log().contains(ASKED_FORWARD) && !other.log().contains(ASKED_FORWARD), "{}", run.context());
    second.quit().assert_clean(&other);
    first.quit().assert_clean(&run);
}

#[test]
fn the_command_line_works_as_before_while_a_copy_runs() {
    let Some(run) = Run::new("the_command_line_works_as_before_while_a_copy_runs") else { return };
    let copy = run.start(&[]);
    // sp's commands, with ctl and without, and the help sp prints itself.
    assert!(run.sp(&["ctl", "status"]).ok, "ctl status{}", run.context());
    assert!(run.sp(&["status"]).ok, "status{}", run.context());
    let help = run.sp(&["help"]).text;
    assert!(help.contains("sp COMMAND"), "sp help{}", run.context());
    // `front --start` is for a start turned away, and not offered to people.
    assert!(help.contains("  front ") && !help.contains("--start"), "{help}");
    // The app's own help, and a list of the displays, run and end as before.
    let mut help = run.program();
    help.arg("--help");
    let (status, stdout, _, _) = run_to_end(help, None, COMMAND_WITHIN);
    assert!(status.is_some_and(|status| status.success()), "--help ended with {status:?}");
    assert!(stdout.contains("Usage: softpresenter"), "--help printed the help: {stdout:?}");
    let mut displays = run.program();
    displays.arg("--list-displays");
    let (status, _, stderr, _) = run_to_end(displays, None, COMMAND_WITHIN);
    assert!(status.is_some_and(|status| status.success()), "--list-displays ended with {status:?}: {stderr}");
    assert!(!stderr.contains(TURNED_AWAY), "--list-displays wasn't turned away: {stderr}");
    let log = run.log();
    assert_eq!(starts_logged(&log), 2, "the list of the displays opened the log, as before{}", run.context());
    assert!(!log.contains(ASKED_FORWARD), "nothing asked the copy to come to the front{}", run.context());
    // It leaves the copy's note that it is running alone: on Windows, where the note isn't
    // locked, it took it for one a crash left behind, said so, and removed it as it ended.
    for said in ["[start] the last run", "another SoftPresenter is running with this folder"] {
        assert!(!log.contains(said), "the list of the displays left the running note alone{}", run.context());
    }
    // `sp front` itself: a quiet copy's window stays behind, and says so; a word it doesn't take is
    // refused with how it goes.
    assert_eq!(copy.ok(&["front"]).text, "A quiet copy's window stays behind everything.");
    copy.refused(&["front", "now"], "front takes nothing after it");
    copy.quit().assert_clean(&run);
}

/// A run that only saves a picture leaves the copy running alone: it asks nothing of it, and ends
/// with a failure, having saved no picture.
#[test]
fn a_capture_on_a_folder_in_use_saves_no_picture_and_leaves_the_copy_alone() {
    let Some(run) = Run::new("a_capture_on_a_folder_in_use_saves_no_picture_and_leaves_the_copy_alone") else {
        return;
    };
    let copy = run.start(&[]);
    let picture = run.file("home.png");
    let mut capture = run.program();
    capture.arg("--capture-home").arg(&picture);
    let (status, _, stderr, _) = run_to_end(capture, None, TURNED_AWAY_WITHIN);
    assert_eq!(status.and_then(|status| status.code()), Some(1), "ended with {status:?}: {stderr}{}", run.context());
    assert!(stderr.contains(TURNED_AWAY), "it said why: {stderr:?}");
    assert!(!picture.exists(), "no picture was saved");
    let log = run.log();
    assert!(!log.contains(ASKED_FORWARD), "the copy running wasn't asked to come forward{}", run.context());
    assert_eq!(starts_logged(&log), 1, "the capture never opened the log{}", run.context());
    copy.quit().assert_clean(&run);
}

/// A copy that is quitting (here, waiting for its songs to be written to a slow disk) refuses to
/// come to the front, so a start made meanwhile, as a person restarting it makes, waits for it to
/// go and then opens the app, rather than ending with nothing open.
///
/// The copy must still be quitting when it is asked. Its songs are written behind the import, so a
/// Quit it takes late quits at once: on GitHub's Windows machines, which draw in software, its
/// window's thread was held drawing for 3.3 s after the import, the Quit was taken only once the
/// 2.4 s of writing then asked for were done, and the copy had gone before it could be asked (`sp`
/// found nothing listening; a test PC drawing the same way held it 7.3 s). So the copy is first
/// waited for until it answers promptly, the writing is long (16 s), the copy is asked only once
/// its log says the Quit waits for it, and the second start is made once four seconds or less of it
/// are left, so the first has gone within the ten seconds that start goes on asking.
#[test]
fn a_start_while_the_copy_running_quits_opens_the_app_once_that_copy_has_gone() {
    /// Each written 100 ms late (SOFTPRESENTER_SLOW_WRITES): 16 s of writing after the import.
    const SONGS: usize = 160;
    const SLOW_MS: u64 = 100;
    /// The second start is made once this many songs or fewer are left to write.
    const LEFT_AT_SECOND_START: usize = 40;
    let Some(run) = Run::new("a_start_while_the_copy_running_quits_opens_the_app_once_that_copy_has_gone") else {
        return;
    };
    let folder = run.file("Songs to write");
    std::fs::create_dir_all(&folder).expect("the folder of songs");
    for n in 1..=SONGS {
        let words = song_text(&[("Verse 1", &format!("The verse of closing test song {n}"))]);
        std::fs::write(folder.join(format!("Closing Song {n:03}.txt")), words).expect("a song");
    }
    let mut first = run.start(&[("SOFTPRESENTER_SLOW_WRITES", &SLOW_MS.to_string())]);
    // Past its first drawings, which on a computer that draws in software hold its window's
    // thread, and so its answers, for seconds (as in the big import's test).
    let settled = Instant::now();
    let mut prompt = 0;
    while prompt < 3 {
        let took = first.ok(&["status"]).took;
        prompt = if took < Duration::from_millis(500) { prompt + 1 } else { 0 };
        assert!(settled.elapsed() < START_WITHIN, "the copy never answered promptly{}", run.context());
    }
    let imported = Instant::now();
    first.ok(&["song", "import", &folder.to_string_lossy()]);
    assert!(run.sp(&["menu", "Quit"]).ok, "menu Quit{}", run.context());
    say(&format!("{}: Quit answered {:.1} s after the import", run.name, imported.elapsed().as_secs_f64()));
    // The quit waits for the songs to be written: its log says so after a second.
    let waiting = Instant::now();
    while !run.log().contains("[saving] waiting for") {
        assert!(
            first.child.try_wait().ok().flatten().is_none() && waiting.elapsed() < Duration::from_secs(30),
            "the copy quit without waiting for its songs ({} of {SONGS} written): the Quit came after they were{}",
            song_files(&run.data).0,
            run.context()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // While it writes them it still answers, and refuses to come to the front.
    let refused = run.sp(&["front", "--start"]);
    assert!(
        !refused.ok && refused.text.contains("closing"),
        "{refused:?} ({} of {SONGS} songs written){}",
        song_files(&run.data).0,
        run.context()
    );
    while song_files(&run.data).0 + LEFT_AT_SECOND_START < SONGS && first.child.try_wait().ok().flatten().is_none() {
        std::thread::sleep(Duration::from_millis(50));
    }
    say(&format!(
        "{}: the second start made {:.1} s after the import, {} of {SONGS} songs written",
        run.name,
        imported.elapsed().as_secs_f64(),
        song_files(&run.data).0
    ));
    let mut second = run.launch(&[]);
    let status = first.wait_exit(Duration::from_secs(60)).unwrap_or_else(|| panic!("it didn't quit{}", run.context()));
    assert!(status.success(), "the first ended with {status}{}", run.context());
    // The second takes the folder once the first has gone, and opens.
    let answers = Instant::now();
    while !run.sp(&["status"]).ok {
        assert!(
            second.ended().is_none(),
            "the second start ended instead of opening: {:?}{}",
            second.stderr(),
            run.context()
        );
        assert!(answers.elapsed() < START_WITHIN, "the second start never answered{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    let log = run.log();
    assert!(!log.contains(ASKED_FORWARD), "nothing was brought to the front{}", run.context());
    assert_eq!(starts_logged(&log), 2, "both starts opened the log{}", run.context());
    assert!(run.sp(&["menu", "Quit"]).ok, "menu Quit{}", run.context());
    let status = second.ended_within(QUIT_WITHIN).unwrap_or_else(|| panic!("it didn't quit{}", run.context()));
    let quitted = Quitted { status, log: run.log(), stderr: second.stderr() };
    quitted.assert_clean(&run);
}

/// A start whose folder a copy holds that never answers (one that hangs, or whose control socket
/// never came up) ends once its ten seconds are up, without opening anything, and says so: on its
/// standard error, and in that copy's log. (On Windows it says so in a message as well, which a
/// quiet run never shows.)
#[cfg(unix)]
#[test]
fn a_start_held_off_by_a_copy_that_never_answers_ends_and_says_so() {
    let Some(run) = Run::new("a_start_held_off_by_a_copy_that_never_answers_ends_and_says_so") else { return };
    // The test holds the folder as a copy would, and answers nothing; the log stands in for that
    // copy's.
    std::fs::create_dir_all(&run.data).expect("the data folder");
    let hold = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(run.data.join("one-copy.lock"))
        .expect("the lock file");
    hold.try_lock().expect("the folder held");
    std::fs::write(run.data.join("SoftPresenter.log"), "").expect("a log");
    // Its note says it is still starting, as a copy's does until its window is up.
    let note = "SoftPresenter 1.0.1\nstarted 2026-12-22T10:00:00+01:00\nstarting\n";
    std::fs::write(run.data.join("running"), note).expect("that copy's note");
    let began = Instant::now();
    let mut start = run.launch(&[]);
    let status = turned_away(&run, &mut start, "the start");
    assert!(status.success(), "it ended with {status}{}", run.context());
    assert!(began.elapsed() >= Duration::from_secs(9), "it asked for its ten seconds: {:?}", began.elapsed());
    assert!(start.stderr().contains("didn't answer"), "it said why: {:?}", start.stderr());
    let log = run.log();
    assert_eq!(log.matches(NO_ANSWER).count(), 1, "said once in the log: {log:?}");
    assert_eq!(starts_logged(&log), 0, "it opened nothing{}", run.context());
    for said in [&start.stderr(), &log] {
        assert!(
            said.contains("The copy running has been starting for"),
            "it says that one is still starting: {said:?}"
        );
    }
    drop(hold);
}

/// The system lets the hold go when the copy holding it ends without quitting (killed, as Task
/// Manager or a crash ends it), so the next start opens the app.
#[test]
fn once_the_copy_running_is_killed_the_next_start_opens_the_app() {
    let Some(run) = Run::new("once_the_copy_running_is_killed_the_next_start_opens_the_app") else { return };
    let mut first = run.start(&[]);
    let mut turned = run.launch(&[]);
    let status = turned_away(&run, &mut turned, "a start while the first runs");
    assert!(status.success(), "it ended with {status}{}", run.context());
    first.kill();
    let second = run.start(&[]);
    second.status();
    let quitted = second.quit();
    quitted.assert_clean(&run);
    assert_eq!(starts_logged(&quitted.log), 2, "the first and the last start opened the log{}", run.context());
}

#[test]
fn a_file_an_import_refuses_is_logged_with_its_size_and_kind_but_not_its_words() {
    let Some(run) = Run::new("a_file_an_import_refuses_is_logged_with_its_size_and_kind_but_not_its_words") else {
        return;
    };
    // Words written for this test, which the log must never hold.
    const WORDS: &str = "Plinth morrow quaver";
    let bible = run.file("Made Up.bbl");
    let mut sqlite = b"SQLite format 3\0".to_vec();
    sqlite.extend(WORDS.as_bytes());
    sqlite.resize(2048, 0);
    std::fs::write(&bible, &sqlite).unwrap();
    let song = run.file("Made Up.txt");
    std::fs::write(&song, [WORDS.as_bytes(), &[0, 1, 2, 3, 0, 0, 7, 0, 0, 1, 0, 0]].concat()).unwrap();
    let picture = run.file("Made Up.png");
    std::fs::write(&picture, format!("{WORDS}\n")).unwrap();
    let copy = run.start(&[]);
    for (words, file) in [(["bible", "install"], &bible), (["song", "import"], &song), (["media", "add"], &picture)] {
        let reply = copy.sp(&[words[0], words[1], &file.to_string_lossy()]);
        assert!(!reply.ok, "sp {} took a file it can't read: {}", reply.words, reply.text);
        assert!(
            !reply.text.contains(" (2 KB") && !reply.text.contains("bytes, "),
            "only the log says more: {}",
            reply.text
        );
    }
    let quitted = copy.quit();
    quitted.assert_clean(&run);
    let line = |area: &str, ending: &str| {
        quitted.log.lines().find(|line| line.contains(area) && line.ends_with(ending)).map(str::to_owned)
    };
    let found = [
        line("[bible] Made Up.bbl ", " (2 KB, SQLite)"),
        line("[songs] not imported: Made Up.txt ", " (32 bytes, binary)"),
        line("[songs] imported 0 songs from 1 file in ", " ms (1 file not imported)"),
        line("[media] Made Up.png: could not be opened ", " (21 bytes, UTF-8 text)"),
    ];
    for (found, what) in found.iter().zip(["the Bible", "the song", "the import", "the picture"]) {
        assert!(found.is_some(), "the log says why {what} was refused{}", run.context());
    }
    assert!(!quitted.log.contains(WORDS), "the log holds a file's words{}", run.context());
}

/// The six layers `clear` takes, in the order of [`filled`].
const LAYERS: [&str; 6] = ["slide", "media", "props", "messages", "audio", "announcements"];

/// Which of the six layers have something on them, from `status --json`.
fn filled(status: &Value) -> [bool; 6] {
    [
        !status["live"].is_null(),
        !status["media"].is_null(),
        status["props"].as_array().is_some_and(|props| !props.is_empty()),
        !status["message"].is_null(),
        !status["audio"]["track"].is_null(),
        !status["announcements"].is_null(),
    ]
}

/// Plays a track. `false`, said, when this computer has no sound output to play it through (CI's
/// machines have none); any other refusal fails the test.
fn play_or_skip(copy: &Copy, track: &str, what: &str) -> bool {
    let reply = copy.sp(&["audio", "play", track]);
    // With none, the track waits for one, and the reply says so.
    if reply.text.contains("sound output") {
        say_skipped(what, &format!("this computer has no sound output ({})", reply.text));
        if reply.ok {
            copy.ok(&["audio", "stop"]);
        }
        return false;
    }
    if reply.ok {
        return true;
    }
    panic!("audio play {track} was refused: {}{}", reply.text, copy.run.context());
}

/// A short video FFmpeg plays on every system (a Mac's own player takes MP4 and MOV, never
/// this), made with the FFmpeg the app finds. `None`, said, when this computer has no FFmpeg or
/// its FFmpeg makes no videos (the app's own only plays them).
fn video_for_ffmpeg(run: &Run, what: &str) -> Option<PathBuf> {
    video_of_length(run, what, "Grey.mkv", 2)
}

/// As [`video_for_ffmpeg`], named `file` and `seconds` long.
fn video_of_length(run: &Run, what: &str, file: &str, seconds: u32) -> Option<PathBuf> {
    let Some(ffmpeg) = sp_video::ffmpeg_program() else {
        say_skipped(what, "FFmpeg isn't on this computer");
        return None;
    };
    let path = run.file(file);
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=gray:s=64x36:r=30:d={seconds}"))
        .args(["-c:v", "ffv1"])
        .arg(&path)
        .stdin(Stdio::null())
        .status();
    if !made.is_ok_and(|status| status.success()) {
        say_skipped(what, "this computer's FFmpeg can't make a test video");
        return None;
    }
    Some(path)
}

#[test]
fn saved_video_points_bound_playback_and_apply_the_end_action() {
    let name = "saved_video_points_bound_playback_and_apply_the_end_action";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = video_of_length(&run, name, "Trim.mkv", 24) else { return };
    let blue = run.file("After.png");
    write_png(&blue, [30, 90, 200]);
    let copy = run.start(&[]);
    copy.ok(&["media", "add", &video.to_string_lossy(), &blue.to_string_lossy()]);
    copy.ok(&["media", "show", "Trim"]);
    copy.ok(&["video", "pause"]);
    let began = Instant::now();
    while copy.ok(&["video", "status"]).data["ends_at"].as_f64() != Some(24.0) {
        assert!(began.elapsed() < Duration::from_secs(30), "length never arrived{}", run.context());
        std::thread::sleep(Duration::from_millis(50));
    }
    copy.ok(&["video", "starts-at", "4"]);
    copy.ok(&["video", "ends-at", "6"]);
    let said = copy.ok(&["video", "end", "stop"]).text;
    assert_eq!(said, "At the end: stop. The video stays on its last picture.");
    copy.quit().assert_clean(&run);

    let copy = run.start(&[]);
    copy.ok(&["media", "show", "Trim"]);
    let saved = copy.ok(&["video", "status"]).data;
    assert_eq!(saved["starts_at"], 4.0);
    assert_eq!(saved["ends_at"], 6.0);
    assert_eq!(saved["end_action"], "stop");
    assert!(saved["position"].as_f64().is_some_and(|at| (4.0..=6.0).contains(&at)), "{saved}");
    let began = Instant::now();
    loop {
        let status = copy.ok(&["video", "status"]).data;
        if status["playing"].as_bool() == Some(false) {
            assert_eq!(status["position"], 6.0, "stopped at the set point: {status}");
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(30), "video did not stop{}", run.context());
        std::thread::sleep(Duration::from_millis(50));
    }
    // Chosen while it stands at its end, CLEAR is for the next end: it stays on screen now.
    copy.ok(&["video", "end", "clear"]);
    std::thread::sleep(Duration::from_millis(1500));
    let still = copy.ok(&["video", "status"]).data;
    assert!(!copy.status()["media"].is_null(), "CLEAR chosen after the end took it off{}", run.context());
    assert_eq!(still["playing"], false, "still at its end: {still}");
    assert_eq!(still["position"], 6.0, "still at its end: {still}");
    // Played again, it is taken off at its end.
    copy.ok(&["video", "restart"]);
    copy.wait_for("the video taken off at its end", Duration::from_secs(30), |status| status["media"].is_null());

    // NEXT does what the Next key would do as the video ends: with a song on slide 3 over the
    // video, the song goes on to slide 4 (not back to its first), and the video is taken off.
    copy.ok(&[
        "song",
        "new",
        "Over",
        "--words",
        "[Verse 1]\nOne\n\n[Verse 2]\nTwo\n\n[Verse 3]\nThree\n\n[Verse 4]\nFour",
    ]);
    copy.ok(&["playlist", "media", "Trim"]);
    copy.ok(&["playlist", "add", "Over"]);
    copy.ok(&["playlist", "header", "Pictures"]);
    copy.ok(&["playlist", "media", "After"]);
    copy.ok(&["playlist", "go", "Trim", "1"]);
    copy.ok(&["video", "pause"]);
    copy.ok(&["video", "end", "next"]);
    copy.ok(&["playlist", "go", "Over", "3"]);
    copy.assert_live("Over", 3);
    copy.ok(&["video", "play"]);
    copy.wait_for("the video taken off at its end", Duration::from_secs(30), |status| status["media"].is_null());
    copy.assert_live("Over", 4);
    // With the video's own item open, NEXT only takes it off: nothing comes on by itself after it,
    // though the Next key would go on to the song.
    copy.ok(&["clear", "slide"]);
    copy.ok(&["continuous", "on"]);
    copy.ok(&["playlist", "go", "Trim", "1"]);
    copy.wait_for("the video taken off at its end", Duration::from_secs(30), |status| status["media"].is_null());
    std::thread::sleep(Duration::from_millis(2500));
    let after = copy.status();
    assert!(after["media"].is_null() && after["live"].is_null(), "nothing came on after it: {after}{}", run.context());
    // Gone on from by hand before its end, it is only taken off too: the song stays on the slide
    // that Next put up, from `sp` or the menu.
    for next in [&["next"][..], &["menu", "NextSlide"]] {
        copy.ok(&["clear", "all"]);
        copy.ok(&["playlist", "go", "Trim", "1"]);
        copy.ok(&["video", "pause"]);
        copy.ok(next);
        copy.assert_live("Over", 1);
        assert!(copy.status()["media"].is_string(), "still on behind the song{}", run.context());
        copy.ok(&["video", "play"]);
        copy.wait_for("the video taken off at its end", Duration::from_secs(30), |status| status["media"].is_null());
        std::thread::sleep(Duration::from_millis(2500));
        copy.assert_live("Over", 1);
    }
    // So it is with its own item open behind the words of a song that a command moved, which leads
    // Next meanwhile.
    copy.ok(&["playlist", "go", "Over", "2"]);
    copy.ok(&["playlist", "go", "Trim", "1"]);
    copy.ok(&["video", "pause"]);
    copy.ok(&["first"]);
    copy.assert_live("Over", 1);
    copy.ok(&["video", "play"]);
    copy.wait_for("the video taken off at its end", Duration::from_secs(30), |status| status["media"].is_null());
    std::thread::sleep(Duration::from_millis(2500));
    copy.assert_live("Over", 1);
    // On the Announcements layer NEXT stops there, as STOP does: the show behind the layer
    // isn't moved, and the video stays on its last picture (it plays from 4 to 6 seconds).
    copy.ok(&["playlist", "go", "Over", "2"]);
    copy.ok(&["announce", "media", "Trim"]);
    std::thread::sleep(Duration::from_secs(6));
    copy.assert_live("Over", 2);
    assert!(!copy.status()["announcements"].is_null(), "it stays on the layer{}", run.context());
    copy.ok(&["announce", "stop"]);
    // In a media playlist the playlist decides, and `sp` says what will happen: with another item
    // to go on to, nothing loops.
    copy.ok(&["media-playlist", "new", "Two"]);
    copy.ok(&["media-playlist", "add", "Trim", "After", "to", "Two"]);
    copy.ok(&["media-playlist", "play", "Two"]);
    copy.wait_for("the playlist's video", Duration::from_secs(30), |status| status["media"] == "Trim.mkv");
    let said = copy.ok(&["video", "loop", "on"]).text;
    assert!(said.ends_with("In the media playlist it plays to its end, then the playlist goes on."), "{said}");
    assert!(said.starts_with("At the end: loop, kept for when the video plays by itself."), "{said}");
    // As its only item, it loops only when it is set to: a NEXT kept with it stops it at its end.
    copy.ok(&["media-playlist", "remove", "After", "from", "Two"]);
    let said = copy.ok(&["video", "end", "next"]).text;
    assert!(said.ends_with("In the media playlist, as its only item, it stops at its end."), "{said}");
    let said = copy.ok(&["video", "loop", "on"]).text;
    assert!(said.ends_with("In the media playlist, as its only item, it loops."), "{said}");
    copy.quit().assert_clean(&run);
}

/// A refused `video` command says why in its own answer, and leaves nothing for the next one,
/// from `sp` and from a remote page: End Here on a video paused at its start point (the phone
/// page's End here) is refused with its words, and the next answer says nothing of them; so with
/// a start point past the end. (A phone test saw `sp` print nothing and the words come with the
/// next answer: that was `sp`'s error stream arriving after its output over ssh. This holds the
/// app to answering each refusal on its own connection.)
#[test]
fn a_refused_video_command_says_why_at_once_and_leaves_nothing_for_the_next() {
    let name = "a_refused_video_command_says_why_at_once_and_leaves_nothing_for_the_next";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = video_of_length(&run, name, "Short.mkv", 4) else { return };
    const WHY: &str = "The point must be inside the video and leave time between its start and end.";
    let copy = run.start(&[]);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    let (page, _buttons, mut editing) = two_programs_paired(&run, &copy);
    copy.ok(&["media", "show", "Short"]);
    copy.ok(&["video", "pause"]);
    let began = Instant::now();
    while copy.ok(&["video", "status"]).data["ends_at"].as_f64() != Some(4.0) {
        assert!(began.elapsed() < Duration::from_secs(30), "length never arrived{}", run.context());
        std::thread::sleep(Duration::from_millis(50));
    }
    // The start point goes where the paused video stands, so End Here is at the start point. (A
    // seek to 0 may stand on the first picture's own time, 0.027 s into this file, not on 0.)
    let began = Instant::now();
    let mut last = None;
    let mut same = 0;
    loop {
        let status = copy.ok(&["video", "status"]).data;
        let position = status["position"].as_f64();
        same = if status["playing"] == false && position.is_some() && position == last { same + 1 } else { 0 };
        if same == 4 {
            break;
        }
        last = position;
        assert!(began.elapsed() < Duration::from_secs(30), "never stood still paused: {status}{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    copy.ok(&["video", "starts-at", "here"]);
    let began = Instant::now();
    loop {
        let status = copy.ok(&["video", "status"]).data;
        if status["playing"] == false && status["position"].is_f64() && status["position"] == status["starts_at"] {
            break;
        }
        assert!(
            began.elapsed() < Duration::from_secs(30),
            "never paused at its start point: {status}{}",
            run.context()
        );
        std::thread::sleep(Duration::from_millis(50));
    }

    // From `sp`, with --json as a script reads it.
    let refused = copy.sp(&["video", "ends-at", "here"]);
    assert!(!refused.ok, "End Here at the start point was done: {:?}{}", refused.text, run.context());
    assert_eq!(refused.text, WHY, "End Here's refusal{}", run.context());
    let status = copy.ok(&["status"]).text;
    assert!(!status.contains(WHY), "the refusal came again with status: {status:?}{}", run.context());
    let refused = copy.sp(&["video", "starts-at", "999"]);
    assert!(!refused.ok, "a start point past the end was done: {:?}{}", refused.text, run.context());
    assert_eq!(refused.text, WHY, "the start point's refusal{}", run.context());
    let said = copy.ok(&["video", "end", "stop"]).text;
    assert_eq!(said, "At the end: stop. The video stays on its last picture.", "{}", run.context());

    // As a person types it, without --json: the refusal on the error stream, at once.
    let mut command = run.program();
    command.args(["video", "ends-at", "here"]);
    let (status, stdout, stderr, _) = run_to_end(command, None, COMMAND_WITHIN);
    assert_eq!(status.and_then(|status| status.code()), Some(1), "{stdout:?} {stderr:?}{}", run.context());
    assert_eq!(stderr.trim(), WHY, "what sp printed on its error stream (its output: {stdout:?}){}", run.context());
    assert_eq!(stdout, "", "sp's output, besides the refusal{}", run.context());
    let status = copy.ok(&["status"]).text;
    assert!(!status.contains(WHY), "the refusal came again with status: {status:?}{}", run.context());

    // From a remote page: End here refused in its own reply, and nothing the page is sent up to
    // its next command's reply says it again.
    let refused = page.command(&mut editing, 1, &["video", "ends-at", "here"]);
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(refused["text"], WHY, "{refused}");
    page.send(&mut editing, serde_json::json!({"type": "command", "id": 2, "args": ["video", "end", "stop"]}));
    let reply = (0..500).find_map(|_| {
        let message = page.receive(&mut editing).unwrap_or_else(|code| panic!("closed ({code:?}){}", run.context()));
        assert!(!message.to_string().contains(WHY), "the page was told the refusal again: {message}");
        (message["type"] == "reply" && message["id"] == 2).then(|| message["reply"].clone())
    });
    let reply = reply.unwrap_or_else(|| panic!("no reply to the page's video end stop{}", run.context()));
    assert_eq!(reply["ok"], true, "{reply}");
    copy.quit().assert_clean(&run);
}

/// How long the window's thread was busy, for each `[stall]` line of the log that says it was.
fn stalls(log: &str) -> Vec<(f64, &str)> {
    log.lines()
        .filter_map(|line| {
            let said = line.split_once("[stall] the window's thread was busy ")?.1;
            Some((said.split_once(" s").and_then(|(seconds, _)| seconds.parse().ok())?, line))
        })
        .collect()
}

/// A video that is slow to open (FFmpeg's programs slow to start, as a virus scanner or a busy
/// processor makes them) holds up neither `sp` nor the window: `media show` answers at once,
/// `status` goes on being answered while the video opens, the window's thread is never busy for
/// long, the screens keep the picture they showed until the video's first picture has come, and
/// the video plays once it has opened.
/// A video the media bin has listed starts without FFmpeg being asked what it is a second time:
/// the bin's reader asks as it takes the video's still, and the player, given the same file by
/// the same name, takes that answer (remembered, or waited for if the reader is still asking).
/// So for a video added in this run, and for one the bin already had when the app started (as
/// in a service), whose still is read as the app starts.
#[test]
fn a_video_the_media_bin_listed_starts_without_asking_ffmpeg_what_it_is_again() {
    let name = "a_video_the_media_bin_listed_starts_without_asking_ffmpeg_what_it_is_again";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = video_for_ffmpeg(&run, name) else { return };
    // Testing aid: SOFTPRESENTER_VIDEO_OPEN_SLOW holds the player back before it asks FFmpeg what
    // the video is, so the bin's reader, asked first, has asked by then on any computer.
    const HELD: [(&str, &str); 1] = [("SOFTPRESENTER_VIDEO_OPEN_SLOW", "3000")];
    // Shows the video and says how its open was logged, in this start's part of the log.
    let shown = |copy: &Copy<'_>, when: &str| {
        copy.ok(&["media", "show", "grey"]);
        let began = Instant::now();
        let this_start = || run.log().rsplit("[start] SoftPresenter").next().unwrap_or_default().to_owned();
        while !this_start().contains("the first picture of Grey.mkv") {
            assert!(began.elapsed() < Duration::from_secs(40), "{when}: no picture of the video{}", run.context());
            std::thread::sleep(Duration::from_millis(100));
        }
        let log = this_start();
        let opened = log
            .lines()
            .find(|line| line.contains("[video] opened ") && line.contains("Grey.mkv"))
            .unwrap_or_else(|| panic!("{when}: the log says the video opened{}", run.context()));
        assert!(
            opened.contains(" for FFmpeg to say what it is (remembered), ")
                || opened.contains(" for FFmpeg to say what it is (asked once, with another reader of the file), "),
            "{when}: FFmpeg was asked what the listed video is a second time: {opened}{}",
            run.context()
        );
        say(&format!("{name}, {when}: {}", opened.split_once("[video] ").map_or(opened, |(_, said)| said)));
        assert_eq!(copy.status()["media"], "Grey.mkv");
        copy.ok(&["clear", "media"]);
    };
    let copy = run.start(&HELD);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    shown(&copy, "added and shown");
    copy.quit().assert_clean(&run);
    // Started again with the video in its bin: nothing was kept of the run before.
    let copy = run.start(&HELD);
    shown(&copy, "in the bin as the app started");
    copy.quit().assert_clean(&run);
}

#[test]
fn a_video_slow_to_open_holds_up_neither_sp_nor_the_window() {
    let name = "a_video_slow_to_open_holds_up_neither_sp_nor_the_window";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = video_for_ffmpeg(&run, name) else { return };
    let picture = run.file("Blue.png");
    write_png(&picture, [30, 90, 200]);
    // Testing aid: SOFTPRESENTER_VIDEO_OPEN_SLOW makes every video FFmpeg plays this slow to open.
    const SLOW: Duration = Duration::from_millis(4000);
    // Testing aid: SOFTPRESENTER_CAPTURE_OUTPUT saves the first screen's picture once, this long
    // after the screens first drew: here while the video is still opening.
    let on_screen = run.file("on-screen.png");
    let copy = run.start(&[
        ("SOFTPRESENTER_VIDEO_OPEN_SLOW", "4000"),
        ("SOFTPRESENTER_CAPTURE_OUTPUT", &on_screen.to_string_lossy()),
        ("SOFTPRESENTER_CAPTURE_OUTPUT_AFTER", "2.5"),
    ]);
    copy.ok(&["media", "add", &picture.to_string_lossy(), &video.to_string_lossy()]);
    // How long `sp` takes on this computer with nothing to wait for: a picture shown.
    let usual = copy.ok(&["media", "show", "blue"]).took;
    // What counts as held up: far longer than that (and than a busy computer's slowest
    // answer), and well short of the video's opening.
    let held_up = (usual * 10).clamp(Duration::from_millis(1500), SLOW / 2);

    // On a computer too slow to get this far in time, the picture was taken before the video
    // was asked for, and says nothing of it.
    let taken_too_soon = on_screen.exists();
    let began = Instant::now();
    let shown = copy.ok(&["media", "show", "grey"]);
    assert!(
        shown.took < held_up,
        "sp media show waited {:?} for a video that takes {SLOW:?} to open (a picture: {usual:?}){}",
        shown.took,
        run.context()
    );
    // While it opens, the window's loop goes on answering.
    let (mut asked, mut longest, mut taken_meanwhile) = (0, Duration::ZERO, false);
    while began.elapsed() + Duration::from_millis(500) < SLOW {
        let status = copy.ok(&["status"]);
        assert_eq!(status.data["media"], "Grey.mkv", "{}", status.data);
        asked += 1;
        longest = longest.max(status.took);
        taken_meanwhile |= on_screen.exists();
    }
    // The screens still show the picture: not the video's still, and not black.
    if taken_meanwhile && !taken_too_soon {
        let shown = image::open(&on_screen).expect("the picture of the screen").to_rgb8();
        let [r, g, b] = shown.get_pixel(shown.width() / 2, shown.height() / 2).0;
        assert!(
            b > 150 && r < 80 && g < 140,
            "while the video opened the screen's middle was {r},{g},{b}, not the blue picture's{}",
            run.context()
        );
    } else {
        say_skipped(
            &format!("{name}: what the screens show while the video opens"),
            "this computer was too slow for the screen's picture to be taken at the right moment",
        );
    }
    say(&format!(
        "{name}: media show answered in {:?}; status answered {asked} times while the video opened, the slowest \
         in {longest:?}",
        shown.took
    ));
    assert!(asked >= 1, "status was never answered while the video opened{}", run.context());
    assert!(
        longest < held_up,
        "a status waited {longest:?} while the video opened (a picture shown: {usual:?}){}",
        run.context()
    );
    // It opens, and plays.
    let opened = Instant::now();
    while !run.log().contains("the first picture of Grey.mkv") {
        assert!(opened.elapsed() < Duration::from_secs(30), "the video never gave a picture{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(began.elapsed() >= SLOW, "the video opened sooner than the testing aid makes it");
    assert_eq!(copy.status()["media"], "Grey.mkv");
    copy.ok(&["video", "pause"]);
    copy.ok(&["clear", "media"]);
    let quitted = copy.quit();
    quitted.assert_clean(&run);
    // From the moment the video was asked for, the window's thread was never busy for long
    // (starting up, before it, may be slow on a slow computer).
    let log = run.log();
    let after = log.find("[video] opening ").map_or("", |at| &log[at..]);
    assert!(!after.is_empty(), "the log says the video was opened");
    let long: Vec<&str> = stalls(after)
        .into_iter()
        .filter(|(seconds, _)| *seconds >= held_up.as_secs_f64().max(1.0))
        .map(|(_, line)| line)
        .collect();
    assert!(long.is_empty(), "the window's thread was held up while the video opened: {long:?}");
}

/// A window the system isn't showing doesn't hold up `sp`. A Linux Wayland desktop gives a window
/// it shows nowhere (a hidden one, one whose display went away) no picture to draw into, and each
/// drawing then waited a second for one, with every command waiting behind it: a copy left
/// running for nine days answered `sp` after up to a second, and wrote a line a second into its
/// log. Here the operator's window's surface is made to do that (SOFTPRESENTER_WINDOW_NOT_SHOWN)
/// while the window asks to be drawn all the time: the surface is asked less and less often, so
/// nearly every `status` is answered at once, and the log says it once.
#[test]
fn a_window_that_is_not_shown_does_not_hold_up_sp() {
    let name = "a_window_that_is_not_shown_does_not_hold_up_sp";
    let Some(run) = Run::new(name) else { return };
    // Testing aids: from three seconds in, the operator's window's surface waits a second and
    // gives no picture each time it is asked; and the window is drawn again at once, always.
    let copy = run.start(&[("SOFTPRESENTER_WINDOW_NOT_SHOWN", "3"), ("SOFTPRESENTER_STRESS", "1")]);
    let usual = copy.ok(&["status"]).took;
    const SAID: &str = "the operator's window isn't being shown";
    let began = Instant::now();
    while !run.log().contains(SAID) {
        if began.elapsed() > Duration::from_secs(20) {
            // A Mac draws no window that others cover, so its surface was never asked.
            say_skipped(name, "the operator's window was never drawn here, so its surface was never asked");
            copy.quit().assert_clean(&run);
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // Held up: far longer than an answer takes here, and well short of the second a drawing
    // waited before.
    let held_up = (usual * 5).clamp(Duration::from_millis(200), Duration::from_millis(600));
    // In these twelve seconds the surface is asked again after one second, two and four: three
    // times, a second each. Before, every drawing asked, and every answer waited for one.
    let watching = Instant::now();
    let (mut asked, mut slow, mut longest) = (0, 0, Duration::ZERO);
    while watching.elapsed() < Duration::from_secs(12) {
        let took = copy.ok(&["status"]).took;
        asked += 1;
        slow += usize::from(took >= held_up);
        longest = longest.max(took);
    }
    say(&format!(
        "{name}: status answered {asked} times in 12 s with the window not shown, {slow} of them in {held_up:?} or \
         more, the slowest in {longest:?} (before the window stopped: {usual:?})"
    ));
    assert!(
        slow <= 5 && asked >= 12 * slow,
        "{slow} of {asked} answers took {held_up:?} or more while the window wasn't shown (the slowest {longest:?}){}",
        run.context()
    );
    let quitted = copy.quit();
    quitted.assert_clean(&run);
    // The drawings that waited are said once in full, not each time.
    let after = quitted.log.split_once(SAID).map_or("", |(_, after)| after);
    let said: Vec<&str> = stalls(after)
        .into_iter()
        .filter(|(_, line)| line.contains("drawing the window"))
        .map(|(_, line)| line)
        .collect();
    assert!(said.len() <= 1, "each drawing that waited was said in the log: {said:?}{}", run.context());
}

/// Runs `sp` with these words, `--json` and the timing switch (`SOFTPRESENTER_TRACE_CLI=1`), as a
/// script would; it must be done. Its reply, its timing line, and how long it took as the test saw
/// it.
fn sp_timed(run: &Run, args: &[&str]) -> (Value, String, Duration) {
    let mut command = run.program();
    command.env("SOFTPRESENTER_TRACE_CLI", "1").args(args).arg("--json");
    let (status, stdout, stderr, took) = run_to_end(command, None, COMMAND_WITHIN);
    let words = args.join(" ");
    assert!(
        status.is_some_and(|status| status.success()),
        "sp {words} ended {status:?}: {stdout:?} {stderr:?}{}",
        run.context()
    );
    let reply: Value = serde_json::from_str(stdout.trim())
        .unwrap_or_else(|e| panic!("sp {words} didn't answer in JSON ({e}): {stdout:?} {stderr:?}{}", run.context()));
    let line = stderr.lines().find(|line| line.starts_with("sp timing: "));
    let line = line.unwrap_or_else(|| panic!("sp {words} said no timing line: {stderr:?}")).to_owned();
    (reply, line, took)
}

/// The milliseconds a timing line says just before `words` (`… 1.3 ms from the request read …`).
fn ms_before(line: &str, words: &str) -> Option<f64> {
    let (before, _) = line.split_once(&format!(" ms {words}"))?;
    before.rsplit(' ').next()?.parse().ok()
}

/// The milliseconds of each step of that name in a timing line (`… reply read 5.2 ms, connected
/// 26.1 ms, …`), in its order.
fn steps_named(line: &str, step: &str) -> Vec<f64> {
    line.split([',', ';'])
        .map(|part| part.trim().trim_start_matches("then "))
        .filter_map(|part| part.strip_prefix(&format!("{step} "))?.strip_suffix(" ms")?.parse().ok())
        .collect()
}

/// The middle one of some times.
fn median<T: std::marker::Copy + PartialOrd>(times: &[T]) -> T {
    let mut sorted = times.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    sorted[sorted.len() / 2]
}

/// A command is answered at once: the time `sp` takes is its own start and the app's turn, never a
/// wait for a timer; in the app, at most a wait for the drawing the main thread is in. With the
/// timing switch set for the copy and for `sp` (`cli_timing`), each run says where its time went
/// and the copy's log says the app's share of each command: printed here, and held to bounds far
/// above what they are anywhere but on a computer that draws in software (where the main thread
/// may be in the middle of a drawing of a second or more when a command comes).
#[test]
fn sp_is_answered_at_once_and_says_where_its_time_went() {
    let name = "sp_is_answered_at_once_and_says_where_its_time_went";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[("SOFTPRESENTER_TRACE_CLI", "1")]);
    let words = song_text(&[("Verse 1", "A line to time"), ("Chorus", "Another to time"), ("Verse 2", "A third")]);
    copy.ok(&["song", "new", "Timed Hymn", "--words", &words]);
    copy.ok(&["go", "Timed Hymn"]);
    let software = draws_in_software(&copy);
    // `help` reaches no app: its line has no connection in it. Only Windows says when a program
    // began, so only there does the line count from the program's start.
    let (_, help, _) = sp_timed(&run, &["help"]);
    assert!(help.contains("console set up") && help.contains("reply printed"), "{help}");
    assert!(!help.contains("connected"), "help reached for the app: {help}");
    if cfg!(windows) {
        assert!(help.contains("from the program's start to main"), "{help}");
    } else {
        assert!(help.contains("when the program started isn't known on this system"), "{help}");
    }
    const RUNS: usize = 20;
    let (mut walls, mut lines) = (Vec::new(), Vec::new());
    for at in 0..RUNS {
        let word = if at % 2 == 0 { "next" } else { "previous" };
        let (reply, line, took) = sp_timed(&run, &[word]);
        assert_eq!(reply["ok"], true, "sp {word}: {reply}{}", run.context());
        for step in ["console set up", "connected", "request sent", "reply read", "reply printed"] {
            assert!(line.contains(step), "sp {word}'s timing line has no {step:?}: {line}");
        }
        walls.push(took);
        lines.push(line);
    }
    // The app's share of each, from its log (written by a thread of its own, so waited for).
    let ours = |log: &str| -> Vec<f64> {
        log.lines()
            .filter(|line| {
                line.contains(r#"[control] timing of ["next"]"#) || line.contains(r#"[control] timing of ["previous"]"#)
            })
            .filter_map(|line| ms_before(line, "from the request read to the reply written"))
            .collect()
    };
    let began = Instant::now();
    while ours(&run.log()).len() < RUNS && began.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let app = ours(&run.log());
    assert_eq!(app.len(), RUNS, "the copy's log says the app's share of each command{}", run.context());
    let (wall_median, wall_most) = (median(&walls), walls.iter().copied().max().unwrap_or_default());
    let (app_median, app_most) = (median(&app), app.iter().copied().fold(0.0, f64::max));
    // And its parts, command by command in the log's order: the wait for the main thread, and the
    // main thread's own work.
    let parts = |words: &[&str], read: fn(&str) -> Option<f64>| -> Vec<f64> {
        run.log()
            .lines()
            .filter(|line| words.iter().any(|word| line.contains(&format!(r#"[control] timing of ["{word}"]"#))))
            .filter_map(read)
            .collect()
    };
    let waited_for = |line: &str| -> Option<f64> { ms_before(line, "later and carried it out") };
    let carried_out =
        |line: &str| -> Option<f64> { line.split_once("carried it out in ")?.1.split(' ').next()?.parse().ok() };
    let waits = parts(&["next", "previous"], waited_for);
    let works = parts(&["next", "previous"], carried_out);
    let least = |times: &[f64]| times.iter().copied().fold(f64::INFINITY, f64::min);
    say(&format!(
        "{name}: {RUNS} runs of sp next and previous took {wall_median:?} each as the test saw them (the slowest \
         {wall_most:?}); in the app {app_median:.1} ms each from the request read to the reply written (the slowest \
         {app_most:.1} ms), of which {:.1} ms waiting for the main thread (the least {:.1} ms) and {:.1} ms its work \
         (middle figures); the middle run's own line: {}",
        median(&waits),
        least(&waits),
        median(&works),
        lines[RUNS / 2]
    ));
    // A command that comes while the window is being drawn waits for the drawing's end, as next
    // and previous do above while their slides dissolve. `status` changes nothing and asks for no
    // drawing (`redraws_after`): asked again and again, it waits no longer than with a pause
    // before each. The two waits printed side by side (on the mini-server, when every command
    // asked for a drawing: 0.1 ms in the middle one after another, the most 5.3 ms; now the most
    // 0.2 ms).
    const ASKED: usize = 8;
    // First the drawings after next and previous, their slides' dissolves, are let end: right
    // after them, status waited 6.4 to 8.2 ms in the middle one after another, whichever rule.
    std::thread::sleep(Duration::from_millis(1500));
    let before = parts(&["status"], waited_for).len();
    for at in 0..2 * ASKED {
        if at >= ASKED {
            std::thread::sleep(Duration::from_millis(300));
        }
        let (reply, _, _) = sp_timed(&run, &["status"]);
        assert_eq!(reply["ok"], true, "sp status: {reply}{}", run.context());
    }
    let began = Instant::now();
    while parts(&["status"], waited_for).len() < before + 2 * ASKED && began.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let status = parts(&["status"], waited_for);
    assert_eq!(status.len(), before + 2 * ASKED, "the copy's log says each status's wait{}", run.context());
    let (together, apart) = (&status[before..before + ASKED], &status[before + ASKED..]);
    say(&format!(
        "{name}: sp status waited for the main thread {:.1} ms (the least {:.1}, the most {:.1}) asked again and \
         again, {:.1} ms (the least {:.1}, the most {:.1}) with 300 ms before each (middle figures)",
        median(together),
        least(together),
        together.iter().copied().fold(0.0, f64::max),
        median(apart),
        least(apart),
        apart.iter().copied().fold(0.0, f64::max),
    ));
    // However slow the computer, never the 15 seconds after which a command the app doesn't
    // answer is given up on, nor anything near.
    assert!(wall_most < Duration::from_secs(10), "a run took {wall_most:?}{}", run.context());
    if software {
        say_skipped(&format!("{name}'s bounds on the time taken"), "this computer draws in software");
    } else {
        assert!(wall_median < Duration::from_secs(1), "sp took {wall_median:?} a run{}", run.context());
        assert!(app_median < 250.0, "the app took {app_median:.1} ms a command{}", run.context());
        assert!(app_most < 2_000.0, "the app took {app_most:.1} ms for a command{}", run.context());
    }
    // A job waited for (a search of an empty folder) is asked about soon after its reply: the run
    // connects again 25 ms after the reply, not half a second (a step's time is the wait before it
    // and the connection), however long the job itself takes here.
    let empty = run.file("Empty");
    std::fs::create_dir_all(&empty).expect("an empty folder");
    let (found, line, took) = sp_timed(&run, &["songs", "find", "--in", &empty.to_string_lossy()]);
    assert_eq!(found["ok"], true, "{found}{}", run.context());
    let connected = steps_named(&line, "connected");
    say(&format!(
        "{name}: a search of an empty folder took {took:?} with --wait, asking {} times: {line}",
        connected.len()
    ));
    assert!(connected.len() >= 2, "the run asked about its job: {line}");
    assert!(connected[1] < 400.0, "the first look at the job came {} ms after the reply: {line}", connected[1]);
    // The line can go to the end of a file instead, for a shell that makes each line on the
    // standard error into something else (Windows PowerShell 5.1's 2>&1).
    let timings = run.file("cli-timing.txt");
    let mut command = run.program();
    command.env("SOFTPRESENTER_TRACE_CLI", &timings).args(["status", "--json"]);
    let (status, stdout, stderr, _) = run_to_end(command, None, COMMAND_WITHIN);
    assert!(status.is_some_and(|status| status.success()), "sp status ended {status:?}: {stdout:?} {stderr:?}");
    assert!(!stderr.contains("sp timing: "), "the line went to the standard error too: {stderr:?}");
    let written = std::fs::read_to_string(&timings).unwrap_or_default();
    assert!(
        written.lines().any(|line| line.starts_with("sp timing: ") && line.contains("reply printed")),
        "the file has no timing line: {written:?}"
    );
    copy.quit().assert_clean(&run);
}

/// An offered Bible's download, waited for with `--wait`, is told as soon as it ends: its thread
/// wakes the app, whose next drawing of the window takes the download in and ends the job. (It
/// woke the toolkit only, which wakes nothing here: each look at the job had the window drawn,
/// and since a look changes nothing shown, the download waited for the clock's drawing, up to a
/// second.) A stand-in for the downloads hands over a file that isn't the Bible, so each is
/// refused at once, with why; three in a row, each told well inside that second.
#[test]
fn an_offered_bibles_download_is_told_as_soon_as_it_ends() {
    let name = "an_offered_bibles_download_is_told_as_soon_as_it_ends";
    let Some(run) = Run::new(name) else { return };
    const TRIES: usize = 3;
    let stand_in = StandIn::serve((0..TRIES).map(|_| (200, "not a Bible".to_owned())).collect());
    let base = format!("http://127.0.0.1:{}", stand_in.port);
    let copy = run.start(&[("SOFTPRESENTER_BIBLE_URL", &base)]);
    let software = draws_in_software(&copy);
    let mut took = Vec::new();
    for _ in 0..TRIES {
        let said = copy.sp(&["bible", "install", "BKR", "--wait"]);
        assert!(!said.ok, "a file that isn't the Bible was installed: {}{}", said.text, run.context());
        assert!(said.text.contains("not the file this version expects"), "refused saying {:?}", said.text);
        took.push(said.took);
    }
    say(&format!("{name}: each refused in {took:?}"));
    assert_eq!(stand_in.asked().len(), TRIES, "each install asked for the file");
    if software {
        say_skipped(&format!("{name}'s bound on the time taken"), "this computer draws in software");
    } else {
        let slowest = took.iter().copied().max().unwrap_or_default();
        assert!(slowest < Duration::from_millis(500), "a download was told after {slowest:?}{}", run.context());
    }
    copy.quit().assert_clean(&run);
}

/// A short MP4, which a Mac's own player is asked to play first (and FFmpeg when it is given up
/// on), made with the FFmpeg the app finds. `None`, said, when it can't be made here.
fn mp4_for_the_system(run: &Run, what: &str, file: &str) -> Option<PathBuf> {
    mp4_of_length(run, what, file, 2)
}

/// As [`mp4_for_the_system`], `seconds` long.
fn mp4_of_length(run: &Run, what: &str, file: &str, seconds: u32) -> Option<PathBuf> {
    let Some(ffmpeg) = sp_video::ffmpeg_program() else {
        say_skipped(what, "FFmpeg isn't on this computer");
        return None;
    };
    let video = run.file(file);
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(format!("color=c=gray:s=64x36:r=30:d={seconds}"))
        .args(["-c:v", "mpeg4"])
        .arg(&video)
        .stdin(Stdio::null())
        .status();
    if !made.is_ok_and(|status| status.success()) {
        say_skipped(what, "this computer's FFmpeg can't make an MP4");
        return None;
    }
    Some(video)
}

/// An MP4 a Mac's own player opens, its file read on a thread of its own, plays on the media
/// layer and on the Announcements layer as before: the log says the system's player opened it
/// (not FFmpeg), and the screens showed its pictures.
#[test]
fn an_mp4_the_systems_player_opens_on_its_own_thread_plays() {
    let name = "an_mp4_the_systems_player_opens_on_its_own_thread_plays";
    if !cfg!(target_os = "macos") {
        say_skipped(name, "only a Mac's own player opens an MP4");
        return;
    }
    let Some(run) = Run::new(name) else { return };
    let Some(video) = mp4_for_the_system(&run, name, "Welcome Loop.mp4") else { return };
    let copy = run.start(&[]);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    // How many times the log says the system's player opened it, and has counted its pictures.
    let opened = |run: &Run| run.log().matches("opened Welcome Loop.mp4 with the system's player in ").count();
    let counted = |run: &Run| {
        run.log().lines().filter(|line| line.contains("Welcome Loop.mp4 at ") && line.contains(" shown, ")).count()
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    for (show, clear) in
        [(vec!["media", "show", "welcome loop"], "media"), (vec!["announce", "media", "welcome loop"], "announcements")]
    {
        // Shown until the screens have counted some of its pictures as it stops (on the media
        // layer, which counts them), each time from a fresh start: a loaded computer may take a
        // while to draw the first.
        loop {
            let (opened_before, counted_before) = (opened(&run), counted(&run));
            copy.ok(&show);
            while opened(&run) == opened_before {
                assert!(Instant::now() < deadline, "the system's player never opened it ({clear}){}", run.context());
                std::thread::sleep(Duration::from_millis(50));
            }
            std::thread::sleep(Duration::from_millis(500));
            copy.ok(&["clear", clear]);
            if clear != "media" {
                break;
            }
            let stopped = Instant::now();
            while counted(&run) == counted_before && stopped.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(100));
            }
            if counted(&run) > counted_before && pictures_shown(&run.log(), "Welcome Loop.mp4").is_some_and(|n| n > 0) {
                break;
            }
            assert!(Instant::now() < deadline, "the screens showed none of its pictures{}", run.context());
        }
    }
    // The system's player played it: it was neither given up on nor found unable to play it,
    // so FFmpeg never took it (and the pictures counted were the system's).
    let log = run.log();
    for said in ["FFmpeg plays Welcome Loop.mp4 instead", "Welcome Loop.mp4 with FFmpeg", "could not be played"] {
        assert!(!log.contains(said), "the log says {said:?}: the system's player didn't play it{}", run.context());
    }
    let quitted = copy.quit();
    quitted.assert_clean(&run);
}

/// An announcements video a Mac's own player is slow to open (on a church's Mac at start-up the
/// system kept it reading the file's tracks for minutes, and the window, `sp` and the screens
/// waited with it) holds up nothing: `announce` answers at once and `status` all along, the
/// window's thread is never busy for long, the layer stays on (showing the video's still); once
/// the limit passes the system's player is given up on and FFmpeg asked instead (an answer the
/// system gives after is let go), the operator is told once that the video hasn't started, and
/// Clear takes that back. Only a Mac's own player reads a file this way: elsewhere FFmpeg plays
/// every video, and `a_video_slow_to_open_holds_up_neither_sp_nor_the_window` covers it.
#[test]
fn an_announcements_video_slow_to_open_holds_up_neither_sp_nor_the_window() {
    let name = "an_announcements_video_slow_to_open_holds_up_neither_sp_nor_the_window";
    if !cfg!(target_os = "macos") {
        say_skipped(name, "only a Mac's own player opens an MP4");
        return;
    }
    let Some(run) = Run::new(name) else { return };
    let Some(video) = mp4_for_the_system(&run, name, "Welcome Loop.mp4") else { return };
    const LIMIT: Duration = Duration::from_secs(2);
    // Testing aids: SOFTPRESENTER_VIDEO_OPEN_SLOW holds every video back 30 s, the system's
    // player reading its file and FFmpeg alike; SOFTPRESENTER_VIDEO_WAIT makes the limit 2 s.
    let copy = run.start(&[("SOFTPRESENTER_VIDEO_OPEN_SLOW", "30000"), ("SOFTPRESENTER_VIDEO_WAIT", "2000")]);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    let usual = copy.ok(&["status"]).took;
    // Far longer than a busy computer's slowest answer, and far shorter than the hold-back.
    let held_up = (usual * 10).clamp(Duration::from_millis(2500), Duration::from_secs(3));
    let began = Instant::now();
    let announced = copy.ok(&["announce", "media", "welcome loop"]);
    assert!(
        announced.took < held_up,
        "sp announce waited {:?} for a video held back 30 s (a status: {usual:?}){}",
        announced.took,
        run.context()
    );
    // While the system's player opens it, and past the limit, the window's loop answers.
    let (mut asked, mut longest) = (0, Duration::ZERO);
    while began.elapsed() < LIMIT + Duration::from_millis(1500) {
        let status = copy.ok(&["status"]);
        assert!(!status.data["announcements"].is_null(), "the layer stays on: {}", status.data);
        asked += 1;
        longest = longest.max(status.took);
    }
    say(&format!(
        "{name}: announce answered in {:?}; status answered {asked} times, the slowest in {longest:?}",
        announced.took
    ));
    assert!(
        longest < held_up,
        "a status waited {longest:?} while the video opened (usually {usual:?}){}",
        run.context()
    );
    // The system's player was the one opening it, and was given up on at the limit.
    let log = run.log();
    assert!(
        log.contains("playing the video Welcome Loop.mp4 with the system's player"),
        "the system's player opened it{}",
        run.context()
    );
    let given_up = Instant::now();
    while !run.log().contains("FFmpeg plays Welcome Loop.mp4 instead") {
        assert!(
            given_up.elapsed() < Duration::from_secs(10),
            "the system's player was never given up on{}",
            run.context()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    // The operator is told once, naming the file.
    let mut told = not_started_notices(&copy);
    while told.is_empty() && given_up.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(100));
        told = not_started_notices(&copy);
    }
    assert_eq!(told.len(), 1, "told once that the video hasn't started: {told:?}{}", run.context());
    assert!(told[0].starts_with("Welcome Loop.mp4: "), "{told:?}");
    assert_eq!(told[0].contains("If macOS is asking"), cfg!(target_os = "macos"), "{told:?}");
    // Clear takes the notice back. The window's thread is looked at up to here: letting go of
    // the FFmpeg player held back (at Clear and at Quit) is no part of opening.
    let before_clear = run.log().len();
    copy.ok(&["clear", "announcements"]);
    let cleared = Instant::now();
    while !not_started_notices(&copy).is_empty() {
        assert!(cleared.elapsed() < Duration::from_secs(5), "Clear left the notice up{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    let quitted = copy.quit();
    quitted.assert_clean(&run);
    let log = run.log();
    let log = log.get(..before_clear).unwrap_or(&log);
    let after = log.find("playing the video Welcome Loop.mp4").map_or("", |at| &log[at..]);
    let long: Vec<&str> = stalls(after)
        .into_iter()
        .filter(|(seconds, _)| *seconds >= held_up.as_secs_f64().max(1.0))
        .map(|(_, line)| line)
        .collect();
    assert!(long.is_empty(), "the window's thread was held up while the video opened: {long:?}");
}

/// The notices that say a video hasn't started in time (`video_wait`), as `sp notices` lists
/// them.
fn not_started_notices(copy: &Copy) -> Vec<String> {
    let listed = copy.ok(&["notices"]).data;
    listed
        .as_array()
        .into_iter()
        .flatten()
        .filter(|notice| notice["kind"] == "trouble")
        .filter_map(|notice| notice["text"].as_str())
        .filter(|text| text.contains("hasn\u{2019}t started after"))
        .map(str::to_owned)
        .collect()
}

/// A notice that a video hasn't started, as it reads on this system: on a Mac it says too that
/// macOS may be asking whether SoftPresenter can open the video's folder (`video_wait`).
fn as_said_here(words: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("{words} If macOS is asking whether SoftPresenter can open this video\u{2019}s folder, choose OK.")
    } else {
        words.to_owned()
    }
}

/// Makes a file with the FFmpeg the app finds, from these arguments; `false`, said, when this
/// computer has none, or one that can't make it.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))] // Only the Mac's tests may use it.
fn made_with_ffmpeg(what: &str, file: &Path, args: &[&str]) -> bool {
    let Some(ffmpeg) = sp_video::ffmpeg_program() else {
        say_skipped(what, "FFmpeg isn't on this computer");
        return false;
    };
    let made = Command::new(ffmpeg).args(["-v", "error", "-y"]).args(args).arg(file).stdin(Stdio::null()).status();
    let made = made.is_ok_and(|status| status.success());
    if !made {
        say_skipped(what, &format!("this computer's FFmpeg can't make {}", file.display()));
    }
    made
}

/// Waits until the bin has read its videos' stills.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))] // Only the Mac's tests may use it.
fn bin_read(run: &Run) {
    let began = Instant::now();
    while !run.log().contains("read the bin's") {
        assert!(began.elapsed() < Duration::from_secs(30), "the bin never read its videos' stills{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// On a Mac without FFmpeg, a video the system's player turns out not to play (its file spoiled
/// after the bin read it) is opened once, not again each time the screens are brought up to date,
/// and a media playlist goes on from it.
#[cfg(target_os = "macos")]
#[test]
fn a_video_the_system_cannot_play_is_tried_once_where_there_is_no_ffmpeg() {
    let name = "a_video_the_system_cannot_play_is_tried_once_where_there_is_no_ffmpeg";
    let Some(run) = Run::new(name) else { return };
    let video = run.file("Spoiled.mp4");
    let gray = ["-f", "lavfi", "-i", "color=c=gray:s=640x360:r=30:d=2", "-pix_fmt", "yuv420p", "-c:v", "libx264"];
    if !made_with_ffmpeg(name, &video, &gray) {
        return;
    }
    let picture = run.file("Blue.png");
    write_png(&picture, [30, 90, 200]);
    // Testing aid: SOFTPRESENTER_HIDE_FFMPEG behaves as on a computer without FFmpeg.
    let copy = run.start(&[("SOFTPRESENTER_HIDE_FFMPEG", "1")]);
    copy.ok(&["media", "add", &video.to_string_lossy(), &picture.to_string_lossy()]);
    bin_read(&run);
    std::fs::write(&video, "not a video at all").expect("junk");
    copy.ok(&["song", "new", "Alpha", "--words", "Alpha one\n\nAlpha two"]);
    let opened = || run.log().matches("[video] opening ").count();
    let told = || copy.ok(&["notices"]).data.to_string().contains("Spoiled.mp4");
    let _ = copy.sp(&["media", "show", "spoiled"]);
    wait_until(&run, "the operator told of the video", Duration::from_secs(10), told);
    // The screens brought up to date four times over: slides, and a message.
    for change in [&["go", "Alpha", "1"][..], &["next"], &["message", "show", "--text", "Parking"], &["clear", "slide"]]
    {
        copy.ok(change);
        std::thread::sleep(Duration::from_millis(700));
    }
    assert_eq!(opened(), 1, "a video that can't be played was opened again{}", run.context());
    copy.ok(&["clear", "media"]);

    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["media-playlist", "add", "spoiled", "blue", "to", "Loop"]);
    copy.ok(&["media-playlist", "play", "Loop"]);
    copy.wait_for("the playlist to go on from it", Duration::from_secs(20), |status| status["media"] == "Blue.png");
    copy.quit().assert_clean(&run);
}

/// A video in a MOV that the system has no decoder for (it says it is ready, reports no failure, its
/// clock runs, and no picture comes): lossless video, which no Mac's own player decodes.
#[cfg(target_os = "macos")]
fn undecodable_mov(run: &Run, what: &str) -> Option<PathBuf> {
    let video = run.file("Undecodable.mov");
    let bars = ["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=4", "-pix_fmt", "yuv420p", "-c:v", "ffv1"];
    made_with_ffmpeg(what, &video, &bars).then_some(video)
}

/// On a Mac, a video in an MP4 or MOV that the system says it can't play on this computer is played
/// with FFmpeg from its start, looping and lined up in a media playlist too, and stayed black before.
/// One it can play stays with the system's player.
#[cfg(target_os = "macos")]
#[test]
fn a_video_the_system_has_no_decoder_for_is_played_with_ffmpeg() {
    let name = "a_video_the_system_has_no_decoder_for_is_played_with_ffmpeg";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = undecodable_mov(&run, name) else { return };
    let good = run.file("Good.mp4");
    let gray = ["-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=4", "-pix_fmt", "yuv420p", "-c:v", "libx264"];
    if !made_with_ffmpeg(name, &good, &gray) {
        return;
    }
    let copy = run.start(&[]);
    copy.ok(&["media", "add", &video.to_string_lossy(), &good.to_string_lossy()]);
    bin_read(&run);
    copy.ok(&["media", "show", "undecodable"]);
    wait_for_log(&run, 0, "FFmpeg plays Undecodable.mov instead", Duration::from_secs(5));
    std::thread::sleep(Duration::from_secs(3));
    copy.ok(&["clear", "media"]);
    wait_until(&run, "its pictures counted", Duration::from_secs(5), || {
        pictures_shown(&run.log(), "Undecodable.mov").is_some()
    });
    let shown = pictures_shown(&run.log(), "Undecodable.mov");
    assert!(shown > Some(30), "the screens showed {shown:?} of its pictures{}", run.context());

    copy.ok(&["media", "show", "good"]);
    wait_for_log(&run, 0, "opened Good.mp4 with the system's player", Duration::from_secs(5));
    std::thread::sleep(Duration::from_secs(1));
    copy.ok(&["clear", "media"]);
    assert!(!run.log().contains("FFmpeg plays Good.mp4"), "one the system plays went to FFmpeg{}", run.context());
    let notices = copy.ok(&["notices"]).data.to_string();
    assert!(!notices.contains("decodable") && !notices.contains("Good"), "a notice: {notices}{}", run.context());
    copy.quit().assert_clean(&run);
}

/// On a Mac, a video whose sound the system can't play (it would play silently, with nothing said) is
/// played with FFmpeg, sound and pictures both; one with a sound track it does play, or none, stays with
/// the system's player.
#[cfg(target_os = "macos")]
#[test]
fn a_video_whose_sound_the_system_cannot_play_is_played_with_ffmpeg() {
    let name = "a_video_whose_sound_the_system_cannot_play_is_played_with_ffmpeg";
    let Some(run) = Run::new(name) else { return };
    let source = ["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=4", "-f", "lavfi", "-i", "sine=d=4", "-map", "0:v"];
    let coded = ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-strict", "-2"];
    let kinds: [(&str, &[&str], bool); 6] = [
        ("Mp2.mp4", &["-map", "1:a", "-c:a", "mp2"], true),
        ("Vorbis.mov", &["-map", "1:a", "-c:a", "vorbis", "-ac", "2"], true),
        ("Second.mov", &["-map", "1:a", "-map", "1:a", "-ac", "2", "-c:a:0", "vorbis", "-c:a:1", "aac"], true),
        ("Both.mp4", &["-map", "1:a", "-map", "1:a", "-c:a:0", "mp2", "-c:a:1", "aac"], false),
        ("Aac.mp4", &["-map", "1:a", "-c:a", "aac"], false),
        ("Silent.mp4", &["-an"], false),
    ];
    for (file, sound, _) in kinds {
        if !made_with_ffmpeg(name, &run.file(file), &[&source[..], sound, &coded].concat()) {
            return;
        }
    }
    let copy = run.start(&[]);
    for (file, _, ffmpeg) in kinds {
        copy.ok(&["media", "add", &run.file(file).to_string_lossy()]);
        let _ = copy.sp(&["media", "show", file.split('.').next().expect("a name")]);
        let player = if ffmpeg {
            format!("can't play its sound on this computer: FFmpeg plays {file} instead")
        } else {
            format!("opened {file} with the system's player")
        };
        wait_for_log(&run, 0, &player, Duration::from_secs(10));
        std::thread::sleep(Duration::from_secs(1));
        copy.ok(&["clear", "media"]);
    }
    copy.quit().assert_clean(&run);
}

/// A video the system says it can play, and gives no picture of, goes to FFmpeg once it has played for
/// as long as a first picture is waited for; shown again, FFmpeg plays it at once.
#[cfg(target_os = "macos")]
#[test]
fn a_video_that_plays_on_with_no_picture_goes_to_ffmpeg_and_is_remembered() {
    let name = "a_video_that_plays_on_with_no_picture_goes_to_ffmpeg_and_is_remembered";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = undecodable_mov(&run, name) else { return };
    // Testing aids: SOFTPRESENTER_SYSTEM_SAYS_PLAYS takes the system to say it can play it, and
    // SOFTPRESENTER_VIDEO_WAIT waits 2 s for a first picture, not 10.
    let copy = run.start(&[("SOFTPRESENTER_SYSTEM_SAYS_PLAYS", "1"), ("SOFTPRESENTER_VIDEO_WAIT", "2000")]);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    bin_read(&run);
    let opened = || run.log().matches("opened Undecodable.mov with the system's player").count();
    let fallen = || run.log().matches("Undecodable.mov with FFmpeg instead").count();
    copy.ok(&["media", "show", "undecodable"]);
    wait_until(&run, "FFmpeg to take over", Duration::from_secs(10), || fallen() == 1);
    assert!(run.log().contains("it gave no picture in 2 seconds"), "why isn't said{}", run.context());
    std::thread::sleep(Duration::from_secs(3));
    copy.ok(&["clear", "media"]);
    copy.ok(&["media", "show", "undecodable"]);
    std::thread::sleep(Duration::from_secs(4));
    copy.ok(&["clear", "media"]);
    assert_eq!((opened(), fallen()), (1, 1), "it went back to the system's player{}", run.context());
    let shown = pictures_shown(&run.log(), "Undecodable.mov");
    assert!(shown > Some(60), "shown again, the screens showed {shown:?} of its pictures{}", run.context());
    copy.quit().assert_clean(&run);
}

/// An AV1 video where neither the system nor FFmpeg has a decoder for it is refused with that and what
/// to do about it, not left black.
#[test]
fn an_av1_video_on_a_computer_with_no_decoder_for_it_is_refused_with_why() {
    let name = "an_av1_video_on_a_computer_with_no_decoder_for_it_is_refused_with_why";
    let Some(run) = Run::new(name) else { return };
    let video = run.file("Downloaded.mp4");
    let bars = ["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=2", "-pix_fmt", "yuv420p", "-c:v", "libsvtav1"];
    if !made_with_ffmpeg(name, &video, &bars) {
        return;
    }
    // Testing aid: SOFTPRESENTER_NO_AV1 behaves as on a computer whose graphics chip can't decode it.
    let copy = run.start(&[("SOFTPRESENTER_NO_AV1", "1")]);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    let _ = copy.sp(&["media", "show", "downloaded"]);
    wait_until(&run, "the operator told why", Duration::from_secs(10), || {
        let notices = copy.ok(&["notices"]).data.to_string();
        notices.contains("Downloaded.mp4: this computer can\u{2019}t play AV1 video. Save it as H.264 (.mp4)")
    });
    copy.quit().assert_clean(&run);
}

/// One FFmpeg can't play either is refused once, naming it, and not tried in turns by the two: whether
/// the system says at once that it can't play it, or gives no picture though it said it could.
#[cfg(target_os = "macos")]
#[test]
fn a_video_neither_player_gives_a_picture_of_is_refused_once() {
    let name = "a_video_neither_player_gives_a_picture_of_is_refused_once";
    for says_plays in [None, Some(("SOFTPRESENTER_SYSTEM_SAYS_PLAYS", "1"))] {
        let Some(run) = Run::new(name) else { return };
        let Some(video) = undecodable_mov(&run, name) else { return };
        let mut aids = vec![("SOFTPRESENTER_VIDEO_WAIT", "2000")];
        aids.extend(says_plays);
        let copy = run.start(&aids);
        copy.ok(&["media", "add", &video.to_string_lossy()]);
        bin_read(&run);
        // Once the bin has read it, its pictures are said to be coded in a way nobody knows.
        let mut bytes = std::fs::read(&video).expect("the video");
        let coded: Vec<usize> =
            bytes.windows(4).enumerate().filter(|(_, four)| four == b"FFV1").map(|(at, _)| at).collect();
        assert!(!coded.is_empty(), "the file doesn't name its codec");
        for at in coded {
            bytes[at..at + 4].copy_from_slice(b"XXXX");
        }
        std::fs::write(&video, bytes).expect("written");
        let _ = copy.sp(&["media", "show", "undecodable"]);
        wait_until(&run, "the operator told of it", Duration::from_secs(10), || {
            copy.ok(&["notices"]).data.to_string().contains("Undecodable.mov")
        });
        std::thread::sleep(Duration::from_secs(4));
        let opened = run.log().matches("[video] opening ").count();
        assert_eq!(opened, 1, "{says_plays:?}: opened again{}", run.context());
        let turns = run.log().matches("with FFmpeg instead").count();
        assert!(turns <= 1, "{says_plays:?}: tried in turns{}", run.context());
        copy.quit().assert_clean(&run);
    }
}

/// A file whose first picture comes late (its pictures begin a second and a half into its sound), and
/// one with sound and no pictures, stay with the system's player.
#[cfg(target_os = "macos")]
#[test]
fn a_late_first_picture_or_none_in_the_file_leaves_the_systems_player_be() {
    let name = "a_late_first_picture_or_none_in_the_file_leaves_the_systems_player_be";
    let Some(run) = Run::new(name) else { return };
    let (late, sound) = (run.file("Late.mp4"), run.file("Sound.mp4"));
    let tone = ["-f", "lavfi", "-i", "sine=d=6"];
    let bars = ["-itsoffset", "1.5", "-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=4"];
    let coded = ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-c:a", "aac"];
    if !made_with_ffmpeg(name, &late, &[&tone[..], &bars, &coded].concat())
        || !made_with_ffmpeg(name, &sound, &[&tone[..], &["-c:a", "aac"]].concat())
    {
        return;
    }
    // Testing aid: SOFTPRESENTER_VIDEO_WAIT waits 3 s for a first picture, not 10.
    let copy = run.start(&[("SOFTPRESENTER_VIDEO_WAIT", "3000")]);
    copy.ok(&["media", "add", &late.to_string_lossy(), &sound.to_string_lossy()]);
    for shown in ["late", "sound"] {
        let _ = copy.sp(&["media", "show", shown]);
        std::thread::sleep(Duration::from_secs(5));
        copy.ok(&["clear", "media"]);
    }
    let log = run.log();
    assert_eq!(log.matches("with the system's player").count(), 2, "both opened by it{}", run.context());
    assert!(!log.contains("with FFmpeg instead") && !log.contains("FFmpeg plays"), "FFmpeg{}", run.context());
    copy.quit().assert_clean(&run);
}

/// A video this computer steadily falls behind on is named to the operator once while the app runs,
/// however often it is shown; one that keeps up never is.
#[test]
fn a_video_the_computer_falls_behind_on_is_said_once() {
    let name = "a_video_the_computer_falls_behind_on_is_said_once";
    for (shown, told) in [("9", 1), ("30", 0)] {
        let Some(run) = Run::new(name) else { return };
        let Some(video) = video_for_ffmpeg(&run, name) else { return };
        // Testing aid: SOFTPRESENTER_VIDEO_BEHIND takes the screens to show that many a second.
        let copy = run.start(&[("SOFTPRESENTER_VIDEO_BEHIND", shown)]);
        copy.ok(&["media", "add", &video.to_string_lossy()]);
        for _ in 0..2 {
            copy.ok(&["media", "show", "grey"]);
            std::thread::sleep(Duration::from_secs(25));
            copy.ok(&["clear", "media"]);
        }
        let notices = copy.ok(&["notices"]).data.to_string();
        // (The test's video is small, and FFV1.)
        let words = "keep up with this video, so it stutters on the screens. Save it as H.264 (.mp4) and add it again.";
        assert_eq!(notices.matches(words).count(), told, "{notices}{}", run.context());
        assert_eq!(notices.matches("keep up with").count(), told, "{notices}{}", run.context());
        assert_eq!(run.log().matches("9.0 pictures shown a second, 30.0 expected").count(), told, "{}", run.context());
        assert!(!run.log().contains("no picture of"), "it gave pictures{}", run.context());
        // Its tile says so too, at the next start as well, until it is shown and keeps up.
        let marked = |copy: &Copy| copy.ok(&["media"]).text.contains("(May stutter)");
        assert_eq!(marked(&copy), told == 1, "{}{}", copy.ok(&["media"]).text, run.context());
        copy.quit().assert_clean(&run);
        if told == 1 {
            let copy = run.start(&[("SOFTPRESENTER_VIDEO_BEHIND", "30")]);
            wait_until(&run, "the mark kept", Duration::from_secs(20), || marked(&copy));
            copy.ok(&["media", "show", "grey"]);
            wait_until(&run, "the mark taken off", Duration::from_secs(40), || !marked(&copy));
            copy.ok(&["clear", "media"]);
            copy.quit().assert_clean(&run);
        }
    }
}

/// The notices' texts, newest first.
fn notices_said(copy: &Copy) -> Vec<String> {
    let reply = copy.ok(&["notices"]);
    let all = reply.data.as_array().cloned().unwrap_or_default();
    all.iter().filter_map(|notice| notice["text"].as_str().map(str::to_owned)).collect()
}

/// A small H.264 video that plays anywhere.
fn small_video(run: &Run, what: &str, file: &str) -> Option<PathBuf> {
    let video = run.file(file);
    let bars = ["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=4", "-pix_fmt", "yuv420p", "-c:v", "libx264"];
    made_with_ffmpeg(what, &video, &bars).then_some(video)
}

/// A video that can't be played on this computer is told of as it is added, by name and with why,
/// before anyone shows it. It stays in the bin, marked, its file is left alone, and it is never put on
/// the screens. It isn't told of again at the next start. A good one is never told of.
#[test]
fn a_video_that_cant_play_is_told_of_as_it_is_added_and_stays_marked() {
    let name = "a_video_that_cant_play_is_told_of_as_it_is_added_and_stays_marked";
    let Some(run) = Run::new(name) else { return };
    let Some(good) = small_video(&run, name, "Good.mp4") else { return };
    let bad = run.file("Welcome loop.mp4");
    std::fs::write(&bad, vec![7u8; 300_000]).expect("a file that is no video");
    let copy = run.start(&[]);
    copy.ok(&["media", "add", &good.to_string_lossy(), &bad.to_string_lossy()]);
    let told = |copy: &Copy| notices_said(copy).iter().filter(|text| text.contains("Welcome loop.mp4")).count();
    wait_until(&run, "the notice", Duration::from_secs(15), || told(&copy) == 1);
    let bin = copy.ok(&["media"]);
    assert!(bin.text.contains("Welcome loop.mp4 (Can't play here)"), "marked: {}{}", bin.text, run.context());
    copy.refused(&["media", "show", "welcome"], "it can't be played");
    assert!(copy.status()["media"].is_null(), "nothing on the media layer{}", run.context());
    assert!(bad.is_file(), "its file is left alone");
    assert_eq!(told(&copy), 1, "{:?}{}", notices_said(&copy), run.context());
    assert!(!notices_said(&copy).iter().any(|text| text.contains("Good.mp4")), "{:?}", notices_said(&copy));
    copy.quit().assert_clean(&run);

    let before = run.log().len();
    let copy = run.start(&[]);
    wait_until(&run, "it checked again", Duration::from_secs(20), || {
        run.log()[before..].contains("can't be played here")
    });
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(told(&copy), 0, "told of again: {:?}{}", notices_said(&copy), run.context());
    assert!(copy.ok(&["media"]).text.contains("Welcome loop.mp4 (Can't play here)"), "still marked{}", run.context());
    copy.quit().assert_clean(&run);
}

/// A picture added by hand that can't be read leaves the bin and is told of, as before there was a check
/// of videos: that check says nothing of pictures.
#[test]
fn a_picture_that_cant_be_read_is_told_of_and_leaves_the_bin() {
    let Some(run) = Run::new("a_picture_that_cant_be_read_is_told_of_and_leaves_the_bin") else { return };
    let broken = run.file("Broken.png");
    std::fs::write(&broken, [&b"\x89PNG\r\n\x1a\n"[..], &[7u8; 4096]].concat()).expect("a broken picture");
    let copy = run.start(&[]);
    let said = copy.sp(&["media", "add", &broken.to_string_lossy()]).text;
    wait_until(&run, "it to be told", Duration::from_secs(15), || {
        !copy.ok(&["media"]).text.contains("Broken.png")
            && (said.contains("Broken.png") && !said.contains("Added")
                || notices_said(&copy).iter().any(|text| text.contains("Broken.png")))
    });
    copy.quit().assert_clean(&run);
}

/// A video added while it is still being copied (its first half there) isn't told of as one that
/// can't play, and shows its picture and plays once all of it has come.
#[test]
fn a_video_still_being_copied_is_not_told_of_and_plays_once_it_is_whole() {
    let name = "a_video_still_being_copied_is_not_told_of_and_plays_once_it_is_whole";
    let Some(run) = Run::new(name) else { return };
    let Some(whole) = small_video(&run, name, "Whole.mp4") else { return };
    let bytes = std::fs::read(&whole).expect("the video");
    let copied = run.file("Copied.mp4");
    std::fs::write(&copied, &bytes[..bytes.len() / 2]).expect("half of it");
    let copy = run.start(&[]);
    copy.ok(&["media", "add", &copied.to_string_lossy()]);
    std::thread::sleep(Duration::from_secs(2));
    std::fs::write(&copied, &bytes).expect("all of it");
    wait_for_log(&run, 0, "Copied.mp4 plays", Duration::from_secs(15));
    assert!(!notices_said(&copy).iter().any(|text| text.contains("Copied")), "{:?}", notices_said(&copy));
    wait_until(&run, "it to be shown", Duration::from_secs(10), || {
        let _ = copy.sp(&["media", "show", "copied"]);
        copy.status()["media"] == "Copied.mp4"
    });
    copy.ok(&["clear", "media"]);
    copy.quit().assert_clean(&run);
}

/// A video this computer decodes too slowly has that on its tile, and no notice; it is measured only
/// while nothing is on the screens. It can still be shown.
#[test]
fn a_video_too_slow_for_this_computer_is_marked_once_the_screens_are_free() {
    let name = "a_video_too_slow_for_this_computer_is_marked_once_the_screens_are_free";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = small_video(&run, name, "Heavy.mp4") else { return };
    // Testing aid: SOFTPRESENTER_DECODE_SPEED says how fast a file decodes.
    let copy = run.start(&[("SOFTPRESENTER_DECODE_SPEED", "Heavy.mp4=0.7")]);
    copy.ok(&["song", "new", "Alpha", "--words", "Alpha one\n\nAlpha two"]);
    copy.ok(&["go", "Alpha", "1"]);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    wait_for_log(&run, 0, "Heavy.mp4 plays", Duration::from_secs(15));
    std::thread::sleep(Duration::from_secs(2));
    assert!(!run.log().contains("Heavy.mp4 decodes"), "measured with a slide on the screens{}", run.context());
    copy.ok(&["clear", "slide"]);
    wait_for_log(&run, 0, "Heavy.mp4 decodes", Duration::from_secs(10));
    // Half a minute goes by before it is measured the second time, to be sure of it.
    wait_until(&run, "the mark", Duration::from_secs(50), || {
        copy.ok(&["media"]).text.contains("Heavy.mp4 (May stutter)")
    });
    assert!(!notices_said(&copy).iter().any(|text| text.contains("Heavy.mp4")), "{:?}", notices_said(&copy));
    copy.ok(&["media", "show", "heavy"]);
    copy.wait_for("it on screen", Duration::from_secs(10), |status| status["media"] == "Heavy.mp4");
    copy.ok(&["clear", "media"]);
    copy.quit().assert_clean(&run);
}

/// A video that can't be played, put in a folder a media playlist follows, comes into the bin marked
/// and is told of: it used to be left out with a line in the log alone.
#[test]
fn a_video_that_cant_play_in_a_followed_folder_is_told_of() {
    let name = "a_video_that_cant_play_in_a_followed_folder_is_told_of";
    let Some(run) = Run::new(name) else { return };
    let folder = run.file("Loops");
    std::fs::create_dir_all(&folder).expect("the folder");
    write_png(&folder.join("Blue.png"), [30, 90, 200]);
    let copy = run.start(&[]);
    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["media-playlist", "follow", "Loop", &folder.to_string_lossy()]);
    std::fs::write(folder.join("Broken.mp4"), vec![7u8; 300_000]).expect("a file that is no video");
    wait_until(&run, "the notice", Duration::from_secs(40), || {
        notices_said(&copy).iter().any(|text| text.contains("Broken.mp4: it can't be played"))
    });
    copy.quit().assert_clean(&run);
}

/// A library of 500 videos, twenty of which can't be played, opens as fast as ever and says so once,
/// with how many.
#[test]
fn a_library_of_500_videos_is_checked_quietly_and_told_of_in_one_notice() {
    let name = "a_library_of_500_videos_is_checked_quietly_and_told_of_in_one_notice";
    let Some(run) = Run::new(name) else { return };
    let Some(good) = small_video(&run, name, "Good.mp4") else { return };
    std::fs::create_dir_all(&run.data).expect("the copy's data folder");
    let entries: Vec<Value> = (0..500)
        .map(|n| {
            let path = run.file(&format!("Video {n}.mp4"));
            if n % 25 == 0 {
                std::fs::write(&path, vec![7u8; 10_000]).expect("a file that is no video");
            } else {
                std::fs::copy(&good, &path).expect("a video");
            }
            serde_json::json!({ "path": path })
        })
        .collect();
    let list = serde_json::json!({ "entries": entries, "playlists": [] });
    std::fs::write(run.data.join("media.json"), list.to_string()).expect("the media bin's file");
    let began = Instant::now();
    let copy = run.start(&[]);
    println!("{name}: the copy answered {:?} after its start", began.elapsed());
    let mut slowest = Duration::ZERO;
    wait_until(&run, "the notice", Duration::from_secs(400), || {
        let asked = Instant::now();
        let said = notices_said(&copy);
        slowest = slowest.max(asked.elapsed());
        said.iter().any(|text| text.starts_with("20 videos can't be played on this computer."))
    });
    println!("{name}: told {:?} after the start; the slowest answer meanwhile took {slowest:?}", began.elapsed());
    let about: Vec<String> = notices_said(&copy).into_iter().filter(|text| text.contains("video")).collect();
    assert_eq!(about.len(), 1, "one notice for them all: {about:?}{}", run.context());
    copy.quit().assert_clean(&run);
}

/// Next takes no longer while a 4K video just added is checked, and quitting in the middle of a
/// check is clean and leaves no FFmpeg behind.
#[test]
fn a_4k_video_being_checked_holds_up_neither_next_nor_quitting() {
    let name = "a_4k_video_being_checked_holds_up_neither_next_nor_quitting";
    let Some(run) = Run::new(name) else { return };
    let video = run.file("Four K.mkv");
    let noise = ["-f", "lavfi", "-i", "testsrc2=s=3840x2160:r=60:d=12", "-vf", "noise=alls=30:allf=t"];
    let coded = ["-pix_fmt", "yuv420p", "-c:v", "libx264", "-preset", "ultrafast", "-b:v", "60M"];
    if !made_with_ffmpeg(name, &video, &[&noise[..], &coded].concat()) {
        return;
    }
    let copy = run.start(&[]);
    let words: Vec<String> = (1..=60).map(|n| format!("Slide {n}")).collect();
    copy.ok(&["song", "new", "Alpha", "--words", &words.join("\n\n")]);
    copy.ok(&["go", "Alpha", "1"]);
    let next = |times: usize| -> Vec<Duration> {
        (0..times)
            .map(|_| {
                let asked = Instant::now();
                copy.ok(&["next"]);
                asked.elapsed()
            })
            .collect()
    };
    let _ = next(5);
    let before = next(20);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    let during = next(20);
    let (calm, checked) = (median(&before), median(&during));
    println!("{name}: Next took {calm:?} before (median of 20), {checked:?} as the file was checked; {during:?}");
    assert!(checked < calm * 2 + Duration::from_millis(30), "Next took {checked:?}, {calm:?} before{}", run.context());
    // The screens free, it is measured: the app is quit in the middle of that.
    copy.ok(&["clear", "slide"]);
    std::thread::sleep(Duration::from_millis(700));
    let asked = Instant::now();
    copy.quit().assert_clean(&run);
    println!("{name}: it quit in {:?}", asked.elapsed());
    #[cfg(unix)]
    {
        let left = Command::new("/usr/bin/pgrep").args(["-f", &video.to_string_lossy()]).output().expect("pgrep");
        assert!(left.stdout.is_empty(), "an FFmpeg was left: {}", String::from_utf8_lossy(&left.stdout));
    }
}

/// How many of a video's pictures the screens showed, as the log's last line of its pace says.
fn pictures_shown(log: &str, file: &str) -> Option<u64> {
    let line = log.lines().rev().find(|line| line.contains(&format!("{file} at ")) && line.contains(" shown, "))?;
    line.split_once(" shown, ")?.0.rsplit([' ', ',']).next()?.parse().ok()
}

/// A video that never gives a picture (nor says it can't play) doesn't leave the screens on what
/// they showed: once the wait for its first picture is over they go on without it, the operator
/// is told once, naming the file, the log says why, `sp` is answered all along, and the screens
/// go on to whatever is shown next.
#[test]
fn a_video_that_never_gives_a_picture_leaves_the_screens_free_after_the_limit() {
    let name = "a_video_that_never_gives_a_picture_leaves_the_screens_free_after_the_limit";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = video_for_ffmpeg(&run, name) else { return };
    let picture = run.file("Blue.png");
    write_png(&picture, [30, 90, 200]);
    const LIMIT: Duration = Duration::from_secs(2);
    let on_screen = run.file("on-screen.png");
    // Testing aids: SOFTPRESENTER_VIDEO_OPEN_SLOW holds FFmpeg back ten minutes, so no picture
    // ever comes; SOFTPRESENTER_VIDEO_WAIT makes the screens wait 2 s for it, not 10 s; and the
    // picture of the first screen is taken 9 s after the screens first drew, past the limit.
    let copy = run.start(&[
        ("SOFTPRESENTER_VIDEO_OPEN_SLOW", "600000"),
        ("SOFTPRESENTER_VIDEO_WAIT", "2000"),
        ("SOFTPRESENTER_CAPTURE_OUTPUT", &on_screen.to_string_lossy()),
        ("SOFTPRESENTER_CAPTURE_OUTPUT_AFTER", "9"),
    ]);
    copy.ok(&["media", "add", &picture.to_string_lossy(), &video.to_string_lossy()]);
    copy.ok(&["media", "show", "blue"]);
    let began = Instant::now();
    copy.ok(&["media", "show", "grey"]);
    // Within the limit nothing is said.
    let early = not_started_notices(&copy);
    if began.elapsed() < LIMIT {
        assert!(early.is_empty(), "a notice came before the limit: {early:?}{}", run.context());
    }
    // At the limit the operator is told, naming the file.
    let told = loop {
        let told = not_started_notices(&copy);
        if !told.is_empty() {
            break told;
        }
        assert!(began.elapsed() < Duration::from_secs(30), "nothing was said at the limit{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    };
    let taken_too_soon = on_screen.exists();
    assert!(began.elapsed() >= LIMIT, "told {:?} after the video was asked for, before the limit", began.elapsed());
    assert_eq!(
        told,
        [as_said_here(
            "Grey.mkv: this video hasn\u{2019}t started after 2 seconds, so the screens went on without it. It will \
             show as soon as it starts."
        )],
        "{}",
        run.context()
    );
    assert!(run.log().contains("no picture of Grey.mkv came in"), "the log says why{}", run.context());
    assert_eq!(copy.status()["media"], "Grey.mkv", "the video is still the one chosen");
    // The screens went on: not the blue picture any more (the video's still, or nothing).
    let taken = Instant::now();
    while !on_screen.exists() && taken.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(100));
    }
    if on_screen.exists() && !taken_too_soon {
        // Read once written in full.
        std::thread::sleep(Duration::from_millis(300));
        let shown = image::open(&on_screen).expect("the picture of the screen").to_rgb8();
        let [r, g, b] = shown.get_pixel(shown.width() / 2, shown.height() / 2).0;
        assert!(
            !(b > 150 && r < 80 && g < 140),
            "past the limit the screen's middle was still the blue picture ({r},{g},{b}){}",
            run.context()
        );
    } else {
        say_skipped(
            &format!("{name}: what the screens show past the limit"),
            "this computer was too slow for the screen's picture to be taken at the right moment",
        );
    }
    // Said once, however long it stays on screen.
    std::thread::sleep(Duration::from_millis(600));
    assert_eq!(not_started_notices(&copy).len(), 1, "{}", run.context());
    // The screens go on to the next thing at once; the video that never opened is let go, and
    // the notice with it ("It will show as soon as it starts" is no longer true).
    let next = copy.ok(&["media", "show", "blue"]);
    assert!(next.took < Duration::from_secs(5), "showing a picture took {:?}", next.took);
    assert_eq!(copy.status()["media"], "Blue.png");
    assert!(not_started_notices(&copy).is_empty(), "the notice outlived the video{}", run.context());
    // Shown again and never starting, then everything cleared: told again, and taken back again.
    let again = Instant::now();
    copy.ok(&["media", "show", "grey"]);
    while not_started_notices(&copy).is_empty() {
        assert!(again.elapsed() < Duration::from_secs(30), "nothing was said the second time{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    copy.ok(&["clear", "all"]);
    assert!(not_started_notices(&copy).is_empty(), "the notice outlived Clear All{}", run.context());
    let quitted = copy.quit();
    quitted.assert_clean(&run);
}

/// A video whose first picture comes after the limit (FFmpeg slow to open, as on a PC whose
/// virus scanner reads it first) still plays: the screens go on without it at the limit and the
/// operator is told, then its pictures go on the screens as they come and the notice is taken
/// back.
#[test]
fn a_video_whose_first_picture_comes_after_the_limit_still_plays_and_the_notice_goes() {
    let name = "a_video_whose_first_picture_comes_after_the_limit_still_plays_and_the_notice_goes";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = video_for_ffmpeg(&run, name) else { return };
    let picture = run.file("Blue.png");
    write_png(&picture, [30, 90, 200]);
    // Testing aids: FFmpeg held back 5 s, the screens' wait 1 s.
    let copy = run.start(&[("SOFTPRESENTER_VIDEO_OPEN_SLOW", "5000"), ("SOFTPRESENTER_VIDEO_WAIT", "1000")]);
    copy.ok(&["media", "add", &picture.to_string_lossy(), &video.to_string_lossy()]);
    copy.ok(&["media", "show", "blue"]);
    let began = Instant::now();
    copy.ok(&["media", "show", "grey"]);
    copy.ok(&["video", "loop", "on"]);
    // Between the limit and the first picture, the operator is told.
    let mut told = Vec::new();
    while !run.log().contains("the first picture of Grey.mkv came") {
        assert!(began.elapsed() < Duration::from_secs(40), "the video never gave a picture{}", run.context());
        let now = not_started_notices(&copy);
        if !now.is_empty() {
            told = now;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    assert_eq!(
        told,
        [as_said_here(
            "Grey.mkv: this video hasn\u{2019}t started after 1 second, so the screens went on without it. It will \
             show as soon as it starts."
        )],
        "the notice while it opened{}",
        run.context()
    );
    // Its picture came: the log says it came late, and the notice is taken back.
    let came = Instant::now();
    loop {
        let log = run.log();
        let (gave_up, late) = (
            log.find("no picture of Grey.mkv came in"),
            log.find("after the screens stopped waiting: it goes on screen as it comes"),
        );
        if let Some(late) = late {
            assert!(
                gave_up.is_some_and(|gave_up| gave_up < late),
                "the log says the wait ended first{}",
                run.context()
            );
            break;
        }
        assert!(came.elapsed() < Duration::from_secs(10), "the late picture wasn't noticed{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    let withdrawn = Instant::now();
    while !not_started_notices(&copy).is_empty() {
        assert!(withdrawn.elapsed() < Duration::from_secs(5), "the notice stayed{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    assert!(began.elapsed() >= Duration::from_secs(5), "the video opened sooner than the testing aid makes it");
    assert_eq!(copy.status()["media"], "Grey.mkv");
    // The screens took its pictures: the log's count of them as it stops.
    std::thread::sleep(Duration::from_millis(1500));
    copy.ok(&["clear", "media"]);
    let stopped = Instant::now();
    let shown = loop {
        if let Some(shown) = pictures_shown(&run.log(), "Grey.mkv") {
            break shown;
        }
        assert!(stopped.elapsed() < Duration::from_secs(10), "the log never counted its pictures{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(shown > 0, "the screens showed none of the late video's pictures{}", run.context());
    let quitted = copy.quit();
    quitted.assert_clean(&run);
}

/// A new file in a followed folder that never gives a picture (FFmpeg held back for it alone)
/// never leaves the screens on a still picture: the video playing, which now plays to its end
/// as the playlist has two files, goes round again once the wait for the new one is over; the
/// operator is told once, naming the new file; and a Clear takes the notice back, as the new
/// file will no longer take over.
#[test]
fn a_followed_folders_new_file_that_never_starts_leaves_the_video_playing_going_round() {
    let name = "a_followed_folders_new_file_that_never_starts_leaves_the_video_playing_going_round";
    let Some(run) = Run::new(name) else { return };
    let Some(made) = video_for_ffmpeg(&run, name) else { return };
    let folder = run.file("Announcements");
    std::fs::create_dir_all(&folder).expect("the followed folder");
    std::fs::copy(&made, folder.join("A.mkv")).expect("the first video");
    // Testing aids: FFmpeg held back ten minutes for a file whose name says Stuck, and the
    // most a video's first picture is waited for 1 s, not 10.
    let copy = run.start(&[("SOFTPRESENTER_VIDEO_OPEN_SLOW", "600000@Stuck"), ("SOFTPRESENTER_VIDEO_WAIT", "1000")]);
    copy.ok(&["media-playlist", "new", "Announce"]);
    copy.ok(&["media-playlist", "follow", "Announce", &folder.to_string_lossy()]);
    // Played once the folder's video has joined the playlist.
    let began = Instant::now();
    while !copy.sp(&["media-playlist", "play", "Announce"]).ok {
        assert!(began.elapsed() < Duration::from_secs(30), "A.mkv never joined the playlist{}", run.context());
        std::thread::sleep(Duration::from_millis(200));
    }
    while !run.log().contains("the first picture of A.mkv came") {
        assert!(began.elapsed() < Duration::from_secs(40), "A.mkv never played{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    // A new file comes into the folder: it is lined up to follow, and never gives a picture.
    std::fs::copy(&made, folder.join("B Stuck.mkv")).expect("the new video");
    let came = Instant::now();
    let told = loop {
        let notices = copy.ok(&["notices"]).data;
        let told: Vec<String> = notices
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|notice| notice["text"].as_str())
            .filter(|text| text.contains("hasn\u{2019}t started after"))
            .map(str::to_owned)
            .collect();
        if !told.is_empty() {
            break told;
        }
        assert!(came.elapsed() < Duration::from_secs(40), "nothing was said of the new file{}", run.context());
        std::thread::sleep(Duration::from_millis(200));
    };
    assert_eq!(
        told,
        ["B Stuck.mkv: this video hasn\u{2019}t started after 1 second, so A.mkv goes on playing. It will take over \
          once it starts."],
        "{}",
        run.context()
    );
    // The video playing goes round again, pass after pass, rather than staying on its last
    // picture.
    let going = Instant::now();
    while !run.log().contains("A.mkv started again from its start, as B Stuck.mkv, lined up to follow it, still hasn't given a picture (2 times") {
        assert!(going.elapsed() < Duration::from_secs(15), "A.mkv didn't go round again{}", run.context());
        std::thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(copy.status()["media"], "A.mkv", "the new file never took over");
    assert_eq!(not_started_notices(&copy).len(), 1, "said once{}", run.context());
    // The media layer is cleared: the new file won't take over now, so the notice goes.
    copy.ok(&["media-playlist", "stop"]);
    copy.ok(&["clear", "media"]);
    let cleared = Instant::now();
    while !not_started_notices(&copy).is_empty() {
        assert!(cleared.elapsed() < Duration::from_secs(5), "the notice outlived what it said{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    let quitted = copy.quit();
    quitted.assert_clean(&run);
}

/// The same with MP4s a Mac's own player plays: the video playing, which the system's player
/// plays, goes round again too while the new file's reading is held up, rather than staying on
/// its last picture (it learns it has reached its end only when ticked, which a file lined up
/// that wasn't ready used to stop).
#[test]
fn a_followed_folders_new_mp4_held_up_leaves_the_mp4_playing_going_round() {
    let name = "a_followed_folders_new_mp4_held_up_leaves_the_mp4_playing_going_round";
    if !cfg!(target_os = "macos") {
        say_skipped(name, "only a Mac's own player opens an MP4");
        return;
    }
    let Some(run) = Run::new(name) else { return };
    let Some(made) = mp4_for_the_system(&run, name, "Made.mp4") else { return };
    let folder = run.file("Announcements");
    std::fs::create_dir_all(&folder).expect("the followed folder");
    std::fs::copy(&made, folder.join("A.mp4")).expect("the first video");
    // Testing aids: every video whose name says Stuck held back ten minutes (the system's
    // player reading it, and FFmpeg after), and the most a first picture is waited for 1 s.
    let copy = run.start(&[("SOFTPRESENTER_VIDEO_OPEN_SLOW", "600000@Stuck"), ("SOFTPRESENTER_VIDEO_WAIT", "1000")]);
    copy.ok(&["media-playlist", "new", "Announce"]);
    copy.ok(&["media-playlist", "follow", "Announce", &folder.to_string_lossy()]);
    let began = Instant::now();
    while !copy.sp(&["media-playlist", "play", "Announce"]).ok {
        assert!(began.elapsed() < Duration::from_secs(30), "A.mp4 never joined the playlist{}", run.context());
        std::thread::sleep(Duration::from_millis(200));
    }
    while !run.log().contains("opened A.mp4 with the system's player in ") {
        assert!(began.elapsed() < Duration::from_secs(40), "A.mp4 never opened{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    std::fs::copy(&made, folder.join("B Stuck.mp4")).expect("the new video");
    // The video playing goes round again, pass after pass.
    let going = Instant::now();
    while !run.log().contains(
        "A.mp4 started again from its start, as B Stuck.mp4, lined up to follow it, still hasn't given a picture (2 times",
    ) {
        assert!(going.elapsed() < Duration::from_secs(30), "A.mp4 didn't go round again{}", run.context());
        std::thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(copy.status()["media"], "A.mp4", "the new file never took over");
    copy.ok(&["media-playlist", "stop"]);
    copy.ok(&["clear", "media"]);
    let quitted = copy.quit();
    quitted.assert_clean(&run);
}

/// A camera or a capture card of this computer, from end to end, with a made-up device (a
/// moving pattern, thirty times a second): its tile, set in the bin's file, is shown on the
/// Media layer; its pictures reach the screen's window, and the log says how long they take
/// from being taken; taken out, it can't be shown and says why; plugged in again, it shows by
/// itself. An opening failure leaves it selected and its notice goes away when it works again.
/// No real camera is listed or opened: a test copy opens none.
#[test]
fn a_capture_device_shows_is_timed_goes_missing_and_comes_back() {
    let Some(run) = Run::new("a_capture_device_shows_is_timed_goes_missing_and_comes_back") else { return };
    std::fs::create_dir_all(&run.data).expect("the copy's data folder");
    let screens = r#"{"format":"softpresenter-screens","version":1,"screens":[
        {"id":"6f0e1c52-8d1e-4d39-9f38-1a2b3c4d5e01","name":"Room","output":"window"}]}"#;
    std::fs::write(run.data.join("screens.json"), screens).expect("the screens' file");
    let source = sp_model::capture_source("usb", "Pretend Capture", "pretend:Pretend Capture");
    let saved = serde_json::json!({
        "entries": [],
        "ndi": [{"id": sp_model::Uuid::new_v4(), "position": 0, "source": source}]
    });
    std::fs::write(run.data.join("media.json"), saved.to_string()).expect("the bin's file");
    let copy = run.start(&[("SOFTPRESENTER_PRETEND_CAPTURE", "Pretend Capture")]);
    assert_eq!(copy.ok(&["media"]).data, serde_json::json!(["Pretend Capture"]));
    copy.ok(&["media", "show", "Pretend Capture"]);
    assert_eq!(copy.status()["media_ndi_source"], "Pretend Capture", "its device's name, not how it is kept");
    let from = wait_for_log(&run, 0, "receiving Pretend Capture", Duration::from_secs(15));
    wait_for_log(&run, 0, "Pretend Capture” on the screens as NV12 (BT.709, limited range)", Duration::from_secs(15));
    // The delay, from a picture being taken to the screen's window having it: said every ten
    // seconds while it shows, with the way in (to the program, and made ready) beside it.
    let at = wait_for_log(&run, from, "taken to on the screens", Duration::from_secs(40));
    let log = run.log();
    let line = log[at..].lines().next().expect("the line");
    let pictures: u32 =
        line.rsplit(", ").next().and_then(|said| said.strip_suffix(" pictures")?.parse().ok()).expect(line);
    assert!(pictures >= 1, "{line}");
    let ready = wait_for_log(&run, from, "made ready in", Duration::from_secs(15));
    say(&format!("a made-up capture device, to the screen: {line}"));
    say(&format!("its way in: {}", run.log()[ready..].lines().next().unwrap_or_default()));
    wait_for_log(&run, from, "1280 \u{d7} 720 YUY2", Duration::from_secs(1));

    // Taken out: its picture stops, the operator is told, and it can't be shown meanwhile.
    let says = run.data.join("pretend-capture");
    std::fs::create_dir_all(&says).expect("the made-up device's folder");
    std::fs::write(says.join("Pretend Capture.unplugged"), "").expect("unplugged");
    let told = Instant::now();
    while !copy.ok(&["notices"]).data.to_string().contains("Pretend Capture\u{201d} stopped giving a picture") {
        assert!(told.elapsed() < Duration::from_secs(20), "no notice that it stopped{}", run.context());
        std::thread::sleep(Duration::from_millis(200));
    }
    copy.ok(&["clear", "media"]);
    let refused = Instant::now();
    loop {
        let reply = run.sp(&["media", "show", "Pretend Capture"]);
        if !reply.ok && reply.text.contains("Not connected to this computer") {
            break;
        }
        assert!(refused.elapsed() < Duration::from_secs(20), "shown though taken out: {}{}", reply.text, run.context());
        copy.ok(&["clear", "media"]);
        std::thread::sleep(Duration::from_millis(200));
    }
    // Plugged in again: it is found by itself, and shows. The log is read from the plugging in,
    // after its "no longer receiving": the last few hundred bytes were too few on a computer that
    // draws slowly, where a long line of the screens' timing came after "receiving".
    let plugged = run.log().len();
    std::fs::remove_file(says.join("Pretend Capture.unplugged")).expect("plugged in again");
    let back = Instant::now();
    while !run.sp(&["media", "show", "Pretend Capture"]).ok {
        assert!(back.elapsed() < Duration::from_secs(20), "never back{}", run.context());
        std::thread::sleep(Duration::from_millis(200));
    }
    wait_for_log(&run, plugged, "receiving Pretend Capture", Duration::from_secs(15));
    copy.ok(&["clear", "media"]);
    let in_use = says.join("Pretend Capture.in-use");
    std::fs::write(&in_use, "").expect("another app holds the camera");
    let retrying = "It stays on the screens and SoftPresenter keeps trying.";
    copy.refused(&["media", "show", "Pretend Capture"], retrying);
    assert_eq!(copy.status()["media"], "Pretend Capture", "the failed camera stays selected");
    let wait_for_failure_notice = |present| {
        let began = Instant::now();
        while copy.ok(&["notices"]).data.to_string().contains(retrying) != present {
            assert!(
                began.elapsed() < Duration::from_secs(15),
                "expected failure notice present: {present}{}",
                run.context()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    wait_for_failure_notice(true);
    std::fs::remove_file(in_use).expect("the other app released the camera");
    wait_for_failure_notice(false);
    copy.ok(&["clear", "media"]);
    let quitted = copy.quit();
    quitted.assert_clean(&run);
}

#[test]
fn media_show_selects_a_camera_with_the_audience_off() {
    let Some(run) = Run::new("media_show_selects_a_camera_with_the_audience_off") else { return };
    let devices = run.data.join("pretend-capture");
    std::fs::create_dir_all(&devices).expect("the made-up device's folder");
    std::fs::write(devices.join("Quiet Camera.no-signal"), "").expect("the camera sends no pictures");
    let source = sp_model::capture_source("usb", "Quiet Camera", "pretend:Quiet Camera");
    let saved = serde_json::json!({
        "entries": [],
        "ndi": [{"id": sp_model::Uuid::new_v4(), "position": 0, "source": source}]
    });
    std::fs::write(run.data.join("media.json"), saved.to_string()).expect("the bin's file");

    let copy = run.start(&[("SOFTPRESENTER_PRETEND_CAPTURE", "Quiet Camera")]);
    copy.ok(&["audience", "off"]);
    let reply = copy.ok(&["media", "show", "Quiet Camera"]);
    assert_eq!(reply.text, "Showing Quiet Camera.", "the command does not wait for a picture");
    assert_eq!(copy.status()["media"], "Quiet Camera", "the camera was selected on the Media layer");
    copy.quit().assert_clean(&run);
}

#[test]
fn ndi_media_status_clear_and_playlist_picture_time() {
    let Some(run) = Run::new("ndi_media_status_clear_and_playlist_picture_time") else { return };
    std::fs::create_dir_all(&run.data).expect("the copy's data folder");
    let first = sp_model::Uuid::new_v4();
    let second = sp_model::Uuid::new_v4();
    let saved = serde_json::json!({
        "entries": [],
        "ndi": [
            {"id": first, "position": 0, "source": "PC (Lectern)"},
            {"id": second, "position": 1, "source": "PC (Wide)"}
        ]
    });
    std::fs::write(run.data.join("media.json"), saved.to_string()).expect("the bin's file");
    let copy = run.start(&[("SOFTPRESENTER_NDI_FOUND", "PC (Lectern)|PC (Wide)")]);
    assert_eq!(copy.ok(&["media"]).data, serde_json::json!(["Lectern", "Wide"]));
    copy.ok(&["media", "show", "Lectern"]);
    assert_eq!(copy.status()["media_ndi_source"], "PC (Lectern)");
    copy.ok(&["clear", "media"]);
    assert!(copy.status()["media_ndi_source"].is_null());

    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["media-playlist", "add", "Lectern", "Wide", "to", "Loop"]);
    copy.ok(&["media-playlist", "seconds", "Loop", "5"]);
    copy.ok(&["media-playlist", "item-seconds", "Wide", "in", "Loop", "3"]);
    let began = Instant::now();
    copy.ok(&["media-playlist", "play", "Loop"]);
    assert_eq!(copy.status()["media"], "Lectern");
    copy.wait_for("the next NDI item", Duration::from_secs(15), |status| status["media"] == "Wide");
    assert!(began.elapsed() >= Duration::from_secs(5));
    // The loop comes back to the first source after Wide has had its own time.
    copy.wait_for("the loop to return to its first NDI item", Duration::from_secs(15), |status| {
        status["media"] == "Lectern"
    });
    copy.ok(&["clear", "media"]);
    assert!(copy.status()["media"].is_null());
    let quitted = copy.quit();
    quitted.assert_clean(&run);
}

/// A media playlist going round never waits for ever on a video of it that never starts (FFmpeg
/// held back for it alone): once the wait for its first picture is over the playlist goes on to
/// its next item, as from a video that can't play, and the operator is told once, naming it and
/// the playlist (not that it will show as soon as it starts: the playlist has gone on).
#[test]
fn a_media_playlist_goes_on_from_a_video_of_it_that_never_starts() {
    let name = "a_media_playlist_goes_on_from_a_video_of_it_that_never_starts";
    let Some(run) = Run::new(name) else { return };
    let Some(made) = video_for_ffmpeg(&run, name) else { return };
    let stuck = run.file("Stuck.mkv");
    std::fs::copy(&made, &stuck).expect("the video that never starts");
    let picture = run.file("Blue.png");
    write_png(&picture, [30, 90, 200]);
    // Testing aids: FFmpeg held back ten minutes for a file whose name says Stuck, and the most
    // a video's first picture is waited for 1 s, not 10.
    let copy = run.start(&[("SOFTPRESENTER_VIDEO_OPEN_SLOW", "600000@Stuck"), ("SOFTPRESENTER_VIDEO_WAIT", "1000")]);
    copy.ok(&["media", "add", &stuck.to_string_lossy(), &picture.to_string_lossy()]);
    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["media-playlist", "add", "stuck", "blue", "to", "Loop"]);
    let began = Instant::now();
    copy.ok(&["media-playlist", "play", "Loop"]);
    assert_eq!(copy.status()["media"], "Stuck.mkv", "it starts with the video{}", run.context());
    // The wait over, the playlist goes on to the picture.
    copy.wait_for("the media playlist to go on to its next item", Duration::from_secs(20), |status| {
        status["media"] == "Blue.png"
    });
    assert!(began.elapsed() >= Duration::from_secs(1), "it went on before the wait was over");
    assert_eq!(
        not_started_notices(&copy),
        [
            "Stuck.mkv: this video hasn\u{2019}t started after 1 second, so the media playlist \u{201c}Loop\u{201d} goes on \
          to its next item."
        ],
        "{}",
        run.context()
    );
    assert!(
        run.log().contains("the media playlist Loop goes on to its next item"),
        "the log says why{}",
        run.context()
    );
    // Seen, then the next round: the playlist comes back to it, it doesn't start again, and the
    // notice isn't raised again as new.
    copy.ok(&["notices", "seen"]);
    let gone_on = |log: &str| log.matches("the media playlist Loop goes on to its next item").count();
    while gone_on(&run.log()) < 2 {
        assert!(began.elapsed() < Duration::from_secs(45), "the playlist never came back to it{}", run.context());
        std::thread::sleep(Duration::from_millis(300));
    }
    let listed = copy.ok(&["notices"]).data;
    let about: Vec<&Value> = listed
        .as_array()
        .into_iter()
        .flatten()
        .filter(|notice| notice["text"].as_str().is_some_and(|text| text.contains("hasn\u{2019}t started after")))
        .collect();
    assert_eq!(about.len(), 1, "said once: {about:?}");
    assert_eq!(about[0]["seen"], true, "not raised again as new on the next round: {about:?}");
    copy.ok(&["media-playlist", "stop"]);
    copy.ok(&["clear", "media"]);
    let quitted = copy.quit();
    quitted.assert_clean(&run);
}

/// A video of a media playlist that never starts (FFmpeg held back for it alone), switched off
/// while it is up, is no longer in the round: once the wait for it is over the playlist goes on
/// to its picture, the one item left on, and keeps going round. It never stops on the video
/// saying none of its videos would play (the round's count of videos that wouldn't play once
/// took the one switched off for the whole round).
#[test]
fn a_video_switched_off_while_it_never_starts_leaves_the_media_playlist_going_round() {
    let name = "a_video_switched_off_while_it_never_starts_leaves_the_media_playlist_going_round";
    let Some(run) = Run::new(name) else { return };
    let Some(made) = video_for_ffmpeg(&run, name) else { return };
    let stuck = run.file("Stuck.mkv");
    std::fs::copy(&made, &stuck).expect("the video that never starts");
    let picture = run.file("Blue.png");
    write_png(&picture, [30, 90, 200]);
    // Testing aids: FFmpeg held back ten minutes for a file whose name says Stuck, and the most
    // a video's first picture is waited for 3 s, so it is switched off before the wait is over.
    let copy = run.start(&[("SOFTPRESENTER_VIDEO_OPEN_SLOW", "600000@Stuck"), ("SOFTPRESENTER_VIDEO_WAIT", "3000")]);
    copy.ok(&["media", "add", &stuck.to_string_lossy(), &picture.to_string_lossy()]);
    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["media-playlist", "add", "stuck", "blue", "to", "Loop"]);
    copy.ok(&["media-playlist", "play", "Loop"]);
    assert_eq!(copy.status()["media"], "Stuck.mkv", "it starts with the video{}", run.context());
    copy.ok(&["media-playlist", "off", "stuck", "in", "Loop"]);
    // It has its time, then the playlist goes on to the picture.
    let gone_on = copy.wait_for("the media playlist to go on to its picture", Duration::from_secs(25), |status| {
        status["media"] == "Blue.png"
    });
    assert!(!gone_on["media_playlist"].is_null(), "still going round: {gone_on}");
    // A while later it is still going round, and it never said none of its videos would play.
    std::thread::sleep(Duration::from_secs(3));
    let later = copy.status();
    assert!(!later["media_playlist"].is_null() && later["media"] == "Blue.png", "{later}{}", run.context());
    let stop = "None of the videos in \u{201c}Loop\u{201d} would play, so it stopped going round.";
    let notices = copy.ok(&["notices"]).data;
    assert!(
        !notices.as_array().into_iter().flatten().any(|notice| notice["text"] == stop),
        "it never stopped going round: {notices}{}",
        run.context()
    );
    assert!(!run.log().contains("none of its videos would play"), "{}", run.context());
    copy.ok(&["media-playlist", "stop"]);
    copy.ok(&["clear", "media"]);
    copy.quit().assert_clean(&run);
}

/// A media playlist going round on the Announcements layer passes over an item switched off in
/// it, shows a picture given three seconds for three and not the usual eight, and takes a
/// change made while it plays from its next step: an item switched on comes round, and one
/// switched off isn't come back to. What was set is kept in `media.json`, and `sp slide
/// go-next` sets a slide's time as its menu does.
#[test]
fn an_announcement_loop_passes_over_items_off_and_shows_each_picture_for_its_time() {
    let name = "an_announcement_loop_passes_over_items_off_and_shows_each_picture_for_its_time";
    let Some(run) = Run::new(name) else { return };
    for (file, colour) in [("Red.png", [200, 40, 30]), ("Green.png", [30, 160, 60]), ("Blue.png", [30, 90, 200])] {
        write_png(&run.file(file), colour);
    }
    let copy = run.start(&[]);
    let files = ["Red.png", "Green.png", "Blue.png"].map(|file| run.file(file).to_string_lossy().into_owned());
    copy.ok(&["media", "add", &files[0], &files[1], &files[2]]);
    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["media-playlist", "add", "red", "green", "blue", "to", "Loop"]);
    // Green is off, every picture has two seconds, and Red three of its own.
    let off = copy.ok(&["media-playlist", "off", "green", "in", "Loop"]);
    assert_eq!(off.text, "Off in Loop (passed over when it plays): Green.png.");
    copy.refused(&["media-playlist", "off", "green", "in", "Loop"], "Nothing changed");
    copy.ok(&["media-playlist", "seconds", "Loop", "2"]);
    copy.ok(&["media-playlist", "item-seconds", "red", "in", "Loop", "3"]);
    copy.refused(&["media-playlist", "seconds", "Loop", "0"], "from 1 to 3600");
    let listed = copy.ok(&["media-playlist", "items", "Loop"]).data;
    assert_eq!(listed["seconds"], 2, "{listed}");
    let facts: Vec<(&str, bool, u64)> = listed["items"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| (item["name"].as_str().unwrap_or(""), item["off"] == true, item["seconds"].as_u64().unwrap_or(0)))
        .collect();
    assert_eq!(facts, [("Red.png", false, 3), ("Green.png", true, 2), ("Blue.png", false, 2)], "{listed}");
    let on_layer = |status: &Value| status["announcements"].as_str().unwrap_or("").to_owned();

    // Timed from before it was asked for, so a slow reply can't make Red's time look short.
    let began = Instant::now();
    copy.ok(&["announce", "media-playlist", "Loop"]);
    assert_eq!(on_layer(&copy.status()), "Loop (Red.png)", "it starts with its first item{}", run.context());
    // Red gives way after its three seconds, not the usual eight (and not the playlist's two),
    // to Blue: Green, which is off, is passed over.
    let next =
        copy.wait_for("the loop to go on from Red", Duration::from_secs(30), |s| on_layer(s) != "Loop (Red.png)");
    let red_for = began.elapsed();
    assert_eq!(on_layer(&next), "Loop (Blue.png)", "Green is off, so Blue follows Red{}", run.context());
    assert!(red_for >= Duration::from_millis(2800), "Red was up only {red_for:?}, not its 3 s{}", run.context());
    assert!(red_for < Duration::from_millis(7500), "Red was up {red_for:?}, as if for 8 s{}", run.context());
    // While Blue is up, Red goes off: Blue is the only item on, so it stays, however long that
    // takes to say. Then Green goes on again: from the next step it comes round, and Red isn't
    // come back to.
    copy.ok(&["media-playlist", "off", "red", "in", "Loop"]);
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(on_layer(&copy.status()), "Loop (Blue.png)", "the last item on stays up{}", run.context());
    copy.ok(&["media-playlist", "on", "green", "in", "Loop"]);
    // What `status` names for a layer, each time it changes, until it has named `count`.
    let watch = |first: String, count: usize, of: &dyn Fn(&Value) -> String| {
        let (mut seen, watched) = (vec![first], Instant::now());
        while seen.len() < count {
            assert!(watched.elapsed() < Duration::from_secs(60), "it stopped going round: {seen:?}{}", run.context());
            let now = of(&copy.status());
            if seen.last() != Some(&now) {
                seen.push(now);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        seen
    };
    assert_eq!(
        watch(on_layer(&next), 4, &on_layer),
        ["Loop (Blue.png)", "Loop (Green.png)", "Loop (Blue.png)", "Loop (Green.png)"],
        "Green is back in the round and Red is passed over{}",
        run.context()
    );
    copy.ok(&["announce", "stop"]);
    // The media layer plays the same playlist the same way: it starts on the first item that
    // is on, and goes round past Red.
    let on_media = |status: &Value| status["media"].as_str().unwrap_or("").to_owned();
    copy.ok(&["media-playlist", "play", "Loop"]);
    let first = on_media(&copy.status());
    let seen = watch(first, 3, &on_media);
    if draws_in_software(&copy) {
        // A computer that draws in software can hold the window's thread longer than a
        // picture's two seconds while Play is answered (GitHub's Windows runners: 2.8 s), so
        // the first picture may be gone before it is asked about: the round is checked, not
        // where it was first seen.
        assert!(
            seen.iter().all(|item| item == "Green.png" || item == "Blue.png"),
            "the media layer passes over Red too: {seen:?}{}",
            run.context()
        );
    } else {
        assert_eq!(
            seen,
            ["Green.png", "Blue.png", "Green.png"],
            "the media layer passes over Red too{}",
            run.context()
        );
    }
    copy.ok(&["media-playlist", "stop"]);
    copy.ok(&["clear", "media"]);
    // With everything off there is nothing to play, and the layer says so when asked.
    copy.ok(&["media-playlist", "off", "green", "blue", "in", "Loop"]);
    copy.refused(&["announce", "media-playlist", "Loop"], "nothing in it to play");
    copy.ok(&["media-playlist", "on", "blue", "in", "Loop"]);

    // A slide's Go to Next, as its menu sets it.
    let set = copy.ok(&["slide", "go-next", "Sample song", "1", "3"]);
    assert!(set.text.contains("goes to the next after 3 seconds"), "{}", set.text);
    assert_eq!(copy.ok(&["slide", "Sample song", "1"]).data["advance"], 3.0);
    copy.ok(&["slide", "go-next", "Sample song", "1", "none"]);
    assert!(copy.ok(&["slide", "Sample song", "1"]).data["advance"].is_null());
    copy.refused(&["slide", "go-next", "Sample song", "1", "soon"], "number of seconds");

    copy.quit().assert_clean(&run);
    // Kept between runs: the playlist's time, Red and Green off, Red's own three seconds.
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(run.data.join("media.json")).expect("media.json"))
        .expect("media.json reads");
    let playlist = &kept["playlists"][0];
    assert_eq!(playlist["seconds"], 2, "{playlist}");
    let own = playlist["own"].as_array().cloned().unwrap_or_default();
    let of = |file: &str| own.iter().find(|own| own["file"].as_str().is_some_and(|path| path.ends_with(file))).cloned();
    assert_eq!(of("Red.png").map(|own| (own["off"] == true, own["seconds"].as_u64())), Some((true, Some(3))));
    assert_eq!(of("Green.png").map(|own| own["off"] == true), Some(true), "{playlist}");
    assert!(of("Blue.png").is_none(), "nothing is kept of an item that is as usual: {playlist}");
}

/// Play on the media layer (the Play key of a media playlist's own view, `sp media-playlist
/// play`) keeps the times as the Announcements layer does: a picture given three seconds of its
/// own is up for three, not the playlist's two or the usual eight, the next for the playlist's
/// two, and an item switched off is passed over. A picture shown on its own (a click on it)
/// stays up past its time: only a playlist playing goes on by itself.
#[test]
fn a_media_playlist_playing_passes_over_items_off_and_shows_each_picture_for_its_time() {
    let name = "a_media_playlist_playing_passes_over_items_off_and_shows_each_picture_for_its_time";
    let Some(run) = Run::new(name) else { return };
    for (file, colour) in [("Red.png", [200, 40, 30]), ("Green.png", [30, 160, 60]), ("Blue.png", [30, 90, 200])] {
        write_png(&run.file(file), colour);
    }
    let copy = run.start(&[]);
    let files = ["Red.png", "Green.png", "Blue.png"].map(|file| run.file(file).to_string_lossy().into_owned());
    copy.ok(&["media", "add", &files[0], &files[1], &files[2]]);
    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["media-playlist", "add", "red", "green", "blue", "to", "Loop"]);
    copy.ok(&["media-playlist", "off", "green", "in", "Loop"]);
    copy.ok(&["media-playlist", "seconds", "Loop", "2"]);
    copy.ok(&["media-playlist", "item-seconds", "red", "in", "Loop", "3"]);
    let on_media = |status: &Value| status["media"].as_str().unwrap_or("").to_owned();

    // Shown on its own, Red stays: twice its three seconds later it is still up.
    copy.ok(&["media", "show", "red"]);
    std::thread::sleep(Duration::from_secs(6));
    assert_eq!(on_media(&copy.status()), "Red.png", "a picture shown on its own stays up{}", run.context());
    copy.ok(&["clear", "media"]);

    // The playlist played on the Announcements layer earlier, and a song's slide is on screen
    // now: Play still puts it behind the words, on the media layer, and the slide stays up
    // with nothing over it.
    copy.ok(&["announce", "media-playlist", "Loop"]);
    copy.ok(&["announce", "stop"]);
    copy.ok(&["go", "Sample song", "1"]);
    let slide = copy.status()["live"].clone();
    assert!(!slide.is_null(), "a slide is on screen{}", run.context());

    // Timed from before it was asked for, so a slow reply can't make Red's time look short.
    let began = Instant::now();
    copy.ok(&["media-playlist", "play", "Loop"]);
    let playing = copy.status();
    assert_eq!(on_media(&playing), "Red.png", "it starts with its first item{}", run.context());
    assert_eq!(playing["live"], slide, "the slide's words stay up{}", run.context());
    assert!(
        playing["announcements"].as_str().unwrap_or("").is_empty(),
        "nothing went on the Announcements layer, over the words: {playing}{}",
        run.context()
    );
    let next = copy.wait_for("the playlist to go on from Red", Duration::from_secs(30), |s| on_media(s) != "Red.png");
    let red_for = began.elapsed();
    assert_eq!(on_media(&next), "Blue.png", "Green is off, so Blue follows Red{}", run.context());
    assert!(red_for >= Duration::from_millis(2800), "Red was up only {red_for:?}, not its 3 s{}", run.context());
    assert!(red_for < Duration::from_millis(7500), "Red was up {red_for:?}, as if for 8 s{}", run.context());
    // Blue has the playlist's two seconds: Red is back five seconds after the start, give or
    // take, and long before the eleven that Blue's usual eight would make it.
    let round =
        copy.wait_for("the playlist to come round to Red", Duration::from_secs(30), |s| on_media(s) != "Blue.png");
    let round_for = began.elapsed();
    assert_eq!(on_media(&round), "Red.png", "round to the first again, past Green{}", run.context());
    assert!(round_for >= Duration::from_millis(4800), "a round took only {round_for:?}, not 5 s{}", run.context());
    assert!(round_for < Duration::from_millis(10_000), "a round took {round_for:?}{}", run.context());
    copy.ok(&["media-playlist", "stop"]);
    copy.ok(&["clear", "media"]);
    copy.quit().assert_clean(&run);
}

/// A video of a media playlist with a time of its own (its menu's Show For, `sp media-playlist
/// item-seconds`) gives way after that time when the video is longer, and at its end when the
/// video is shorter, on the media layer and on the Announcements layer alike; one without a
/// time plays to its end as before. So does an MP4, which a Mac's own player plays. The time is
/// kept in `media.json` under a word of its own.
#[test]
fn a_video_of_a_media_playlist_gives_way_after_its_time_or_at_its_end_if_that_comes_first() {
    let name = "a_video_of_a_media_playlist_gives_way_after_its_time_or_at_its_end_if_that_comes_first";
    let Some(run) = Run::new(name) else { return };
    // Forty seconds long with three of its own; two seconds long with thirty of its own; and
    // an MP4 forty seconds long with three of its own.
    let Some(long) = video_of_length(&run, name, "Long.mkv", 40) else { return };
    let Some(short) = video_of_length(&run, name, "Short.mkv", 2) else { return };
    let Some(clip) = mp4_of_length(&run, name, "Clip.mp4", 40) else { return };
    let picture = run.file("Blue.png");
    write_png(&picture, [30, 90, 200]);
    let copy = run.start(&[]);
    let files = [&long, &picture, &short, &clip].map(|file| file.to_string_lossy().into_owned());
    copy.ok(&["media", "add", &files[0], &files[1], &files[2], &files[3]]);
    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["media-playlist", "add", "long", "blue", "short", "clip", "to", "Loop"]);
    copy.ok(&["media-playlist", "seconds", "Loop", "2"]);
    let listed = copy.ok(&["media-playlist", "items", "Loop"]);
    assert!(listed.text.contains("Long.mkv  to its end"), "as it comes, a video plays to its end: {}", listed.text);
    let set = copy.ok(&["media-playlist", "item-seconds", "long", "clip", "in", "Loop", "3"]);
    assert_eq!(set.text, "In Loop, shown for 3 seconds, or to its end if that comes first: Long.mkv, Clip.mp4.");
    copy.ok(&["media-playlist", "item-seconds", "short", "in", "Loop", "30"]);
    let listed = copy.ok(&["media-playlist", "items", "Loop"]);
    assert!(listed.text.contains("Long.mkv  3 s, or to its end"), "{}", listed.text);
    let times: Vec<(&str, Option<u64>)> = listed.data["items"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|item| (item["name"].as_str().unwrap_or(""), item["seconds"].as_u64()))
        .collect();
    let set = [("Long.mkv", Some(3)), ("Blue.png", Some(2)), ("Short.mkv", Some(30)), ("Clip.mp4", Some(3))];
    assert_eq!(times, set, "{}", listed.data);

    // One round on a layer, from before it is asked for: Long gives way after its three
    // seconds (not at its end, forty seconds on) to Blue; Blue to Short after the playlist's
    // two; Short at its end, two seconds on (not after its thirty), to Clip; and Clip after its
    // three seconds to Long again.
    let round = |layer: &str, start: &[&str], shows: &dyn Fn(&Value) -> String, says: &dyn Fn(&str) -> String| {
        // What follows `file`, and how long `file` was up as far as the test saw.
        let after = |file: &str, since: Instant| {
            let gone =
                copy.wait_for(&format!("the playlist to go on from {file}"), Duration::from_secs(60), |status| {
                    shows(status) != says(file)
                });
            (shows(&gone), since.elapsed())
        };
        let began = Instant::now();
        copy.ok(start);
        assert_eq!(shows(&copy.status()), says("Long.mkv"), "{layer}: it starts with its first item{}", run.context());
        let (next, long_for) = after("Long.mkv", began);
        assert_eq!(next, says("Blue.png"), "{layer}: Blue follows Long{}", run.context());
        assert!(long_for >= Duration::from_millis(2800), "{layer}: Long was up only {long_for:?}{}", run.context());
        assert!(long_for < Duration::from_secs(25), "{layer}: Long was up {long_for:?}, not its 3 s{}", run.context());
        let (next, _) = after("Blue.png", Instant::now());
        assert_eq!(next, says("Short.mkv"), "{layer}: Short follows Blue{}", run.context());
        let (next, short_for) = after("Short.mkv", Instant::now());
        assert_eq!(next, says("Clip.mp4"), "{layer}: Clip follows Short{}", run.context());
        assert!(
            short_for < Duration::from_secs(20),
            "{layer}: Short was up {short_for:?}, as if for 30 s{}",
            run.context()
        );
        let (next, clip_for) = after("Clip.mp4", Instant::now());
        assert_eq!(next, says("Long.mkv"), "{layer}: round to Long again{}", run.context());
        assert!(clip_for < Duration::from_secs(25), "{layer}: Clip was up {clip_for:?}, not its 3 s{}", run.context());
    };
    let on_media = |status: &Value| status["media"].as_str().unwrap_or("").to_owned();
    round("the media layer", &["media-playlist", "play", "Loop"], &on_media, &|file| file.to_owned());
    copy.ok(&["media-playlist", "stop"]);
    copy.ok(&["clear", "media"]);
    let on_layer = |status: &Value| status["announcements"].as_str().unwrap_or("").to_owned();
    round("the Announcements layer", &["announce", "media-playlist", "Loop"], &on_layer, &|file| {
        format!("Loop ({file})")
    });
    copy.ok(&["announce", "stop"]);
    // On a Mac it was the system's own player that played the MP4, on both layers.
    if cfg!(target_os = "macos") {
        let opened = run.log().matches("opened Clip.mp4 with the system's player in ").count();
        assert!(
            opened >= 2,
            "the Mac's own player opened Clip.mp4 {opened} times, not on both layers{}",
            run.context()
        );
    }

    // Taken back, a video plays to its end again; a picture has the playlist's time again.
    let back = copy.ok(&["media-playlist", "item-seconds", "long", "blue", "clip", "in", "Loop", "usual"]);
    assert_eq!(
        back.text,
        "In Loop, shown for the playlist's 2 seconds again: Blue.png. In Loop, played to its end again: Long.mkv, Clip.mp4."
    );
    copy.quit().assert_clean(&run);
    // Kept between runs under a word of its own, which a build from before takes no notice of.
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(run.data.join("media.json")).expect("media.json"))
        .expect("media.json reads");
    let own = kept["playlists"][0]["own"].as_array().cloned().unwrap_or_default();
    assert_eq!(own.len(), 1, "only Short has anything kept: {own:?}");
    assert!(own[0]["file"].as_str().is_some_and(|path| path.ends_with("Short.mkv")), "{own:?}");
    assert_eq!((own[0]["video_seconds"].as_u64(), own[0].get("seconds")), (Some(30), None), "{own:?}");
}

/// A video's time in a media playlist is the time it is seen playing. One that takes four
/// seconds to open (FFmpeg held back for it), given three seconds, is not gone on from before
/// it has reached the screens: it is up for its four seconds of opening and then its three, on
/// the media layer and on the Announcements layer. Paused, its time stands still, however
/// long; played again, it has the rest of it.
#[test]
fn a_videos_time_in_a_media_playlist_counts_from_its_first_picture_and_not_while_paused() {
    let name = "a_videos_time_in_a_media_playlist_counts_from_its_first_picture_and_not_while_paused";
    let Some(run) = Run::new(name) else { return };
    let Some(slow) = video_of_length(&run, name, "Slow.mkv", 40) else { return };
    let Some(long) = video_of_length(&run, name, "Long.mkv", 40) else { return };
    let picture = run.file("Blue.png");
    write_png(&picture, [30, 90, 200]);
    // Testing aid: FFmpeg held back four seconds for the file whose name says Slow.
    let copy = run.start(&[("SOFTPRESENTER_VIDEO_OPEN_SLOW", "4000@Slow")]);
    copy.ok(&["media", "add", &slow.to_string_lossy(), &long.to_string_lossy(), &picture.to_string_lossy()]);
    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["media-playlist", "add", "slow", "blue", "to", "Loop"]);
    copy.ok(&["media-playlist", "seconds", "Loop", "2"]);
    copy.ok(&["media-playlist", "item-seconds", "slow", "in", "Loop", "3"]);
    let on_media = |status: &Value| status["media"].as_str().unwrap_or("").to_owned();
    let on_layer = |status: &Value| status["announcements"].as_str().unwrap_or("").to_owned();

    let slow_for = |layer: &str, start: &[&str], shows: &dyn Fn(&Value) -> String, says: &dyn Fn(&str) -> String| {
        let began = Instant::now();
        copy.ok(start);
        assert_eq!(shows(&copy.status()), says("Slow.mkv"), "{layer}: it starts with the video{}", run.context());
        let next =
            copy.wait_for("the playlist to go on from Slow", Duration::from_secs(60), |s| shows(s) != says("Slow.mkv"));
        let up = began.elapsed();
        assert_eq!(shows(&next), says("Blue.png"), "{layer}{}", run.context());
        // Four seconds to open and three of its own: never gone on from at three, unseen.
        assert!(up >= Duration::from_millis(6500), "{layer}: Slow was gone on from after {up:?}{}", run.context());
        assert!(up < Duration::from_secs(30), "{layer}: Slow was up {up:?}, not its 3 s{}", run.context());
    };
    slow_for("the media layer", &["media-playlist", "play", "Loop"], &on_media, &|file| file.to_owned());
    copy.ok(&["media-playlist", "stop"]);
    copy.ok(&["clear", "media"]);
    slow_for("the Announcements layer", &["announce", "media-playlist", "Loop"], &on_layer, &|file| {
        format!("Loop ({file})")
    });
    copy.ok(&["announce", "stop"]);

    // Paused a second in, Long stays up well past its three seconds; played again, it has the
    // rest of its time, a second at the least, and then gives way.
    copy.ok(&["media-playlist", "new", "Held"]);
    copy.ok(&["media-playlist", "add", "long", "blue", "to", "Held"]);
    copy.ok(&["media-playlist", "item-seconds", "long", "in", "Held", "3"]);
    copy.ok(&["media-playlist", "play", "Held"]);
    let asked = Instant::now();
    while !run.log().contains("the first picture of Long.mkv") {
        assert!(asked.elapsed() < Duration::from_secs(30), "Long never gave a picture{}", run.context());
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_secs(1));
    copy.ok(&["video", "pause"]);
    std::thread::sleep(Duration::from_secs(6));
    assert_eq!(on_media(&copy.status()), "Long.mkv", "paused, it stays up past its time{}", run.context());
    let resumed = Instant::now();
    copy.ok(&["video", "play"]);
    let next = copy.wait_for("the playlist to go on from Long", Duration::from_secs(30), |s| on_media(s) != "Long.mkv");
    let rest = resumed.elapsed();
    assert_eq!(on_media(&next), "Blue.png", "{}", run.context());
    assert!(rest >= Duration::from_secs(1), "it went on {rest:?} after playing again{}", run.context());
    copy.ok(&["media-playlist", "stop"]);
    copy.ok(&["clear", "media"]);
    copy.quit().assert_clean(&run);
}

/// Videos of a media playlist that never give a picture are not gone on from as if they had
/// played because they have a time of their own: each stays up as long as a picture, counts as
/// one that wouldn't play, and after a whole round of them the playlist stops and says so.
#[test]
fn videos_with_a_time_that_never_start_still_stop_the_media_playlist_after_a_round() {
    let name = "videos_with_a_time_that_never_start_still_stop_the_media_playlist_after_a_round";
    let Some(run) = Run::new(name) else { return };
    let Some(made) = video_for_ffmpeg(&run, name) else { return };
    let (first, second) = (run.file("Stuck one.mkv"), run.file("Stuck two.mkv"));
    std::fs::copy(&made, &first).expect("the first video");
    std::fs::copy(&made, &second).expect("the second video");
    // Testing aids: FFmpeg held back ten minutes for both, and the most a video's first
    // picture is waited for 1 s, not 10.
    let copy = run.start(&[("SOFTPRESENTER_VIDEO_OPEN_SLOW", "600000@Stuck"), ("SOFTPRESENTER_VIDEO_WAIT", "1000")]);
    copy.ok(&["media", "add", &first.to_string_lossy(), &second.to_string_lossy()]);
    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["media-playlist", "add", "stuck one", "stuck two", "to", "Loop"]);
    copy.ok(&["media-playlist", "item-seconds", "stuck one", "stuck two", "in", "Loop", "3"]);
    let began = Instant::now();
    copy.ok(&["media-playlist", "play", "Loop"]);
    // Five seconds in, past its three: the first is still up (it has played none of them).
    std::thread::sleep(Duration::from_secs(5));
    assert_eq!(copy.status()["media"], "Stuck one.mkv", "never seen, it has had none of its time{}", run.context());
    let stop = "None of the videos in \u{201c}Loop\u{201d} would play, so it stopped going round.";
    let said =
        |copy: &Copy| copy.ok(&["notices"]).data.as_array().into_iter().flatten().filter(|n| n["text"] == stop).count();
    while said(&copy) == 0 {
        assert!(began.elapsed() < Duration::from_secs(60), "it never stopped going round{}", run.context());
        std::thread::sleep(Duration::from_millis(300));
    }
    assert!(copy.status()["media_playlist"].is_null(), "the playlist stopped{}", run.context());
    copy.ok(&["clear", "media"]);
    copy.quit().assert_clean(&run);
}

/// A media playlist on the Announcements layer whose last item that is on is switched off while
/// it is up keeps it up, past its time, rather than the layer clearing at once; switched on
/// again, another item goes on after it. With every item off, one clicked (from the playlist in
/// front, as on its tile) is shown and stays up.
#[test]
fn an_announcement_loop_keeps_its_item_up_when_every_item_is_switched_off() {
    let name = "an_announcement_loop_keeps_its_item_up_when_every_item_is_switched_off";
    let Some(run) = Run::new(name) else { return };
    write_png(&run.file("Red.png"), [200, 40, 30]);
    write_png(&run.file("Blue.png"), [30, 90, 200]);
    let copy = run.start(&[]);
    let files = ["Red.png", "Blue.png"].map(|file| run.file(file).to_string_lossy().into_owned());
    copy.ok(&["media", "add", &files[0], &files[1]]);
    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["media-playlist", "add", "red", "blue", "to", "Loop"]);
    copy.ok(&["media-playlist", "seconds", "Loop", "2"]);
    copy.ok(&["media-playlist", "off", "blue", "in", "Loop"]);
    let on_layer = |status: &Value| status["announcements"].as_str().unwrap_or("").to_owned();
    copy.ok(&["announce", "media-playlist", "Loop"]);
    assert_eq!(on_layer(&copy.status()), "Loop (Red.png)", "{}", run.context());
    // Red, the last item on, is switched off while it is up: it stays, past its two seconds.
    copy.ok(&["media-playlist", "off", "red", "in", "Loop"]);
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(on_layer(&copy.status()), "Loop (Red.png)", "it stays up{}", run.context());
    // Blue is switched on again: it goes on after Red, and Red isn't come back to.
    copy.ok(&["media-playlist", "on", "blue", "in", "Loop"]);
    copy.wait_for("Blue to go on after Red", Duration::from_secs(15), |status| on_layer(status) == "Loop (Blue.png)");
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(on_layer(&copy.status()), "Loop (Blue.png)", "Red is off: Blue stays{}", run.context());
    copy.ok(&["announce", "stop"]);
    assert!(copy.status()["announcements"].is_null());

    // Every item off: Blue, clicked in the playlist in front (the loop played there last, so a
    // click on one of its items plays it there), is shown and stays up.
    copy.ok(&["media-playlist", "off", "blue", "in", "Loop"]);
    copy.ok(&["playlist", "media", "blue"]);
    let played = copy.ok(&["playlist", "go", "blue", "1"]);
    assert!(played.text.contains("Announcements layer"), "{}", played.text);
    assert_eq!(on_layer(&copy.status()), "Loop (Blue.png)", "{}", run.context());
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(on_layer(&copy.status()), "Loop (Blue.png)", "it stays up{}", run.context());
    copy.ok(&["announce", "stop"]);
    copy.quit().assert_clean(&run);
}

/// A video input can't play on the Announcements layer: asked for by `sp` or a macro's step, the
/// refusal names it and says so (`[refused]` in the log is the cue in the window), and what plays
/// there goes on.
#[test]
fn a_video_input_refused_on_the_announcements_layer_is_said_to_be() {
    let Some(run) = Run::new("a_video_input_refused_on_the_announcements_layer_is_said_to_be") else { return };
    let devices = run.data.join("pretend-capture");
    std::fs::create_dir_all(&devices).expect("the made-up device's folder");
    std::fs::write(devices.join("Quiet Camera.no-signal"), "").expect("the camera sends no pictures");
    let source = sp_model::capture_source("usb", "Quiet Camera", "pretend:Quiet Camera");
    let saved = serde_json::json!({
        "entries": [],
        "ndi": [{"id": sp_model::Uuid::new_v4(), "position": 0, "source": source}]
    });
    std::fs::write(run.data.join("media.json"), saved.to_string()).expect("the bin's file");
    let copy = run.start(&[("SOFTPRESENTER_PRETEND_CAPTURE", "Quiet Camera")]);
    copy.ok(&["song", "new", "Notices", "--words", "Some words"]);
    copy.ok(&["announce", "Notices"]);
    copy.ok(&["macro", "new", "Camera"]);
    copy.ok(&["macro", "add", "Camera", "announce", "media", "Quiet Camera"]);
    copy.ok(&["macro", "run", "Camera"]);
    let why = "Quiet Camera is a video input; it can\u{2019}t play on the Announcements layer.";
    let said = || run.log().matches(&format!("[refused] {why}")).count();
    // The step is carried out as the window's loop comes round.
    wait_until(&run, "the macro's refusal said", Duration::from_secs(10), || {
        copy.status();
        said() == 1
    });
    copy.refused(&["announce", "media", "Quiet Camera"], why);
    assert_eq!(copy.status()["announcements"], "Notices, slide 1");
    copy.quit().assert_clean(&run);
}

/// Something that can't play on the Announcements layer is refused and changes nothing there: what
/// plays goes on, `sp status` says it, and each clear takes it off the screens (`cleared` in the
/// log is the screens being told). The same asked for by `sp` and by a macro's step.
#[test]
fn an_announcement_refused_leaves_the_one_playing_and_a_clear_takes_it_off() {
    let name = "an_announcement_refused_leaves_the_one_playing_and_a_clear_takes_it_off";
    let Some(run) = Run::new(name) else { return };
    let picture = run.file("Gone.png");
    write_png(&picture, [200, 40, 30]);
    let copy = run.start(&[]);
    for title in ["Notices", "Silent"] {
        copy.ok(&["song", "new", title, "--words", "Some words"]);
    }
    copy.ok(&["slide", "disable", "Silent", "1"]);
    copy.ok(&["media", "add", &picture.to_string_lossy()]);
    copy.ok(&["macro", "new", "Opening"]);
    copy.ok(&["macro", "add", "Opening", "announce", "Silent"]);
    // A macro plays the picture there, so its item in a playlist plays there too.
    copy.ok(&["macro", "new", "Picture"]);
    copy.ok(&["macro", "add", "Picture", "announce", "media", "Gone.png"]);
    copy.ok(&["playlist", "media", "Gone.png"]);
    copy.quit().assert_clean(&run);
    std::fs::remove_file(&picture).expect("the picture goes");
    let copy = run.start(&[]);
    wait_until(&run, "the picture found missing", Duration::from_secs(15), || {
        copy.ok(&["notices"]).data.to_string().contains("isn't on this computer")
    });
    let playing = |after: &str| {
        let status = copy.status();
        assert_eq!(status["announcements"], "Notices, slide 1", "after {after}: {status}");
    };
    let clears: [&[&str]; 3] = [&["clear", "announcements"], &["clear"], &["announce", "stop"]];
    for clear in clears {
        copy.ok(&["announce", "Notices"]);
        copy.refused(&["announce", "Silent"], "has no slide that is on");
        playing("a song with every slide off");
        copy.refused(&["announce", "media", "Gone.png"], "isn't on this computer");
        playing("a picture that is missing");
        copy.refused(&["playlist", "go", "1", "1"], "isn't on this computer");
        playing("a missing picture's item in a playlist");
        copy.ok(&["macro", "run", "Opening"]);
        // The step is carried out as the window's loop comes round.
        std::thread::sleep(Duration::from_millis(500));
        playing("a macro's step");
        copy.ok(clear);
        assert!(copy.status()["announcements"].is_null(), "{clear:?}: {}", copy.status());
    }
    // Refused again while it plays, itself: said, and it isn't said to play anew.
    copy.ok(&["announce", "Notices"]);
    copy.ok(&["slide", "disable", "Notices", "1"]);
    copy.refused(&["announce", "Notices"], "has no slide that is on");
    copy.ok(&["clear"]);
    let quitted = copy.quit();
    quitted.assert_clean(&run);
    let cleared = quitted.log.matches("[announcements] cleared").count();
    assert_eq!(cleared, 4, "each clear reached the screens: {}", quitted.log);
}

/// A picture of a playlist that has gone missing is refused where it is asked for, and nothing on
/// the screens changes: one of the announcements (another of its media playlist doesn't play in its
/// place), an ordinary one, and a media playlist with nothing else in it. The command, `sp`'s or a
/// remote page's, is told why. Next goes past it, on in what is on screen. One that is there plays
/// on the Announcements layer.
#[test]
fn a_missing_picture_of_a_playlist_is_refused_to_sp_and_a_page_and_next_goes_past_it() {
    let name = "a_missing_picture_of_a_playlist_is_refused_to_sp_and_a_page_and_next_goes_past_it";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[]);
    copy.ok(&["song", "new", "Alpha", "--words", "Alpha one\n\nAlpha two\n\nAlpha three"]);
    copy.ok(&["song", "new", "Notices", "--words", "Some words"]);
    let pictures = ["Here.png", "Gone.png", "Plain.png"].map(|name| run.file(name));
    for picture in &pictures {
        write_png(picture, [200, 40, 30]);
        copy.ok(&["media", "add", &picture.to_string_lossy()]);
    }
    for (name, holds) in [("Loop", &["Here.png", "Gone.png"][..]), ("Lost", &["Plain.png"])] {
        copy.ok(&["media-playlist", "new", name]);
        copy.ok(&[&["media-playlist", "add"], holds, &["to", name]].concat());
    }
    copy.ok(&["macro", "new", "Opening"]);
    copy.ok(&["macro", "add", "Opening", "announce", "media-playlist", "Loop"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "Alpha"]);
    for picture in ["Gone.png", "Here.png", "Plain.png"] {
        copy.ok(&["playlist", "media", picture]);
    }
    copy.ok(&["playlist", "media-playlist", "Lost"]);
    copy.quit().assert_clean(&run);
    for picture in &pictures[1..] {
        std::fs::remove_file(picture).expect("the picture goes");
    }
    let copy = run.start(&[]);
    wait_until(&run, "the two pictures found missing", Duration::from_secs(15), || {
        copy.ok(&["notices"]).data.to_string().contains("2 pictures or videos in the media bin")
    });
    let (page, mut socket, _, _) = page_for_confirmation_test(&copy);
    // Alpha's first slide on screen, and Notices going round over it.
    let start = || {
        copy.ok(&["playlist", "go", "1", "1"]);
        copy.ok(&["announce", "Notices"]);
    };
    let up = || {
        let status = copy.status();
        (status["live"]["slide"].clone(), status["announcements"].clone(), status["media"].clone())
    };
    start();
    let before = (Value::from(1), Value::from("Notices, slide 1"), Value::Null);
    assert_eq!(up(), before);
    let missing = "isn't on this computer";
    for (id, item, why) in [(1, "2", missing), (2, "4", missing), (3, "5", "nothing in it to play")] {
        copy.refused(&["playlist", "go", item, "1"], why);
        assert_eq!(up(), before, "sp playlist go {item} 1");
        let why = if item == "5" { "nothing to show" } else { why };
        copy.refused(&["go", "--aim", item, "1"], why);
        let said = page.command(&mut socket, id, &["go", "--aim", item]);
        assert_eq!(said["ok"], false, "{said}");
        assert!(said["text"].as_str().is_some_and(|text| text.contains(why)), "{said}");
        assert_eq!(up(), before, "a page's go --aim {item}");
    }
    // Next with such an item open, the window's and the page's own, goes on in the song on screen.
    for (id, item) in [(10, "2"), (20, "4"), (30, "5")] {
        start();
        copy.ok(&["playlist", "go", item]);
        let said = copy.ok(&["status"]).text;
        assert!(said.contains("Next: Verse 2") || said.contains("Next: slide 2"), "with {item} open: {said}");
        copy.ok(&["next"]);
        assert_eq!(up().0, 2, "Next with {item} open");
        let said = page.command(&mut socket, id, &["next", "--aim", item]);
        assert_eq!((&said["ok"], up().0), (&Value::Bool(true), Value::from(3)), "{said}");
    }
    // One that is there plays, in its media playlist.
    start();
    assert_eq!(copy.ok(&["playlist", "go", "3", "1"]).text, "Playing Here.png on the Announcements layer.");
    assert_eq!(up(), (1.into(), "Loop (Here.png)".into(), Value::Null));
    start();
    let said = page.command(&mut socket, 40, &["go", "--aim", "3", "1"]);
    assert_eq!(said["ok"], true, "{said}");
    assert_eq!(up(), (1.into(), "Loop (Here.png)".into(), Value::Null));
    copy.quit().assert_clean(&run);
}

/// The same of a playlist that isn't in front, with a reference begun at the computer, so it isn't
/// opened there: what is missing, or has nothing to play, is refused with why, not said to show, and
/// nothing on the screens or in the window changes. One that is there plays.
#[test]
fn a_missing_picture_of_a_playlist_not_in_front_is_refused_too() {
    let Some(run) = Run::new("a_missing_picture_of_a_playlist_not_in_front_is_refused_too") else { return };
    let copy = run.start(&[]);
    copy.ok(&["song", "new", "Alpha", "--words", "Alpha one\n\nAlpha two"]);
    copy.ok(&["song", "new", "Notices", "--words", "Some words"]);
    let pictures = ["Here.png", "Gone.png", "Plain.png"].map(|name| run.file(name));
    for picture in &pictures {
        write_png(picture, [200, 40, 30]);
        copy.ok(&["media", "add", &picture.to_string_lossy()]);
    }
    for (name, holds) in [("Loop", &["Here.png", "Gone.png"][..]), ("Lost", &["Plain.png"])] {
        copy.ok(&["media-playlist", "new", name]);
        copy.ok(&[&["media-playlist", "add"], holds, &["to", name]].concat());
    }
    copy.ok(&["media-playlist", "new", "Empty"]);
    copy.ok(&["macro", "new", "Opening"]);
    copy.ok(&["macro", "add", "Opening", "announce", "media-playlist", "Loop"]);
    copy.ok(&["bible", "rows", "KJV"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    for picture in ["Gone.png", "Here.png", "Plain.png"] {
        copy.ok(&["playlist", "media", picture, "in", "Sunday"]);
    }
    for name in ["Lost", "Empty"] {
        copy.ok(&["playlist", "media-playlist", name, "in", "Sunday"]);
    }
    copy.ok(&["playlist", "new", "Evening"]);
    copy.ok(&["playlist", "add", "Alpha", "to", "Evening"]);
    copy.ok(&["playlist", "open", "Evening"]);
    copy.quit().assert_clean(&run);
    for picture in &pictures[1..] {
        std::fs::remove_file(picture).expect("the picture goes");
    }
    let copy = run.start(&[("SOFTPRESENTER_REFERENCE_TYPED", "ps 11")]);
    wait_until(&run, "the two pictures found missing", Duration::from_secs(15), || {
        copy.ok(&["notices"]).data.to_string().contains("2 pictures or videos in the media bin")
    });
    copy.ok(&["playlist", "open", "Evening"]);
    copy.ok(&["go", "Alpha", "1"]);
    copy.ok(&["announce", "Notices"]);
    // The reference is begun for a minute from here.
    copy.ok(&["bible", "Psalm 23:4"]);
    copy.ok(&["view", "bible"]);
    let up = || {
        let status = copy.status();
        ["live", "announcements", "media", "playlist"].map(|part| status[part].clone())
    };
    let before = up();
    assert_eq!((&before[0]["slide"], &before[1], &before[2]), (&1.into(), &"Notices, slide 1".into(), &Value::Null));
    let (missing, empty) = ("isn't on this computer", "nothing in it to play");
    for (item, why) in [("1", missing), ("3", missing), ("4", empty), ("5", empty)] {
        copy.refused(&["playlist", "go", item, "1", "in", "Sunday"], why);
        assert_eq!(up(), before, "playlist go {item} 1 in Sunday");
    }
    let said = copy.ok(&["playlist", "go", "2", "1", "in", "Sunday"]).text;
    let not_opened = "Not opened: a reference is being typed on the Bible page at the computer (ps 11).";
    assert_eq!(said, format!("Playing Here.png on the Announcements layer. {not_opened}"));
    let after = up();
    assert_eq!(after[1], "Loop (Here.png)");
    assert_eq!([&after[0], &after[2], &after[3]], [&before[0], &before[2], &before[3]]);
    copy.quit().assert_clean(&run);
}

/// Next and Previous with a missing picture or video open, or a media playlist whose files are all
/// missing, from sp, a phone's page and the
/// operator's window (its menu's Next Slide does what the Space and arrow keys do): they go on in
/// the words on screen, and with none on, or at their end, the item is refused, saying why, and
/// the screens stay as they are. The "Next:" line says what Next does each time. Next by itself
/// goes from a song to the next one, past them; one that is there is still started.
#[test]
fn next_and_previous_go_past_an_open_missing_picture_or_video_only_while_words_are_on_screen() {
    let name = "next_and_previous_go_past_an_open_missing_picture_or_video_only_while_words_are_on_screen";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = video_for_ffmpeg(&run, name) else { return };
    let copy = run.start(&[]);
    // Another song comes first in the library: the one a bare Next would start with.
    for song in ["Aaa first", "Alpha", "Beta"] {
        copy.ok(&["song", "new", song, "--words", "Line one\n\nLine two\n\nLine three"]);
    }
    let [here, gone] = ["Here.png", "Gone.png"].map(|name| run.file(name));
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "Alpha"]);
    for picture in [&here, &gone] {
        write_png(picture, [200, 40, 30]);
    }
    for file in [&gone, &video, &here] {
        copy.ok(&["media", "add", &file.to_string_lossy()]);
        copy.ok(&["playlist", "media", &file.file_name().expect("a name").to_string_lossy()]);
    }
    copy.ok(&["playlist", "add", "Beta"]);
    copy.ok(&["media-playlist", "new", "Lost"]);
    copy.ok(&["media-playlist", "add", "Gone.png", "to", "Lost"]);
    copy.ok(&["playlist", "media-playlist", "Lost"]);
    copy.quit().assert_clean(&run);
    for file in [&gone, &video] {
        std::fs::remove_file(file).expect("the file goes");
    }
    let copy = run.start(&[]);
    wait_until(&run, "the two files found missing", Duration::from_secs(15), || {
        copy.ok(&["notices"]).data.to_string().contains("2 pictures or videos in the media bin")
    });
    let (page, socket, _, _) = page_for_confirmation_test(&copy);
    let socket = std::cell::RefCell::new((socket, 0));
    let next_line = || {
        let said = copy.ok(&["status"]).text;
        said.lines().find(|line| line.starts_with("Next:")).map(str::to_owned)
    };
    // Next or Previous pressed: whether it was refused as missing, by the cue in the window (kept
    // in the log) and by the reply.
    let press = |by: &str, word: &str, item: &str| {
        let empty = item == "6";
        let why = if empty { "nothing in it to play" } else { "isn't on this computer" };
        let cues = || run.log().matches(why).count();
        let before = cues();
        let reply = match by {
            "sp" => {
                let said = copy.sp(&[word]);
                Some((said.ok, said.text))
            }
            "the window" => {
                copy.ok(&["menu", if word == "next" { "NextSlide" } else { "PreviousSlide" }]);
                None
            }
            _ => {
                let (socket, id) = &mut *socket.borrow_mut();
                *id += 1;
                let said = page.command(socket, *id, &[word, "--aim", item]);
                Some((said["ok"] == true, said["text"].as_str().unwrap_or_default().to_owned()))
            }
        };
        let refused = cues() > before;
        if let Some((ok, text)) = reply {
            assert_eq!(text.contains(why), refused, "{word} from {by}: {text}");
            assert_eq!(ok, !refused || empty, "{word} from {by}: {text}");
        }
        refused
    };
    let continuous = |on: bool| copy.ok(&["continuous", if on { "on" } else { "off" }]);
    let ways = ["2", "3", "6"].into_iter().flat_map(|item| ["sp", "the window", "a page"].map(|by| (item, by)));
    // Nothing shown yet: nothing goes on, least of all a song nobody asked for.
    for (item, by) in ways.clone() {
        copy.ok(&["playlist", "go", item]);
        assert_eq!(next_line(), None, "nothing shown yet, {item} open");
        for word in ["next", "previous"] {
            assert!(press(by, word, item), "{word} from {by} with nothing shown yet and {item} open");
            assert_eq!(copy.live(), None, "{word} from {by} with nothing shown yet and {item} open");
        }
    }
    copy.ok(&["bible", "rows", "KJV"]);
    copy.ok(&["bible", "Psalm 117:1", "--show"]);
    let (psalm, _) = copy.live().expect("the reading on screen");
    // What is put on screen first (a song's or the reading's slide, then maybe cleared, with
    // Continuous on or off), then what the line says and what Next and Previous do: the slide
    // then on screen, or `None` where the item is refused and nothing changes.
    let (alpha, beta, psalm) = ("Alpha", "Beta", psalm.as_str());
    type Goes<'a> = Option<(&'a str, u64)>;
    type Case<'a> = (&'a str, (&'a str, u64), bool, bool, Option<&'a str>, Goes<'a>, Goes<'a>);
    let cases: [Case; 11] = [
        ("mid-song", (alpha, 2), false, false, Some("3"), Some((alpha, 3)), Some((alpha, 1))),
        ("a song's end", (alpha, 3), false, false, None, None, Some((alpha, 2))),
        ("a song's start", (alpha, 1), false, false, Some("2"), Some((alpha, 2)), None),
        ("a song's end, Continuous", (alpha, 3), false, true, Some("Beta, slide 1"), Some((beta, 1)), Some((alpha, 2))),
        ("the next song's start, Continuous", (beta, 1), false, true, Some("2"), Some((beta, 2)), Some((alpha, 3))),
        ("the last item's end, Continuous", (beta, 3), false, true, None, None, Some((beta, 2))),
        ("a song cleared", (alpha, 2), true, false, None, None, None),
        ("a song cleared, Continuous", (alpha, 2), true, true, None, None, None),
        // At its first slide Previous stays, as ever.
        ("a reading", (psalm, 1), false, false, Some("2"), Some((psalm, 2)), Some((psalm, 1))),
        ("a reading's end", (psalm, 2), false, false, None, None, Some((psalm, 1))),
        ("a reading cleared", (psalm, 1), true, false, None, None, None),
    ];
    for (item, by) in ways {
        for (what, (song, slide), cleared, on, line, next, previous) in cases {
            for (word, goes) in [("next", next), ("previous", previous)] {
                let what = format!("{what}: {word} from {by} with {item} open");
                if song == psalm {
                    copy.ok(&["bible", &format!("Psalm 117:{slide}"), "--show"]);
                    copy.ok(&["view", "service"]);
                } else {
                    copy.ok(&["playlist", "go", song, &slide.to_string()]);
                }
                copy.assert_live(song, slide);
                if cleared {
                    copy.ok(&["clear", "slide"]);
                }
                continuous(on);
                copy.ok(&["playlist", "go", item]);
                let before = copy.live();
                assert_eq!(before.is_none(), cleared, "{what}: opening it changes nothing");
                let said = next_line();
                match line {
                    Some(line) => assert!(said.as_ref().is_some_and(|said| said.ends_with(line)), "{what}: {said:?}"),
                    None => assert_eq!(said, None, "{what}"),
                }
                let refused = press(by, word, item);
                let after = copy.live();
                match goes {
                    Some((song, slide)) => {
                        assert_eq!((after, refused), (Some((song.to_owned(), slide)), false), "{what}")
                    }
                    None => assert_eq!((after, refused), (before, true), "{what}"),
                }
                assert_eq!(copy.status()["media"], Value::Null, "{what}");
            }
        }
    }
    // Next from the end of a song goes on into the next one by itself, never onto one of them.
    continuous(true);
    copy.ok(&["playlist", "go", "Alpha", "3"]);
    copy.ok(&["next"]);
    copy.assert_live("Beta", 1);
    continuous(false);
    // One that is there is started, though the song has more slides.
    for by in ["sp", "the window", "a page"] {
        copy.ok(&["playlist", "go", "Alpha", "1"]);
        copy.ok(&["clear", "media"]);
        assert_eq!(copy.status()["media"], Value::Null);
        copy.ok(&["playlist", "go", "4"]);
        assert_eq!(next_line().as_deref(), Some("Next: Here.png"));
        // A page that hadn't heard the picture is off wouldn't put it on again.
        {
            let (socket, id) = &mut *socket.borrow_mut();
            page.catch_up(socket, id);
        }
        assert!(!press(by, "next", "4"));
        assert_eq!(copy.status()["media"], "Here.png", "Next from {by} starts the picture");
    }
    copy.quit().assert_clean(&run);
}

/// A service with a picture and a media playlist among its songs, to press Next and Previous in
/// from `sp`, the window's menu and a remote page: 1 Morning Field (3 slides), 2 Harbour Lamp (2),
/// 3 Psalm 117 (2 verses), 4 Garden.png, 5 Quiet River (2), 6 Welcome (a media playlist), 7 a
/// placeholder, 8 Last Light (2).
struct PicturesAmongSongs<'c, 'r> {
    copy: &'c Copy<'r>,
    page: remote::Page,
    socket: std::cell::RefCell<(remote::Socket, u64)>,
    token: String,
}

impl<'c, 'r> PicturesAmongSongs<'c, 'r> {
    const WAYS: [&'static str; 3] = ["sp", "the window", "a page"];

    fn new(run: &Run, copy: &'c Copy<'r>) -> Self {
        for (song, words) in [
            ("Morning Field", "One\n\nTwo\n\nThree"),
            ("Harbour Lamp", "One\n\nTwo"),
            ("Quiet River", "One\n\nTwo"),
            ("Last Light", "One\n\nTwo"),
        ] {
            copy.ok(&["song", "new", song, "--words", words]);
        }
        for picture in ["Garden.png", "Loop one.png", "Loop two.png"] {
            let file = run.file(picture);
            write_png(&file, [200, 40, 30]);
            copy.ok(&["media", "add", &file.to_string_lossy()]);
        }
        copy.ok(&["media-playlist", "new", "Welcome"]);
        copy.ok(&["media-playlist", "add", "Loop one.png", "Loop two.png", "to", "Welcome"]);
        copy.ok(&["media-playlist", "seconds", "Welcome", "3600"]);
        copy.ok(&["bible", "rows", "KJV"]);
        copy.ok(&["playlist", "new", "Sunday"]);
        copy.ok(&["playlist", "open", "Sunday"]);
        copy.ok(&["playlist", "add", "Morning Field"]);
        copy.ok(&["playlist", "add", "Harbour Lamp"]);
        copy.ok(&["playlist", "passage", "Psalm 117:1-2", "in", "Sunday"]);
        copy.ok(&["playlist", "media", "Garden.png"]);
        copy.ok(&["playlist", "add", "Quiet River"]);
        copy.ok(&["playlist", "media-playlist", "Welcome"]);
        copy.ok(&["playlist", "placeholder", "Sermon"]);
        copy.ok(&["playlist", "add", "Last Light"]);
        // Has the Bible read, as the page does when it is opened.
        copy.ok(&["bible", "text", "Psalm 117:1"]);
        let (page, socket, _, token) = page_for_confirmation_test(copy);
        PicturesAmongSongs { copy, page, socket: std::cell::RefCell::new((socket, 0)), token }
    }

    /// Presses `next` or `previous` one of the `WAYS`, a page's aimed at `item`: what the reply
    /// said, but for the window's menu. The page has first heard all that has happened.
    fn press(&self, by: &str, word: &str, item: &str) -> Option<String> {
        // By `sp` and the window too, or on a slow computer it is let go before its own turn.
        self.page.hear(&mut self.socket.borrow_mut().0);
        match by {
            "sp" => Some(self.copy.ok(&[word]).text),
            "the window" => {
                self.copy.ok(&["menu", if word == "next" { "NextSlide" } else { "PreviousSlide" }]);
                None
            }
            _ => {
                let (socket, id) = &mut *self.socket.borrow_mut();
                self.page.catch_up(socket, id);
                *id += 1;
                let said = self.page.command(socket, *id, &[word, "--aim", item]);
                assert_eq!(said["ok"], true, "{word} --aim {item}: {said}");
                Some(said["text"].as_str().unwrap_or_default().to_owned())
            }
        }
    }

    /// The line that says what Next will do.
    fn line(&self) -> Option<String> {
        let said = self.copy.ok(&["status"]).text;
        said.lines().find(|line| line.starts_with("Next:")).map(str::to_owned)
    }

    /// Asserts the slide on screen, and the picture or the media playlist's picture behind it.
    fn assert_up(&self, slide: Option<(&str, u64)>, media: &str, what: &str) {
        self.page.hear(&mut self.socket.borrow_mut().0);
        let slide = slide.map(|(song, slide)| (song.to_owned(), slide));
        assert_eq!((self.copy.live(), self.copy.status()["media"].clone()), (slide, media.into()), "{what}");
    }
}

/// With words on screen, Next puts an opened picture or media playlist on behind them, once; from
/// then on Next and Previous go on in the words, and with Continuous on into the items after and
/// before, while it stays on. With Continuous off they stop at the song's end and say why. (Every
/// Next used to put the same picture on again.)
#[test]
fn next_goes_on_with_the_words_once_an_opened_picture_is_on_behind_them() {
    let Some(run) = Run::new("next_goes_on_with_the_words_once_an_opened_picture_is_on_behind_them") else { return };
    let copy = run.start(&[]);
    let service = PicturesAmongSongs::new(&run, &copy);
    let psalm = "Psalms 117:1-2";
    for (item, media, title) in [("4", "Garden.png", "Garden.png"), ("6", "Loop one.png", "Welcome")] {
        for by in PicturesAmongSongs::WAYS {
            let what = |then: &str| format!("{title} open, {by}: {then}");
            let picture_on = |slide: &str| {
                copy.ok(&["clear", "media"]);
                copy.ok(&["playlist", "go", "Harbour Lamp", slide]);
                copy.ok(&["playlist", "go", item]);
                assert_eq!(service.line(), Some(format!("Next: {title}")), "{}", what("not on yet"));
                service.press(by, "next", item);
            };
            copy.ok(&["continuous", "on"]);
            picture_on("1");
            service.assert_up(Some(("Harbour Lamp", 1)), media, &what("the first Next puts it on"));
            let line = service.line();
            assert!(line.as_ref().is_some_and(|line| line.ends_with('2')), "{}: {line:?}", what("the line"));
            service.press(by, "next", item);
            service.assert_up(Some(("Harbour Lamp", 2)), media, &what("the second goes on in the song"));
            assert_eq!(service.line(), Some(format!("Next: {psalm}, slide 1")), "{}", what("the line at its end"));
            service.press(by, "previous", item);
            service.assert_up(Some(("Harbour Lamp", 1)), media, &what("Previous goes back in it"));
            service.press(by, "previous", item);
            service.assert_up(Some(("Morning Field", 3)), media, &what("and into the song before"));
            picture_on("2");
            service.press(by, "next", item);
            service.assert_up(Some((psalm, 1)), media, &what("from the song's end into the reading"));
            copy.ok(&["view", "service"]);

            copy.ok(&["continuous", "off"]);
            picture_on("2");
            assert_eq!(service.line().as_deref(), Some("Next: nothing \u{2014} Continuous is off"), "{}", what("off"));
            let said = service.press(by, "next", item);
            service.assert_up(Some(("Harbour Lamp", 2)), media, &what("Continuous off, at the end"));
            let why = "That is the last slide of Harbour Lamp, and Continuous is off.";
            assert!(said.as_ref().is_none_or(|said| said.contains(why)), "{}: {said:?}", what("why"));
        }
    }
    copy.quit().assert_clean(&run);
}

/// With no words on screen, Next puts an opened picture or media playlist on, and the next one goes
/// on to the song after it, Previous to the end of the reading or song before it, with it still on
/// behind. With Continuous off it stays, and a command's reply says why. Taken off again, it is
/// what Next puts on. The "Next:" line and a page's `next` say so each time.
#[test]
fn next_goes_on_from_an_opened_picture_once_it_is_on_with_no_words() {
    let Some(run) = Run::new("next_goes_on_from_an_opened_picture_once_it_is_on_with_no_words") else { return };
    let copy = run.start(&[]);
    let service = PicturesAmongSongs::new(&run, &copy);
    let mut phone = AimingPage::new(&service.page, &service.token);
    let cases = [
        ("4", "Garden.png", "Garden.png", ("Quiet River", 1), ("Psalms 117:1-2", 2)),
        ("6", "Loop one.png", "Welcome", ("Last Light", 1), ("Quiet River", 2)),
    ];
    for (item, media, title, after, before) in cases {
        for by in PicturesAmongSongs::WAYS {
            let what = |then: &str| format!("{title} open, {by}: {then}");
            // What the reply says is on screen.
            let of = if title == media { "" } else { ", of the media playlist Welcome" };
            let up = format!("On screen: {media}{of}.");
            let picture_on = || {
                copy.ok(&["view", "service"]);
                copy.ok(&["clear", "all"]);
                // Another first: a song a page put up leads Next until another item is opened.
                copy.ok(&["playlist", "go", "1"]);
                copy.ok(&["playlist", "go", item]);
                assert_eq!(service.line(), Some(format!("Next: {title}")), "{}", what("not on yet"));
                let said = service.press(by, "next", item);
                service.assert_up(None, media, &what("the first Next puts it on"));
                assert!(said.as_ref().is_none_or(|said| *said == up), "{}: {said:?}", what("the reply"));
            };
            copy.ok(&["continuous", "on"]);
            picture_on();
            assert_eq!(service.line(), Some(format!("Next: {}, slide 1", after.0)), "{}", what("the line"));
            phone.until("what comes after it", |parts| parts["live"]["next"]["title"] == after.0);
            service.press(by, "next", item);
            service.assert_up(Some(after), media, &what("the second goes on to what follows"));
            picture_on();
            service.press(by, "previous", item);
            service.assert_up(Some(before), media, &what("Previous goes to what comes before"));

            copy.ok(&["continuous", "off"]);
            picture_on();
            assert_eq!(service.line().as_deref(), Some("Next: nothing \u{2014} Continuous is off"), "{}", what("off"));
            let end = serde_json::json!({"kind": "end", "of": "item"});
            phone.until("the end", |parts| parts["live"]["next"] == end);
            for word in ["next", "previous"] {
                let said = service.press(by, word, item);
                service.assert_up(None, media, &what("Continuous off"));
                let why = format!("Continuous is off. {up}");
                assert!(said.as_ref().is_none_or(|said| *said == why), "{}: {said:?}", what(word));
            }
            copy.ok(&["clear", "media"]);
            assert_eq!(service.line(), Some(format!("Next: {title}")), "{}", what("taken off"));
            phone.until("it to be next again", |parts| parts["live"]["next"].is_null());
            service.press(by, "next", item);
            service.assert_up(None, media, &what("put on again"));
        }
    }
    // One that plays on the Announcements layer is named too.
    copy.ok(&["clear", "all"]);
    copy.ok(&["announce", "media", "Garden.png"]);
    copy.ok(&["playlist", "go", "1"]);
    copy.ok(&["playlist", "go", "4"]);
    for by in ["sp", "a page"] {
        let said = service.press(by, "next", "4");
        assert_eq!(said.as_deref(), Some("On the Announcements layer: Garden.png."), "{by}");
    }
    copy.quit().assert_clean(&run);
}

/// Words cleared while an opened picture or media playlist is on behind them (for an instrumental):
/// Next and Previous go on in their song, Continuous on or off, and the line and a page say so; from
/// its last slide Next is on from the later of the song and the picture, and back from its first,
/// Previous is on from the earlier. So it is where a macro cleared them, in a reading of the
/// playlist, in the second of a song that is there twice, and after the media playlist went on to
/// its next picture.
#[test]
fn next_goes_on_with_words_cleared_over_an_opened_picture() {
    let Some(run) = Run::new("next_goes_on_with_words_cleared_over_an_opened_picture") else { return };
    let copy = run.start(&[]);
    let service = PicturesAmongSongs::new(&run, &copy);
    let mut phone = AimingPage::new(&service.page, &service.token);
    copy.ok(&["macro", "new", "Instrumental"]);
    copy.ok(&["macro", "add", "Instrumental", "clear", "slide"]);
    // The song's slide on, the picture opened and put on behind it, and the words cleared.
    let cleared = |song: &str, slide: &str, item: &str, clear: &[&str]| {
        copy.ok(&["view", "service"]);
        copy.ok(&["clear", "all"]);
        copy.ok(&["playlist", "go", song, slide]);
        copy.ok(&["playlist", "go", item]);
        copy.ok(&["next"]);
        copy.ok(clear);
        copy.wait_for("the words cleared", Duration::from_secs(10), |status| status["live"].is_null());
    };
    let (by_hand, by_macro): (&[&str], &[&str]) = (&["clear", "slide"], &["macro", "run", "Instrumental"]);
    let field = |slide| Some(("Morning Field", slide));
    // Moved to the top of the playlist, the picture has Quiet River after it, at `below`.
    for (item, media, after, below) in
        [("4", "Garden.png", ("Quiet River", 1), "5"), ("6", "Loop one.png", ("Last Light", 1), "6")]
    {
        for by in PicturesAmongSongs::WAYS {
            let what = |then: &str| format!("{media} open, {by}: {then}");
            for (continuous, clear) in [("on", by_hand), ("off", by_macro)] {
                copy.ok(&["continuous", continuous]);
                cleared("1", "1", item, clear);
                service.assert_up(None, media, &what("the words cleared over it"));
                let line = service.line();
                assert!(line.as_ref().is_some_and(|line| line.ends_with('2')), "{}: {line:?}", what("the line"));
                phone.until("the song's next slide", |parts| {
                    let next = &parts["live"]["next"];
                    next["title"] == "Morning Field" && next["words"] == "Two"
                });
                service.press(by, "next", item);
                service.assert_up(field(2), media, &what("on in the song"));
                copy.ok(clear);
                copy.wait_for("cleared again", Duration::from_secs(10), |status| status["live"].is_null());
                service.press(by, "previous", item);
                service.assert_up(field(1), media, &what("back in it"));
            }
            cleared("1", "3", item, by_hand);
            assert_eq!(service.line().as_deref(), Some("Next: nothing \u{2014} Continuous is off"), "{}", what("off"));
            service.press(by, "next", item);
            service.assert_up(None, media, &what("its last slide, Continuous off"));
            copy.ok(&["continuous", "on"]);
            service.press(by, "next", item);
            service.assert_up(Some(after), media, &what("from its last slide, on from the picture"));
            cleared("3", "1", item, by_hand);
            service.press(by, "previous", item);
            service.assert_up(Some(("Harbour Lamp", 2)), media, &what("from its first, back to the song before it"));
            copy.ok(&["playlist", "move", item, "to", "1"]);
            for (continuous, then) in [("off", None), ("on", Some(("Last Light", 1)))] {
                copy.ok(&["continuous", continuous]);
                cleared(below, "2", "1", by_hand);
                service.press(by, "next", "1");
                service.assert_up(then, media, &what("above the song, never back to an earlier one"));
            }
            copy.ok(&["playlist", "move", "1", "to", item]);
        }
    }
    cleared("3", "1", "4", by_hand);
    copy.ok(&["next"]);
    service.assert_up(Some(("Psalms 117:1-2", 2)), "Garden.png", "a reading of the playlist");
    // The song a second time, at the end: it goes on there, and then ends the playlist.
    copy.ok(&["playlist", "add", "Morning Field"]);
    cleared("9", "2", "4", by_hand);
    copy.ok(&["next"]);
    service.assert_up(field(3), "Garden.png", "the second Morning Field");
    assert_eq!(service.line().as_deref(), Some("Next: nothing \u{2014} end of the playlist"));
    // The media playlist goes on to its next picture meanwhile.
    cleared("1", "1", "6", by_hand);
    copy.ok(&["media-playlist", "seconds", "Welcome", "1"]);
    copy.wait_for("its next picture", Duration::from_secs(30), |status| status["media"] == "Loop two.png");
    copy.ok(&["media-playlist", "seconds", "Welcome", "3600"]);
    copy.ok(&["next"]);
    assert_eq!(copy.live(), Some(("Morning Field".to_owned(), 2)), "after the media playlist went on");
    copy.quit().assert_clean(&run);
}

/// Words hidden (Hide the Words) over an opened picture that is on screen: Next goes on in their song
/// and brings the words back, by each of the ways, also aimed at the picture. Only a key hides them,
/// and a test has no keyboard: the copy is a run that saves a picture of the window, which hides them
/// for it once a slide is on, and is quit long before it would save one.
#[test]
fn next_goes_on_with_words_hidden_over_an_opened_picture() {
    let Some(run) = Run::new("next_goes_on_with_words_hidden_over_an_opened_picture") else { return };
    let copy = run.start(&[]);
    PicturesAmongSongs::new(&run, &copy);
    copy.quit().assert_clean(&run);
    let picture = run.file("never saved.png");
    for by in PicturesAmongSongs::WAYS {
        let hiding = [
            // Morning Field chosen, its first slide on over Garden.png, and the words hidden.
            ("SOFTPRESENTER_OPEN_ITEM", "0"),
            ("SOFTPRESENTER_CAPTURE_SLIDE", "1"),
            ("SOFTPRESENTER_CAPTURE_HIDE_WORDS", "1"),
            ("SOFTPRESENTER_CAPTURE_AFTER", "600"),
        ];
        let (child, err) = run.spawn_with(&["--capture-home", &picture.to_string_lossy()], &hiding);
        let mut copy = Copy { run: &run, child, exit: None, err };
        copy.wait_until_it_answers();
        let hidden = || copy.ok(&["status"]).text.contains("(words hidden)");
        wait_until(&run, "the words hidden", Duration::from_secs(60), hidden);
        copy.ok(&["playlist", "open", "Sunday"]);
        copy.ok(&["playlist", "go", "4"]);
        copy.assert_live("Morning Field", 1);
        assert_eq!(copy.status()["media"], "Garden.png");
        assert!(hidden(), "still, with the picture opened");
        let (page, socket, _, token) = page_for_confirmation_test(&copy);
        let service = PicturesAmongSongs { copy: &copy, page, socket: std::cell::RefCell::new((socket, 0)), token };
        service.press(by, "next", "4");
        service.assert_up(Some(("Morning Field", 2)), "Garden.png", by);
        assert!(!hidden(), "{by}: the words are back");
        copy.quit().assert_clean(&run);
    }
}

/// A song's words cleared over a video that has ended, and the video's row clicked again, with another
/// row clicked before or not: opening only lines up, so Next goes on in the song. What asks for the
/// video itself starts it: Enter (`go --aim ITEM` starts an item as Enter does), and a click on its
/// tile, which `media show` stands for; Next is then on from the video.
#[test]
fn an_ended_videos_row_opened_again_leaves_next_in_the_song_and_enter_or_its_tile_starts_it() {
    let name = "an_ended_videos_row_opened_again_leaves_next_in_the_song_and_enter_or_its_tile_starts_it";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = video_of_length(&run, name, "Walk-in.mkv", 3) else { return };
    let click = run.file("Open this item");
    let copy = run.start(&[("SOFTPRESENTER_OPEN_ITEM_WHEN", &click.to_string_lossy())]);
    let service = PicturesAmongSongs::new(&run, &copy);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    copy.ok(&["playlist", "media", "Walk-in.mkv"]);
    copy.ok(&["song", "new", "Closing", "--words", "One\n\nTwo"]);
    copy.ok(&["playlist", "add", "Closing"]);
    copy.ok(&["continuous", "on"]);
    let click_row = |item: usize| {
        std::fs::write(&click, (item - 1).to_string()).expect("the click");
        copy.wait_for("the row to be opened", Duration::from_secs(20), |status| {
            status["playlist"]["item"] == item && !click.exists()
        });
    };
    // Morning Field's first slide on, the video behind it, the words cleared, the video at its end,
    // and its row clicked again.
    let ended_and_opened = |another_first: bool| {
        copy.ok(&["clear", "all"]);
        copy.ok(&["playlist", "go", "1", "1"]);
        copy.ok(&["playlist", "go", "9", "1"]);
        copy.ok(&["video", "pause"]);
        copy.ok(&["video", "end", "clear"]);
        copy.ok(&["clear", "slide"]);
        copy.ok(&["video", "play"]);
        copy.wait_for("the video off at its end", Duration::from_secs(30), |status| status["media"].is_null());
        if another_first {
            click_row(5);
        }
        click_row(9);
        assert_eq!(copy.live(), None, "opening puts nothing on");
        assert!(copy.status()["media"].is_null(), "nor the video");
    };
    for another_first in [false, true] {
        for by in PicturesAmongSongs::WAYS {
            let what = format!("another row clicked before: {another_first}, {by}");
            ended_and_opened(another_first);
            let line = service.line();
            assert!(line.as_ref().is_some_and(|line| line.ends_with('2')), "{what}: {line:?}");
            service.press(by, "next", "9");
            assert_eq!(copy.live(), Some(("Morning Field".to_owned(), 2)), "{what}: on in the song");
            assert!(copy.status()["media"].is_null(), "{what}: the video isn't started again");
        }
        for start in [&["go", "--aim", "9"][..], &["media", "show", "Walk-in.mkv"]] {
            let what = format!("another row clicked before: {another_first}, {start:?}");
            ended_and_opened(another_first);
            copy.ok(start);
            copy.ok(&["video", "pause"]);
            assert_eq!(copy.status()["media"], "Walk-in.mkv", "{what}: the video is started");
            assert_eq!(copy.live(), None, "{what}: by itself");
            service.press("sp", "next", "9");
            assert_eq!(copy.live(), Some(("Closing".to_owned(), 1)), "{what}: Next is on from the video");
        }
    }
    copy.quit().assert_clean(&run);
}

/// Words cleared over an opened picture, video or media playlist that then comes off by itself
/// (Clear Media, or a video at its end): Next and Previous go on in their song, as while it was up,
/// and it isn't started again; from the last slide it is on from the later of the two. The line, and
/// what a page is told, say so.
#[test]
fn next_goes_on_in_the_song_once_what_its_words_were_cleared_over_is_off() {
    let name = "next_goes_on_in_the_song_once_what_its_words_were_cleared_over_is_off";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[]);
    let service = PicturesAmongSongs::new(&run, &copy);
    let mut phone = AimingPage::new(&service.page, &service.token);
    let mut items = vec![("4", "", "Quiet River"), ("6", "", "Last Light")];
    if let Some(video) = video_of_length(&run, name, "Walk-in.mkv", 2) {
        copy.ok(&["media", "add", &video.to_string_lossy()]);
        copy.ok(&["playlist", "media", "Walk-in.mkv"]);
        copy.ok(&["song", "new", "Closing", "--words", "One\n\nTwo"]);
        copy.ok(&["playlist", "add", "Closing"]);
        items.extend([("9", "clear", "Closing"), ("9", "next", "Closing")]);
    }
    let nothing_up = || {
        let status = copy.status();
        assert!(status["live"].is_null() && status["media"].is_null(), "{status}");
    };
    for (item, at_its_end, after) in items {
        // The song's slide on, the item put on behind it, the words cleared, and the item off.
        let off = |slide: &str| {
            copy.ok(&["view", "service"]);
            copy.ok(&["clear", "all"]);
            copy.ok(&["playlist", "go", "1", slide]);
            copy.ok(&["playlist", "go", item, "1"]);
            if at_its_end.is_empty() {
                copy.ok(&["clear", "slide"]);
                copy.ok(&["clear", "media"]);
            } else {
                copy.ok(&["video", "pause"]);
                copy.ok(&["video", "end", at_its_end]);
                copy.ok(&["clear", "slide"]);
                copy.ok(&["video", "play"]);
                copy.wait_for("the video off at its end", Duration::from_secs(30), |status| status["media"].is_null());
            }
            nothing_up();
        };
        for by in PicturesAmongSongs::WAYS {
            let what = |then: &str| format!("item {item} {at_its_end}, {by}: {then}");
            let up = |song: &str, slide: u64, then: &str| {
                assert_eq!(copy.live(), Some((song.to_owned(), slide)), "{}", what(then));
                assert!(copy.status()["media"].is_null(), "{}: it isn't put on again", what(then));
            };
            copy.ok(&["continuous", "on"]);
            off("1");
            let line = service.line();
            assert!(line.as_ref().is_some_and(|line| line.ends_with('2')), "{}: {line:?}", what("the line"));
            phone.until("the song's next slide", |parts| {
                let live = &parts["live"];
                live["last_item"] == item.parse::<u64>().unwrap()
                    && live["next"]["title"] == "Morning Field"
                    && live["next"]["words"] == "Two"
            });
            service.press(by, "next", item);
            up("Morning Field", 2, "on in the song");
            off("2");
            service.press(by, "previous", item);
            up("Morning Field", 1, "back in it");
            off("3");
            service.press(by, "next", item);
            up(after, 1, "from its last slide");
        }
    }
    copy.quit().assert_clean(&run);
}

/// A song or reading from outside the playlist whose words were cleared over an opened picture or
/// media playlist is gone on with too, with that on still or off again; from its last slide it is on
/// from the picture.
#[test]
fn next_goes_on_in_a_song_from_outside_the_playlist_cleared_over_an_opened_picture() {
    let name = "next_goes_on_in_a_song_from_outside_the_playlist_cleared_over_an_opened_picture";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[]);
    let service = PicturesAmongSongs::new(&run, &copy);
    let mut phone = AimingPage::new(&service.page, &service.token);
    copy.ok(&["song", "new", "Evening Star", "--words", "One\n\nTwo"]);
    copy.ok(&["continuous", "on"]);
    let song: &[&str] = &["go", "Evening Star", "1"];
    // A psalm of three verses, from its second.
    let reading: &[&str] = &["bible", "Psalm 134:2", "--show"];
    for (item, media, after) in [("4", "Garden.png", "Quiet River"), ("6", "Loop one.png", "Last Light")] {
        for (show, title, next) in [(song, "Evening Star", 2), (reading, "Psalms 134", 3)] {
            for (by, off) in PicturesAmongSongs::WAYS.into_iter().zip([false, true, false]) {
                let what = |then: &str| format!("{title} over {media} (off again: {off}), {by}: {then}");
                let up = if off { Value::Null } else { media.into() };
                let clear = || {
                    copy.ok(&["clear", "slide"]);
                    if off {
                        copy.ok(&["clear", "media"]);
                    }
                };
                let now = || (copy.live(), copy.status()["media"].clone());
                copy.ok(&["view", "service"]);
                copy.ok(&["clear", "all"]);
                copy.ok(&["playlist", "go", "1"]);
                copy.ok(&["playlist", "go", item, "1"]);
                copy.ok(show);
                clear();
                phone.until("the item to go on from", |parts| {
                    parts["live"]["live"].is_null() && parts["live"]["last_item"] == item.parse::<u64>().unwrap()
                });
                service.press(by, "next", item);
                let live = copy.live().map(|(song, slide)| (song.starts_with(title), slide));
                assert_eq!((live, now().1), (Some((true, next)), up.clone()), "{}", what("on in it"));
                if off {
                    continue;
                }
                clear();
                service.press(by, "next", item);
                assert_eq!(now(), (Some((after.to_owned(), 1)), up), "{}", what("from its last slide"));
            }
        }
    }
    copy.quit().assert_clean(&run);
}

/// The words cleared are forgotten, and Next is on from the picture, once everything has been
/// cleared or another put on in its place, and when the song is gone; so it is when they were cleared
/// before the picture came on.
#[test]
fn next_goes_on_from_an_opened_picture_where_no_words_were_cleared_over_it() {
    let name = "next_goes_on_from_an_opened_picture_where_no_words_were_cleared_over_it";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[]);
    let service = PicturesAmongSongs::new(&run, &copy);
    copy.ok(&["continuous", "on"]);
    let garden = |step: &[&str]| {
        copy.ok(&["view", "service"]);
        copy.ok(&["clear", "all"]);
        copy.ok(step);
        copy.ok(&["playlist", "go", "4", "1"]);
        copy.ok(&["clear", "slide"]);
        service.assert_up(None, "Garden.png", &format!("{step:?}, its words cleared"));
    };
    let field: &[&str] = &["playlist", "go", "1", "1"];
    let goes_on_to = |after: &str, media: &str, what: &str| {
        copy.ok(&["next"]);
        service.assert_up(Some((after, 1)), media, what);
    };
    // Clear Media first leaves Next in the song; Clear All then has it forgotten all the same, and so
    // has the picture put on again.
    for clear in [&["all"][..], &["media", "all"]] {
        garden(field);
        for layer in clear {
            copy.ok(&["clear", layer]);
        }
        copy.ok(&["next"]);
        service.assert_up(None, "Garden.png", &format!("clear {clear:?}, put on again"));
        goes_on_to("Quiet River", "Garden.png", &format!("clear {clear:?}"));
    }
    garden(field);
    copy.ok(&["clear", "media"]);
    copy.ok(&["playlist", "go", "4", "1"]);
    goes_on_to("Quiet River", "Garden.png", "the picture off, and put on again");
    garden(field);
    copy.ok(&["playlist", "go", "6", "1"]);
    goes_on_to("Last Light", "Loop one.png", "a media playlist put on in its place");
    garden(field);
    copy.ok(&["playlist", "go", "6", "1"]);
    copy.ok(&["playlist", "go", "4", "1"]);
    goes_on_to("Quiet River", "Garden.png", "and the picture again");
    copy.ok(&["clear", "all"]);
    copy.ok(field);
    copy.ok(&["clear", "slide"]);
    copy.ok(&["playlist", "go", "4", "1"]);
    goes_on_to("Quiet River", "Garden.png", "cleared before the picture came on");
    garden(field);
    copy.ok(&["song", "delete", "Morning Field", "--yes"]);
    copy.ok(&["next"]);
    service.assert_up(Some(("Quiet River", 1)), "Garden.png", "the song deleted");
    copy.quit().assert_clean(&run);
}

/// A picture of the playlist opened while a media playlist going round shows it: it is on screen, so
/// Next goes on from it, in the words or to what follows it, and the media playlist stays as it is.
/// Once the media playlist has gone on to another picture, Next puts it on, and then goes on.
#[test]
fn next_goes_on_from_an_opened_picture_that_a_media_playlist_shows() {
    let Some(run) = Run::new("next_goes_on_from_an_opened_picture_that_a_media_playlist_shows") else { return };
    let copy = run.start(&[]);
    let service = PicturesAmongSongs::new(&run, &copy);
    let mut phone = AimingPage::new(&service.page, &service.token);
    // The media playlist's first picture is an item of its own too, before Quiet River.
    copy.ok(&["playlist", "media", "Loop one.png"]);
    copy.ok(&["playlist", "move", "9", "to", "5"]);
    let going_round = |words: Option<&str>| {
        copy.ok(&["clear", "all"]);
        if let Some(slide) = words {
            copy.ok(&["playlist", "go", "Morning Field", slide]);
        } else {
            copy.ok(&["playlist", "go", "1"]);
        }
        copy.ok(&["media-playlist", "play", "Welcome"]);
        copy.ok(&["playlist", "go", "5"]);
    };
    let playing = || copy.status()["media_playlist"].clone();
    for by in PicturesAmongSongs::WAYS {
        let what = |then: &str| format!("{by}: {then}");
        copy.ok(&["continuous", "on"]);
        going_round(None);
        assert_eq!(service.line().as_deref(), Some("Next: Quiet River, slide 1"), "{}", what("the line"));
        phone.until("what comes after it", |parts| parts["live"]["next"]["title"] == "Quiet River");
        service.press(by, "next", "5");
        service.assert_up(Some(("Quiet River", 1)), "Loop one.png", &what("on to what follows it"));
        assert_eq!(playing(), "Welcome", "{}", what("still going round"));
        going_round(None);
        service.press(by, "previous", "5");
        service.assert_up(Some(("Psalms 117:1-2", 2)), "Loop one.png", &what("back to what is before it"));
        copy.ok(&["view", "service"]);
        going_round(Some("1"));
        service.press(by, "next", "5");
        service.assert_up(Some(("Morning Field", 2)), "Loop one.png", &what("on in the words"));

        copy.ok(&["continuous", "off"]);
        going_round(None);
        let said = service.press(by, "next", "5");
        service.assert_up(None, "Loop one.png", &what("Continuous off"));
        let why = "Continuous is off. On screen: Loop one.png, of the media playlist Welcome.";
        assert!(said.as_ref().is_none_or(|said| said == why), "{}: {said:?}", what("why"));
    }
    copy.ok(&["continuous", "on"]);
    going_round(None);
    copy.ok(&["media-playlist", "seconds", "Welcome", "4"]);
    copy.wait_for("its next picture", Duration::from_secs(30), |status| status["media"] == "Loop two.png");
    copy.ok(&["media-playlist", "seconds", "Welcome", "3600"]);
    copy.ok(&["next"]);
    service.assert_up(None, "Loop one.png", "put on, once it was no longer there");
    copy.ok(&["next"]);
    service.assert_up(Some(("Quiet River", 1)), "Loop one.png", "and gone on from");
    copy.quit().assert_clean(&run);
}

/// A reading from outside the playlist over an opened picture that is on already: at its last verse
/// the item lined up comes, and that one is up, so Next goes on from it, to the song after it. With
/// Continuous off the reading stays. From `sp`, the window's menu, and a page: its bare Next (nothing
/// lined up on it) and one aimed at the picture.
#[test]
fn at_a_readings_last_verse_next_goes_on_from_an_opened_picture_that_is_on() {
    let name = "at_a_readings_last_verse_next_goes_on_from_an_opened_picture_that_is_on";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[]);
    let service = PicturesAmongSongs::new(&run, &copy);
    let mut phone = AimingPage::new(&service.page, &service.token);
    let reading = ("John 3:1-36", 36);
    let last_verse = |item: &str| {
        copy.ok(&["view", "service"]);
        copy.ok(&["clear", "all"]);
        copy.ok(&["playlist", "go", "1"]);
        copy.ok(&["playlist", "go", item, "1"]);
        copy.ok(&["bible", "John 3:36", "--show"]);
        copy.assert_live(reading.0, reading.1);
    };
    for (item, media, after) in [("4", "Garden.png", "Quiet River"), ("6", "Loop one.png", "Last Light")] {
        for by in ["sp", "the window", "a page", "a page, bare"] {
            let what = |then: &str| format!("{media} open, {by}: {then}");
            let press = |phone: &mut AimingPage| match by {
                "a page, bare" => Some(phone.ask(&["next"])["text"].as_str().unwrap_or_default().to_owned()),
                by => service.press(by, "next", item),
            };
            copy.ok(&["continuous", "on"]);
            last_verse(item);
            assert_eq!(service.line(), Some(format!("Next: {after}, slide 1")), "{}", what("the line"));
            phone.until("the song after the picture", |parts| parts["live"]["next"]["title"] == after);
            press(&mut phone);
            service.assert_up(Some((after, 1)), media, &what("on from the picture"));

            copy.ok(&["continuous", "off"]);
            last_verse(item);
            let end = serde_json::json!({"kind": "end", "of": "item"});
            phone.until("the end", |parts| parts["live"]["next"] == end && parts["live"]["live"]["slide"] == 36);
            let said = press(&mut phone);
            service.assert_up(Some(reading), media, &what("Continuous off"));
            assert!(said.as_ref().is_none_or(|said| said.starts_with("That is the last slide.")), "{said:?}");
        }
    }
    copy.quit().assert_clean(&run);
}

/// A reading stepped through from a page, to its last verse and past it, with the Service view or the
/// Bible page open at the computer. At its end a page with a song lined up starts that song, and one
/// with nothing lined up does what the computer's Next does: it starts the item open there in the
/// Service view, and stays with the Bible page open. Staying is always said to be an end (`at_end`),
/// so a page never waits for what that press does; so it is before the first verse.
#[test]
fn a_page_steps_through_a_reading_to_its_end_and_is_told_so() {
    let Some(run) = Run::new("a_page_steps_through_a_reading_to_its_end_and_is_told_so") else { return };
    let copy = run.start(&[]);
    let service = PicturesAmongSongs::new(&run, &copy);
    let mut phone = AimingPage::new(&service.page, &service.token);
    let psalm = "Psalms 117:1-2";
    for view in ["service", "bible"] {
        for lined_up in [false, true] {
            let what = format!("the {view} view, a song lined up on the page: {lined_up}");
            copy.ok(&["clear", "all"]);
            copy.ok(&["view", "service"]);
            copy.ok(&["playlist", "go", "1"]);
            copy.ok(&["bible", "Psalm 117:1", "--show"]);
            copy.ok(&["view", view]);
            copy.assert_live(psalm, 1);
            phone.catch_up();
            let aim = phone.uid(8);
            let args = |key: &'static str| if lined_up { vec![key, "--aim", &aim] } else { vec![key] };
            let first = phone.ask(&args("previous"));
            assert_eq!(first["data"]["at_end"], true, "{what}: before the first verse: {first}");
            phone.ask(&args("next"));
            copy.assert_live(psalm, 2);
            let last = phone.ask(&args("next"));
            let (then, stays) = match (lined_up, view) {
                (true, _) => (("Last Light", 1), false),
                (false, "service") => (("Morning Field", 1), false),
                _ => ((psalm, 2), true),
            };
            copy.assert_live(then.0, then.1);
            assert_eq!(last["data"]["at_end"] == true, stays, "{what}: at the last verse: {last}");
        }
    }
    copy.quit().assert_clean(&run);
}

/// A page is told which item the show is on with no slide on screen (`last_item`): the item whose
/// words were last on, or an opened picture or media playlist that is up, where Next at the computer
/// goes on from. Aimed there, the page's Next does what the computer's does.
#[test]
fn a_page_is_told_the_opened_picture_next_goes_on_from() {
    let Some(run) = Run::new("a_page_is_told_the_opened_picture_next_goes_on_from") else { return };
    let copy = run.start(&[]);
    let service = PicturesAmongSongs::new(&run, &copy);
    let mut phone = AimingPage::new(&service.page, &service.token);
    copy.ok(&["continuous", "on"]);
    for (item, after) in [(4, "Quiet River"), (6, "Last Light")] {
        for by_page in [false, true] {
            // Harbour Lamp's last slide, the item put on behind it, and the words cleared: the reading
            // between them in the playlist is gone past.
            copy.ok(&["view", "service"]);
            copy.ok(&["clear", "all"]);
            copy.ok(&["playlist", "go", "2", "2"]);
            copy.ok(&["playlist", "go", &item.to_string(), "1"]);
            phone.until("the song's own item while it is on", |parts| parts["live"]["last_item"] == 2);
            copy.ok(&["clear", "slide"]);
            phone.until("the item Next goes on from", |parts| {
                parts["live"]["live"].is_null() && parts["live"]["last_item"] == item
            });
            assert_eq!(phone.parts["live"]["next"]["title"], after);
            if by_page {
                let at = phone.uid(phone.parts["live"]["last_item"].as_u64().expect("an item"));
                phone.send(&["next", "--aim", &at]);
            } else {
                copy.ok(&["next"]);
            }
            copy.assert_live(after, 1);
        }
    }
    // Taken off, the item whose words were last on is where the show is.
    copy.ok(&["clear", "all"]);
    copy.ok(&["playlist", "go", "2", "2"]);
    copy.ok(&["clear", "slide"]);
    copy.ok(&["playlist", "go", "4", "1"]);
    phone.until("the picture", |parts| parts["live"]["last_item"] == 4);
    copy.ok(&["clear", "media"]);
    phone.until("the song again", |parts| {
        parts["live"]["live"].is_null() && parts["media"]["showing"].is_null() && parts["live"]["last_item"] == 2
    });
    copy.quit().assert_clean(&run);
}

/// A page opened with the screen clear is told the item Next at the computer acts on (`next_item`):
/// one only lined up there, not the item last on screen. Aimed at it, its Next does the same. With a
/// library listed at the computer, or a header open, there is none.
#[test]
fn a_page_opened_with_the_screen_clear_is_told_the_item_lined_up_at_the_computer() {
    let name = "a_page_opened_with_the_screen_clear_is_told_the_item_lined_up_at_the_computer";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[]);
    let service = PicturesAmongSongs::new(&run, &copy);
    copy.ok(&["continuous", "on"]);
    let lined_up = || {
        copy.ok(&["playlist", "go", "8", "2"]);
        copy.ok(&["clear", "all"]);
        copy.ok(&["playlist", "go", "1"]);
    };
    lined_up();
    copy.ok(&["next"]);
    copy.assert_live("Morning Field", 1);
    lined_up();
    let mut phone = AimingPage::new(&service.page, &service.token);
    let live = &phone.parts["live"];
    assert_eq!((&live["last_item"], &live["next_item"]), (&8.into(), &1.into()), "{live}");
    assert_eq!(live["next"]["title"], "Morning Field", "{live}");
    phone.send(&["next", "--aim", &phone.uid(1)]);
    copy.assert_live("Morning Field", 1);
    // A placeholder can't start.
    copy.ok(&["clear", "all"]);
    copy.ok(&["playlist", "go", "7"]);
    phone.until("no item to start", |parts| parts["live"]["live"].is_null() && parts["live"]["next_item"].is_null());
    copy.quit().assert_clean(&run);
}

/// A page is told whether a video set to go on at its end does (`goes_on`): not with its own item
/// open, nor once Next went on from it, when it is only taken off.
#[test]
fn a_page_is_told_whether_a_video_goes_on_at_its_end() {
    let name = "a_page_is_told_whether_a_video_goes_on_at_its_end";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = video_of_length(&run, name, "Walk-in.mkv", 24) else { return };
    let copy = run.start(&[]);
    let service = PicturesAmongSongs::new(&run, &copy);
    let mut phone = AimingPage::new(&service.page, &service.token);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    copy.ok(&["playlist", "media", "Walk-in.mkv", "at", "1"]);
    copy.ok(&["continuous", "on"]);
    copy.ok(&["playlist", "go", "1", "1"]);
    copy.ok(&["video", "pause"]);
    let goes_on = |phone: &mut AimingPage, end: &str, on: bool| {
        phone.until(&format!("a video set to {end} that goes on: {on}"), |parts| {
            let video = &parts["media"]["video"];
            video["end_action"] == end && video["goes_on"] == on
        });
    };
    copy.ok(&["video", "end", "clear"]);
    goes_on(&mut phone, "clear", false);
    copy.ok(&["video", "end", "next"]);
    goes_on(&mut phone, "next", false);
    // Another item opened is what it goes on to.
    copy.ok(&["playlist", "go", "2"]);
    goes_on(&mut phone, "next", true);
    copy.ok(&["playlist", "go", "1"]);
    goes_on(&mut phone, "next", false);
    // Gone on from: the song is up, and the video's end moves it no further.
    copy.ok(&["next"]);
    copy.assert_live("Morning Field", 1);
    assert_eq!(copy.status()["playlist"]["item"], 2, "the song's item is the one open");
    goes_on(&mut phone, "next", false);
    copy.quit().assert_clean(&run);
}

/// Presses from a page that hasn't yet heard what the one before did, all aimed at the picture,
/// media playlist or video opened on it: the first puts it on, and the others go on from there, with
/// words on screen or none. It isn't started again.
#[test]
fn next_pressed_again_before_the_page_hears_goes_on_from_an_opened_picture() {
    let name = "next_pressed_again_before_the_page_hears_goes_on_from_an_opened_picture";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[]);
    let service = PicturesAmongSongs::new(&run, &copy);
    let mut items = vec![
        (4, "Garden.png", [("Quiet River", 1), ("Quiet River", 2)]),
        (6, "Loop one.png", [("Last Light", 1), ("Last Light", 2)]),
    ];
    if let Some(video) = video_of_length(&run, name, "Walk-in.mkv", 24) {
        copy.ok(&["media", "add", &video.to_string_lossy()]);
        copy.ok(&["playlist", "media", "Walk-in.mkv"]);
        copy.ok(&["song", "new", "Closing", "--words", "One\n\nTwo"]);
        copy.ok(&["playlist", "add", "Closing"]);
        items.push((9, "Walk-in.mkv", [("Closing", 1), ("Closing", 2)]));
    }
    copy.ok(&["continuous", "on"]);
    let mut phone = AimingPage::new(&service.page, &service.token);
    // A picture put on in place of a media playlist going round.
    copy.ok(&["clear", "all"]);
    copy.ok(&["playlist", "go", "6", "1"]);
    phone.catch_up();
    phone.press("next", 4);
    phone.press("next", 4);
    phone.catch_up();
    service.assert_up(Some(("Quiet River", 1)), "Garden.png", "a picture in place of a media playlist, Next twice");
    for (item, media, after) in items {
        for (presses, then) in [(1, None), (2, Some(after[0])), (3, Some(after[1]))] {
            copy.ok(&["clear", "all"]);
            phone.catch_up();
            for _ in 0..presses {
                phone.press("next", item);
            }
            phone.catch_up();
            service.assert_up(then, media, &format!("{media}, no words, Next {presses} times"));
        }
        for (presses, slide) in [(1, 1), (2, 2), (3, 3)] {
            copy.ok(&["clear", "all"]);
            copy.ok(&["playlist", "go", "Morning Field", "1"]);
            phone.catch_up();
            for _ in 0..presses {
                phone.press("next", item);
            }
            phone.catch_up();
            service.assert_up(
                Some(("Morning Field", slide)),
                media,
                &format!("{media}, words on, Next {presses} times"),
            );
        }
    }
    copy.quit().assert_clean(&run);
}

/// Next or Previous aimed at an opened picture, media playlist or video by a page that hasn't yet
/// heard that it has come off doesn't put it on again: it goes on as the page still said it would, or
/// in what has gone up since. A page that has heard puts it on.
#[test]
fn next_from_a_page_that_is_behind_never_puts_back_a_picture_that_has_just_left() {
    let name = "next_from_a_page_that_is_behind_never_puts_back_a_picture_that_has_just_left";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[]);
    let service = PicturesAmongSongs::new(&run, &copy);
    let mut items = vec![(4, "Garden.png", "Quiet River"), (6, "Loop one.png", "Last Light")];
    if let Some(video) = video_of_length(&run, name, "Walk-in.mkv", 24) {
        copy.ok(&["media", "add", &video.to_string_lossy()]);
        copy.ok(&["playlist", "media", "Walk-in.mkv"]);
        copy.ok(&["song", "new", "Closing", "--words", "One\n\nTwo"]);
        copy.ok(&["playlist", "add", "Closing"]);
        items.push((9, "Walk-in.mkv", "Closing"));
    }
    copy.ok(&["continuous", "on"]);
    let mut phone = AimingPage::new(&service.page, &service.token);
    for (item, media, after) in items {
        let on = |phone: &mut AimingPage| {
            copy.ok(&["clear", "all"]);
            // Its words cleared before the item went on: they aren't what Next goes on with.
            copy.ok(&["playlist", "go", "1", "1"]);
            copy.ok(&["clear", "slide"]);
            copy.ok(&["playlist", "go", &item.to_string(), "1"]);
            phone.catch_up();
            service.assert_up(None, media, "on by itself");
        };
        let media_now = || copy.status()["media"].clone();
        on(&mut phone);
        copy.ok(&["clear", "media"]);
        phone.press("next", item);
        phone.catch_up();
        assert_eq!((copy.live(), media_now()), (Some((after.to_owned(), 1)), Value::Null), "{media} off, unheard");
        // A song has gone up since.
        on(&mut phone);
        copy.ok(&["clear", "media"]);
        copy.ok(&["playlist", "go", "1", "1"]);
        phone.press("next", item);
        phone.catch_up();
        let field = Some(("Morning Field".to_owned(), 2));
        assert_eq!((copy.live(), media_now()), (field, Value::Null), "{media} off and a song on, unheard");
        // Heard of, it is what Next puts on, as at the computer.
        on(&mut phone);
        copy.ok(&["clear", "media"]);
        phone.catch_up();
        phone.press("next", item);
        phone.catch_up();
        service.assert_up(None, media, "put on again once the page knew");
    }
    // Another picture put on in its place: on from that one.
    copy.ok(&["clear", "all"]);
    copy.ok(&["playlist", "go", "4", "1"]);
    phone.catch_up();
    copy.ok(&["playlist", "go", "6", "1"]);
    phone.press("next", 4);
    phone.catch_up();
    service.assert_up(Some(("Last Light", 1)), "Loop one.png", "a media playlist in its place, unheard");
    copy.quit().assert_clean(&run);
}

/// A video input opened that isn't there is asked for all the same, words on screen or not: it may
/// be back in a moment, and Next must not move the words in its place. One that is there starts.
#[test]
fn next_asks_for_an_open_video_input_that_isnt_there_rather_than_going_past_it() {
    let Some(run) = Run::new("next_asks_for_an_open_video_input_that_isnt_there_rather_than_going_past_it") else {
        return;
    };
    std::fs::create_dir_all(&run.data).expect("the copy's data folder");
    let input = |position: usize, source: &str| serde_json::json!({"id": sp_model::Uuid::new_v4(), "position": position, "source": source});
    let saved = serde_json::json!({"entries": [], "ndi": [input(0, "PC (Lectern)"), input(1, "PC (Wide)")]});
    std::fs::write(run.data.join("media.json"), saved.to_string()).expect("the bin's file");
    let copy = run.start(&[("SOFTPRESENTER_NDI_FOUND", "PC (Lectern)")]);
    copy.ok(&["song", "new", "Alpha", "--words", "Line one\n\nLine two\n\nLine three"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "Alpha"]);
    copy.ok(&["playlist", "media", "Wide"]);
    copy.ok(&["playlist", "media", "Lectern"]);
    copy.ok(&["playlist", "go", "1", "1"]);
    copy.ok(&["playlist", "go", "2"]);
    assert!(!copy.ok(&["status"]).text.contains("Next:"), "it would be refused");
    for word in ["next", "previous"] {
        copy.refused(&[word], "Not found on the network");
        copy.assert_live("Alpha", 1);
    }
    copy.ok(&["playlist", "go", "3"]);
    assert!(copy.ok(&["status"]).text.contains("\nNext: Lectern\n"));
    copy.ok(&["next"]);
    assert_eq!(copy.status()["media"], "Lectern");
    copy.quit().assert_clean(&run);
}

/// A media playlist whose videos all can't play (their files written over with junk) never
/// races round, opening one after another: each is up as long as a picture (its still, or
/// nothing) before the next is tried, and once a whole round has gone by with none playing the
/// playlist stops going round, on the last of them, and says so once.
#[test]
fn a_media_playlist_of_videos_that_cant_play_never_races_round_and_stops_after_a_round() {
    let name = "a_media_playlist_of_videos_that_cant_play_never_races_round_and_stops_after_a_round";
    let Some(run) = Run::new(name) else { return };
    let Some(made) = video_for_ffmpeg(&run, name) else { return };
    let (first, second) = (run.file("Junk one.mkv"), run.file("Junk two.mkv"));
    std::fs::copy(&made, &first).expect("the first video");
    std::fs::copy(&made, &second).expect("the second video");
    let copy = run.start(&[]);
    copy.ok(&["media", "add", &first.to_string_lossy(), &second.to_string_lossy()]);
    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["media-playlist", "add", "junk one", "junk two", "to", "Loop"]);
    // Both written over with junk once in the bin, their stills read.
    let added = Instant::now();
    while !run.log().contains("read the bin's") {
        assert!(added.elapsed() < Duration::from_secs(30), "the bin never read its videos' stills{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    std::fs::write(&first, "not a video at all").expect("junk");
    std::fs::write(&second, "not a video at all either").expect("junk");
    let opens = |log: &str| log.matches("[video] opening ").count();
    let began = Instant::now();
    copy.ok(&["media-playlist", "play", "Loop"]);
    // Ten seconds in: the first tried once and up as long as a picture, the second maybe tried.
    while began.elapsed() < Duration::from_secs(10) {
        copy.ok(&["status"]);
        std::thread::sleep(Duration::from_millis(300));
    }
    let early = opens(&run.log());
    assert!((1..=3).contains(&early), "{early} videos opened in the first ten seconds{}", run.context());
    // A whole round with none playing: it stops going round, and says so once.
    let stop = "None of the videos in \u{201c}Loop\u{201d} would play, so it stopped going round.";
    let said =
        |copy: &Copy| copy.ok(&["notices"]).data.as_array().into_iter().flatten().filter(|n| n["text"] == stop).count();
    while said(&copy) == 0 {
        assert!(began.elapsed() < Duration::from_secs(40), "it never stopped going round{}", run.context());
        std::thread::sleep(Duration::from_millis(300));
    }
    let stopped = copy.status();
    assert!(stopped["media_playlist"].is_null(), "the playlist stopped: {stopped}");
    assert_eq!(stopped["media"], "Junk two.mkv", "on the last of them");
    // Nothing more is tried, and nothing more said.
    std::thread::sleep(Duration::from_secs(3));
    let log = run.log();
    assert!(opens(&log) <= 3, "{} videos opened in all{}", opens(&log), run.context());
    assert_eq!(said(&copy), 1, "said once");
    let quitted = copy.quit();
    quitted.assert_clean(&run);
}

#[test]
fn a_song_from_text_runs_slide_by_slide_and_each_layer_clears() {
    let Some(run) = Run::new("a_song_from_text_runs_slide_by_slide_and_each_layer_clears") else { return };
    // Sung as written: its chorus comes after its only verse (a chorus written once before a
    // second verse is sung after that one too: `a_chorus_written_once_is_sung_after_each_verse`).
    let words = song_text(&[
        ("Verse 1", "Morning light on the hill\nWe walk the quiet road"),
        ("Chorus", "Sing out, the day is new"),
        ("Ending", "Evening comes with gentle rain"),
    ]);
    let file = run.file("Hill Road.txt");
    std::fs::write(&file, words).expect("the song's file");
    let picture = run.file("Blue.png");
    write_png(&picture, [30, 90, 200]);
    let tone = run.file("Tone.wav");
    write_wav(&tone, 30);
    let copy = run.start(&[]);

    let imported = copy.ok(&["song", "import", &file.to_string_lossy()]);
    assert!(imported.text.contains("Hill Road"), "{}", imported.text);
    let slides = copy.ok(&["slides", "Hill Road"]).data;
    let groups: Vec<&str> = slides.as_array().into_iter().flatten().filter_map(|s| s["group"].as_str()).collect();
    assert_eq!(groups, ["Verse 1", "Chorus", "Ending"], "{slides}");

    // Through the song, and back, as the arrow keys, Home and End do.
    copy.ok(&["go", "Hill Road"]);
    copy.assert_live("Hill Road", 1);
    let status = copy.status();
    assert_eq!(status["live"]["words"], "Morning light on the hill / We walk the quiet road", "{status}");
    assert_eq!(status["live"]["kind"], "song");
    assert_eq!(status["next_slide"], 2, "{status}");
    copy.ok(&["next"]);
    copy.assert_live("Hill Road", 2);
    copy.ok(&["next"]);
    copy.assert_live("Hill Road", 3);
    let end = copy.ok(&["next"]);
    assert_eq!(end.data["at_end"], true, "at the end Next says so: {end:?}");
    copy.assert_live("Hill Road", 3);
    copy.ok(&["previous"]);
    copy.assert_live("Hill Road", 2);
    copy.ok(&["first"]);
    copy.assert_live("Hill Road", 1);
    copy.ok(&["last"]);
    copy.assert_live("Hill Road", 3);
    copy.ok(&["go", "Hill Road", "2"]);
    copy.assert_live("Hill Road", 2);
    copy.refused(&["go", "Hill Road", "9"], "there is no slide 9");
    copy.assert_live("Hill Road", 2);
    copy.ok(&["go", "Hill Road", "1"]);
    copy.ok(&["group", "chorus"]);
    copy.assert_live("Hill Road", 2);
    // A slide's words changed while it is on screen: shown at once, and saved.
    copy.ok(&["slide", "text", "Hill Road", "2", "Sing out, the day is here"]);
    assert_eq!(copy.status()["live"]["words"], "Sing out, the day is here");

    // Something on every layer.
    copy.ok(&["media", "add", &picture.to_string_lossy()]);
    copy.ok(&["media", "show", "blue"]);
    copy.ok(&["prop", "new", "Banner"]);
    copy.ok(&["prop", "show", "Banner"]);
    copy.ok(&["message", "show", "--text", "Welcome, friends"]);
    copy.ok(&["announce", "Sample song"]);
    copy.ok(&["audio", "add", &tone.to_string_lossy()]);
    let sound =
        play_or_skip(&copy, "tone", "a_song_from_text_runs_slide_by_slide_and_each_layer_clears: the audio layer");
    let mut expected = [true, true, true, true, sound, true];
    assert_eq!(filled(&copy.status()), expected, "every layer has something: {}", copy.status());
    // Each clear takes its own layer, and leaves the others.
    for (at, layer) in LAYERS.iter().enumerate() {
        let cleared = copy.ok(&["clear", layer]);
        assert_eq!(cleared.text, format!("Cleared {layer}."));
        expected[at] = false;
        let status = copy.status();
        assert_eq!(filled(&status), expected, "after clear {layer} ({LAYERS:?}): {status}");
    }
    copy.refused(&["clear", "bogus"], "isn't a layer");
    // Everything again, then Clear All.
    copy.ok(&["go", "Hill Road", "3"]);
    copy.ok(&["media", "show", "blue"]);
    copy.ok(&["prop", "show", "Banner"]);
    copy.ok(&["message", "show", "--text", "Welcome, friends"]);
    copy.ok(&["announce", "Sample song"]);
    if sound {
        copy.ok(&["audio", "play", "tone"]);
    }
    assert_eq!(filled(&copy.status()), [true, true, true, true, sound, true]);
    copy.ok(&["clear"]);
    assert_eq!(filled(&copy.status()), [false; 6], "Clear All: {}", copy.status());

    copy.quit().assert_clean(&run);
    let saved = song_file_with(&run.data, "Morning light on the hill").expect("the song's file in Songs");
    assert!(saved.contains("Sing out, the day is here"), "the changed words were saved: {saved}");
    assert!(!saved.contains("the day is new"), "{saved}");
}

/// What is on the screens, as the updaters and NDI's installer go by it, is one answer, which
/// `sp update` names (`on_screen`): each kind on screen counts, a Clear of one layer leaves the
/// others' (a picture left after the slide's), and after Clear All nothing is on screen. (The
/// Updates row's words, its asking and the restart after Clear and Restart: `updates`'s tests;
/// which kinds count and which don't, `on_screen`'s.)
#[test]
fn sp_update_names_what_is_on_screen_and_clear_all_leaves_nothing() {
    let Some(run) = Run::new("sp_update_names_what_is_on_screen_and_clear_all_leaves_nothing") else { return };
    let file = run.file("Hill Road.txt");
    std::fs::write(&file, song_text(&[("Verse 1", "Morning light on the hill")])).expect("the song's file");
    let picture = run.file("Blue.png");
    write_png(&picture, [30, 90, 200]);
    let copy = run.start(&[]);
    let on_screen = || copy.ok(&["update"]).data["on_screen"].clone();
    assert_eq!(on_screen(), serde_json::json!([]), "nothing on screen at the start");
    // A Backdrop is no layer: with only it up, nothing is on screen, and it stays through
    // Clear All (below).
    copy.ok(&["backdrop", "set", &picture.to_string_lossy()]);
    assert!(!copy.status()["backdrop"].is_null());
    assert_eq!(on_screen(), serde_json::json!([]), "the Backdrop alone");
    copy.ok(&["song", "import", &file.to_string_lossy()]);
    copy.ok(&["go", "Hill Road"]);
    assert_eq!(on_screen(), serde_json::json!(["song"]));
    copy.ok(&["media", "add", &picture.to_string_lossy()]);
    copy.ok(&["media", "show", "blue"]);
    copy.ok(&["announce", "Sample song"]);
    copy.ok(&["prop", "new", "Banner"]);
    copy.ok(&["prop", "show", "Banner"]);
    copy.ok(&["message", "show", "--text", "Welcome, friends"]);
    copy.ok(&["stage", "message", "Two minutes"]);
    assert_eq!(
        on_screen(),
        serde_json::json!(["song", "picture", "announcement", "prop", "message", "stage_message"]),
        "{}",
        copy.status()
    );
    // Clearing the slide leaves the picture, and the rest.
    copy.ok(&["clear", "slide"]);
    assert_eq!(on_screen(), serde_json::json!(["picture", "announcement", "prop", "message", "stage_message"]));
    // Clear All: nothing on screen, the stage message gone too, the Backdrop still there.
    copy.ok(&["clear"]);
    assert_eq!(on_screen(), serde_json::json!([]), "after Clear All: {}", copy.status());
    assert!(!copy.status()["backdrop"].is_null(), "the Backdrop stays");
    copy.quit().assert_clean(&run);
}

/// `sp update` names a Bible verse on screen by its kind, and after Clear All, nothing.
#[test]
fn sp_update_names_a_verse_on_screen() {
    let Some(run) = Run::new("sp_update_names_a_verse_on_screen") else { return };
    let copy = run.start(&[]);
    let on_screen = || copy.ok(&["update"]).data["on_screen"].clone();
    copy.ok(&["bible", "rows", "KJV"]);
    copy.ok(&["bible", "John 3:16", "--show"]);
    assert_eq!(on_screen(), serde_json::json!(["verse"]), "{}", copy.status());
    copy.ok(&["clear"]);
    assert_eq!(on_screen(), serde_json::json!([]));
    copy.quit().assert_clean(&run);
}

/// `sp update` names a video on screen by its kind (not a picture), and after Clear All,
/// nothing. Skipped where FFmpeg can't make the video.
#[test]
fn sp_update_names_a_video_on_screen() {
    let name = "sp_update_names_a_video_on_screen";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = video_of_length(&run, name, "Clip.mkv", 4) else { return };
    let copy = run.start(&[]);
    let on_screen = || copy.ok(&["update"]).data["on_screen"].clone();
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    copy.ok(&["media", "show", "Clip"]);
    assert_eq!(on_screen(), serde_json::json!(["video"]), "{}", copy.status());
    copy.ok(&["clear"]);
    assert_eq!(on_screen(), serde_json::json!([]));
    copy.quit().assert_clean(&run);
}

/// `sp settings set end_mark=on|off` switches the end of a song's mark as Settings › Slides
/// does: off until asked for, said by `sp settings`, kept between runs; and with a song's last
/// slide up, switching it off and on again leaves the slide up and the copy quits cleanly.
/// (Which slide is marked is `end_mark`'s tests'; what the mark looks like and where it goes,
/// the renderer's.)
#[test]
fn sp_settings_sets_end_mark() {
    let Some(run) = Run::new("sp_settings_sets_end_mark") else { return };
    let file = run.file("Hill Road.txt");
    let words = song_text(&[("Verse 1", "Morning light on the hill"), ("Ending", "Evening comes with gentle rain")]);
    std::fs::write(&file, words).expect("the song's file");
    let copy = run.start(&[]);
    let settings = copy.ok(&["settings"]);
    assert!(settings.text.contains("end mark: off"), "off until asked for: {}", settings.text);
    assert_eq!(settings.data["end_mark"], false, "{}", settings.data);
    let said = copy.ok(&["settings", "set", "end_mark=on"]);
    assert!(said.text.contains("end mark on"), "{}", said.text);
    let settings = copy.ok(&["settings"]);
    assert!(settings.text.contains("end mark: on"), "{}", settings.text);
    assert_eq!(settings.data["end_mark"], true, "{}", settings.data);
    copy.refused(&["settings", "set", "end_mark=maybe"], "end_mark is on or off");
    // With the song's last slide up, the mark is switched off and on again: the slide stays.
    copy.ok(&["song", "import", &file.to_string_lossy()]);
    copy.ok(&["go", "Hill Road"]);
    copy.ok(&["last"]);
    copy.assert_live("Hill Road", 2);
    copy.ok(&["settings", "set", "end_mark=off"]);
    copy.ok(&["settings", "set", "end_mark=on"]);
    copy.assert_live("Hill Road", 2);
    copy.quit().assert_clean(&run);
    // Kept between runs.
    let copy = run.start(&[]);
    let settings = copy.ok(&["settings"]);
    assert_eq!(settings.data["end_mark"], true, "kept between runs: {}", settings.data);
    copy.ok(&["settings", "set", "end_mark=off"]);
    assert_eq!(copy.ok(&["settings"]).data["end_mark"], false);
    copy.quit().assert_clean(&run);
}

/// Each audience screen's switch for VoxLive's captions: read from the screens' file (on for a
/// screen saved before the switch), said by `sp screens`, and set by `sp screen SCREEN voxlive
/// on|off` and `screen set SCREEN voxlive=on|off`; a stage screen has none.
#[test]
fn sp_switches_a_screens_voxlive_captions() {
    let Some(run) = Run::new("sp_switches_a_screens_voxlive_captions") else { return };
    // Saved before the switch (the room's and the stream's), and with it off (the lobby's).
    let screens = r#"{"format":"softpresenter-screens","version":1,"screens":[
        {"id":"6f0e1c52-8d1e-4d39-9f38-1a2b3c4d5e01","name":"Room","output":"window"},
        {"id":"6f0e1c52-8d1e-4d39-9f38-1a2b3c4d5e02","name":"Stream","output":"off",
         "look":{"slides":true,"media":false,"props":true,"messages":true,"announcements":true,
                 "color":{"r":0,"g":0,"b":0,"a":255},"mask":[0.0,0.0,0.0,0.0]}},
        {"id":"6f0e1c52-8d1e-4d39-9f38-1a2b3c4d5e03","name":"Lobby","output":"off","look":{"voxlive":false}},
        {"id":"6f0e1c52-8d1e-4d39-9f38-1a2b3c4d5e04","name":"Stage","output":"off","kind":"stage"}]}"#;
    std::fs::create_dir_all(&run.data).expect("the copy's data folder");
    std::fs::write(run.data.join("screens.json"), screens).expect("the screens' file");
    let copy = run.start(&[]);
    let switches = |copy: &Copy<'_>| {
        let reply = copy.ok(&["screens"]);
        let list = reply.data.as_array().cloned().unwrap_or_default();
        (list.iter().map(|screen| screen["voxlive"].clone()).collect::<Vec<Value>>(), reply.text)
    };
    let (now, text) = switches(&copy);
    assert_eq!(now, [Value::Bool(true), Value::Bool(true), Value::Bool(false), Value::Null], "{text}");
    assert!(text.lines().any(|line| line.contains("Lobby") && line.contains("no VoxLive captions")), "{text}");
    assert!(!text.lines().any(|line| line.contains("Stream") && line.contains("VoxLive")), "{text}");
    // The short way, by name and by number, and `screen set`.
    let said = copy.ok(&["screen", "Stream", "voxlive", "off"]);
    assert!(said.text.contains("shows nothing in place of VoxLive's captions"), "{}", said.text);
    assert_eq!(switches(&copy).0[1], Value::Bool(false));
    copy.ok(&["screen", "set", "Stream", "voxlive=on"]);
    assert_eq!(switches(&copy).0[1], Value::Bool(true));
    copy.ok(&["screen", "2", "voxlive", "off"]);
    assert_eq!(switches(&copy).0, [Value::Bool(true), Value::Bool(false), Value::Bool(false), Value::Null]);
    copy.ok(&["screen", "Lobby", "voxlive", "on"]);
    assert_eq!(switches(&copy).0[2], Value::Bool(true));
    // A stage screen never shows the captions; a word other than on or off isn't taken.
    copy.refused(&["screen", "Stage", "voxlive", "off"], "stage screen");
    copy.refused(&["screen", "set", "Stream", "voxlive=maybe"], "voxlive is on or off");
    copy.refused(&["screen", "Stream", "voxlive", "maybe"], "screen SCREEN voxlive on|off");
    assert_eq!(switches(&copy).0, [Value::Bool(true), Value::Bool(false), Value::Bool(true), Value::Null]);
    copy.quit().assert_clean(&run);
}

/// `sp settings set interface_size=80|90` chooses the smaller interface sizes as Settings ›
/// Slides › In your window does: said by `sp settings` as chosen, kept in the settings file by
/// its percentage and between runs; a size it doesn't offer is refused with the ones it does.
/// (The factor each choice draws at, and the window drawn at it, are `interface_size`'s and
/// `home`'s tests.)
#[test]
fn sp_settings_sets_a_smaller_interface_size() {
    let Some(run) = Run::new("sp_settings_sets_a_smaller_interface_size") else { return };
    let copy = run.start(&[]);
    let settings = copy.ok(&["settings"]);
    assert!(settings.text.contains("interface size: automatic"), "Automatic until asked for: {}", settings.text);
    let said = copy.ok(&["settings", "set", "interface_size=80"]);
    assert!(said.text.contains("interface size 80%"), "{}", said.text);
    let settings = copy.ok(&["settings"]);
    assert!(settings.text.contains("interface size: 80%"), "{}", settings.text);
    assert_eq!(settings.data["interface_size"], "80", "{}", settings.data);
    copy.refused(&["settings", "set", "interface_size=70"], "interface_size is auto, 80, 90, 100, 125, 150 or 175");
    assert_eq!(copy.ok(&["settings"]).data["interface_size"], "80", "a refusal changes nothing");
    copy.quit().assert_clean(&run);
    let file = std::fs::read_to_string(run.data.join("preferences.json")).expect("the preferences file");
    let saved: serde_json::Value = serde_json::from_str(&file).expect("JSON");
    assert_eq!(saved["interface_size"], "80", "{saved}");
    // Kept between runs, and 90% (typed with its sign) too.
    let copy = run.start(&[]);
    let settings = copy.ok(&["settings"]);
    assert_eq!(settings.data["interface_size"], "80", "kept between runs: {}", settings.data);
    assert!(settings.text.contains("interface size: 80%"), "{}", settings.text);
    copy.ok(&["settings", "set", "interface_size=90%"]);
    let settings = copy.ok(&["settings"]);
    assert!(settings.text.contains("interface size: 90%"), "{}", settings.text);
    assert_eq!(settings.data["interface_size"], "90", "{}", settings.data);
    copy.ok(&["settings", "set", "interface_size=auto"]);
    assert_eq!(copy.ok(&["settings"]).data["interface_size"], "auto");
    copy.quit().assert_clean(&run);
}

/// A setting changed by `sp` is kept when the copy quits straight after, its window hardly
/// drawn (as with the window covered or minimised): the small choices are saved as the window
/// is drawn, which a quiet copy's, behind everything, seldom is; quitting saves them too.
#[test]
fn a_setting_changed_by_sp_is_kept_when_the_copy_quits_straight_after() {
    let Some(run) = Run::new("a_setting_changed_by_sp_is_kept_when_the_copy_quits_straight_after") else { return };
    let copy = run.start(&[]);
    assert_eq!(copy.ok(&["settings"]).data["end_mark"], false);
    copy.ok(&["settings", "set", "end_mark=on"]);
    copy.quit().assert_clean(&run);
    let saved = |said: &str| -> serde_json::Value {
        let file = std::fs::read_to_string(run.data.join("preferences.json"));
        serde_json::from_str(&file.unwrap_or_else(|e| panic!("{said}: the preferences file: {e}"))).expect("JSON")
    };
    let on = saved("after the first quit");
    assert_eq!(on["end_mark"], true, "{on}");
    let copy = run.start(&[]);
    let settings = copy.ok(&["settings"]);
    assert_eq!(settings.data["end_mark"], true, "kept between runs: {}", settings.data);
    // Switched off and quit at once again: nothing else in the file moves, though the window
    // was hardly drawn either time.
    copy.ok(&["settings", "set", "end_mark=off"]);
    copy.quit().assert_clean(&run);
    let mut off = saved("after the second quit");
    assert_eq!(off["end_mark"], false, "{off}");
    off["end_mark"] = true.into();
    assert_eq!(off, on, "only the end mark's switch changed");
}

#[test]
fn a_bible_passage_goes_on_screen_and_steps_verse_by_verse() {
    let Some(run) = Run::new("a_bible_passage_goes_on_screen_and_steps_verse_by_verse") else { return };
    let copy = run.start(&[]);
    // The King James Version comes with the app (public domain).
    let bibles = copy.ok(&["bibles"]).data;
    let shipped: Vec<&str> =
        bibles["installed"].as_array().into_iter().flatten().filter_map(|b| b["short"].as_str()).collect();
    assert!(shipped.contains(&"KJV"), "the Bibles that come with the app: {bibles}");
    copy.ok(&["bible", "rows", "KJV"]);
    let shown = copy.ok(&["bible", "John 3:16", "--show"]);
    assert!(shown.text.contains("slide 16 of 36"), "{}", shown.text);
    let status = copy.status();
    assert_eq!(status["live"]["kind"], "passage", "{status}");
    copy.assert_live("John 3:1-36", 16);
    let words = status["live"]["words"].as_str().unwrap_or_default();
    assert!(words.starts_with("For God so loved the world"), "{words}");
    copy.ok(&["next"]);
    copy.assert_live("John 3:1-36", 17);
    let words = copy.status()["live"]["words"].as_str().unwrap_or_default().to_owned();
    assert!(words.starts_with("For God sent not his Son into the world"), "{words}");
    copy.ok(&["next"]);
    copy.assert_live("John 3:1-36", 18);
    copy.ok(&["previous"]);
    copy.ok(&["previous"]);
    copy.assert_live("John 3:1-36", 16);
    // Read without touching the page or the screens.
    let text = copy.ok(&["bible", "text", "Psalm 117"]).data;
    assert_eq!(text["slides"].as_array().map(Vec::len), Some(2), "{text}");
    copy.assert_live("John 3:1-36", 16);
    let found = copy.ok(&["bible", "search", "everlasting life"]).data;
    assert!(found.as_array().into_iter().flatten().any(|hit| hit["verse"] == "John 3:16"), "{found}");
    copy.refused(&["bible", "John 99:1"], "John has 21 chapters");
    copy.ok(&["clear"]);
    assert!(copy.live().is_none());

    copy.quit().assert_clean(&run);
    let history = std::fs::read_to_string(run.data.join("bible-history.json")).unwrap_or_default();
    assert!(history.contains("John 3:16"), "the passage looked up is in the history: {history}");
}

/// The figures of a source's line saying how its pictures went out (`sp_ndi::Minute::words`): how
/// many new pictures it sent, how many came late, how many a newer one overtook before they were
/// sent, and the longest wait between two while they moved, in milliseconds (`None` when nothing
/// moved).
fn ndi_lines(log: &str, name: &str) -> Vec<(u32, u32, u32, Option<f64>)> {
    let number = |text: &str, before: &str| -> Option<f64> {
        let upto = &text[..text.find(before)?];
        upto.rsplit(|c: char| !(c.is_ascii_digit() || c == '.')).next()?.parse().ok()
    };
    log.lines()
        .filter(|line| line.contains(&format!("NDI \"{name}\" at ")))
        .filter_map(|line| {
            let sent = number(line, " pictures sent")? as u32;
            let late = number(line, " late,")? as u32;
            let skipped = number(line, " skipped")? as u32;
            Some((sent, late, skipped, number(line, " ms, ").filter(|_| line.contains("longest gap"))))
        })
        .collect()
}

/// The fades a copy's `go` and `next` began, from its log, in order: how many of each one's
/// pictures went to NDI by the screens' own count, `None` for one that didn't end whole (no "A
/// Dissolve fade of" line before the next began); and whether a screen's window was uncovered
/// before it ended. An uncovered window has every screen drawn again at once, which ends a fade
/// under way there and on NDI, so a quiet copy's window, behind everything on a computer running
/// other tests whose windows come and go over it, has fades cut short that say nothing of NDI's
/// pace.
fn fades_in(log: &str) -> Vec<(Option<u32>, bool)> {
    let mut fades: Vec<(Option<u32>, bool)> = Vec::new();
    for line in log.lines() {
        if line.contains("[control] [\"go\"") || line.contains("[control] [\"next\"]") {
            fades.push((None, false));
        } else if let Some((sent, uncovered)) = fades.last_mut().filter(|(sent, _)| sent.is_none()) {
            *uncovered |= line.contains("the window is uncovered");
            *sent = line
                .split_once(" of its pictures went to NDI")
                .filter(|_| line.contains(" fade of "))
                .and_then(|(before, _)| before.rsplit(' ').next()?.parse().ok());
        }
    }
    fades
}

#[test]
fn a_window_whose_pictures_come_late_never_holds_up_the_pictures_sent_over_ndi() {
    let name = "a_window_whose_pictures_come_late_never_holds_up_the_pictures_sent_over_ndi";
    // Pictures are timed to a few hundredths of a second here: not on the shared, slow
    // computers the automatic checks run on, where anything may come late.
    if std::env::var_os("GITHUB_ACTIONS").is_some() || std::env::var_os("CI").is_some() {
        say_skipped(name, "pictures aren't timed on the computers of the automatic checks");
        return;
    }
    let Some(run) = Run::new(name) else { return };
    let words = song_text(&[
        ("Verse 1", "Morning light on the hill"),
        ("Verse 2", "We walk the quiet road"),
        ("Verse 3", "Evening comes with gentle rain"),
        ("Verse 4", "Night falls soft on the town"),
        ("Verse 5", "Stars keep watch till the dawn"),
    ]);
    let file = run.file("Hill Road.txt");
    std::fs::write(&file, words).expect("the song's file");
    // Three tries at most: a try with fewer than three of its five fades whole, the others cut
    // short by a window uncovered (`fades_in`), is made again.
    const TRIES: u32 = 3;
    for attempt in 1..=TRIES {
        // A second screen goes to a stand-in for NDI that somebody is always watching, and says
        // how its pictures went out every two seconds; every picture the first screen's window
        // asks for comes 150 ms late, as when the window system holds a window's pictures back.
        let copy = run.start(&[
            ("SOFTPRESENTER_NDI", "Late window"),
            ("SOFTPRESENTER_PRETEND_NDI", "2"),
            ("SOFTPRESENTER_SLOW_PRESENT", "150"),
        ]);
        if attempt == 1 {
            if draws_in_software(&copy) {
                say_skipped(name, "this computer draws in software, too slowly to time pictures by");
                copy.quit().assert_clean(&run);
                return;
            }
            copy.ok(&["song", "import", &file.to_string_lossy()]);
        }
        copy.ok(&["settings", "set", "transition=dissolve:2"]);
        // How busy this computer is meanwhile: the longest a sleep of 5 ms takes here. On one
        // building and testing other things at once it takes several times that, and so does
        // every wait in the copy, whatever the copy does.
        let done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let theirs = done.clone();
        let busy = std::thread::spawn(move || {
            let mut longest = Duration::ZERO;
            while !theirs.load(Ordering::Relaxed) {
                let began = Instant::now();
                std::thread::sleep(Duration::from_millis(5));
                longest = longest.max(began.elapsed());
            }
            longest
        });
        copy.ok(&["go", "Hill Road"]);
        std::thread::sleep(Duration::from_millis(2600));
        // Four dissolves of two seconds, each some sixty pictures at NDI's pace, with a rest of
        // half a second or so on each verse, as an operator reading along rests.
        for _ in 0..4 {
            copy.ok(&["next"]);
            std::thread::sleep(Duration::from_millis(2600));
        }
        // The source's last line, and a moment for the window's last picture to come.
        std::thread::sleep(Duration::from_millis(2500));
        done.store(true, Ordering::Relaxed);
        let slept = busy.join().unwrap_or_default();
        let quitted = copy.quit();
        quitted.assert_clean(&run);
        // (This start's part of the log: a copy started again in the same folder writes on.)
        let log = quitted.log.rsplit("[start] SoftPresenter").next().unwrap_or_default();
        // The window was held up, time after time, and said so...
        assert!(log.contains("comes 150 ms late"), "the switch was not taken{}", run.context());
        assert!(log.contains("was given its next picture after"), "the window was never passed over{}", run.context());
        // ...and NDI kept its own pace beside it. As it was, each time the window fell behind
        // the screens waited 50 ms for it, so a fade's pictures went out 20 a second (some forty
        // of a fade's sixty) with one in ten late and one in fifteen standing still for two
        // pictures' times or more, and every rest between two fades was taken for a picture that
        // stood still half a second. (A computer busy with other tests may still be late with a
        // picture or two: one is let pass.) Each fade that ran whole is judged by how many of its
        // pictures went to NDI; one cut short by a window uncovered is set aside, and said.
        let lines = ndi_lines(log, "Late window");
        let sent: u32 = lines.iter().map(|(sent, ..)| sent).sum();
        let late: u32 = lines.iter().map(|(_, late, ..)| late).sum();
        let skipped: u32 = lines.iter().map(|(_, _, skipped, _)| skipped).sum();
        let longest = lines.iter().filter_map(|(.., gap)| *gap).fold(0.0, f64::max);
        let stood: Vec<&str> = log.lines().filter(|line| line.contains("stood still")).collect();
        let more: u32 = stood
            .iter()
            .filter_map(|line| line.split_once(" more since")?.0.rsplit('(').next()?.parse::<u32>().ok())
            .sum();
        let stood_still = stood.len() as u32 + more;
        let fades = fades_in(log);
        let whole: Vec<u32> = fades.iter().filter_map(|(fade, _)| *fade).collect();
        let cut = fades.iter().filter(|(fade, uncovered)| fade.is_none() && *uncovered).count();
        let cut_otherwise = fades.iter().filter(|(fade, uncovered)| fade.is_none() && !*uncovered).count();
        let uncovered = fades.iter().filter(|(_, uncovered)| *uncovered).count();
        say(&format!(
            "NDI beside a window 150 ms late, try {attempt}: {sent} new pictures, {late} late, {stood_still} stood \
             still, longest gap {longest:.1} ms; of {} fades, {uncovered} with a window uncovered during them, {} \
             whole, sending {whole:?} of their pictures to NDI, {cut} cut short by a window uncovered, \
             {cut_otherwise} cut short otherwise",
            fades.len(),
            whole.len()
        ));
        assert!(longest > 0.0, "no line said how the pictures went out{}", run.context());
        let slow_fade = whole.iter().any(|fade| *fade < 50);
        if slept > Duration::from_millis(30)
            && (slow_fade || cut_otherwise > 0 || late > 6 || stood_still > 1 || longest > 150.0)
        {
            let why = format!("this computer was too busy to time pictures by (a sleep of 5 ms took {slept:.0?})");
            say_skipped(name, &why);
            return;
        }
        assert_eq!(fades.len(), 5, "go and four nexts began five fades{}", run.context());
        assert_eq!(cut_otherwise, 0, "a fade ended early with no window uncovered{}", run.context());
        if whole.len() < 3 {
            if attempt < TRIES {
                continue;
            }
            let why = format!(
                "in each of {TRIES} tries, other windows uncovered the screen's window during most of its fades, \
                 which cuts them short"
            );
            say_skipped(name, &why);
            return;
        }
        for fade in &whole {
            assert!(*fade >= 50, "a fade of two seconds sent only {fade} of its pictures to NDI{}", run.context());
        }
        // The screens' count is the source's: it sent as many new pictures as the whole fades
        // handed it, less those a newer one overtook (the cut fades' pictures besides).
        let handed: u32 = whole.iter().sum();
        assert!(sent + skipped + 3 >= handed, "the source sent {sent} of {handed} pictures{}", run.context());
        assert!(late <= 6, "{late} pictures went out late{}", run.context());
        assert!(stood_still <= 1, "NDI pictures stood still {stood_still} times{}", run.context());
        assert!(longest <= 150.0, "a picture came {longest:.1} ms after the one before{}", run.context());
        return;
    }
}

/// How long the slowest of something done over and over took ([`Strain`]), the one still being
/// done counted as far as it has got.
#[derive(Default)]
struct Slowest(Mutex<(Duration, Option<Instant>)>);

impl Slowest {
    fn time(&self, work: impl FnOnce()) {
        self.0.lock().expect("the slowest").1 = Some(Instant::now());
        work();
        let mut slowest = self.0.lock().expect("the slowest");
        let took = slowest.1.take().map_or(Duration::ZERO, |began| began.elapsed());
        slowest.0 = slowest.0.max(took);
    }

    /// The slowest since this was last asked.
    fn take(&self) -> Duration {
        let mut slowest = self.0.lock().expect("the slowest");
        let under_way = slowest.1.map_or(Duration::ZERO, |began| began.elapsed());
        std::mem::take(&mut slowest.0).max(under_way)
    }
}

/// How held up this computer is by other work, measured in this process and not in the app: how
/// late a sleep of 5 ms ends, and how long the graphics take to clear a small picture and hand it
/// back.
struct Strain {
    sleep: Slowest,
    graphics: Slowest,
    done: std::sync::atomic::AtomicBool,
}

impl Strain {
    const SLEEP: Duration = Duration::from_millis(5);

    /// Measures until the last of it is let go.
    fn watch() -> std::sync::Arc<Strain> {
        let strain = std::sync::Arc::new(Strain {
            sleep: Slowest::default(),
            graphics: Slowest::default(),
            done: std::sync::atomic::AtomicBool::new(false),
        });
        let theirs = strain.clone();
        std::thread::spawn(move || {
            while !theirs.done.load(Ordering::Relaxed) {
                theirs.sleep.time(|| std::thread::sleep(Strain::SLEEP));
            }
        });
        let theirs = strain.clone();
        std::thread::spawn(move || {
            let Some(hand_back) = small_picture_handed_back() else { return };
            while !theirs.done.load(Ordering::Relaxed) {
                theirs.graphics.time(&hand_back);
                std::thread::sleep(Duration::from_millis(10));
            }
        });
        strain
    }

    /// The longest since this was last asked: how late a sleep ended, and a small picture's way
    /// back from the graphics.
    fn take(&self) -> (Duration, Duration) {
        (self.sleep.take().saturating_sub(Strain::SLEEP), self.graphics.take())
    }
}

/// Clears a small picture on this computer's graphics and waits until it can be read; none where
/// there are none.
fn small_picture_handed_back() -> Option<impl Fn()> {
    use egui_wgpu::wgpu;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())).ok()?;
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
    let size = wgpu::Extent3d { width: 64, height: 64, depth_or_array_layers: 1 };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 64 * 64 * 4,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    Some(move || {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::WHITE), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        }));
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(64 * 4), rows_per_image: None },
            },
            size,
        );
        queue.submit([encoder.finish()]);
        buffer.slice(..).map_async(wgpu::MapMode::Read, |_| {});
        let _ = device.poll(wgpu::PollType::wait_indefinitely());
        buffer.unmap();
    })
}

/// A 30 fps video on a screen sent over NDI at 59.94 a second goes out evenly: each new picture
/// two of the source's picture times after the one before, sent again once in between, and none
/// counted late. As it was, a picture handed over a moment late found the one before it being
/// sent again and went a whole picture's time later: with the stand-in for NDI, which takes a
/// picture in no time, one in five or so was late. Told from the source's own lines, every two
/// seconds.
///
/// If it doesn't at first, only the spells in which this computer wasn't held up by other work
/// are judged ([`Strain`]): with other programs on the graphics, a picture can take a second to
/// come back from them, whoever drew it. With too few such spells it says so and judges nothing,
/// unless the computer is held up only while the app runs, which is the app's own doing.
#[test]
fn a_30_fps_video_goes_out_evenly_from_an_ndi_screen_that_sends_59_94_a_second() {
    let name = "a_30_fps_video_goes_out_evenly_from_an_ndi_screen_that_sends_59_94_a_second";
    /// How many spells of two seconds are waited for, at most, to have enough to judge by.
    const SPELLS: usize = 24;
    // Pictures are timed to a few hundredths of a second here: not on the shared, slow
    // computers the automatic checks run on, where anything may come late.
    if std::env::var_os("GITHUB_ACTIONS").is_some() || std::env::var_os("CI").is_some() {
        say_skipped(name, "pictures aren't timed on the computers of the automatic checks");
        return;
    }
    let Some(run) = Run::new(name) else { return };
    let Some(ffmpeg) = sp_video::ffmpeg_program() else {
        say_skipped(name, "FFmpeg isn't on this computer");
        return;
    };
    // A minute of a moving test picture at 30 a second, which FFmpeg plays on every system.
    let video = run.file("Moving.mkv");
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=60", "-c:v", "ffv1"])
        .arg(&video)
        .stdin(Stdio::null())
        .status();
    if !made.is_ok_and(|status| status.success()) {
        say_skipped(name, "this computer's FFmpeg can't make a test video");
        return;
    }
    // A stand-in for NDI that somebody is always watching, which says how its pictures went out
    // every two seconds. Measure this output on its own, with no operator preview or audience
    // window drawing. The test above measures NDI beside an audience window.
    let copy = run.start(&[("SOFTPRESENTER_PRETEND_NDI", "2"), ("SOFTPRESENTER_STOP_DRAWING_AFTER", "0")]);
    if draws_in_software(&copy) {
        say_skipped(name, "this computer draws in software, too slowly to time pictures by");
        copy.quit().assert_clean(&run);
        return;
    }
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    copy.ok(&["screen", "set", "Screen 1", "output=ndi:Even video", "rate=59.94"]);
    let strain = Strain::watch();
    // Held up: the source wakes a turn late, or a picture's way back takes one more.
    let turn = sp_ndi::Rate::R59_94.frame();
    let held_up = |(sleep, graphics): (Duration, Duration)| sleep >= turn || graphics >= turn;
    let source_lines = || -> Vec<String> {
        let log = run.log();
        let lines = log.lines().filter(|line| line.contains("NDI \"Even video\" at ") && line.contains("59.94fps"));
        lines.map(str::to_owned).collect()
    };
    let shown = source_lines().len();
    copy.ok(&["media", "show", "Moving.mkv"]);
    // Each spell's line, with whether the computer was held up in it.
    let mut spells: Vec<(String, bool)> = Vec::new();
    while !enough_spells(&spells) && spells.len() < SPELLS {
        let next = shown + spells.len();
        wait_until(&run, "the source's next line", Duration::from_secs(20), || source_lines().len() > next);
        let line = source_lines().swap_remove(next);
        let (sleep, graphics) = strain.take();
        say(&format!("a sleep ended {sleep:.1?} late, the graphics took {graphics:.1?}: {line}"));
        spells.push((line, held_up((sleep, graphics))));
    }
    copy.quit().assert_clean(&run);
    // Held up by the app itself, it isn't any more: watched a while longer, if that matters.
    let alone = if !enough_spells(&spells) {
        strain.take();
        let watched = (0..5).map(|_| {
            std::thread::sleep(Duration::from_secs(2));
            held_up(strain.take())
        });
        watched.filter(|held| *held).count()
    } else {
        0
    };
    strain.done.store(true, Ordering::Relaxed);
    match judge_even_video(&spells, alone) {
        Ok(EvenVideo::Even(said)) => say(&said),
        Ok(EvenVideo::NotJudged(why)) => say_skipped(name, &why),
        Err(wrong) => panic!("{wrong}{}", run.context()),
    }
}

/// How many spells of the source's (two seconds each) a video's pictures are judged by.
const SPELLS_JUDGED: usize = 4;

/// What the source's lines say of a 30 fps video at 59.94.
#[derive(Debug, PartialEq)]
enum EvenVideo {
    /// It went out evenly: the figures.
    Even(String),
    /// The computer was too busy to tell: why.
    NotJudged(String),
}

/// The lines of the spells in which the computer wasn't held up, nor just before: what held it up
/// may still be made up for. (In the first two, the pictures' pace is still being found.)
fn calm_spells(spells: &[(String, bool)]) -> Vec<&str> {
    let calm = spells.windows(2).skip(1).filter(|pair| !pair[0].1 && !pair[1].1);
    calm.map(|pair| pair[1].0.as_str()).take(SPELLS_JUDGED).collect()
}

/// The first spells after the start's two, whether or not the computer was held up in them.
fn first_spells(spells: &[(String, bool)]) -> Vec<&str> {
    spells.iter().skip(2).map(|(line, _)| line.as_str()).take(SPELLS_JUDGED).collect()
}

/// Whether enough spells are known to judge by: the first were even, or enough were calm.
fn enough_spells(spells: &[(String, bool)]) -> bool {
    even_video(&first_spells(spells)).is_ok() || calm_spells(spells).len() == SPELLS_JUDGED
}

/// Judges a 30 fps video sent at 59.94 by the source's own lines (`spells`, each with whether the
/// computer was held up in it), and by how many of the spells after the app had gone the computer
/// was held up in (`alone`). What is wrong, if anything. A video that went out evenly on a busy
/// computer went out evenly; one that didn't is judged by the calm spells.
fn judge_even_video(spells: &[(String, bool)], alone: usize) -> Result<EvenVideo, String> {
    if let Ok(said) = even_video(&first_spells(spells)) {
        return Ok(EvenVideo::Even(said));
    }
    let calm = calm_spells(spells);
    if calm.len() == SPELLS_JUDGED {
        return even_video(&calm).map(EvenVideo::Even);
    }
    let held = spells.iter().filter(|(_, held)| *held).count();
    let why = format!("the computer was held up in {held} of {} spells of two seconds", spells.len());
    if alone == 0 {
        Err(format!("{why}, and in none once the app had gone"))
    } else {
        Ok(EvenVideo::NotJudged(format!("{why}, and in {alone} of 5 once the app had gone")))
    }
}

/// Whether the pictures in these lines of the source's went out evenly, with the figures.
fn even_video(lines: &[&str]) -> Result<String, String> {
    let figure = |line: &str, before: &str| -> u32 {
        let digits = line.find(before).and_then(|at| line[..at].rsplit(|c: char| !c.is_ascii_digit()).next());
        let figure = digits.and_then(|digits| digits.parse().ok());
        figure.unwrap_or_else(|| panic!("no figure before {before:?} in {line}"))
    };
    let total = |before: &str| lines.iter().map(|line| figure(line, before)).sum::<u32>();
    let [sent, again, late, skipped] = [" pictures sent", " repeated", " late,", " skipped"].map(total);
    let said = format!(
        "a 30 fps video over NDI at 59.94: in {} spells of two seconds, {sent} new pictures, {again} sent again, \
         {late} late, {skipped} passed over",
        lines.len()
    );
    let too_few = lines.len() < SPELLS_JUDGED || lines.iter().any(|line| figure(line, " pictures sent") < 55);
    if too_few || late > 3 || again * 10 < sent * 9 || skipped > 3 {
        return Err(format!("{said}: not evenly\n{}", lines.join("\n")));
    }
    Ok(said)
}

/// An uneven video is told whenever the computer was calm for long enough, whatever it was
/// before; nothing is judged by a spell it was held up in; and a computer held up only while the
/// app runs is the app's fault, not a reason to skip.
#[test]
fn a_video_is_judged_even_by_the_spells_the_computer_was_calm_in() {
    let line = |sent: u32, again: u32, late: u32, skipped: u32| {
        format!(
            "[ndi] NDI \"Even video\" at 1920x1080 59.94fps: {sent} pictures sent (29.9/s), {again} repeated, {late} \
             late, {skipped} skipped, longest gap 39.0 ms"
        )
    };
    let (even, late, few) = (line(60, 60, 0, 0), line(60, 48, 6, 0), line(28, 77, 8, 23));
    let spells = |of: &[(&String, bool)]| of.iter().map(|(line, held)| ((*line).clone(), *held)).collect::<Vec<_>>();
    // The first two are the start's, however they went.
    let start = [(&few, false), (&late, false)];
    let with = |rest: &[(&String, bool)]| spells(&[&start[..], rest].concat());
    let calm = with(&[(&even, false); 4]);
    assert!(matches!(judge_even_video(&calm, 0), Ok(EvenVideo::Even(_))));
    for wrong in [&late, &few, &line(60, 40, 0, 0), &line(60, 60, 0, 5)] {
        let one = with(&[(&even, false), (wrong, false), (&even, false), (&even, false)]);
        let all = with(&[(wrong, false); 4]);
        // Two pictures late are let pass, not a spell of six; the repeats are told by them all.
        assert!(judge_even_video(&all, 5).is_err(), "{wrong}");
        assert_eq!(judge_even_video(&one, 5).is_err(), !wrong.contains(" 40 repeated"), "{wrong}");
    }
    // Held up, or just after it, nothing is judged by a spell; the calm ones after it are.
    let after = [(&few, true), (&late, false), (&even, false), (&even, false), (&even, false), (&even, false)];
    assert!(matches!(judge_even_video(&with(&after), 5), Ok(EvenVideo::Even(_))));
    let after = [(&few, true), (&even, false), (&late, false), (&late, false), (&late, false), (&late, false)];
    assert!(judge_even_video(&with(&after), 5).is_err());
    // Too few calm ones: skipped, unless it was the app that held the computer up.
    let held = with(&[(&few, true); 22]);
    assert!(matches!(judge_even_video(&held, 2), Ok(EvenVideo::NotJudged(_))));
    assert!(judge_even_video(&held, 0).is_err());
    // Even all the same, it is even.
    assert!(matches!(judge_even_video(&with(&[(&even, true); 4]), 0), Ok(EvenVideo::Even(_))));
}

/// Slides changed over a playing video dissolve from textures of the two slides laid over the
/// video's pictures, in the window, the live preview and an NDI picture that is no window's:
/// the fade's line in the log says so for each change from one of the song's slides to the next.
/// (The song's first slide coming on over the bare video may be drawn either way: a theme with a
/// colour of its own draws it under the video, which the bare video had not.) With the way back (SOFTPRESENTER_FADE_CACHE=0) the same fades are
/// drawn from the slides, as they were. Nothing goes wrong in the log either way.
#[test]
fn slides_changed_over_a_playing_video_dissolve_from_their_textures() {
    let name = "slides_changed_over_a_playing_video_dissolve_from_their_textures";
    let Some(run) = Run::new(name) else { return };
    let Some(ffmpeg) = sp_video::ffmpeg_program() else {
        say_skipped(name, "FFmpeg isn't on this computer");
        return;
    };
    // Forty seconds of a moving test picture at 30 a second, which FFmpeg plays on every system.
    let video = run.file("Moving.mkv");
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=40", "-c:v", "ffv1"])
        .arg(&video)
        .stdin(Stdio::null())
        .status();
    if !made.is_ok_and(|status| status.success()) {
        say_skipped(name, "this computer's FFmpeg can't make a test video");
        return;
    }
    let words = song_text(&[
        ("Verse 1", "Morning light on the hill"),
        ("Verse 2", "We walk the quiet road"),
        ("Verse 3", "Evening comes with gentle rain"),
        ("Verse 4", "Night falls soft on the town"),
    ]);
    let file = run.file("Hill Road.txt");
    std::fs::write(&file, words).expect("the song's file");
    const OVER: &str = "from textures of the two slides, over the video's pictures";
    for (way_back, first) in [(false, true), (true, false)] {
        let mut switches = vec![("SOFTPRESENTER_PRETEND_NDI", "2")];
        if way_back {
            switches.push(("SOFTPRESENTER_FADE_CACHE", "0"));
        }
        let copy = run.start(&switches);
        if first {
            if draws_in_software(&copy) {
                say_skipped(name, "this computer draws in software, too slowly for a fade's pictures");
                copy.quit().assert_clean(&run);
                return;
            }
            copy.ok(&["song", "import", &file.to_string_lossy()]);
            copy.ok(&["media", "add", &video.to_string_lossy()]);
            copy.ok(&["screen", "add", "audience", "Stream", "on", "ndi", "Over video"]);
        }
        copy.ok(&["settings", "set", "transition=dissolve:1"]);
        copy.ok(&["media", "show", "Moving.mkv"]);
        // The video's pictures come, and the screens draw them.
        std::thread::sleep(Duration::from_millis(2500));
        copy.ok(&["go", "Hill Road"]);
        std::thread::sleep(Duration::from_millis(2500));
        for _ in 0..3 {
            copy.ok(&["next"]);
            std::thread::sleep(Duration::from_millis(2500));
        }
        let quitted = copy.quit();
        quitted.assert_clean(&run);
        // (This start's part of the log: a copy started again in the same folder writes on.)
        let log = quitted.log.rsplit("[start] SoftPresenter").next().unwrap_or_default();
        let after_next = log.split_once("[control] [\"next\"]").map_or("", |(_, after)| after);
        let fades: Vec<&str> = after_next.lines().filter(|line| line.contains(" fade of ")).collect();
        say(&format!("fades over a video{}:\n{}", if way_back { ", the way back" } else { "" }, fades.join("\n")));
        // The slide over the video is drawn once into a texture for each place that shows it,
        // the live preview's among them (its size is the smallest); with the way back, for none.
        let kept: Vec<&str> = log
            .lines()
            .filter_map(|line| {
                line.split_once("is drawn once into a texture (")?.1.split_once(')').map(|(size, _)| size)
            })
            .collect();
        say(&format!("slides kept in textures over the video, by size: {kept:?}"));
        if way_back {
            assert!(kept.is_empty(), "the way back kept a slide in a texture: {kept:?}{}", run.context());
        } else {
            let mut sizes = kept.clone();
            sizes.sort_unstable();
            sizes.dedup();
            assert!(sizes.len() >= 3, "the window, NDI and the live preview each keep one: {kept:?}{}", run.context());
        }
        // (A fade cut short by the next slide says nothing; a busy computer may lose one.)
        assert!(fades.len() >= 2, "too few fades ended whole: {fades:?}{}", run.context());
        for fade in &fades {
            if way_back {
                assert!(
                    fade.ends_with("from the slides") || fade.contains("from the slides; "),
                    "{fade}{}",
                    run.context()
                );
            } else {
                assert!(
                    fade.contains(OVER),
                    "a fade over the video was not drawn from textures: {fade}{}",
                    run.context()
                );
                assert!(fade.contains(" of its pictures went to NDI"), "{fade}{}", run.context());
            }
        }
    }
}

/// A screen's window uncovered while a fade is under way (another window going from over it, as
/// over a quiet copy's, behind everything, on a computer running other tests) lets the fade go on
/// to its end, in the windows and on NDI. It used to have every screen drawn again at once, which
/// ended the fade there and then: on every screen and over NDI the slide jumped to the next.
#[test]
fn a_window_uncovered_during_a_fade_never_cuts_the_fade_short() {
    let name = "a_window_uncovered_during_a_fade_never_cuts_the_fade_short";
    let Some(run) = Run::new(name) else { return };
    let words = song_text(&[
        ("Verse 1", "Morning light on the hill"),
        ("Verse 2", "We walk the quiet road"),
        ("Verse 3", "Evening comes with gentle rain"),
    ]);
    let file = run.file("Hill Road.txt");
    std::fs::write(&file, words).expect("the song's file");
    // A screen sent to a stand-in for NDI that somebody always watches, and the screens told a
    // window was uncovered four times a second: several times in every fade of two seconds.
    let copy = run.start(&[
        ("SOFTPRESENTER_NDI", "Uncovered"),
        ("SOFTPRESENTER_PRETEND_NDI", "2"),
        ("SOFTPRESENTER_UNCOVER_EVERY", "250"),
    ]);
    // A computer that draws in software takes longer over one picture than a fade's whole two
    // seconds (GitHub's Windows runners: one picture in a fade of 7.6 s, the screens' thread held
    // 14 s), so the next fade is begun before the last has said it ended.
    if draws_in_software(&copy) {
        say_skipped(name, "this computer draws in software, too slowly for a fade to end before the next");
        copy.quit().assert_clean(&run);
        return;
    }
    copy.ok(&["song", "import", &file.to_string_lossy()]);
    copy.ok(&["settings", "set", "transition=dissolve:2"]);
    // Each fade's line in the log is waited for, as long as a slow computer may need for it; a
    // fade cut short never writes one.
    let wait_for_fades = |ended: usize| {
        let began = Instant::now();
        while run.log().matches(" fade of ").count() < ended && began.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    copy.ok(&["go", "Hill Road"]);
    wait_for_fades(1);
    for ended in 2..=3 {
        copy.ok(&["next"]);
        wait_for_fades(ended);
    }
    let quitted = copy.quit();
    quitted.assert_clean(&run);
    let log = &quitted.log;
    assert!(log.contains("is said to be uncovered every 250 ms"), "the switch was not taken{}", run.context());
    // Each of the three fades ran to its end, and said how many of its pictures went to NDI.
    let fades = fades_in(log);
    say(&format!("Fades with a window uncovered four times a second: {fades:?}"));
    assert_eq!(fades.len(), 3, "go and two nexts began three fades{}", run.context());
    for (at, (sent, _)) in fades.iter().enumerate() {
        assert!(sent.is_some(), "fade {} was cut short{}", at + 1, run.context());
    }
}

/// What a stage screen on NDI was sent, picture by picture, from the log of a copy started with
/// `SOFTPRESENTER_NDI_SAMPLE` naming two parts of the picture: how bright the first was (here the
/// picture of the audience screen on the stage layout), and the second (the stage's own words).
fn stage_pictures(log: &str) -> Vec<(f64, f64)> {
    log.lines()
        .filter_map(|line| line.split_once("Testing aid: the NDI picture of the stage screen ")?.1.split_once(" is "))
        .filter_map(|(_, means)| {
            let mut means = means.split_whitespace().map(|mean| mean.parse::<f64>().ok());
            Some((means.next()??, means.next()??))
        })
        .collect()
}

/// How far each of a stage screen's pictures had got from one whole picture (`old`, 0) to another
/// (`new`, 1): the picture of the audience screen on it, and its own words.
fn stage_fade(pictures: &[(f64, f64)], old: (f64, f64), new: (f64, f64)) -> Vec<(f64, f64)> {
    pictures
        .iter()
        .map(|(screen, words)| ((screen - old.0) / (new.0 - old.0), (words - old.1) / (new.1 - old.1)))
        .collect()
}

/// A stage screen sent over NDI whose layout shows a picture of the audience screen (which is in
/// a window) is sent that picture as the window shows it: through a dissolve it goes from the old
/// slide through the mix to the new one, as a stage screen in a window does, while the stage's
/// own words change at once. It used to be sent the new slide whole as the fade began, before
/// the window was drawn, and then the fade from the old one (with another screen on NDI or
/// DeckLink fading), or no fade at all (with none). Told from the pictures the stage's source was
/// handed, by their order, never by their times. `audience_on_ndi` adds an audience screen on
/// NDI, as a church with a stream has.
fn a_stage_screen_on_ndi_is_sent_the_fade(name: &'static str, audience_on_ndi: bool) {
    let Some(run) = Run::new(name) else { return };
    // Two slides, the second much the brighter, on the audience screen and in the stage's words.
    let words = song_text(&[("Verse 1", "I"), ("Verse 2", "MMMMMM\nMMMMMM\nMMMMMM")]);
    let file = run.file("Brighter.txt");
    std::fs::write(&file, words).expect("the song's file");
    // The picture of the audience screen goes at the bottom left of the stage layout, clear of
    // the stage's own words in the middle: each is sampled well inside its own part.
    let mut switches =
        vec![("SOFTPRESENTER_PRETEND_NDI", "2"), ("SOFTPRESENTER_NDI_SAMPLE", "20,800,490,260;560,200,800,560")];
    if audience_on_ndi {
        switches.push(("SOFTPRESENTER_NDI", "Stream"));
    }
    let copy = run.start(&switches);
    if draws_in_software(&copy) {
        say_skipped(name, "this computer draws in software, too slowly for a fade to have pictures between its ends");
        copy.quit().assert_clean(&run);
        return;
    }
    copy.ok(&["song", "import", &file.to_string_lossy()]);
    copy.ok(&["screen", "add", "stage", "Band", "on", "ndi", "Stage band"]);
    let layout = "Words Only";
    copy.ok(&["screen", "set", "Band", "layout=Words Only"]);
    copy.ok(&["stage", "picture", layout, "main"]);
    let objects = copy.ok(&["stage", "objects", layout]).data;
    let picture = objects
        .as_array()
        .and_then(|objects| objects.iter().find(|object| !object["screen"].is_null()))
        .and_then(|object| object["object"].as_u64())
        .unwrap_or_else(|| panic!("the layout has no screen picture: {objects}{}", run.context()))
        .to_string();
    copy.ok(&["stage", "frame", layout, &picture, "x=0", "y=780", "w=533", "h=300"]);
    // Each fade's line in the log is waited for, then the whole picture owed after it.
    let fades = || run.log().matches(" fade of ").count();
    let wait_for_fade = |ended: usize| {
        let began = Instant::now();
        while fades() < ended && began.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(fades() >= ended, "the fade never ended{}", run.context());
        std::thread::sleep(Duration::from_millis(700));
    };
    // What the stage was sent from a place in the log on, and the last of it, which is what it
    // rests on.
    let since = |from: usize| stage_pictures(run.log().get(from..).unwrap_or_default());
    let rests_on = |from: usize| {
        *since(from).last().unwrap_or_else(|| panic!("the stage screen was sent nothing{}", run.context()))
    };
    let between = |amount: f64| (0.15..=0.85).contains(&amount);
    // Never back towards the old slide, once nearer the new one.
    let never_back = |fade: &[(f64, f64)], what: &str| {
        let mut furthest = f64::MIN;
        for (at, (screen, _)) in fade.iter().enumerate() {
            assert!(
                *screen >= furthest - 0.1,
                "{what}: picture {} of the audience screen on the stage went back, from {furthest:.2} of the way \
                 to the new slide to {screen:.2}: {fade:.2?}{}",
                at + 1,
                run.context()
            );
            furthest = furthest.max(*screen);
        }
    };
    // The stage's own words are never a mix, and the picture with the new words is the first
    // of the fade.
    let words_at_once = |fade: &[(f64, f64)], what: &str| {
        for (_, words) in fade {
            assert!(!between(*words), "{what}: the stage's own words were sent as a mix: {fade:.2?}{}", run.context());
        }
        fade.iter()
            .find(|(_, words)| *words > 0.5)
            .copied()
            .unwrap_or_else(|| panic!("{what}: the stage's own words never changed: {fade:.2?}{}", run.context()))
    };

    // A dissolve of two seconds, from the first slide to the second.
    copy.ok(&["settings", "set", "transition=dissolve:2"]);
    copy.ok(&["go", "Brighter"]);
    wait_for_fade(1);
    let first = rests_on(0);
    let from = run.log().len();
    copy.ok(&["next"]);
    wait_for_fade(2);
    let second = rests_on(from);
    assert!(
        second.0 - first.0 > 1.0 && second.1 - first.1 > 1.0,
        "the slides are alike: {first:?} {second:?}{}",
        run.context()
    );
    let fade = stage_fade(&since(from), first, second);
    say(&format!("{name}: a dissolve reached the stage screen on NDI as {fade:.2?}"));
    never_back(&fade, "a dissolve");
    assert!(
        fade.iter().any(|(screen, _)| between(*screen)),
        "the audience screen's picture on the stage never showed the mix: {fade:.2?}{}",
        run.context()
    );
    let (screen, _) = words_at_once(&fade, "a dissolve");
    assert!(
        screen < 0.5,
        "the stage's new words came with the new slide whole, not the fade's start: {fade:.2?}{}",
        run.context()
    );

    // A fade cut short by another slide starts again where the window's does: back towards the
    // first slide, then, before that is done, on to the second again, which is never sent whole
    // and then less. (The pictures of the fade being cut short are still coming as the second
    // step is asked for, so the order of every picture is not judged here.)
    copy.ok(&["previous"]);
    std::thread::sleep(Duration::from_millis(700));
    let (ended, from) = (fades(), run.log().len());
    copy.ok(&["next"]);
    wait_for_fade(ended + 1);
    let fade = stage_fade(&since(from), first, second);
    say(&format!("{name}: a dissolve that cut another short reached the stage screen on NDI as {fade:.2?}"));
    let last_mix = fade.iter().rposition(|(screen, _)| *screen < 0.9).unwrap_or_else(|| {
        panic!("the audience screen's picture on the stage never showed the mix: {fade:.2?}{}", run.context())
    });
    assert!(
        fade[..last_mix].iter().all(|(screen, _)| *screen < 0.95),
        "the stage was sent the new slide whole before the fade to it had ended: {fade:.2?}{}",
        run.context()
    );
    assert!(
        fade.last().is_some_and(|(screen, _)| (screen - 1.0).abs() < 0.05),
        "the fade did not end on the new slide: {fade:.2?}{}",
        run.context()
    );
    words_at_once(&fade, "a dissolve that cut another short");

    // A cut: the new slide whole at once, with the new words, and nothing between. The slide
    // it shows is the very one the dissolve ended on: the fade's last picture was the whole
    // new slide.
    copy.ok(&["settings", "set", "transition=cut"]);
    let arrives = |from: usize, slide: (f64, f64)| {
        let there =
            || since(from).last().is_some_and(|(screen, _)| ((screen - slide.0) / (second.0 - first.0)).abs() < 0.1);
        let began = Instant::now();
        while !there() && began.elapsed() < Duration::from_secs(15) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(there(), "a cut never reached the stage screen{}", run.context());
        std::thread::sleep(Duration::from_millis(300));
    };
    let from = run.log().len();
    copy.ok(&["previous"]);
    arrives(from, first);
    let from = run.log().len();
    copy.ok(&["next"]);
    arrives(from, second);
    let cut = stage_fade(&since(from), first, second);
    say(&format!("{name}: a cut reached the stage screen on NDI as {cut:.2?}"));
    for (screen, words) in &cut {
        assert!(!between(*screen) && !between(*words), "a cut was sent as a mix: {cut:.2?}{}", run.context());
        assert_eq!(
            *screen > 0.5,
            *words > 0.5,
            "a cut changed the words and the picture apart: {cut:.2?}{}",
            run.context()
        );
    }
    let (screen, words) = cut.last().copied().unwrap_or_default();
    assert!(
        (screen - 1.0).abs() < 0.05 && (words - 1.0).abs() < 0.05,
        "the second slide after a dissolve ({second:?}) is not the one after a cut: {cut:.2?}{}",
        run.context()
    );
    copy.quit().assert_clean(&run);
}

#[test]
fn a_stage_screen_on_ndi_fades_its_picture_of_the_audience_screen_as_the_window_does() {
    a_stage_screen_on_ndi_is_sent_the_fade(
        "a_stage_screen_on_ndi_fades_its_picture_of_the_audience_screen_as_the_window_does",
        true,
    );
}

/// The same with no audience screen on NDI or DeckLink: a projector's window, and the stage on NDI.
#[test]
fn a_stage_screen_alone_on_ndi_fades_its_picture_of_the_audience_screen_as_the_window_does() {
    a_stage_screen_on_ndi_is_sent_the_fade(
        "a_stage_screen_alone_on_ndi_fades_its_picture_of_the_audience_screen_as_the_window_does",
        false,
    );
}

/// An NDI picture is copied back from the GPU, and the graphics library says when the copy is
/// done. It can lose that answer: setting a window's surface up (the operator's window being
/// resized) takes the answers of the copies that finished meanwhile, and drops them if another
/// thread handed the GPU work at that moment. The picture was then waited for until the app
/// was started again, and no newer one was drawn meanwhile: NDI and the DeckLink outputs sent
/// one picture for good, their log lines reading "0 pictures sent". Here the answer to one
/// copy is dropped, as the library drops it, and then, in a second start, held for good: the
/// picture is found in its buffer (at once, and after two seconds), the log says so, and the
/// pictures after it go out.
#[test]
fn ndi_goes_on_when_a_read_back_never_comes_back() {
    let name = "ndi_goes_on_when_a_read_back_never_comes_back";
    let Some(run) = Run::new(name) else { return };
    let words = song_text(&[
        ("Verse 1", "Morning light on the hill"),
        ("Verse 2", "We walk the quiet road"),
        ("Verse 3", "Evening comes with gentle rain"),
    ]);
    let file = run.file("Hill Road.txt");
    std::fs::write(&file, words).expect("the song's file");
    const NEVER: &str = "Testing aid: nothing will be said of this NDI picture's copy back";
    let cases = [
        ("1", "copy back from the GPU was dropped, ", "; the picture was there, and was sent"),
        ("1:held", "Nothing was said of an NDI picture's copy back from the GPU in 2", " ms; the picture was there"),
    ];
    for (start, (asked, given_up, then)) in cases.into_iter().enumerate() {
        // A screen sent to a stand-in for NDI that somebody always watches, which says how its
        // pictures went out every two seconds.
        let copy = run.start(&[
            ("SOFTPRESENTER_NDI", "Never back"),
            ("SOFTPRESENTER_PRETEND_NDI", "2"),
            ("SOFTPRESENTER_NDI_NEVER_BACK", asked),
        ]);
        if start == 0 {
            // A computer that draws in software takes seconds over each picture (GitHub's
            // Windows runners: the screens' thread held 14 s), so a copy held for good is looked
            // at long after its two seconds, and only a few pictures go out in half a minute.
            if draws_in_software(&copy) {
                say_skipped(name, "this computer draws in software, too slowly to see the two-second limit");
                copy.quit().assert_clean(&run);
                return;
            }
            copy.ok(&["song", "import", &file.to_string_lossy()]);
        }
        // (This start's part of the log: a copy started again in the same folder writes on.)
        let this_start = || run.log().rsplit("[start] SoftPresenter").next().unwrap_or_default().to_owned();
        copy.ok(&["go", "Hill Road"]);
        copy.wait_for("the NDI screen to be watched", Duration::from_secs(20), |_| {
            copy.ok(&["screens"]).data.to_string().contains("to 1 receiver")
        });
        // New pictures, until nothing is said of the copy of one, and that copy is given up.
        let said = |what: &str| this_start().contains(what);
        let began = Instant::now();
        let mut steps = ["next", "previous"].into_iter().cycle();
        while !(said(NEVER) && said(given_up)) && began.elapsed() < Duration::from_secs(30) {
            copy.ok(&[steps.next().unwrap_or("next")]);
            std::thread::sleep(Duration::from_millis(250));
        }
        assert!(said(NEVER), "{asked}: the switch was not taken{}", run.context());
        let log = this_start();
        let line = log.lines().find(|line| line.contains(given_up)).unwrap_or_default();
        assert!(
            line.contains(then),
            "{asked}: the log does not say the copy was given up and its picture sent: {line:?}{}",
            run.context()
        );
        // The source's line for the time up to now is let pass, then new pictures are asked
        // for: they go out. (As it was, every line from here on said "0 pictures sent".)
        std::thread::sleep(Duration::from_millis(2500));
        let from = this_start().len();
        let sent_since = || -> u32 {
            let log = this_start();
            ndi_lines(log.get(from..).unwrap_or_default(), "Never back").iter().map(|(sent, ..)| sent).sum()
        };
        let began = Instant::now();
        while sent_since() < 3 && began.elapsed() < Duration::from_secs(30) {
            copy.ok(&[steps.next().unwrap_or("next")]);
            std::thread::sleep(Duration::from_millis(250));
        }
        let sent = sent_since();
        say(&format!("NDI after a copy back never said to be done ({asked}): {sent} new pictures sent; {line}"));
        assert!(sent >= 3, "{asked}: only {sent} new pictures went out after the copy given up{}", run.context());
        let quitted = copy.quit();
        quitted.assert_clean(&run);
        let log = quitted.log.rsplit("[start] SoftPresenter").next().unwrap_or_default();
        assert!(!log.contains("could not be read back"), "{asked}: a picture was lost{}", run.context());
        // (Held, the copy is waited for two seconds, and the source says it stood still then.)
        if asked == "1" {
            assert!(!log.contains("no new picture went out"), "{asked}: the source stood still{}", run.context());
        }
    }
}

/// The same, met for real: the operator's window is resized time after time, as a drag does,
/// while fades send thirty pictures a second to three watched NDI screens. Each resize sets the
/// window's surface up, on the thread of the operator's window, with the screens' thread
/// handing the GPU work meanwhile, which is when the graphics library drops the answers to
/// copies back. The resizing goes on until it has dropped one (a minute at most: on an M4 Pro
/// Mac it drops one in some hundreds of resizes; a computer that never meets it says so, and
/// passes). The log says each, and the pictures asked for after it go out. As it was, the
/// first answer dropped stopped every NDI screen and DeckLink output for good.
#[test]
fn resizing_the_operators_window_never_stops_ndi() {
    let name = "resizing_the_operators_window_never_stops_ndi";
    let Some(run) = Run::new(name) else { return };
    let words = song_text(&[
        ("Verse 1", "Morning light on the hill"),
        ("Verse 2", "We walk the quiet road"),
        ("Verse 3", "Evening comes with gentle rain"),
    ]);
    let file = run.file("Hill Road.txt");
    std::fs::write(&file, words).expect("the song's file");
    const DROPPED: &str = "copy back from the GPU was dropped";
    // Forty resizes there and back, fifty times over, from three seconds after the start.
    let copy = run.start(&[
        ("SOFTPRESENTER_NDI", "Resized"),
        ("SOFTPRESENTER_PRETEND_NDI", "2"),
        ("SOFTPRESENTER_RESIZE_AID", "900x1400x50@3"),
    ]);
    // A computer that draws in software takes a second over a drawing: its window's set-ups
    // are held back from the first, and a minute of them would show nothing.
    if draws_in_software(&copy) {
        say_skipped(name, "this computer draws in software, too slowly to meet the fault in a minute");
        copy.quit().assert_clean(&run);
        return;
    }
    copy.ok(&["song", "import", &file.to_string_lossy()]);
    copy.ok(&["settings", "set", "transition=dissolve:2"]);
    // Two stage screens over NDI besides, each with a picture of its own: three copies back
    // for every drawing, as a church with a stage screen and a stream has.
    copy.ok(&["screen", "add", "stage", "Band", "on", "ndi", "Resized band"]);
    copy.ok(&["screen", "add", "stage", "Choir", "on", "ndi", "Resized choir"]);
    copy.ok(&["go", "Hill Road"]);
    // Fades one after another, each begun before the last has ended, while the window is
    // resized, until the first round is over and an answer has been dropped since the resizing
    // began: the window's first set-up can drop one too, seconds before it.
    let mut steps = ["next", "previous"].into_iter().cycle();
    let began = Instant::now();
    let mut resizing_from = None;
    let met = |resizing_from: &mut Option<usize>| {
        let said = std::fs::read_to_string(&copy.err).unwrap_or_default();
        if resizing_from.is_none() && said.contains("resize step 1: ") {
            *resizing_from = Some(run.log().len());
        }
        said.contains("resize step 40: ")
            && resizing_from.is_some_and(|from| run.log().get(from..).is_some_and(|log| log.contains(DROPPED)))
    };
    while !met(&mut resizing_from) && began.elapsed() < Duration::from_secs(60) {
        copy.ok(&[steps.next().unwrap_or("next")]);
        std::thread::sleep(Duration::from_millis(300));
    }
    let met_after = began.elapsed();
    // The source's line for the time up to now is let pass, then new pictures are asked for,
    // the window still being resized.
    std::thread::sleep(Duration::from_millis(2500));
    let from = run.log().len();
    let sent_since = || -> u32 {
        let log = run.log();
        ndi_lines(log.get(from..).unwrap_or_default(), "Resized").iter().map(|(sent, ..)| sent).sum()
    };
    let began = Instant::now();
    while sent_since() < 3 && began.elapsed() < Duration::from_secs(30) {
        copy.ok(&[steps.next().unwrap_or("next")]);
        std::thread::sleep(Duration::from_millis(300));
    }
    let sent = sent_since();
    let quitted = copy.quit();
    let log = &quitted.log;
    let raced = log.matches("met other work on the GPU as it was set up").count();
    let dropped: Vec<&str> = log.lines().filter(|line| line.contains(DROPPED)).collect();
    let too_long = log.matches("Nothing was said of an NDI picture's copy back").count();
    let while_resized = resizing_from.and_then(|from| log.get(from..)).unwrap_or_default();
    let met = match while_resized.lines().find(|line| line.contains(DROPPED)) {
        Some(first) => format!("the first answer was dropped after {met_after:.0?} ({first})"),
        None => format!("no answer was dropped in {met_after:.0?}: the fault was not met on this computer"),
    };
    say(&format!(
        "NDI while the operator's window was resized: {raced} lines of set-ups that met other work, {} of answers \
         dropped, {too_long} of copies nothing was said of; {sent} new pictures sent after; {met}",
        dropped.len()
    ));
    assert!(quitted.stderr.contains("resize step 40: "), "the window was not resized{}", run.context());
    assert!(sent >= 3, "only {sent} new pictures went out after an answer was dropped{}", run.context());
    assert!(!log.contains("no new picture went out"), "an NDI screen stood still{}", run.context());
    assert_eq!(too_long, 0, "a copy back was waited for to the limit{}", run.context());
    for line in &dropped {
        assert!(line.contains("the picture was there, and was sent"), "a picture was lost: {line}{}", run.context());
    }
    quitted.assert_clean(&run);
}

/// What each screen on NDI or a DeckLink output was sent, picture by picture, from the log of a
/// copy started with `SOFTPRESENTER_NDI_SAMPLE` naming one part of the picture: the screen's id
/// and how bright that part was.
fn sent_pictures(log: &str) -> Vec<(String, f64)> {
    log.lines()
        .filter_map(|line| {
            line.split_once("Testing aid: the NDI picture of the audience screen ")?.1.split_once(" is ")
        })
        .filter_map(|(id, mean)| Some((id.to_owned(), mean.split_whitespace().next()?.parse().ok()?)))
        .collect()
}

/// A copy with the room's screen in a window, a livestream on a (pretend) DeckLink output and a
/// third screen on a stand-in for NDI somebody always watches, whose screens' thread panics as
/// `panic` says (`SOFTPRESENTER_OUTPUT_PANIC`); a song of two slides, the second much the
/// brighter, is brought in.
fn copy_whose_screens_panic<'a>(run: &'a Run, panic: &str, more: &[(&str, &str)]) -> Copy<'a> {
    let screens = r#"{"format":"softpresenter-screens","version":1,"screens":[
        {"id":"6f0e1c52-8d1e-4d39-9f38-1a2b3c4d5e21","name":"Room","output":"window"},
        {"id":"6f0e1c52-8d1e-4d39-9f38-1a2b3c4d5e22","name":"Stream",
         "output":{"decklink":{"device":"Pretend DeckLink (1)","mode":"1080p29.97"}}}]}"#;
    std::fs::create_dir_all(&run.data).expect("the copy's data folder");
    std::fs::write(run.data.join("screens.json"), screens).expect("the screens' file");
    let file = run.file("Brighter.txt");
    std::fs::write(&file, song_text(&[("Verse 1", "I"), ("Verse 2", "MMMMMM\nMMMMMM\nMMMMMM")])).expect("the song");
    let mut switches = vec![
        ("SOFTPRESENTER_PRETEND_DECKLINK", "1"),
        ("SOFTPRESENTER_NDI", "Watched"),
        ("SOFTPRESENTER_PRETEND_NDI", "2"),
        ("SOFTPRESENTER_NDI_SAMPLE", "560,200,800,560"),
        ("SOFTPRESENTER_OUTPUT_PANIC", panic),
    ];
    switches.extend_from_slice(more);
    let copy = run.start(&switches);
    let began = Instant::now();
    while !copy.ok(&["screens"]).text.contains("Stream: Playing") {
        assert!(began.elapsed() < Duration::from_secs(20), "the DeckLink output didn't start{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    copy.ok(&["song", "import", &file.to_string_lossy()]);
    copy.ok(&["settings", "set", "transition=cut"]);
    copy
}

/// A copy whose screens' thread panicked on purpose quit as any other does, but for the panics
/// in its log: exit code 0, exactly `panics` of them, no graphics error, no reply to `sp` left
/// unwritten, its socket and its running note gone.
fn assert_clean_but_for_panics(quitted: &Quitted, run: &Run, panics: usize) {
    assert!(quitted.status.success(), "the copy exited with {}{}", quitted.status, run.context());
    assert_eq!(quitted.log.matches("[crash]").count(), panics, "the panics in the log{}", run.context());
    assert_eq!(
        quitted.log.matches("Testing aid: the screens' thread panics here").count(),
        panics,
        "every panic in the log is the testing aid's{}",
        run.context()
    );
    for bad in ["Graphics error", "still unwritten"] {
        assert!(!quitted.log.contains(bad), "the copy's log says {bad:?}{}", run.context());
        assert!(!quitted.stderr.contains(bad), "the copy's standard error says {bad:?}{}", run.context());
    }
    assert!(std::fs::symlink_metadata(&run.socket).is_err(), "the copy left its socket behind{}", run.context());
    assert!(!run.data.join("running").exists(), "the copy left its running note behind{}", run.context());
}

/// What NDI and DeckLink (two screens) were each sent last, from a place in the log on, once
/// both have had a picture and neither's has changed for a while.
fn sent_rests_on(run: &Run, from: usize, what: &str) -> std::collections::BTreeMap<String, f64> {
    let began = Instant::now();
    let mut seen = (std::collections::BTreeMap::new(), Instant::now());
    loop {
        let log = run.log();
        let sent = sent_pictures(log.get(from..).unwrap_or_default());
        let last: std::collections::BTreeMap<String, f64> = sent.iter().cloned().collect();
        if last != seen.0 {
            seen = (last, Instant::now());
        } else if last.len() == 2 && seen.1.elapsed() >= Duration::from_millis(1500) {
            return last;
        }
        assert!(
            began.elapsed() < Duration::from_secs(60),
            "{what}: NDI and DeckLink were not both sent a picture that stayed: {sent:?}{}",
            run.context()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Waits until NDI and DeckLink, from a place in the log on, were both sent a picture as bright as
/// `expected` (screen by screen) that then stayed for a second and a half, and says what they were
/// sent. Unlike [`sent_rests_on`] it passes over a picture of the slide before that comes back from
/// the GPU late: on a computer with no graphics card (Windows on GitHub's machines), a picture can
/// take seconds to draw and seconds more to come back, so the slide before can arrive after the
/// command and stay a second and a half before the slide asked for comes.
fn sent_comes_to(
    run: &Run,
    from: usize,
    expected: &std::collections::BTreeMap<String, f64>,
    what: &str,
) -> std::collections::BTreeMap<String, f64> {
    let began = Instant::now();
    let mut seen = (std::collections::BTreeMap::new(), Instant::now());
    loop {
        let log = run.log();
        let sent = sent_pictures(log.get(from..).unwrap_or_default());
        let last: std::collections::BTreeMap<String, f64> = sent.iter().cloned().collect();
        if last != seen.0 {
            seen = (last, Instant::now());
        } else if sent_alike(&last, expected) && seen.1.elapsed() >= Duration::from_millis(1500) {
            return last;
        }
        assert!(
            began.elapsed() < Duration::from_secs(60),
            "{what}: NDI and DeckLink were not sent a picture like {expected:?} that stayed: {sent:?}{}",
            run.context()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Whether two sets of pictures (`sent_rests_on`) are as bright as each other, screen by screen.
fn sent_alike(one: &std::collections::BTreeMap<String, f64>, other: &std::collections::BTreeMap<String, f64>) -> bool {
    one.len() == other.len() && one.iter().all(|(id, mean)| other.get(id).is_some_and(|it| (it - mean).abs() < 0.3))
}

/// Waits until NDI and DeckLink, from a place in the log on, were both sent a picture unlike
/// `before` (on every screen) that then stayed for a second and a half, and says what they were
/// sent: for a slide just asked for whose picture isn't known yet, only what was on the screens
/// before it. Unlike [`sent_rests_on`] it passes over pictures of what was there before, however
/// long they stay: on a computer with no graphics card (Windows on GitHub's machines) the slide's
/// own picture can come seconds after the command, with the picture before it, or the first step
/// of a fade from it, sent meanwhile.
fn sent_leaves(
    run: &Run,
    from: usize,
    before: &std::collections::BTreeMap<String, f64>,
    what: &str,
) -> std::collections::BTreeMap<String, f64> {
    let began = Instant::now();
    let mut seen = (std::collections::BTreeMap::new(), Instant::now());
    loop {
        let log = run.log();
        let sent = sent_pictures(log.get(from..).unwrap_or_default());
        let last: std::collections::BTreeMap<String, f64> = sent.iter().cloned().collect();
        let left = last.len() == before.len()
            && last.iter().all(|(id, mean)| before.get(id).is_some_and(|it| (it - mean).abs() >= 0.3));
        if last != seen.0 {
            seen = (last, Instant::now());
        } else if left && seen.1.elapsed() >= Duration::from_millis(1500) {
            return last;
        }
        assert!(
            began.elapsed() < Duration::from_secs(60),
            "{what}: NDI and DeckLink were not sent a picture unlike {before:?} that stayed: {sent:?}{}",
            run.context()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Puts the first slide of `copy_whose_screens_panic`'s song on, and says what NDI and DeckLink
/// were sent with nothing on screen, and what they were sent of the slide. The slide's picture is
/// the one that came after the command and is unlike the empty screens': read from the start of
/// the log, as it was, the empty screens' pictures were already there, and on a computer that
/// draws slowly they stayed the second and a half that was taken as settled, so the empty screen
/// was taken for the first slide (and the slide itself, shown again later, for something else).
fn first_slide_goes_on(
    run: &Run,
    copy: &Copy,
) -> (std::collections::BTreeMap<String, f64>, std::collections::BTreeMap<String, f64>) {
    let nothing = sent_rests_on(run, 0, "nothing on screen");
    let from = run.log().len();
    copy.ok(&["go", "Brighter"]);
    let first = sent_leaves(run, from, &nothing, "the first slide");
    (nothing, first)
}

/// Waits until the copy's log, from a place on, has these words, and says where they begin.
fn wait_for_log(run: &Run, from: usize, words: &str, within: Duration) -> usize {
    let began = Instant::now();
    loop {
        let log = run.log();
        if let Some(at) = log.get(from..).and_then(|since| since.find(words)) {
            return from + at;
        }
        assert!(began.elapsed() < within, "the log never said {words:?}{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A panic on the thread that draws the screens (at `place`: see `SOFTPRESENTER_OUTPUT_PANIC`)
/// used to end every screen, NDI source and DeckLink output until the app was started again.
/// Now the thread starts again: with the room's screen in a window, a livestream on DeckLink and
/// a screen on NDI, a panic in the drawing of the second slide (with `dissolve`, in the first
/// step of its dissolve) is followed by that slide, whole, as the first picture NDI and DeckLink
/// are sent after it, with nothing asked of the copy meanwhile; the slides shown after it reach
/// them as before; the log says once that the screens were started again, the window says
/// nothing of it, and the sources never went.
///
/// With `late_window`, every picture the room's window asks for comes 150 ms late, so the window
/// is owed one when the panic comes: its surface and the thread that asks for its pictures are
/// kept as they are, and the window is given its next picture, and shown, after the restart.
/// (What the window then shows is not read back here: only that it was given a picture and
/// drawn into without trouble.)
fn the_screens_start_again_after_a_panic(name: &'static str, place: &str, dissolve: bool, late_window: bool) {
    let Some(run) = Run::new(name) else { return };
    let late: &[(&str, &str)] = if late_window { &[("SOFTPRESENTER_SLOW_PRESENT", "150@Room")] } else { &[] };
    let copy = copy_whose_screens_panic(&run, &format!("{place}@2"), late);
    let restarted = "and were started again";
    let (_, first) = first_slide_goes_on(&run, &copy);
    assert!(!run.log().contains("[crash]"), "the screens panicked before the second slide{}", run.context());
    if dissolve {
        copy.ok(&["settings", "set", "transition=dissolve:2"]);
    }
    // The second slide: the panic comes as it is drawn, with the slide already taken in.
    let from = run.log().len();
    copy.ok(&["next"]);
    let after = wait_for_log(&run, from, restarted, Duration::from_secs(60));
    let second = sent_rests_on(&run, after, "the second slide, after the panic");
    for (id, mean) in &second {
        assert!(mean - first[id] > 1.0, "the slides are alike on {id}: {first:?} {second:?}{}", run.context());
    }
    // The first picture each was sent after the restart is the second slide, whole: not the
    // slide before, and not a step of a fade.
    let log = run.log();
    let sent = sent_pictures(log.get(after..).unwrap_or_default());
    for (id, mean) in &second {
        let first_sent = sent.iter().find(|(have, _)| have == id).map(|(_, mean)| *mean).expect("a picture");
        assert!(
            (first_sent - mean).abs() < 0.3,
            "the first picture {id} was sent after the restart is not the slide on screen ({mean:.3}): {sent:?}{}",
            run.context()
        );
    }
    assert!(
        log.contains("with 1 windows (")
            && log.contains("1 NDI sources and 1 DeckLink outputs: what is on screen is drawn again"),
        "the window, the NDI source and the DeckLink output were all kept{}",
        run.context()
    );
    // Said when the window opened, for a tester's log: the present modes its surface offers.
    assert!(
        log.contains("[output] the window of \"Room\": the surface offers the present modes ["),
        "the log says the present modes of the screen's window{}",
        run.context()
    );
    // How many windows had their next picture in hand at the panic (taken from the window
    // system and not shown), as the log says: with `present` it is the room's window's, where
    // the window system gives a quiet copy's window pictures (it gives a covered window none, and
    // then there was none to hold). The surface is set up again either way.
    let in_hand = log
        .split_once("with 1 windows (")
        .and_then(|(_, after)| after.split_once(" with a picture in hand at the error, each set up again)"))
        .and_then(|(count, _)| count.parse::<usize>().ok())
        .unwrap_or_else(|| panic!("the log doesn't say how many pictures were in hand{}", run.context()));
    say(&format!("{name}: {in_hand} of 1 windows had a picture in hand at the panic"));
    if place == "present" && log.contains("(Present), without a window picture") {
        assert_eq!(in_hand, 0, "{in_hand} pictures in hand at {place}{}", run.context());
        say_skipped(name, "the window system gave the Room window no picture at the panic");
    } else {
        assert_eq!(in_hand, usize::from(place == "present"), "{in_hand} pictures in hand at {place}{}", run.context());
    }
    if late_window {
        let given = "The window of \"Room\" was given its next picture after";
        assert!(
            log.get(after..).is_some_and(|since| since.contains(given)),
            "the window was not given a picture after the restart{}",
            run.context()
        );
    }
    // The slides shown after it go out as before.
    copy.ok(&["settings", "set", "transition=cut"]);
    let from = run.log().len();
    copy.ok(&["previous"]);
    sent_comes_to(&run, from, &first, "back on the first slide");
    let from = run.log().len();
    copy.ok(&["next"]);
    sent_comes_to(&run, from, &second, "on the second slide again");
    // Once, in the log; nothing in the window; the DeckLink output never went.
    let log = run.log();
    assert_eq!(log.matches(restarted).count(), 1, "started again once{}", run.context());
    // A picture given up because the GPU took too long over it is not a window that couldn't be
    // drawn: on software graphics (Windows on GitHub's machines) a window's first picture after
    // the restart can take longer than the screens wait for one, and they draw it again. Passed
    // over only there, and said; for any other reason, or on a real GPU, it fails.
    let software = log.contains("software graphics: pictures are worked out on the processor");
    let too_slow = |line: &&str| software && line.contains("The GPU took too long to work out the picture");
    let (slow, undrawn): (Vec<&str>, Vec<&str>) =
        log.lines().filter(|line| line.contains("could not draw a frame")).partition(too_slow);
    assert!(undrawn.is_empty(), "a window couldn't be drawn: {undrawn:?}{}", run.context());
    if !slow.is_empty() {
        say(&format!("{name}: software graphics gave up {} pictures as too slow, and drew them again", slow.len()));
    }
    let notices = copy.ok(&["notices"]).text;
    for told in ["The output has stopped", "could not draw what was on them"] {
        assert!(!notices.contains(told), "the window says {told:?}: {notices}");
    }
    assert!(copy.ok(&["screens"]).text.contains("Stream: Playing"), "the DeckLink output went{}", run.context());
    assert_clean_but_for_panics(&copy.quit(), &run, 1);
}

#[test]
fn the_screens_start_again_after_a_panic_in_a_drawing() {
    the_screens_start_again_after_a_panic("the_screens_start_again_after_a_panic_in_a_drawing", "draw", false, false);
}

#[test]
fn the_screens_start_again_after_a_panic_in_a_fade() {
    the_screens_start_again_after_a_panic("the_screens_start_again_after_a_panic_in_a_fade", "fade", true, false);
}

#[test]
fn the_screens_cut_after_two_panics_in_fades() {
    the_screens_cut_after_two_panics("the_screens_cut_after_two_panics_in_fades", "fade:3@2");
}

#[test]
fn a_panic_caching_the_first_pictures_counts_as_a_fade_panic() {
    the_screens_cut_after_two_panics(
        "a_panic_caching_the_first_pictures_counts_as_a_fade_panic",
        "fade-cache@2;fade:2@3",
    );
}

fn the_screens_cut_after_two_panics(name: &'static str, panics: &str) {
    let Some(run) = Run::new(name) else { return };
    let copy = copy_whose_screens_panic(&run, panics, &[("SOFTPRESENTER_FADE_CACHE", "1")]);
    let cuts = "[output] The screens switched to cuts only after two panics during fades.";
    let (_, first) = first_slide_goes_on(&run, &copy);
    copy.ok(&["settings", "set", "transition=dissolve:2"]);

    let from = run.log().len();
    copy.ok(&["next"]);
    let after = wait_for_log(&run, from, "and were started again", Duration::from_secs(60));
    let second = sent_rests_on(&run, after, "the second slide after the first restart");
    assert!(!sent_alike(&first, &second), "the slides look alike{}", run.context());
    assert!(!run.log().contains(cuts), "the screens cut after one panic{}", run.context());

    let from = run.log().len();
    copy.ok(&["previous"]);
    let after = wait_for_log(&run, from, "and were started again", Duration::from_secs(60));
    sent_comes_to(&run, after, &first, "the first slide restored after the second restart");

    let from = run.log().len();
    copy.ok(&["next"]);
    sent_comes_to(&run, from, &second, "the second slide shown by a cut");
    let log = run.log();
    assert_eq!(log.matches(cuts).count(), 1, "the switch to cuts was logged once{}", run.context());
    // Every picture sent since is the second slide or, still on its way back from the GPU, the
    // first: none is a step of a fade between them.
    let sent = sent_pictures(log.get(from..).unwrap_or_default());
    assert!(
        sent.iter().all(|(id, mean)| (mean - second[id]).abs() < 0.3 || (mean - first[id]).abs() < 0.3),
        "the cut sent a picture of a fade: {sent:?}{}",
        run.context()
    );
    assert_clean_but_for_panics(&copy.quit(), &run, 2);
}

#[test]
fn the_screens_start_again_with_a_window_that_was_owed_a_picture() {
    let name = "the_screens_start_again_with_a_window_that_was_owed_a_picture";
    the_screens_start_again_after_a_panic(name, "fade", true, true);
}

#[test]
fn the_screens_start_again_after_a_panic_drawing_for_ndi_and_decklink() {
    let name = "the_screens_start_again_after_a_panic_drawing_for_ndi_and_decklink";
    the_screens_start_again_after_a_panic(name, "ndi", false, false);
}

/// The panic comes with the room's window's next picture in hand, before it is shown: the
/// picture is let go as the thread unwinds, and the window's surface is set up again.
#[test]
fn the_screens_start_again_after_a_panic_with_a_windows_picture_in_hand() {
    let name = "the_screens_start_again_after_a_panic_with_a_windows_picture_in_hand";
    the_screens_start_again_after_a_panic(name, "present", false, false);
}

/// The panic comes with copies for NDI and DeckLink on their way back from the GPU.
#[test]
fn the_screens_start_again_after_a_panic_with_pictures_on_their_way_back() {
    let name = "the_screens_start_again_after_a_panic_with_pictures_on_their_way_back";
    the_screens_start_again_after_a_panic(name, "readback", false, false);
}

/// What makes the screens' thread panic twice is most likely what is on screen, and would make
/// it panic again at once: it is taken off (the screens show the theme's background), the
/// operator is told once, and the next thing shown goes on as usual. The outputs are never
/// stopped for it.
#[test]
fn what_stops_the_screens_twice_is_taken_off_and_the_next_slide_goes_on() {
    let name = "what_stops_the_screens_twice_is_taken_off_and_the_next_slide_goes_on";
    let Some(run) = Run::new(name) else { return };
    let copy = copy_whose_screens_panic(&run, "draw:2@2", &[]);
    let (nothing, first) = first_slide_goes_on(&run, &copy);
    assert!(!run.log().contains("[crash]"), "the screens panicked before the second slide{}", run.context());
    // The second slide panics as it is drawn, and again as it is drawn after the restart.
    let from = run.log().len();
    copy.ok(&["next"]);
    let off = wait_for_log(&run, from, "what was on screen was taken off", Duration::from_secs(60));
    let after = sent_rests_on(&run, off, "after it was taken off");
    assert!(
        sent_alike(&after, &nothing),
        "nothing is on NDI and DeckLink: {after:?}, not {nothing:?}{}",
        run.context()
    );
    // The window says so, once, and not that the output has stopped.
    let told = "The screens could not draw what was on them, so it was taken off. Show a slide to go on.";
    let began = Instant::now();
    let said = |copy: &Copy| copy.ok(&["notices"]).text.matches(told).count();
    while said(&copy) == 0 {
        assert!(began.elapsed() < Duration::from_secs(20), "the window never said so{}", run.context());
        std::thread::sleep(Duration::from_millis(200));
    }
    assert_eq!(said(&copy), 1, "said once{}", run.context());
    assert!(!copy.ok(&["notices"]).text.contains("The output has stopped"), "the output stopped{}", run.context());
    // The window agrees with the screens: nothing is marked live there, as after Clear, so
    // nothing it sends the screens later puts the slide back by itself.
    let cleared =
        copy.wait_for("nothing live in the window", Duration::from_secs(20), |status| status["live"].is_null());
    for layer in ["media", "message"] {
        assert!(cleared[layer].is_null(), "{layer} is still marked live: {}{}", cleared[layer], run.context());
    }
    let from = run.log().len();
    copy.ok(&["settings", "set", "transition=dissolve:1"]);
    copy.ok(&["settings", "set", "transition=cut"]);
    std::thread::sleep(Duration::from_secs(2));
    let still = sent_pictures(run.log().get(from..).unwrap_or_default());
    assert!(
        still.iter().all(|(_, mean)| *mean < 0.3),
        "what was taken off came back by itself: {still:?}{}",
        run.context()
    );
    assert!(copy.status()["live"].is_null(), "something is live again{}", run.context());
    // The next thing shown goes on as usual, on every output.
    let from = run.log().len();
    copy.ok(&["go", "Brighter"]);
    copy.assert_live("Brighter", 1);
    sent_comes_to(&run, from, &first, "the first slide, shown after");
    let log = run.log();
    assert_eq!(log.matches("and were started again").count(), 2, "started again twice{}", run.context());
    assert!(!log.contains("are not started again"), "the screens stopped drawing{}", run.context());
    assert!(copy.ok(&["screens"]).text.contains("Stream: Playing"), "the DeckLink output went{}", run.context());
    assert_clean_but_for_panics(&copy.quit(), &run, 2);
}

#[test]
fn a_take_off_clears_the_live_slide_without_drawing_the_operator_window() {
    let name = "a_take_off_clears_the_live_slide_without_drawing_the_operator_window";
    let Some(run) = Run::new(name) else { return };
    let copy = copy_whose_screens_panic(&run, "draw:2@2", &[("SOFTPRESENTER_STOP_DRAWING_AFTER", "0")]);
    first_slide_goes_on(&run, &copy);
    copy.assert_live("Brighter", 1);

    let from = run.log().len();
    copy.ok(&["next"]);
    wait_for_log(&run, from, "what was on screen was taken off", Duration::from_secs(60));
    copy.wait_for("nothing live without drawing", Duration::from_secs(20), |status| status["live"].is_null());
    assert_clean_but_for_panics(&copy.quit(), &run, 2);
}

/// The operator's Next while the screens are starting over must not be undone: the slide asked
/// for was on its way to the screens when they took the one before off, so it goes on, and the
/// window, which clears only what it has sent nothing for since, leaves it live.
#[test]
fn a_slide_shown_while_the_screens_start_over_stays_when_the_one_before_is_taken_off() {
    let name = "a_slide_shown_while_the_screens_start_over_stays_when_the_one_before_is_taken_off";
    let Some(run) = Run::new(name) else { return };
    // The second slide panics as it is drawn, twice; starting over takes three seconds each time.
    let copy = copy_whose_screens_panic(&run, "draw:2@2;slow-restart:2", &[]);
    let (_, first) = first_slide_goes_on(&run, &copy);
    let from = run.log().len();
    copy.ok(&["next"]);
    // The second panic: the screens are starting over, with the second slide to be taken off.
    let began = Instant::now();
    while run.log().get(from..).unwrap_or_default().matches("[crash]").count() < 2 {
        assert!(began.elapsed() < Duration::from_secs(60), "the second panic never came{}", run.context());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!run.log().contains("what was on screen was taken off"), "starting over was not slow{}", run.context());
    copy.ok(&["previous"]);
    copy.assert_live("Brighter", 1);
    let off = wait_for_log(&run, from, "what was on screen was taken off", Duration::from_secs(60));
    // The slide asked for meanwhile is on NDI and DeckLink, and stays live in the window.
    sent_comes_to(&run, off, &first, "the slide shown meanwhile");
    let told = "The screens could not draw what was on them, so it was taken off.";
    let began = Instant::now();
    while !copy.ok(&["notices"]).text.contains(told) {
        assert!(began.elapsed() < Duration::from_secs(20), "the window never said so{}", run.context());
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(Duration::from_secs(2));
    copy.assert_live("Brighter", 1);
    let still = sent_rests_on(&run, off, "the slide shown meanwhile, later");
    assert!(sent_alike(&still, &first), "the first slide stayed on: {still:?}, not {first:?}{}", run.context());
    assert_clean_but_for_panics(&copy.quit(), &run, 2);
}

/// A video that is paused has given the only picture it will give until it plays on. The
/// screens' thread, starting over after a panic, makes its textures anew, so the player lends
/// that picture once more: the paused picture is on the screens again, not the video's still
/// (its first picture) and not nothing. The video is white for two seconds and grey after; it is
/// paused on grey. On a Mac the system's player plays it, elsewhere FFmpeg.
#[test]
fn a_paused_video_is_on_the_screens_again_after_they_start_over() {
    let name = "a_paused_video_is_on_the_screens_again_after_they_start_over";
    let Some(run) = Run::new(name) else { return };
    let Some(ffmpeg) = sp_video::ffmpeg_program() else {
        return say_skipped(name, "FFmpeg isn't on this computer");
    };
    let video = run.file("White Then Grey.mp4");
    let pictures = "color=c=white:s=64x36:r=30:d=2[a];color=c=gray:s=64x36:r=30:d=120[b];[a][b]concat=n=2:v=1:a=0";
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", pictures, "-c:v", "mpeg4"])
        .arg(&video)
        .stdin(Stdio::null())
        .status();
    if !made.is_ok_and(|status| status.success()) {
        return say_skipped(name, "this computer's FFmpeg can't make an MP4");
    }
    // One screen on a stand-in for NDI somebody watches; the first slide shown panics as it is
    // drawn.
    let copy = run.start(&[
        ("SOFTPRESENTER_NDI", "Watched"),
        ("SOFTPRESENTER_PRETEND_NDI", "2"),
        ("SOFTPRESENTER_NDI_SAMPLE", "560,200,800,560"),
        ("SOFTPRESENTER_OUTPUT_PANIC", "draw@1"),
    ]);
    copy.ok(&["song", "new", "Quiet", "--words", "[Verse 1]\n."]);
    copy.ok(&["settings", "set", "transition=cut"]);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    copy.ok(&["media", "show", "white then grey"]);
    // What NDI was sent last, from a place in the log on.
    let last = |from: usize| sent_pictures(run.log().get(from..).unwrap_or_default()).last().map(|(_, mean)| *mean);
    let grey = |mean: f64| (60.0..200.0).contains(&mean);
    // Once it has shown its white and is past it (the same grey twice, half a second apart: not
    // a step of the fade the media came on by), it is paused.
    let began = Instant::now();
    let mut white_at = None;
    loop {
        let log = run.log();
        if white_at.is_none() {
            white_at = log.lines().position(|line| sent_pictures(line).iter().any(|(_, mean)| *mean > 220.0));
        }
        let since: String = log.lines().skip(white_at.unwrap_or(usize::MAX)).collect::<Vec<_>>().join("\n");
        let now = sent_pictures(&since).last().map(|(_, mean)| *mean);
        if let Some(mean) = now.filter(|mean| grey(*mean)) {
            std::thread::sleep(Duration::from_millis(500));
            if last(0).is_some_and(|later| (later - mean).abs() < 1.0) {
                break;
            }
        }
        assert!(began.elapsed() < Duration::from_secs(60), "the video never reached its grey{}", run.context());
        std::thread::sleep(Duration::from_millis(50));
    }
    copy.ok(&["video", "pause"]);
    std::thread::sleep(Duration::from_secs(2));
    let paused = last(0).expect("a picture");
    assert!(grey(paused), "paused on {paused:.1}, not on the grey{}", run.context());
    if cfg!(target_os = "macos") {
        let log = run.log();
        assert!(log.contains("White Then Grey.mp4 with the system's player"), "the system's player{}", run.context());
    }
    // A slide over it: the screens panic as they draw it, and start over.
    let from = run.log().len();
    copy.ok(&["go", "Quiet"]);
    let after = wait_for_log(&run, from, "and were started again", Duration::from_secs(60));
    let began = Instant::now();
    while last(after).is_none() {
        assert!(began.elapsed() < Duration::from_secs(30), "NDI was sent nothing after{}", run.context());
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_secs(2));
    assert_eq!(copy.status()["media"], "White Then Grey.mp4");
    let sent = sent_pictures(run.log().get(after..).unwrap_or_default());
    let rests = sent.last().map(|(_, mean)| *mean).expect("a picture");
    assert!(
        (rests - paused).abs() < 25.0,
        "after starting over the screens show {rests:.1}, not the paused picture ({paused:.1}): {sent:?}{}",
        run.context()
    );
    assert_clean_but_for_panics(&copy.quit(), &run, 1);
}

/// The copy of `copy_whose_screens_panic` with the second slide panicking twice and each
/// starting over slowed, brought to the moment the screens are starting over the second time
/// (the second slide about to be taken off), for something to be asked meanwhile. The place in
/// the log the second slide was asked for at.
fn at_the_second_slow_restart(run: &Run, copy: &Copy) -> usize {
    first_slide_goes_on(run, copy);
    let from = run.log().len();
    copy.ok(&["next"]);
    let began = Instant::now();
    while run.log().get(from..).unwrap_or_default().matches("[crash]").count() < 2 {
        assert!(began.elapsed() < Duration::from_secs(60), "the second panic never came{}", run.context());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!run.log().contains("what was on screen was taken off"), "starting over was not slow{}", run.context());
    from
}

/// What the window sends again, for something the operator did while the screens were starting
/// over, carries the slide they could not draw: the screens leave that slide off, the window
/// clears it (nothing is live), what the operator put on stays, and the screens don't panic a
/// third time.
fn assert_the_slide_was_left_off(run: &Run, copy: &Copy, from: usize) {
    wait_for_log(run, from, "what was on screen was taken off", Duration::from_secs(60));
    wait_for_log(run, from, "was sent to them again, and is left off", Duration::from_secs(20));
    copy.wait_for("nothing live in the window", Duration::from_secs(20), |status| status["live"].is_null());
    std::thread::sleep(Duration::from_secs(2));
    let since = run.log().get(from..).unwrap_or_default().to_owned();
    assert_eq!(since.matches("[crash]").count(), 2, "the slide came back and stopped the screens{}", run.context());
    assert_eq!(since.matches("what was on screen was taken off").count(), 1, "taken off once{}", run.context());
}

/// A video started while the screens are starting over (the slide before about to be taken
/// off): the video goes on and stays, on the screens and in the window; the slide doesn't come
/// back with it.
#[test]
fn a_video_started_while_the_screens_start_over_stays_and_the_slide_taken_off_stays_off() {
    let name = "a_video_started_while_the_screens_start_over_stays_and_the_slide_taken_off_stays_off";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = mp4_for_the_system(&run, name, "Grey Loop.mp4") else { return };
    let copy = copy_whose_screens_panic(&run, "draw:2@2;slow-restart:2", &[]);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    let from = at_the_second_slow_restart(&run, &copy);
    copy.ok(&["media", "show", "grey loop"]);
    assert_the_slide_was_left_off(&run, &copy, from);
    assert_eq!(copy.status()["media"], "Grey Loop.mp4", "the video is still on in the window{}", run.context());
    // The video's grey is what NDI and DeckLink show, with no slide over it.
    let off = wait_for_log(&run, from, "was sent to them again, and is left off", Duration::from_secs(5));
    let began = Instant::now();
    loop {
        let sent = sent_pictures(run.log().get(off..).unwrap_or_default());
        if sent.last().is_some_and(|(_, mean)| (60.0..200.0).contains(mean)) {
            break;
        }
        assert!(
            began.elapsed() < Duration::from_secs(30),
            "the video is not on the screens: {sent:?}{}",
            run.context()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    copy.ok(&["video", "pause"]);
    copy.ok(&["clear", "media"]);
    assert_clean_but_for_panics(&copy.quit(), &run, 2);
}

/// A message put on while the screens are starting over: it goes on and stays, and the slide
/// about to be taken off doesn't come back with the frame the window sends again for it.
#[test]
fn a_message_put_on_while_the_screens_start_over_stays_and_the_slide_taken_off_stays_off() {
    let name = "a_message_put_on_while_the_screens_start_over_stays_and_the_slide_taken_off_stays_off";
    let Some(run) = Run::new(name) else { return };
    let copy = copy_whose_screens_panic(&run, "draw:2@2;slow-restart:2", &[]);
    let from = at_the_second_slow_restart(&run, &copy);
    copy.ok(&["message", "show", "--text", "Welcome, friends"]);
    assert_the_slide_was_left_off(&run, &copy, from);
    assert!(!copy.status()["message"].is_null(), "the message is still on in the window{}", run.context());
    assert_clean_but_for_panics(&copy.quit(), &run, 2);
}

#[test]
fn status_shows_the_stage_message_until_it_is_cleared() {
    let Some(run) = Run::new("status_shows_the_stage_message_until_it_is_cleared") else { return };
    let copy = run.start(&[]);
    let status_text = || {
        let mut command = run.program();
        command.arg("status");
        let (status, stdout, stderr, _) = run_to_end(command, None, COMMAND_WITHIN);
        assert!(status.is_some_and(|status| status.success()), "sp status: {stdout} {stderr}");
        stdout
    };
    let assert_absent = || {
        assert!(copy.status().get("stage_message").is_none());
        assert!(!status_text().lines().any(|line| line.starts_with("Stage message:")));
    };
    assert_absent();
    copy.ok(&["stage", "message", "Two minutes\\nThen the sermon"]);
    let data = copy.status();
    assert_eq!(data["stage_message"], "Two minutes\nThen the sermon");
    assert_eq!(data["message"], Value::Null, "the audience message is separate");
    assert!(status_text().lines().any(|line| line == "Stage message: Two minutes / Then the sermon"));
    copy.ok(&["stage", "message", "clear"]);
    assert_absent();
    copy.quit().assert_clean(&run);
}

/// A take-off leaves the stage its countdown: a stage screen on NDI whose layout shows the
/// timer shows it before the slide is taken off and after. (The timers reach the screens with
/// the props and messages, which a take-off removes; the window sends them again only when
/// they change, so taken with the rest they were gone from the stage for good.)
#[test]
fn a_take_off_leaves_the_stage_its_countdown() {
    let name = "a_take_off_leaves_the_stage_its_countdown";
    let Some(run) = Run::new(name) else { return };
    // A second part of each picture is sampled: where the Clock and Timer layout shows the timer.
    let sample = [("SOFTPRESENTER_NDI_SAMPLE", "560,200,800,560;560,700,800,180")];
    let copy = copy_whose_screens_panic(&run, "draw:2@2", &sample);
    copy.ok(&["timer", "new", "Sermon", "countdown", "25:00"]);
    copy.ok(&["timer", "start", "Sermon"]);
    copy.ok(&["screen", "add", "stage", "Band", "on", "ndi", "Stage band"]);
    copy.ok(&["screen", "set", "Band", "layout=Clock and Timer"]);
    // How bright the timer's part of the stage screen's last picture was, from a place on.
    let timer = |from: usize| stage_pictures(run.log().get(from..).unwrap_or_default()).last().map(|(_, timer)| *timer);
    first_slide_goes_on(&run, &copy);
    // The stage screen's picture with the timer on it is waited for: on a computer that draws
    // slowly it can come after the audience screens' pictures of the slide.
    let began = Instant::now();
    let before = loop {
        match timer(0) {
            Some(timer) if timer > 1.0 => break timer,
            _ if began.elapsed() < Duration::from_secs(60) => std::thread::sleep(Duration::from_millis(100)),
            Some(timer) => panic!("the stage screen shows no timer ({timer:.3}){}", run.context()),
            None => panic!("the stage screen was sent nothing{}", run.context()),
        }
    };
    let from = run.log().len();
    copy.ok(&["next"]);
    let off = wait_for_log(&run, from, "what was on screen was taken off", Duration::from_secs(60));
    copy.wait_for("nothing live in the window", Duration::from_secs(20), |status| status["live"].is_null());
    // The stage's second picture from here on is the one read, however long it takes to come (on
    // software graphics a picture can take seconds to draw and seconds more to come back). A
    // source has one picture on its way back from the GPU at a time, so the second was drawn
    // after the first came back: after the take-off and after the window cleared the slide, with
    // whatever either took from the stage gone from it. The first may have been drawn before.
    let cleared = run.log().len().max(off);
    let began = Instant::now();
    let after = loop {
        let sent = stage_pictures(run.log().get(cleared..).unwrap_or_default());
        if let [.., (_, timer)] = sent[..]
            && sent.len() >= 2
        {
            break timer;
        }
        assert!(
            began.elapsed() < Duration::from_secs(60),
            "the stage screen was sent {} pictures after the take-off, not two{}",
            sent.len(),
            run.context()
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    assert!(after > 1.0, "the timer is gone from the stage ({after:.3}, {before:.3} before){}", run.context());
    assert_clean_but_for_panics(&copy.quit(), &run, 2);
}

/// A copy whose screens draw no more says so in the window and still holds its outputs: the
/// DeckLink output plays, and the NDI source is there to be stopped when the copy quits (after
/// the place in the log `from`). The app goes on answering, and quits as usual.
fn assert_held_and_quit(copy: Copy, run: &Run, from: usize, panics: usize) {
    let stopped = "The output has stopped. Restart SoftPresenter to bring it back.";
    let began = Instant::now();
    while !copy.ok(&["notices"]).text.contains(stopped) {
        assert!(began.elapsed() < Duration::from_secs(20), "the window never said so{}", run.context());
        std::thread::sleep(Duration::from_millis(200));
    }
    assert!(copy.ok(&["screens"]).text.contains("Stream: Playing"), "the DeckLink output went{}", run.context());
    assert!(
        !run.log().get(from..).unwrap_or_default().contains("was stopped before closing"),
        "the NDI source was stopped before the copy quit{}",
        run.context()
    );
    copy.ok(&["previous"]);
    copy.assert_live("Brighter", 1);
    let quitted = copy.quit();
    assert!(
        quitted.log.get(from..).unwrap_or_default().contains("NDI \"Watched\" was stopped before closing"),
        "the NDI source was held until the copy quit, and stopped then{}",
        run.context()
    );
    assert_clean_but_for_panics(&quitted, run, panics);
}

/// A fault that isn't what is on screen (it panics with nothing on screen too) must not start
/// the screens' thread again without end: at the third such panic within a minute it draws no
/// more, the log says so, and the window says the output has stopped. It keeps its windows, its
/// NDI source and its DeckLink output as they are, so they go on showing their last picture.
#[test]
fn the_screens_stop_drawing_at_the_third_panic_with_nothing_on_screen_and_keep_their_outputs() {
    let name = "the_screens_stop_drawing_at_the_third_panic_with_nothing_on_screen_and_keep_their_outputs";
    let Some(run) = Run::new(name) else { return };
    // The second slide's drawing, its drawing again, then three drawings of nothing.
    let copy = copy_whose_screens_panic(&run, "draw:5@2", &[]);
    copy.ok(&["go", "Brighter"]);
    assert!(!run.log().contains("[crash]"), "the screens panicked before the second slide{}", run.context());
    copy.ok(&["next"]);
    let over = "The screens stopped on an error 3 times within 60 seconds with nothing on screen, and are not started";
    let at = wait_for_log(&run, 0, over, Duration::from_secs(90));
    let log = run.log();
    assert_eq!(log.matches("and were started again").count(), 4, "started again four times{}", run.context());
    assert_eq!(log.matches("what was on screen was taken off").count(), 1, "taken off once{}", run.context());
    assert_eq!(log.matches(over).count(), 1, "said once{}", run.context());
    assert_held_and_quit(copy, &run, at, 5);
}

/// A panic while the screens' thread starts over leaves it nothing to draw with: it draws no
/// more, and keeps its windows and sources as they are, as at the limit.
#[test]
fn the_screens_that_cannot_start_again_keep_their_outputs() {
    let name = "the_screens_that_cannot_start_again_keep_their_outputs";
    let Some(run) = Run::new(name) else { return };
    let copy = copy_whose_screens_panic(&run, "draw@2;restart", &[]);
    copy.ok(&["go", "Brighter"]);
    assert!(!run.log().contains("[crash]"), "the screens panicked before the second slide{}", run.context());
    copy.ok(&["next"]);
    let at = wait_for_log(&run, 0, "could not be started again", Duration::from_secs(60));
    assert!(!run.log().contains("and were started again"), "it was started again{}", run.context());
    assert_held_and_quit(copy, &run, at, 2);
}

/// A panic as the screens' thread is told the app is closing: the message was taken, so a thread
/// started again would wait for good, and the app with it. It is not started again; the NDI
/// source is still stopped before the program goes, and the copy quits in its usual time.
#[test]
fn quitting_ends_though_the_screens_panic_as_they_are_told_to_stop() {
    let name = "quitting_ends_though_the_screens_panic_as_they_are_told_to_stop";
    let Some(run) = Run::new(name) else { return };
    let copy = copy_whose_screens_panic(&run, "shutdown", &[]);
    first_slide_goes_on(&run, &copy);
    let quitted = copy.quit();
    assert!(!quitted.log.contains("and were started again"), "it was started again{}", run.context());
    assert!(
        quitted.log.contains("NDI \"Watched\" was stopped before closing"),
        "the NDI source was stopped all the same{}",
        run.context()
    );
    assert_clean_but_for_panics(&quitted, &run, 1);
}

/// Quit is answered while the screens start over after a panic. The copy still quits cleanly.
#[test]
fn quitting_while_the_screens_start_again_ends_cleanly() {
    let name = "quitting_while_the_screens_start_again_ends_cleanly";
    for round in 1..=3 {
        let Some(run) = Run::new(name) else { return };
        let copy = copy_whose_screens_panic(&run, "draw@2;slow-restart", &[("SOFTPRESENTER_TRACE_CLI", "1")]);
        first_slide_goes_on(&run, &copy);
        let from = run.log().len();
        copy.ok(&["next"]);
        let crash = wait_for_log(&run, from, "[crash]", Duration::from_secs(60));
        let restart = wait_for_log(
            &run,
            crash,
            "Testing aid: starting the screens over waits three seconds",
            Duration::from_secs(10),
        );
        copy.ok(&["menu", "Quit"]);
        let quitted = copy.wait_for_quit(QUIT_WITHIN);
        let log = &quitted.log[restart..];
        let quit = log.find("quitting: saving, then letting go of everything").expect("the quit began");
        assert!(
            log.find("and were started again").is_some_and(|finished| quit < finished),
            "round {round}: quit did not begin during the restart{}",
            run.context()
        );
        let replied = log.find(r#"[control] timing of ["menu", "Quit"]"#).expect("the Quit reply was written");
        assert!(
            log.find("and were started again").is_some_and(|finished| replied < finished),
            "round {round}: Quit was answered after the screens restarted{}",
            run.context()
        );
        assert_clean_but_for_panics(&quitted, &run, 1);
    }
}

#[test]
fn status_reports_the_figures_of_a_watched_ndi_output() {
    let Some(run) = Run::new("status_reports_the_figures_of_a_watched_ndi_output") else { return };
    let copy = run.start(&[("SOFTPRESENTER_NDI", "Livestream"), ("SOFTPRESENTER_PRETEND_NDI", "2")]);
    let status = copy.wait_for("the NDI output's picture counts", Duration::from_secs(20), |status| {
        let output = &status["ndi_outputs"][0];
        output["receivers"] == 1 && output["recent"]["sent"].is_number()
    });
    let output = &status["ndi_outputs"][0];
    assert_eq!(output["name"], "Livestream");
    assert_eq!(output["width"], 1920);
    assert_eq!(output["height"], 1080);
    assert!((output["rate"].as_f64().unwrap() - 30_000.0 / 1001.0).abs() < 0.001);
    for count in ["repeated", "late", "skipped", "not_drawn", "gpu_lost"] {
        assert!(output["recent"][count].is_u64(), "{count}: {output}");
    }
    let words = copy.ok(&["status"]).text;
    assert!(words.contains("Livestream): 1920x1080 at 29.97 frames a second, 1 receiver"), "{words}");
    assert!(words.contains(" repeated, ") && words.contains(" late, ") && words.contains(" skipped"), "{words}");
    copy.quit().assert_clean(&run);
}

#[test]
fn quitting_while_an_ndi_screen_is_watched_stops_its_source_first_every_time() {
    let Some(run) = Run::new("quitting_while_an_ndi_screen_is_watched_stops_its_source_first_every_time") else {
        return;
    };
    let file = run.file("Hill Road.txt");
    std::fs::write(&file, song_text(&[("Verse 1", "Morning light on the hill")])).expect("the song's file");
    // A watched NDI screen sends its picture again thirty times a second, so a quit nearly
    // always comes while its thread is sending one. A copy that ended then, the thread still
    // inside NDI, crashed as it went (one quit in three, with a receiver connected). Five
    // quits, each with a picture going out to a stand-in somebody always watches: each stops
    // the source first, and ends cleanly.
    for quit in 1..=5 {
        let copy = run.start(&[("SOFTPRESENTER_NDI", "Quit watched"), ("SOFTPRESENTER_PRETEND_NDI", "1")]);
        if quit == 1 {
            copy.ok(&["song", "import", &file.to_string_lossy()]);
        }
        copy.ok(&["go", "Hill Road"]);
        copy.wait_for("the NDI screen to be watched", Duration::from_secs(20), |_| {
            let screens = copy.ok(&["screens"]).data.to_string();
            screens.contains("to 1 receiver")
        });
        // A different moment of a picture's time each round.
        std::thread::sleep(Duration::from_millis(200 + 7 * quit));
        let quitted = copy.quit();
        quitted.assert_clean(&run);
        // (This start's part of the log: a copy started again in the same folder writes on.)
        let this_start = quitted.log.rsplit("[start] SoftPresenter").next().unwrap_or_default();
        let stopped = this_start.lines().filter(|line| line.contains("was stopped before closing")).count();
        assert_eq!(stopped, 1, "quit {quit}: the source was not stopped before the copy closed{}", run.context());
    }
}

/// On a Mac, the Dock's Quit, a log-out, a restart and a shut-down end the app without its own
/// Quit: macOS says it will terminate, and ends the program. The app must do then what its Quit
/// does: save what was changed a moment before, and stop its NDI sources before the program
/// goes (one still sending as the program ended crashed it).
#[cfg(target_os = "macos")]
#[test]
fn terminated_by_the_system_the_app_saves_and_stops_its_ndi_sources_as_its_own_quit_does() {
    let name = "terminated_by_the_system_the_app_saves_and_stops_its_ndi_sources_as_its_own_quit_does";
    let Some(run) = Run::new(name) else { return };
    let file = run.file("Hill Road.txt");
    let words = song_text(&[("Verse 1", "Morning light on the hill"), ("Chorus", "Sing out, the day is new")]);
    std::fs::write(&file, words).expect("the song's file");
    let began = Instant::now();
    let copy = run.start(&[
        ("SOFTPRESENTER_NDI", "Terminated"),
        ("SOFTPRESENTER_PRETEND_NDI", "1"),
        ("SOFTPRESENTER_TERMINATE_AFTER", "6"),
    ]);
    copy.ok(&["song", "import", &file.to_string_lossy()]);
    copy.ok(&["go", "Hill Road"]);
    // Words changed a moment before the system ends the app.
    std::thread::sleep(Duration::from_millis(5300).saturating_sub(began.elapsed()));
    copy.ok(&["slide", "text", "Hill Road", "2", "Sing out, the day is here"]);
    let ended = copy.ended_within(Duration::from_secs(30));
    ended.assert_clean(&run);
    assert!(ended.log.contains("asking macOS to terminate the app"), "the switch was not taken{}", run.context());
    assert!(ended.log.contains("was stopped before closing"), "the NDI source was still running{}", run.context());
    let saved = song_file_with(&run.data, "Morning light on the hill").expect("the song's file in Songs");
    assert!(saved.contains("Sing out, the day is here"), "the changed words were not saved: {saved}");
}

/// On Windows, a log-off, a restart and a shut-down end the app without its own Quit: Windows
/// tells each window the session is ending, and may end the program as soon as it is answered.
/// The app must save first what was changed a moment before (words, and a setting whose save
/// waits its turn), and stop as its Quit does. The testing aid sends the operator's window what
/// Windows sends at a log-off.
#[cfg(windows)]
#[test]
fn a_windows_log_off_saves_and_stops_the_app_as_its_own_quit_does() {
    let name = "a_windows_log_off_saves_and_stops_the_app_as_its_own_quit_does";
    let Some(run) = Run::new(name) else { return };
    let file = run.file("Hill Road.txt");
    let words = song_text(&[("Verse 1", "Morning light on the hill"), ("Chorus", "Sing out, the day is new")]);
    std::fs::write(&file, words).expect("the song's file");
    // The log-off comes once this file is there: after the changes below, however slowly the
    // copy started.
    let log_off = run.file("log off now");
    // Each file takes a while to write, as on a slow disk, so the writer still has some to write
    // when Windows asks whether the session may end: the last change below is handed to it a
    // second after it at the latest (or when Windows asks), and takes 2 s to write, while
    // Windows asks within a quarter of a second of the file that sends the log-off, written as
    // soon as `sp` answers. At 300 ms a slow computer's `sp` answered after the writer was done.
    let copy = run.start(&[
        ("SOFTPRESENTER_END_SESSION_WHEN", &log_off.to_string_lossy()),
        ("SOFTPRESENTER_SLOW_WRITES", "2000"),
    ]);
    copy.ok(&["song", "import", &file.to_string_lossy()]);
    copy.ok(&["go", "Hill Road"]);
    // Changed a moment before Windows ends the session.
    copy.ok(&["settings", "set", "columns=5"]);
    copy.ok(&["settings", "set", "columns=7"]);
    copy.ok(&["slide", "text", "Hill Road", "2", "Sing out, the day is here"]);
    std::fs::write(&log_off, "").expect("the file that sends the log-off");
    let ended = copy.ended_within(Duration::from_secs(40));
    ended.assert_clean(&run);
    assert!(
        ended.log.contains("sending the window what Windows sends at a log-off"),
        "the switch was not taken{}",
        run.context()
    );
    // Asked whether the session may end, the app handed every save over and told Windows why it
    // waits; told the session is ending, it wrote what was left and took that back.
    let log = &ended.log;
    let at = |words: &str| log.find(words).unwrap_or_else(|| panic!("the log doesn't say {words:?}{}", run.context()));
    let asked = at("Windows asked whether the session may end: handing every save over now");
    let told = at("told Windows the app is saving");
    let ending = at("Windows is ending the session: saving and stopping first");
    let done = at("everything is written: Windows is no longer told the app is saving");
    assert!(asked < told && told < ending && ending < done, "in that order{}", run.context());
    let saved = song_file_with(&run.data, "Morning light on the hill").expect("the song's file in Songs");
    assert!(saved.contains("Sing out, the day is here"), "the changed words were not saved: {saved}");
    let prefs: Value = serde_json::from_str(&std::fs::read_to_string(run.data.join("preferences.json")).unwrap())
        .expect("the settings file reads");
    assert_eq!(prefs["columns"], 7, "the last setting is on disk: {prefs}");
}

/// On Windows, the Restart Manager asks a program to close when an installer needs a file it
/// holds (a driver or NDI update run in the room): the same messages as a log-off, marked
/// `ENDSESSION_CLOSEAPP`. The session goes on, and the screens may be in use, so the app saves
/// everything (words, and a setting whose save waits its turn) and stays open, the slide still
/// on screen.
#[cfg(windows)]
#[test]
fn an_installer_asking_the_app_to_close_gets_everything_saved_and_the_app_stays_open() {
    let name = "an_installer_asking_the_app_to_close_gets_everything_saved_and_the_app_stays_open";
    let Some(run) = Run::new(name) else { return };
    let file = run.file("Hill Road.txt");
    let words = song_text(&[("Verse 1", "Morning light on the hill"), ("Chorus", "Sing out, the day is new")]);
    std::fs::write(&file, words).expect("the song's file");
    let ask = run.file("close for an installer");
    let copy = run.start(&[("SOFTPRESENTER_END_SESSION_WHEN", &ask.to_string_lossy())]);
    copy.ok(&["song", "import", &file.to_string_lossy()]);
    copy.ok(&["go", "Hill Road"]);
    copy.ok(&["settings", "set", "columns=5"]);
    copy.ok(&["settings", "set", "columns=7"]);
    copy.ok(&["slide", "text", "Hill Road", "2", "Sing out, the day is here"]);
    std::fs::write(&ask, "closeapp").expect("the file that sends the Restart Manager's ask");
    let began = Instant::now();
    while !run.log().contains("SoftPresenter stays open") {
        assert!(began.elapsed() < Duration::from_secs(30), "the ask wasn't answered{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    let log = run.log();
    assert!(
        log.contains("what the Restart Manager sends for an installer"),
        "the switch was not taken{}",
        run.context()
    );
    assert!(!log.contains("Windows is ending the session"), "taken for the session's end{}", run.context());
    // Everything is on disk, while the app runs on with the slide on screen.
    let saved = song_file_with(&run.data, "Morning light on the hill").expect("the song's file in Songs");
    assert!(saved.contains("Sing out, the day is here"), "the changed words were not saved: {saved}");
    let prefs: Value = serde_json::from_str(&std::fs::read_to_string(run.data.join("preferences.json")).unwrap())
        .expect("the settings file reads");
    assert_eq!(prefs["columns"], 7, "the last setting is on disk: {prefs}");
    copy.assert_live("Hill Road", 1);
    copy.quit().assert_clean(&run);
}

/// What an audience screen on NDI was sent, picture by picture, from the log of a copy started
/// with `SOFTPRESENTER_NDI_SAMPLE` naming one part of the picture: how bright that part was.
fn audience_pictures(log: &str) -> Vec<f64> {
    log.lines()
        .filter_map(|line| {
            line.split_once("Testing aid: the NDI picture of the audience screen ")?.1.split_once(" is ")
        })
        .filter_map(|(_, means)| means.split_whitespace().next()?.parse::<f64>().ok())
        .collect()
}

/// A video a song's slide shows by itself (a video dragged from the media bin into a song, Add
/// to Song as Slide) looks on the screens as it does shown from the bin. The theme here lays a
/// shade behind the words, as many do (a black box over the whole slide, 55% solid): it was
/// laid over the video on such a slide too, which had no words, so the video was sent at under
/// half its brightness. Under words the shade stays. Told from the pictures an audience screen
/// on NDI was handed: how bright a corner clear of any words is, once it rests.
#[test]
fn a_video_a_songs_slide_shows_by_itself_is_as_bright_as_from_the_media_bin() {
    let name = "a_video_a_songs_slide_shows_by_itself_is_as_bright_as_from_the_media_bin";
    let Some(run) = Run::new(name) else { return };
    let Some(ffmpeg) = sp_video::ffmpeg_program() else {
        say_skipped(name, "FFmpeg isn't on this computer");
        return;
    };
    // A light grey video, which FFmpeg plays on every system.
    let video = run.file("Bright.mkv");
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=0xC8C8C8:s=64x36:r=30:d=2", "-c:v", "ffv1"])
        .arg(&video)
        .stdin(Stdio::null())
        .status();
    if !made.is_ok_and(|status| status.success()) {
        say_skipped(name, "this computer's FFmpeg can't make a test video");
        return;
    }
    // The main theme, with the shade behind the words in each of its layouts for songs.
    let mut theme = sp_model::Theme::builtin();
    let mut shade = sp_model::Object::shape(sp_model::Shape::Rectangle);
    (shade.frame, shade.opacity, shade.fill) = (Some(sp_model::WHOLE_SLIDE), 0.55, Some(sp_model::Rgba::BLACK));
    for template in theme.templates.iter_mut().filter(|template| template.songs) {
        template.objects.push(shade.clone());
    }
    let themes = run.data.join("Themes");
    std::fs::create_dir_all(&themes).expect("the themes' folder");
    std::fs::write(themes.join(format!("{}.sptheme", theme.id)), theme.to_json()).expect("the theme's file");
    let words = run.file("Plain.txt");
    std::fs::write(&words, song_text(&[("Verse 1", "I"), ("Verse 2", "I")])).expect("the song's file");
    // A first run brings the song and the video in; its files are then changed as a video
    // dragged from the bin between the song's slides changes them, which `sp` has no command
    // for: the second slide keeps nothing of its own, and shows the bin's item.
    let copy = run.start(&[]);
    copy.ok(&["song", "import", &words.to_string_lossy()]);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    copy.quit().assert_clean(&run);
    let read = |file: &Path| -> Value {
        serde_json::from_str(&std::fs::read_to_string(file).unwrap_or_default()).unwrap_or(Value::Null)
    };
    let in_bin = read(&run.data.join("media.json"))["entries"][0]["id"].clone();
    assert!(in_bin.is_string(), "the video is in the media bin's file{}", run.context());
    let (file, mut song) = std::fs::read_dir(run.data.join("Songs"))
        .expect("the songs' folder")
        .flatten()
        .map(|entry| (entry.path(), read(&entry.path())))
        .find(|(_, song)| song["title"] == "Plain")
        .unwrap_or_else(|| panic!("the song was saved{}", run.context()));
    let slide = &mut song["groups"][1]["slides"][0];
    assert!(slide["objects"].is_array(), "the song's second slide: {slide}");
    slide["objects"] = serde_json::json!([]);
    slide["actions"] = serde_json::json!([{ "do": "media", "id": in_bin }]);
    std::fs::write(&file, song.to_string()).expect("the song's file");
    let copy = run.start(&[
        ("SOFTPRESENTER_PRETEND_NDI", "2"),
        ("SOFTPRESENTER_NDI", "Stream"),
        ("SOFTPRESENTER_NDI_SAMPLE", "40,40,300,150"),
    ]);
    // How bright the corner is once it rests on something other than black, and other than
    // what it showed before (`was`): the video goes on sending pictures, so the last several
    // the same is the screen at rest.
    let rests_on = |what: &str, was: Option<f64>| {
        let from = run.log().len();
        let began = Instant::now();
        loop {
            let log = run.log();
            let since = audience_pictures(log.get(from..).unwrap_or_default());
            if let [.., a, b, c, d, e, f] = since.as_slice()
                && *f > 1.0
                && was.is_none_or(|was| (*f - was).abs() > 3.0)
                && [a, b, c, d, e].iter().all(|mean| (**mean - f).abs() < 0.5)
            {
                return *f;
            }
            assert!(
                began.elapsed() < Duration::from_secs(40),
                "{what}: the audience screen's picture never came to rest: {since:.1?}{}",
                run.context()
            );
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    // From the bin, with nothing else on screen.
    copy.ok(&["media", "show", "Bright.mkv"]);
    let from_bin = rests_on("the video shown from the media bin", None);
    assert!(from_bin > 150.0, "the video from the bin is sent light grey, not {from_bin:.1}{}", run.context());
    // Behind a slide's words, the theme's shade lies over it, as it is there to.
    copy.ok(&["go", "Plain", "1"]);
    let under_words = rests_on("the video behind a slide's words", Some(from_bin));
    assert!(
        under_words < from_bin * 0.6,
        "the shade behind the words lies over the video: {under_words:.1} beside {from_bin:.1}{}",
        run.context()
    );
    copy.ok(&["clear", "all"]);
    // The slide that is only the video.
    let slide = copy.ok(&["slide", "Plain", "2"]).data;
    assert_eq!(slide["objects"], serde_json::json!([]), "the slide has nothing of its own: {slide}");
    assert_eq!(slide["actions"], serde_json::json!(["Show Media: Bright.mkv"]), "{slide}");
    copy.ok(&["go", "Plain", "2"]);
    assert_eq!(copy.status()["media"], "Bright.mkv");
    let by_slide = rests_on("the video a slide shows by itself", None);
    assert!(
        (by_slide - from_bin).abs() < 3.0,
        "the video a song's slide shows by itself was sent at {by_slide:.1}, and from the media bin at \
         {from_bin:.1}{}",
        run.context()
    );
    println!("e2e: {name}: from the bin {from_bin:.1}, behind words {under_words:.1}, by a slide alone {by_slide:.1}");
    copy.quit().assert_clean(&run);
}

#[test]
fn a_picture_from_the_media_bin_shows_behind_the_words_and_clears() {
    let Some(run) = Run::new("a_picture_from_the_media_bin_shows_behind_the_words_and_clears") else { return };
    let blue = run.file("Blue.png");
    let green = run.file("Green.png");
    write_png(&blue, [30, 90, 200]);
    write_png(&green, [40, 160, 60]);
    let copy = run.start(&[]);
    let added = copy.ok(&["media", "add", &blue.to_string_lossy(), &green.to_string_lossy()]);
    assert!(added.text.contains("Added 2 to the media bin"), "{}", added.text);
    assert_eq!(copy.ok(&["media"]).data, serde_json::json!(["Blue.png", "Green.png"]));
    // Words on screen, the picture behind them.
    copy.ok(&["go", "Sample song", "1"]);
    copy.ok(&["media", "show", "blue"]);
    let status = copy.status();
    assert_eq!(status["media"], "Blue.png", "{status}");
    copy.assert_live("Sample song", 1);
    copy.ok(&["media", "next"]);
    assert_eq!(copy.status()["media"], "Green.png");
    copy.ok(&["media", "set", "green", "scaling=fit"]);
    copy.refused(&["media", "set", "green", "loop=on"], "loop is for videos");
    // Cleared: the picture goes, the words stay.
    copy.ok(&["clear", "media"]);
    let status = copy.status();
    assert!(status["media"].is_null(), "{status}");
    copy.assert_live("Sample song", 1);
    copy.ok(&["media", "show", "1"]);
    assert_eq!(copy.status()["media"], "Blue.png");
    copy.ok(&["next"]);
    assert_eq!(copy.status()["media"], "Blue.png", "the picture stays behind the next slide");
    copy.ok(&["clear"]);
    assert_eq!(filled(&copy.status()), [false; 6]);

    copy.quit().assert_clean(&run);
    let bin = std::fs::read_to_string(run.data.join("media.json")).unwrap_or_default();
    assert!(bin.contains("Blue.png") && bin.contains("Green.png"), "the media bin was saved: {bin}");
}

#[test]
fn media_moved_in_the_bin_keeps_showing_and_its_order_survives_a_restart() {
    let Some(run) = Run::new("media_moved_in_the_bin_keeps_showing_and_its_order_survives_a_restart") else { return };
    let files: Vec<_> = ["Blue.png", "Green.png", "Red.png"].iter().map(|name| run.file(name)).collect();
    for (file, colour) in files.iter().zip([[30, 90, 200], [40, 160, 60], [200, 40, 40]]) {
        write_png(file, colour);
    }
    let copy = run.start(&[]);
    let mut add = vec!["media".to_owned(), "add".to_owned()];
    add.extend(files.iter().map(|file| file.to_string_lossy().into_owned()));
    copy.ok(&add.iter().map(String::as_str).collect::<Vec<_>>());
    copy.ok(&["media", "show", "green"]);
    // One place at a time, as the tile's menu moves it: what is on screen stays on screen.
    let moved = copy.ok(&["media", "move", "red", "left"]);
    assert!(moved.text.contains("Red.png is now number 2"), "{}", moved.text);
    assert_eq!(copy.ok(&["media"]).data, serde_json::json!(["Blue.png", "Red.png", "Green.png"]));
    assert_eq!(copy.status()["media"], "Green.png", "the picture on screen is the one it was");
    // The one on screen moved: still on screen.
    copy.ok(&["media", "move", "green", "to", "1"]);
    assert_eq!(copy.ok(&["media"]).data, serde_json::json!(["Green.png", "Blue.png", "Red.png"]));
    assert_eq!(copy.status()["media"], "Green.png");
    copy.refused(&["media", "move", "green", "left"], "already first");
    copy.refused(&["media", "move", "red", "right"], "already last");
    copy.refused(&["media", "move", "red", "to", "9"], "there is no place 9");
    // Next goes on from where the one on screen is now.
    copy.ok(&["media", "next"]);
    assert_eq!(copy.status()["media"], "Blue.png");
    copy.ok(&["media", "move", "blue", "right"]);
    copy.quit().assert_clean(&run);
    // The order is the bin's own, written by the library's writer: the next start has it.
    let copy = run.start(&[]);
    assert_eq!(copy.ok(&["media"]).data, serde_json::json!(["Green.png", "Red.png", "Blue.png"]));
    copy.quit().assert_clean(&run);
}

#[test]
fn import_files_land_after_the_open_item_or_at_the_end_and_undo_together() {
    let Some(run) = Run::new("import_files_land_after_the_open_item_or_at_the_end_and_undo_together") else { return };
    let first = run.file("First import.sppres");
    let second = run.file("Second import.txt");
    std::fs::write(&first, sp_model::to_json(&sp_model::parse_song_text("First import", "[Verse 1]\nHere we sing")))
        .expect("the song document");
    std::fs::write(&second, "[Verse 1]\nAnd here again").expect("the text file");
    let paths = std::env::join_paths([first, second]).unwrap();
    let copy = run.start(&[("SOFTPRESENTER_IMPORT_FILES", paths.to_str().unwrap())]);
    for list in ["With an open item", "With no open item"] {
        copy.ok(&["playlist", "new", list]);
        copy.ok(&["playlist", "add", "Sample song", "to", list]);
        copy.ok(&["playlist", "header", "Closing", "in", list]);
        copy.ok(&["playlist", "open", list]);
        let open = list == "With an open item";
        if open {
            copy.ok(&["playlist", "go", "1", "1"]);
        } else {
            copy.ok(&["clear", "all"]);
            assert!(copy.status()["playlist"]["item"].is_null());
        }
        let live = copy.live();
        copy.ok(&["menu", "Import"]);
        let status = copy.wait_for("the import's first song picked", Duration::from_secs(15), |status| {
            status["playlist"]["item_last_opened"] == "First import"
        });
        assert_eq!(status["playlist"]["listed"], true);
        assert_eq!(status["playlist"]["name"], list);
        assert_eq!(status["selected_song"], "First import");
        assert_eq!(copy.live(), live, "the import leaves the screens alone");
        let titles = || {
            copy.ok(&["playlist", list])
                .data
                .as_array()
                .unwrap()
                .iter()
                .map(|item| item["title"].as_str().unwrap().to_owned())
                .collect::<Vec<_>>()
        };
        let expected = if open {
            ["Sample song", "First import", "Second import", "Closing"]
        } else {
            ["Sample song", "Closing", "First import", "Second import"]
        };
        assert_eq!(titles(), expected);
        copy.ok(&["undo"]);
        assert_eq!(titles(), ["Sample song", "Closing"]);
        copy.ok(&["redo"]);
        assert_eq!(titles(), expected);
    }
    copy.quit().assert_clean(&run);
}

#[test]
fn import_files_join_the_listed_library_and_one_undo_removes_them() {
    let Some(run) = Run::new("import_files_join_the_listed_library_and_one_undo_removes_them") else { return };
    let first = run.file("Imported lyrics.txt");
    let second = run.file("Imported chords.cho");
    std::fs::write(&first, "[Verse 1]\nA light on the hill").expect("the text file");
    std::fs::write(&second, "{title: Imported chords}\n{start_of_verse}\nAnother light\nAhead\n{end_of_verse}\n")
        .expect("the ChordPro song");
    let paths = std::env::join_paths([first, second]).unwrap();
    let copy = run.start(&[("SOFTPRESENTER_IMPORT_FILES", paths.to_str().unwrap())]);
    copy.ok(&["library", "new", "Hymns"]);
    copy.ok(&["library", "open", "Hymns"]);
    copy.ok(&["menu", "Import"]);
    let status = copy.wait_for("the library import selected", Duration::from_secs(15), |status| {
        status["selected_song"] == "Imported lyrics"
    });
    assert_eq!(status["playlist"]["listed"], false);
    assert!(status["live"].is_null());
    let titles = || {
        copy.ok(&["library", "Hymns"])
            .data
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["title"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(titles(), ["Imported lyrics", "Imported chords"]);
    std::fs::write(run.file("Imported lyrics.txt"), "[Verse 1]\nWords for a second import")
        .expect("the replacement text file");
    copy.ok(&["menu", "Import"]);
    assert_eq!(titles(), ["Imported lyrics", "Imported chords", "Imported lyrics"]);
    copy.ok(&["undo"]);
    assert_eq!(titles(), ["Imported lyrics", "Imported chords"]);
    copy.ok(&["undo"]);
    assert!(titles().is_empty());
    copy.quit().assert_clean(&run);
}

#[test]
fn undo_from_all_songs_removes_the_imported_files_across_a_restart() {
    let Some(run) = Run::new("undo_from_all_songs_removes_the_imported_files_across_a_restart") else { return };
    let first = run.file("First library import.txt");
    let second = run.file("Second library import.txt");
    std::fs::write(&first, "[Verse 1]\nFrom the first file").expect("first song");
    std::fs::write(&second, "[Verse 1]\nFrom the second file").expect("second song");
    let paths = std::env::join_paths([first, second]).unwrap();
    let copy = run.start(&[("SOFTPRESENTER_IMPORT_FILES", paths.to_str().unwrap())]);
    copy.ok(&["library", "open", "all"]);
    copy.ok(&["menu", "Import"]);
    let status = copy.wait_for("first song picked", Duration::from_secs(15), |status| {
        status["selected_song"] == "First library import"
    });
    assert_eq!(status["playlist"]["listed"], false);
    let songs = || copy.ok(&["songs"]).text;
    assert!(songs().contains("First library import") && songs().contains("Second library import"));
    copy.ok(&["undo"]);
    assert!(!songs().contains("First library import") && !songs().contains("Second library import"));
    copy.ok(&["redo"]);
    assert!(songs().contains("First library import") && songs().contains("Second library import"));
    copy.ok(&["undo"]);
    copy.quit().assert_clean(&run);
    let copy = run.start(&[]);
    assert!(!copy.ok(&["songs"]).text.contains("library import"));
    copy.quit().assert_clean(&run);
}

/// An import undone and redone while its songs' files are still being written, and one of them read
/// again at once: every song has its file afterwards, and is there after a restart.
#[test]
fn an_import_redone_keeps_the_file_of_a_song_read_again_at_once() {
    let Some(run) = Run::new("an_import_redone_keeps_the_file_of_a_song_read_again_at_once") else { return };
    let imported = ["Amber", "Birch", "Cedar", "Dawn", "Ember"];
    let files = imported.map(|title| {
        let file = run.file(&format!("{title}.txt"));
        std::fs::write(&file, song_text(&[("Verse 1", &format!("{title} words"))])).expect("the song's file");
        file
    });
    let paths = std::env::join_paths(files).unwrap();
    let copy =
        run.start(&[("SOFTPRESENTER_IMPORT_FILES", paths.to_str().unwrap()), ("SOFTPRESENTER_SLOW_WRITES", "1000")]);
    copy.ok(&["library", "open", "all"]);
    copy.ok(&["menu", "Import"]);
    copy.wait_for("the first song picked", Duration::from_secs(15), |status| status["selected_song"] == "Amber");
    copy.ok(&["undo"]);
    copy.ok(&["redo"]);
    copy.ok(&["song", "reload", "Ember", "--now"]);
    copy.quit().assert_clean(&run);
    let written = || {
        let songs = std::fs::read_dir(run.data.join("Songs")).expect("the songs").flatten();
        let texts: Vec<String> = songs.filter_map(|song| std::fs::read_to_string(song.path()).ok()).collect();
        imported.map(|title| texts.iter().filter(|text| text.contains(&format!("{title} words"))).count())
    };
    assert_eq!(written(), [1; 5], "a file each{}", run.context());
    let copy = run.start(&[]);
    let have = titles(&copy);
    assert!(imported.iter().all(|title| have.iter().any(|have| have == title)), "after a restart: {have:?}");
    copy.quit().assert_clean(&run);
}

/// An import undone while its songs are up takes them off, as deleting them does: the slide, and
/// the song on the Announcements layer. No show key brings one back. What isn't the import's
/// stays on screen.
#[test]
fn undo_of_an_import_takes_its_songs_off_the_screens() {
    let Some(run) = Run::new("undo_of_an_import_takes_its_songs_off_the_screens") else { return };
    let files = ["Harbour", "Notices"].map(|title| {
        let file = run.file(&format!("{title}.txt"));
        std::fs::write(&file, song_text(&[("Verse 1", &format!("{title} words"))])).expect("the song's file");
        file
    });
    let paths = std::env::join_paths(files).unwrap();
    let copy = run.start(&[("SOFTPRESENTER_IMPORT_FILES", paths.to_str().unwrap())]);
    copy.ok(&["song", "new", "Alpha", "--words", "Alpha words"]);
    copy.ok(&["library", "open", "all"]);
    copy.ok(&["menu", "Import"]);
    copy.wait_for("the first song picked", Duration::from_secs(15), |status| status["selected_song"] == "Harbour");
    copy.ok(&["go", "Harbour"]);
    copy.ok(&["announce", "Notices"]);
    let status = copy.status();
    assert_eq!(status["live"]["song"], "Harbour", "{status}");
    assert_eq!(status["announcements"], "Notices, slide 1", "{status}");
    copy.ok(&["undo"]);
    let status = copy.status();
    assert!(status["live"].is_null(), "its slide came off: {status}");
    assert!(status["announcements"].is_null(), "and so did its announcement: {status}");
    copy.ok(&["clear"]);
    for key in ["next", "previous", "first", "last"] {
        run.sp(&[key]);
        let status = copy.status();
        assert!(status["live"].is_null(), "{key} brought nothing back: {status}");
    }
    // Done again with nothing on screen, its songs are back in the library, and only there.
    copy.ok(&["redo"]);
    let status = copy.status();
    assert!(status["live"].is_null() && status["announcements"].is_null(), "{status}");
    let songs = copy.ok(&["songs"]).text;
    assert!(songs.contains("Harbour") && songs.contains("Notices"), "{songs}");
    // Another song on both layers is no business of the import's.
    copy.ok(&["go", "Alpha"]);
    copy.ok(&["announce", "Alpha"]);
    copy.ok(&["undo"]);
    let status = copy.status();
    assert_eq!(status["live"]["song"], "Alpha", "{status}");
    assert_eq!(status["announcements"], "Alpha, slide 1", "{status}");
    copy.quit().assert_clean(&run);
}

/// An import undone leaves a song of it that words are typed for in Edit Words, open or left
/// there: in the library, on the screens, and with its words, which are in it after a quit. The
/// others go. Done again, those come back, and the one that stayed is there once.
#[test]
fn undo_of_an_import_leaves_a_song_with_words_typed_in_edit_words() {
    for left in [true, false] {
        let name = "undo_of_an_import_leaves_a_song_with_words_typed_in_edit_words";
        let Some(run) = Run::new(name) else { return };
        let paths = ["Harbour", "Lantern"].map(|title| {
            let file = run.file(&format!("{title}.txt"));
            std::fs::write(&file, song_text(&[("Verse 1", &format!("{title} words"))])).expect("the song's file");
            file
        });
        let paths = std::env::join_paths(paths).unwrap();
        let copy = run.start(&[
            ("SOFTPRESENTER_IMPORT_FILES", paths.to_str().unwrap()),
            ("SOFTPRESENTER_WORDS_TYPED", WORDS_TYPED),
        ]);
        copy.ok(&["song", "new", "Alpha", "--words", "Alpha words"]);
        copy.ok(&["library", "open", "all"]);
        copy.ok(&["menu", "Import"]);
        copy.wait_for("the first song picked", Duration::from_secs(15), |status| status["selected_song"] == "Harbour");
        copy.ok(&["go", "Harbour"]);
        copy.ok(&["view", "words", "Harbour"]);
        if left {
            // Left there for another song's.
            copy.ok(&["view", "words", "Alpha"]);
        }
        let count = |title: &str| titles(&copy).iter().filter(|have| *have == title).count();
        let undone = copy.ok(&["undo"]).text;
        assert!(
            undone.contains("Undid the import.") && undone.contains("Harbour\u{201d} has changed since"),
            "{undone}"
        );
        copy.assert_live("Harbour", 1);
        assert_eq!((count("Harbour"), count("Lantern")), (1, 0));
        copy.ok(&["redo"]);
        copy.assert_live("Harbour", 1);
        assert_eq!((count("Harbour"), count("Lantern")), (1, 1), "each once");
        copy.quit().assert_clean(&run);
        let copy = run.start(&[]);
        let have = titles(&copy);
        let count = |title: &str| have.iter().filter(|have| *have == title).count();
        assert_eq!((count("Harbour"), count("Lantern")), (1, 1), "each once after a restart: {have:?}");
        let words = copy.ok(&["song", "text", "Harbour"]).text;
        assert!(words.contains("Harbour words") && words.contains(TYPED), "{words}{}", run.context());
        copy.quit().assert_clean(&run);
    }
}

/// When every song of an import has words typed for it, Undo says it can't take it back, and what
/// came before the import can still be undone.
#[test]
fn undo_of_an_import_is_refused_when_all_its_songs_have_words_typed() {
    let name = "undo_of_an_import_is_refused_when_all_its_songs_have_words_typed";
    let Some(run) = Run::new(name) else { return };
    let file = run.file("Harbour.txt");
    std::fs::write(&file, song_text(&[("Verse 1", "Harbour words")])).expect("the song's file");
    let copy = run
        .start(&[("SOFTPRESENTER_IMPORT_FILES", file.to_str().unwrap()), ("SOFTPRESENTER_WORDS_TYPED", WORDS_TYPED)]);
    copy.ok(&["playlist", "new", "Earlier"]);
    copy.ok(&["playlist", "delete", "Earlier"]);
    copy.ok(&["library", "open", "all"]);
    copy.ok(&["menu", "Import"]);
    copy.wait_for("the song picked", Duration::from_secs(15), |status| status["selected_song"] == "Harbour");
    copy.ok(&["view", "words", "Harbour"]);
    copy.refused(&["undo"], "has changed since, so that can't be undone.");
    assert!(titles(&copy).iter().any(|have| have == "Harbour"));
    copy.ok(&["undo"]);
    assert!(copy.ok(&["playlists"]).text.contains("Earlier"), "the playlist deleted before is back");
    copy.quit().assert_clean(&run);
}

/// A song as a free songbook brings it, nobody having changed it, in the Songs folder of a copy yet
/// to start: its mark holds the fingerprint of the song with its ids numbered in order
/// (`catalog::fingerprint`). Its file.
fn songbook_song(run: &Run, key: &str, title: &str, words: &str) -> PathBuf {
    use sha2::{Digest, Sha256};
    use sp_model::Uuid;
    let mut song = sp_model::parse_song_text(title, words);
    song.id = Uuid::nil();
    let mut next = 0;
    let mut fresh = || {
        next += 1;
        Uuid::from_u128(next)
    };
    for group in &mut song.groups {
        group.id = fresh();
        for slide in &mut group.slides {
            slide.id = fresh();
            slide.objects.iter_mut().for_each(|object| object.id = fresh());
        }
    }
    let made: String =
        Sha256::digest(sp_model::to_json(&song).as_bytes())[..8].iter().map(|b| format!("{b:02x}")).collect();
    song.id = Uuid::new_v4();
    let origin = serde_json::json!({
        "source": "free-songbooks", "key": key, "language": "cs", "text_hash": "", "made_hash": made,
        "added": "2026-12-01"
    });
    song.catalog = Some(serde_json::from_value(origin).expect("the songbook's mark"));
    let songs = run.data.join("Songs");
    std::fs::create_dir_all(&songs).expect("the Songs folder");
    let file = songs.join(format!("{}.sppres", song.id));
    std::fs::write(&file, sp_model::to_json(&song)).expect("the song's file");
    file
}

/// A free songbook removed takes its songs off the screens, slide and Announcements layer alike,
/// `sp` having said so first, and Next doesn't bring them back. A song of it that stays (a
/// playlist has it) stays up.
#[test]
fn a_free_songbook_removed_comes_off_the_screens() {
    let Some(run) = Run::new("a_free_songbook_removed_comes_off_the_screens") else { return };
    for (key, title) in [
        ("kancionaly-cb/1", "One"),
        ("kancionaly-cb/2", "Two"),
        ("laudate/1", "Three"),
        ("vanoce/1", "Four"),
        ("vanoce/2", "Five"),
    ] {
        songbook_song(&run, key, title, &format!("[Verse 1]\nWords of {title}"));
    }

    let copy = run.start(&[]);
    let titles = || -> Vec<String> {
        let songs = copy.ok(&["songs"]).data;
        let songs = songs.as_array().expect("the songs").clone();
        songs.iter().map(|song| song["title"].as_str().unwrap_or_default().to_owned()).collect()
    };
    let has = |title: &str| titles().iter().any(|have| have == title);
    let up = || {
        let status = copy.status();
        (status["live"]["song"].clone(), status["announcements"].clone())
    };

    // Both of the songbook's songs that go are up, a slide and an announcement.
    copy.ok(&["go", "Three"]);
    copy.ok(&["announce", "Three"]);
    let both = (Value::from("Three"), Value::from("Three, slide 1"));
    copy.refused(
        &["songbook", "remove", "laudate"],
        "One of them is on the screens now; it comes off. One of them is playing on the Announcements layer; that stops.",
    );
    assert_eq!(up(), both, "asking changes nothing");
    copy.ok(&["songbook", "remove", "laudate", "--yes"]);
    assert_eq!(up(), (Value::Null, Value::Null));
    assert!(!has("Three"), "it left the library");
    copy.sp(&["next"]);
    assert_ne!(up().0, "Three", "Next doesn't bring it back");

    // Two is in a playlist, so it stays the church's own, and on the screens.
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "Two"]);
    copy.ok(&["go", "Two"]);
    copy.ok(&["announce", "One"]);
    copy.refused(
        &["songbook", "remove", "kancionaly-cb"],
        "library uses. One of them is playing on the Announcements layer; that stops. Add --yes",
    );
    copy.ok(&["songbook", "remove", "kancionaly-cb", "--yes"]);
    assert_eq!(up(), (Value::from("Two"), Value::Null));
    assert!(has("Two") && !has("One"));

    // One open in the editor stays, and on the screens; nothing is said of it.
    // (Chosen first: `go` leaves the song the window has chosen, which the editor opens.)
    copy.ok(&["select", "Four"]);
    copy.ok(&["go", "Four"]);
    copy.ok(&["menu", "EditView"]);
    copy.refused(&["songbook", "remove", "vanoce"], "library uses. Add --yes");
    copy.ok(&["songbook", "remove", "vanoce", "--yes"]);
    assert_eq!(up().0, "Four");
    assert!(has("Four") && !has("Five"));
    copy.quit().assert_clean(&run);
}

/// A large library's second start takes the songs from the packed copy the first one wrote; one
/// changed by the app since, one changed by another program that kept its size and date, and one
/// another program has written and still holds open, reached by Next in a playlist, show their new
/// words; one deleted is gone; and no song is taken for one changed outside.
#[test]
fn a_large_library_starts_from_its_packed_copy_and_shows_every_change() {
    const SONGS: usize = 300;
    /// Kept on Windows without it.
    const ON: [(&str, &str); 1] = [("SOFTPRESENTER_SONG_PACK", "on")];
    const WRITTEN: Duration = Duration::from_secs(60);
    let Some(run) = Run::new("a_large_library_starts_from_its_packed_copy_and_shows_every_change") else { return };
    let songs = run.data.join("Songs");
    std::fs::create_dir_all(&songs).expect("the Songs folder");
    let files: Vec<PathBuf> = (0..SONGS)
        .map(|n| {
            let title = format!("Field {n:03}");
            let song = sp_model::parse_song_text(&title, &format!("[Verse 1]\nThe morning of field {n:03}"));
            let file = songs.join(format!("{}.sppres", song.id));
            std::fs::write(&file, sp_model::to_json(&song)).expect("a song");
            file
        })
        .collect();
    let packed_said = |run: &Run| {
        let log = run.log();
        let line = log.lines().rev().find(|line| line.contains("[start] songs: ")).unwrap_or_default().to_owned();
        line.split_once("[start] ").map(|(_, said)| said.to_owned()).unwrap_or_default()
    };
    let written = |run: &Run| run.log().matches("the packed copy of ").count();

    let copy = run.start(&ON);
    assert!(packed_said(&run).starts_with("songs: 0 of 300 files taken from the packed copy (not used"));
    wait_until(&run, "the copy written", WRITTEN, || written(&run) == 1);
    copy.ok(&["slide", "text", "Field 001", "1", "The evening the app wrote"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "Field 004", "to", "Sunday"]);
    copy.ok(&["playlist", "add", "Field 005", "to", "Sunday"]);
    copy.quit().assert_clean(&run);

    let meta = std::fs::metadata(&files[2]).expect("a song's file");
    let words = std::fs::read_to_string(&files[2]).expect("a song's file");
    std::fs::write(&files[2], words.replace("The morning of", "The evening of")).expect("changed outside");
    let file = std::fs::File::options().write(true).open(&files[2]).expect("a song's file");
    file.set_modified(meta.modified().expect("its date")).expect("its date put back");
    drop(file);
    assert_eq!(std::fs::metadata(&files[2]).expect("a song's file").len(), meta.len());
    std::fs::remove_file(&files[3]).expect("a song deleted");
    let words = std::fs::read_to_string(&files[5]).expect("a song's file");
    let mut held = std::fs::File::options().write(true).open(&files[5]).expect("a song's file");
    held.write_all(words.replace("The morning of", "The evening of").as_bytes()).expect("changed, still open");

    let copy = run.start(&ON);
    assert!(packed_said(&run).starts_with("songs: 296 of 299 files"), "{}", packed_said(&run));
    // From one playlist song into the next, which nobody has opened.
    copy.ok(&["continuous", "on"]);
    copy.ok(&["playlist", "go", "1", "1", "in", "Sunday"]);
    copy.ok(&["next"]);
    assert_eq!(copy.status()["live"]["words"], "The evening of field 005");
    drop(held);
    let live = |copy: &Copy<'_>, song: &str| {
        copy.ok(&["go", song]);
        copy.status()["live"]["words"].clone()
    };
    assert_eq!(live(&copy, "Field 001"), "The evening the app wrote");
    assert_eq!(live(&copy, "Field 002"), "The evening of field 002");
    assert_eq!(live(&copy, "Field 004"), "The morning of field 004");
    assert!(!titles(&copy).iter().any(|title| title == "Field 003"));
    // A song from the copy is as its file is to the app: it is changed and saved, unasked.
    copy.ok(&["slide", "text", "Field 004", "1", "The evening of a packed song"]);
    assert_eq!(asked_about_files(&copy), 0);
    wait_until(&run, "the copy written again", WRITTEN, || written(&run) == 2);
    copy.quit().assert_clean(&run);
    let cache = std::fs::read(run.data.join("songs-at-start.cache")).expect("the packed copy");
    assert!(!String::from_utf8_lossy(&cache).contains("field 003"), "a deleted song's words leave the copy");

    // Switched off: every file is opened, and the copy is let alone.
    let copy = run.start(&[("SOFTPRESENTER_SONG_PACK", "off")]);
    assert!(packed_said(&run).starts_with("songs: all 299 files opened"), "{}", packed_said(&run));
    assert_eq!(live(&copy, "Field 004"), "The evening of a packed song");
    copy.quit().assert_clean(&run);
    assert_eq!(std::fs::read(run.data.join("songs-at-start.cache")).expect("the packed copy"), cache);
}

/// The question whether to read a song again, its file changed outside the app while it was on
/// screen, goes with the song when its import is undone: neither answer could do anything then.
#[test]
fn a_question_about_a_songs_file_goes_when_the_song_does() {
    let Some(run) = Run::new("a_question_about_a_songs_file_goes_when_the_song_does") else { return };
    let text = run.file("Harbour.txt");
    std::fs::write(&text, song_text(&[("Verse 1", "Harbour words")])).expect("the song's file");
    let paths = std::env::join_paths([&text]).unwrap();
    let copy = run.start(&[("SOFTPRESENTER_IMPORT_FILES", paths.to_str().unwrap())]);
    copy.ok(&["library", "open", "all"]);
    copy.ok(&["menu", "Import"]);
    copy.wait_for("the song brought in", Duration::from_secs(15), |status| status["selected_song"] == "Harbour");
    let songs = run.data.join("Songs");
    let imported = || {
        std::fs::read_dir(&songs).expect("the Songs folder").flatten().map(|entry| entry.path()).find(|path| {
            path.extension().is_some_and(|kind| kind == "sppres")
                && std::fs::read_to_string(path).is_ok_and(|song| song.contains("Harbour words"))
        })
    };
    wait_until(&run, "the song's file", Duration::from_secs(10), || imported().is_some());
    let imported = imported().expect("the song's file");
    copy.ok(&["go", "Harbour"]);
    change_outside(&imported, "Harbour words");
    // Its file is looked at when it is opened: on screen, it is asked about, not read again.
    copy.ok(&["select", "Harbour"]);
    assert_eq!(asked_about_files(&copy), 1, "{}", copy.ok(&["notices"]).text);
    copy.ok(&["undo"]);
    assert!(copy.status()["live"].is_null(), "it came off");
    assert_eq!(asked_about_files(&copy), 0, "{}", copy.ok(&["notices"]).text);
    copy.quit().assert_clean(&run);
}

/// Nobody looks at the library's folders in a copy started with this: a song's file changed
/// outside the app is found only when the song is opened.
const LOOK_OFF: (&str, &str) = ("SOFTPRESENTER_LIBRARY_LOOK", "off");

/// Changes a song's file as another program would.
fn change_outside(file: &Path, words: &str) {
    let was = std::fs::read_to_string(file).expect("the song's file");
    assert!(was.contains(words), "{was}");
    std::fs::write(file, was.replace(words, "Words from elsewhere")).expect("changed outside");
}

/// How many songs the notices ask about, their files changed outside the app.
fn asked_about_files(copy: &Copy<'_>) -> usize {
    copy.ok(&["notices"]).data.to_string().matches("was changed outside SoftPresenter").count()
}

/// The titles of the songs in the library.
fn titles(copy: &Copy<'_>) -> Vec<String> {
    let songs = copy.ok(&["songs"]).data;
    let songs = songs.as_array().expect("the songs");
    songs.iter().map(|song| song["title"].as_str().unwrap_or_default().to_owned()).collect()
}

/// Whether the app counts a free songbook as installed.
fn songbook_installed(copy: &Copy<'_>, id: &str) -> bool {
    let books = copy.ok(&["songbooks"]).data;
    let books = books["songbooks"].as_array().expect("the songbooks");
    books.iter().any(|book| book["id"] == id && book["installed"] == true)
}

/// Removes a free songbook from a copy started with SOFTPRESENTER_SONGBOOK_LOOK_UNTIL=`until`,
/// and does `meanwhile` once its songs are looked through and before any goes, however long that
/// takes: it ends the look itself.
fn remove_songbook_while(run: &Run, id: &str, until: &Path, meanwhile: impl FnOnce()) {
    let from = run.log().len();
    let mut command = run.program();
    command.args(["songbook", "remove", id, "--yes"]).stdout(Stdio::piped()).stderr(Stdio::piped());
    let removing = command.spawn().expect("the remove asked for");
    wait_for_log(run, from, "looked through them; waiting for", Duration::from_secs(60));
    meanwhile();
    std::fs::write(until, "").expect("the look's end");
    let removed = removing.wait_with_output().expect("the songbook removed");
    assert!(removed.status.success(), "{}{}", String::from_utf8_lossy(&removed.stderr), run.context());
}

/// A free songbook's song whose file was changed outside the app stays when the songbook is
/// removed, as one changed in the app does: on the screens, with the question about it, or, when
/// nobody has opened it since, read again as it is opened. Either is the church's own from then
/// on, in its file too. So does one whose file was deleted, while the question about it waits.
#[test]
fn a_song_changed_outside_the_app_stays_when_its_songbook_is_removed() {
    let name = "a_song_changed_outside_the_app_stays_when_its_songbook_is_removed";
    let Some(run) = Run::new(name) else { return };
    let songs = [("laudate/1", "Three"), ("laudate/2", "Four"), ("laudate/3", "Five"), ("laudate/4", "Six")];
    let [asked, unseen, gone, deleted] =
        songs.map(|(key, title)| songbook_song(&run, key, title, &format!("[Verse 1]\nWords of {title}")));
    let copy = run.start(&[LOOK_OFF]);
    copy.ok(&["go", "Three"]);
    change_outside(&asked, "Words of Three");
    copy.ok(&["select", "Three"]);
    assert_eq!(asked_about_files(&copy), 1, "{}", copy.ok(&["notices"]).text);
    change_outside(&unseen, "Words of Four");
    std::fs::remove_file(&deleted).expect("a file deleted outside");
    copy.ok(&["select", "Six"]);
    assert_eq!(asked_about_files(&copy), 2, "{}", copy.ok(&["notices"]).text);

    copy.ok(&["songbook", "remove", "laudate", "--yes"]);
    copy.assert_live("Three", 1);
    assert_eq!(asked_about_files(&copy), 2, "their questions stay: {}", copy.ok(&["notices"]).text);
    // They never left the list, to be brought back into it.
    assert!(run.log().contains("removed laudate: 1 songs gone, 3 kept"), "{}", run.context());
    wait_until(&run, "the unchanged song's file gone", Duration::from_secs(20), || !gone.exists());
    let have = titles(&copy);
    let has = |title: &str| have.iter().any(|have| have == title);
    assert!(has("Three") && has("Four") && has("Six") && !has("Five"), "{have:?}");
    for file in [&asked, &unseen] {
        let song = std::fs::read_to_string(file).expect("a changed song's file stays");
        assert!(song.contains("Words from elsewhere"), "not written over: {song}");
    }
    assert!(!songbook_installed(&copy, "laudate"));

    // Read again, by the answer to the question and by opening it, they are the church's own.
    copy.ok(&["song", "reload", "Three", "--now"]);
    assert_eq!(asked_about_files(&copy), 1, "{}", copy.ok(&["notices"]).text);
    copy.ok(&["select", "Four"]);
    for title in ["Three", "Four"] {
        assert!(song_says(&copy, title, "Words from elsewhere"), "{title}{}", run.context());
    }
    assert!(!songbook_installed(&copy, "laudate"));
    copy.quit().assert_clean(&run);
    let copy = run.start(&[]);
    assert!(!songbook_installed(&copy, "laudate"), "nor after a restart");
    assert!(song_says(&copy, "Three", "Words from elsewhere") && song_says(&copy, "Four", "Words from elsewhere"));
    copy.quit().assert_clean(&run);
}

/// One changed outside the app that nobody has read again before the app quits, whether it was
/// asked about or not, is the church's own at the next start too: the songbook isn't installed
/// again, and the file keeps the words it was given.
#[test]
fn a_song_changed_outside_and_not_read_again_is_the_churchs_own_after_a_restart() {
    let name = "a_song_changed_outside_and_not_read_again_is_the_churchs_own_after_a_restart";
    let Some(run) = Run::new(name) else { return };
    let files = [("laudate/1", "Three"), ("laudate/2", "Four")]
        .map(|(key, title)| songbook_song(&run, key, title, &format!("[Verse 1]\nWords of {title}")));
    let copy = run.start(&[LOOK_OFF]);
    copy.ok(&["go", "Three"]);
    change_outside(&files[0], "Words of Three");
    copy.ok(&["select", "Three"]);
    assert_eq!(asked_about_files(&copy), 1, "{}", copy.ok(&["notices"]).text);
    change_outside(&files[1], "Words of Four");
    copy.ok(&["songbook", "remove", "laudate", "--yes"]);
    assert!(!songbook_installed(&copy, "laudate"));
    copy.quit().assert_clean(&run);
    let read = |file: &Path| std::fs::read_to_string(file).expect("the song's file");
    for file in &files {
        let song = read(file);
        assert!(song.contains("Words from elsewhere") && song.contains("free-songbooks"), "as it was left: {song}");
    }

    // The second start has their files saved without the mark, and the third needs no note.
    for start in ["next", "one after"] {
        let copy = run.start(&[]);
        assert!(!songbook_installed(&copy, "laudate"), "the {start}{}", run.context());
        for title in ["Three", "Four"] {
            assert!(song_says(&copy, title, "Words from elsewhere"), "{title}, the {start}{}", run.context());
        }
        copy.quit().assert_clean(&run);
        for file in &files {
            let song = read(file);
            assert!(song.contains("Words from elsewhere") && !song.contains("free-songbooks"), "{song}");
        }
    }
    let settings = read(&run.data.join("preferences.json"));
    assert!(!settings.contains("own_songs"), "{settings}");
}

/// A song's file changed outside the app after it was looked at, and before it goes, isn't moved
/// to the Trash: the song comes back into the list, with the file's words, and one that a
/// playlist uses isn't written over. Both are the church's own, after a restart too.
#[test]
fn a_song_changed_outside_after_it_was_looked_at_isnt_moved_to_the_trash() {
    let name = "a_song_changed_outside_after_it_was_looked_at_isnt_moved_to_the_trash";
    let Some(run) = Run::new(name) else { return };
    let [changed, gone, listed] = [("laudate/1", "One"), ("laudate/2", "Two"), ("laudate/3", "Three")]
        .map(|(key, title)| songbook_song(&run, key, title, &format!("[Verse 1]\nWords of {title}")));
    let until = run.file("looked at");
    let copy = run.start(&[LOOK_OFF, ("SOFTPRESENTER_SONGBOOK_LOOK_UNTIL", &until.to_string_lossy())]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "Three", "to", "Sunday"]);
    remove_songbook_while(&run, "laudate", &until, || {
        change_outside(&changed, "Words of One");
        change_outside(&listed, "Words of Three");
    });
    let within = Duration::from_secs(60);
    wait_until(&run, "the unchanged song's file gone", within, || !gone.exists());
    wait_until(&run, "the changed song back in the list", within, || titles(&copy).iter().any(|have| have == "One"));
    wait_until(&run, "the listed song asked about", within, || asked_about_files(&copy) == 1);
    assert!(song_says(&copy, "One", "Words from elsewhere"), "{}", run.context());
    assert!(!titles(&copy).iter().any(|have| have == "Two"));
    assert!(std::fs::read_to_string(&listed).expect("its file").contains("Words from elsewhere"));
    assert!(!songbook_installed(&copy, "laudate"));
    copy.quit();
    let copy = run.start(&[]);
    assert!(!songbook_installed(&copy, "laudate"), "nor after a restart{}", run.context());
    assert!(song_says(&copy, "One", "Words from elsewhere") && song_says(&copy, "Three", "Words from elsewhere"));
    assert!(!titles(&copy).iter().any(|have| have == "Two"));
    copy.quit().assert_clean(&run);
}

/// A songbook whose songs are still being looked through as the app quits isn't removed: its songs
/// keep their files, and are in its library at the next start, where it can be removed.
#[test]
fn a_songbook_isnt_removed_once_the_app_is_quitting() {
    let Some(run) = Run::new("a_songbook_isnt_removed_once_the_app_is_quitting") else { return };
    let files = [("laudate/1", "One"), ("laudate/2", "Two")]
        .map(|(key, title)| songbook_song(&run, key, title, &format!("[Verse 1]\nWords of {title}")));
    let until = run.file("looked at");
    // Slow to write, so the quit is still waiting for the new songs' files as the look ends.
    let copy = run.start(&[
        ("SOFTPRESENTER_SONGBOOK_LOOK_UNTIL", &until.to_string_lossy()),
        ("SOFTPRESENTER_SLOW_WRITES", "1500"),
    ]);
    let from = run.log().len();
    let mut command = run.program();
    command.args(["songbook", "remove", "laudate", "--yes"]).stdout(Stdio::null()).stderr(Stdio::null());
    let mut removing = command.spawn().expect("the remove asked for");
    wait_for_log(&run, from, "looked through them; waiting for", Duration::from_secs(60));
    for title in ["Amber", "Birch", "Cedar"] {
        copy.ok(&["song", "new", title, "--words", "New words"]);
    }
    copy.sp(&["menu", "Quit"]);
    wait_for_log(&run, from, "files to be written before quitting", Duration::from_secs(30));
    std::fs::write(&until, "").expect("the look's end");
    copy.wait_for_quit(QUIT_WITHIN).assert_clean(&run);
    let _ = removing.wait();
    assert!(run.log()[from..].contains("laudate stays: SoftPresenter is quitting"), "{}", run.context());
    assert!(files.iter().all(|file| file.exists()), "its songs' files are where they were{}", run.context());
    let copy = run.start(&[]);
    assert!(songbook_installed(&copy, "laudate"));
    let have = titles(&copy);
    assert!(["One", "Two", "Amber"].iter().all(|title| have.iter().any(|have| have == title)), "{have:?}");
    copy.ok(&["songbook", "remove", "laudate", "--yes"]);
    assert!(!songbook_installed(&copy, "laudate"), "removed when asked again");
    copy.quit().assert_clean(&run);
}

/// A free songbook's song with words typed in Edit Words, open or left there without Done, stays
/// when the songbook is removed, and the words are in it after a quit.
#[test]
fn a_songbook_removed_leaves_the_songs_with_words_typed_in_edit_words() {
    let name = "a_songbook_removed_leaves_the_songs_with_words_typed_in_edit_words";
    let Some(run) = Run::new(name) else { return };
    for (key, title) in [("laudate/1", "Left"), ("laudate/2", "Open"), ("laudate/3", "Plain")] {
        songbook_song(&run, key, title, &format!("[Verse 1]\nWords of {title}"));
    }
    let copy = run.start(&[("SOFTPRESENTER_WORDS_TYPED", WORDS_TYPED)]);
    copy.ok(&["view", "words", "Left"]);
    copy.ok(&["view", "words", "Open"]);
    copy.ok(&["songbook", "remove", "laudate", "--yes"]);
    assert!(song_says(&copy, "Left", "Words of Left") && song_says(&copy, "Open", "Words of Open"));
    assert!(!song_says(&copy, "Plain", "Words of Plain"), "nothing typed, it went");
    copy.quit().assert_clean(&run);
    let copy = run.start(&[]);
    for title in ["Left", "Open"] {
        let words = copy.ok(&["song", "text", title]).text;
        assert!(words.contains(TYPED) && words.contains(&format!("Words of {title}")), "{words}{}", run.context());
    }
    assert!(!songbook_installed(&copy, "laudate"), "they are the church's own");
    copy.quit().assert_clean(&run);
}

/// The words of a song and of its copy after a quit that kept words typed over it, the song having
/// been changed another way since: the song has the change alone (`changed`), and its one copy the
/// words typed.
fn assert_words_in_a_copy(run: &Run, copy: &Copy<'_>, title: &str, changed: &str) {
    let song = copy.ok(&["song", "text", title]).text;
    assert!(song.contains(changed) && !song.contains(TYPED), "{title}: {song}{}", run.context());
    let beside = format!("{title} copy");
    let have = titles(copy);
    assert_eq!(have.iter().filter(|have| **have == beside).count(), 1, "{have:?}{}", run.context());
    let words = copy.ok(&["song", "text", &beside]).text;
    assert!(words.contains(TYPED) && !words.contains(changed), "{beside}: {words}{}", run.context());
}

/// A free songbook's songs with words typed in Edit Words, changed another way since (in the app, or
/// in their files), when the songbook is removed: they stay, and after a quit the change is in the
/// song and the words in its copy, neither of them the songbook's. One whose file nobody read
/// again keeps the file's words, and SoftPresenter's version, with those typed, is in Not saved.
#[test]
fn a_songbook_removed_keeps_words_typed_over_songs_changed_since() {
    let name = "a_songbook_removed_keeps_words_typed_over_songs_changed_since";
    let Some(run) = Run::new(name) else { return };
    let [_, _, read_again, unread, plain] = ["Left", "Open", "Reread", "Unread", "Plain"]
        .map(|title| songbook_song(&run, &format!("laudate/{title}"), title, &format!("[Verse 1]\nWords of {title}")));
    let copy = run.start(&[LOOK_OFF, ("SOFTPRESENTER_WORDS_TYPED", WORDS_TYPED)]);
    for title in ["Left", "Reread", "Unread", "Open"] {
        copy.ok(&["view", "words", title]);
    }
    for title in ["Left", "Open"] {
        copy.ok(&["slide", "text", title, "1", "Changed in the app"]);
    }
    change_outside(&read_again, "Words of Reread");
    change_outside(&unread, "Words of Unread");
    copy.ok(&["songbook", "remove", "laudate", "--yes"]);
    wait_until(&run, "the unchanged song's file gone", Duration::from_secs(20), || !plain.exists());
    copy.ok(&["song", "reload", "Reread", "--now"]);
    let mut have = titles(&copy);
    have.retain(|title| ["Left", "Open", "Reread", "Unread", "Plain"].contains(&title.as_str()));
    have.sort();
    assert_eq!(have, ["Left", "Open", "Reread", "Unread"]);
    // (The reply to Quit says that Unread was not saved over its file, so it is refused.)
    copy.sp(&["menu", "Quit"]);
    copy.wait_for_quit(QUIT_WITHIN).assert_clean(&run);
    // A second quit makes no other copy.
    for _ in 1..=2 {
        let copy = run.start(&[]);
        for (title, changed) in
            [("Left", "Changed in the app"), ("Open", "Changed in the app"), ("Reread", "Words from elsewhere")]
        {
            assert_words_in_a_copy(&run, &copy, title, changed);
        }
        let unread = copy.ok(&["song", "text", "Unread"]).text;
        assert!(unread.contains("Words from elsewhere") && !unread.contains(TYPED), "{unread}{}", run.context());
        assert!(kept_not_saved(&run, TYPED), "{}", run.context());
        assert!(!songbook_installed(&copy, "laudate"), "they are the church's own{}", run.context());
        copy.quit().assert_clean(&run);
    }
}

/// An import undone with words typed over one of its songs, whose file was changed outside the app
/// since and read again: the song stays, and after a quit it has the file's words and its copy the
/// words typed. The import's other song is gone for good.
#[test]
fn undo_of_an_import_keeps_words_typed_over_a_song_changed_since() {
    for left in [true, false] {
        let name = "undo_of_an_import_keeps_words_typed_over_a_song_changed_since";
        let Some(run) = Run::new(name) else { return };
        let paths = ["Harbour", "Lantern"].map(|title| {
            let file = run.file(&format!("{title}.txt"));
            std::fs::write(&file, song_text(&[("Verse 1", &format!("{title} words"))])).expect("the song's file");
            file
        });
        let paths = std::env::join_paths(paths).unwrap();
        let copy = run.start(&[
            LOOK_OFF,
            ("SOFTPRESENTER_IMPORT_FILES", paths.to_str().unwrap()),
            ("SOFTPRESENTER_WORDS_TYPED", WORDS_TYPED),
        ]);
        copy.ok(&["song", "new", "Alpha", "--words", "Alpha words"]);
        copy.ok(&["library", "open", "all"]);
        copy.ok(&["menu", "Import"]);
        copy.wait_for("the first song picked", Duration::from_secs(15), |status| status["selected_song"] == "Harbour");
        // Read again once, so its file is written.
        copy.ok(&["song", "reload", "Harbour", "--now"]);
        let file = std::fs::read_dir(run.data.join("Songs"))
            .expect("the songs")
            .flatten()
            .map(|entry| entry.path())
            .find(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains("Harbour words")))
            .expect("the song's file");
        copy.ok(&["view", "words", "Harbour"]);
        if left {
            copy.ok(&["view", "words", "Alpha"]);
        }
        change_outside(&file, "Harbour words");
        copy.ok(&["song", "reload", "Harbour", "--now"]);
        let undone = copy.ok(&["undo"]).text;
        assert!(undone.contains("Harbour\u{201d} has changed since"), "{undone}");
        copy.quit().assert_clean(&run);
        for _ in 1..=2 {
            let copy = run.start(&[]);
            assert_words_in_a_copy(&run, &copy, "Harbour", "Words from elsewhere");
            assert!(!titles(&copy).iter().any(|have| have == "Lantern"), "{}", run.context());
            copy.quit().assert_clean(&run);
        }
    }
}

/// While a songbook being removed is looked through, nothing has gone yet: its song stays on the
/// screens, Next goes on in it, and a second Remove is refused. A song edited or opened in Edit
/// Words meanwhile stays; the rest go, and come off the screens, together, and Next doesn't bring
/// them back.
#[test]
fn a_songbook_being_looked_through_stays_on_the_screens_until_its_songs_go() {
    let name = "a_songbook_being_looked_through_stays_on_the_screens_until_its_songs_go";
    let Some(run) = Run::new(name) else { return };
    for (key, title) in [("laudate/1", "One"), ("laudate/2", "Two"), ("laudate/3", "Three"), ("laudate/4", "Four")] {
        songbook_song(&run, key, title, &format!("[Verse 1]\nWords of {title}\n\n[Verse 2]\nMore of {title}"));
    }
    let until = run.file("looked at");
    let copy = run.start(&[
        ("SOFTPRESENTER_SONGBOOK_LOOK_UNTIL", &until.to_string_lossy()),
        ("SOFTPRESENTER_WORDS_TYPED", WORDS_TYPED),
    ]);
    copy.ok(&["go", "One"]);
    remove_songbook_while(&run, "laudate", &until, || {
        copy.assert_live("One", 1);
        copy.ok(&["next"]);
        copy.assert_live("One", 2);
        copy.ok(&["slide", "text", "Two", "1", "Changed meanwhile"]);
        copy.ok(&["view", "words", "Three"]);
        copy.refused(&["songbook", "remove", "laudate", "--yes"], "is being removed already");
        copy.assert_live("One", 2);
    });
    assert!(copy.status()["live"].is_null(), "it came off as it went: {}", copy.status());
    let have = titles(&copy);
    let has = |title: &str| have.iter().any(|have| have == title);
    assert!(has("Two") && has("Three"), "changed meanwhile, they stay: {have:?}");
    assert!(!has("One") && !has("Four"), "{have:?}");
    assert!(song_says(&copy, "Two", "Changed meanwhile"));
    copy.sp(&["next"]);
    assert_ne!(copy.status()["live"]["song"], "One", "Next doesn't bring it back");
    copy.refused(&["songbook", "remove", "laudate", "--yes"], "isn't installed");
    copy.quit().assert_clean(&run);
}

/// Measures how long removing a songbook of 3,300 songs holds the app's main thread, a video
/// looping meanwhile: the app's own figure (its log's `removed` line), and the longest `sp status`
/// waited. Once with all of them going, and twice with all of them staying, another library naming
/// them: with a pause before it quits, and quitting at once, with how long it takes to close. SOFTPRESENTER_KEEP_SONGBOOK=<folder> copies the songs made there, for another computer.
#[test]
#[ignore = "a measurement, run by hand"]
fn how_long_removing_a_big_songbook_holds_the_app() {
    for (listed, pause) in [(false, true), (true, true), (true, false)] {
        measure_removing_a_big_songbook(listed, pause);
    }
}

/// The measurement, with the songs in another library too (`listed`) or not, and a pause before
/// it quits or not.
fn measure_removing_a_big_songbook(listed: bool, pause: bool) {
    let name = "how_long_removing_a_big_songbook_holds_the_app";
    let Some(run) = Run::new(name) else { return };
    // As long as most hymns: four verses of four lines and a chorus.
    let part = |name: &str| format!("[{name}]\n{}", "A line of a made-up hymn, sung slowly\n".repeat(4));
    let words = ["Verse 1", "Chorus", "Verse 2", "Verse 3", "Verse 4"].map(part).join("\n");
    let keys: Vec<String> = (1..=3300)
        .map(|n| songbook_song(&run, &format!("pv3300/{n}"), &format!("{n}. A song made up"), &words))
        .map(|file| file.file_stem().expect("the song's id").to_string_lossy().into_owned())
        .collect();
    if listed {
        let library = serde_json::json!({ "id": sp_model::Uuid::new_v4(), "name": "Ours", "songs": keys });
        let file = serde_json::json!({ "format": "softpresenter-libraries", "version": 2, "libraries": [library] });
        std::fs::write(run.data.join("libraries.json"), file.to_string()).expect("the libraries' file");
    }
    if let Some(folder) = std::env::var_os("SOFTPRESENTER_KEEP_SONGBOOK").map(PathBuf::from) {
        std::fs::create_dir_all(&folder).expect("the folder to keep them in");
        for entry in std::fs::read_dir(run.data.join("Songs")).expect("the Songs folder").flatten() {
            std::fs::copy(entry.path(), folder.join(entry.file_name())).expect("a song kept");
        }
    }
    let Some(video) = video_for_ffmpeg(&run, name) else { return };
    let copy = run.start(&[]);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    let media = copy.ok(&["media"]).data[0].as_str().expect("the video").to_owned();
    copy.ok(&["media", "show", &media]);
    copy.ok(&["go", "1. A song made up"]);
    std::thread::sleep(Duration::from_secs(5));
    let done = std::sync::atomic::AtomicBool::new(false);
    let longest = std::thread::scope(|scope| {
        let asking = scope.spawn(|| {
            let mut longest = Duration::ZERO;
            while !done.load(Ordering::Relaxed) {
                longest = longest.max(copy.ok(&["status"]).took);
            }
            longest
        });
        let removed = copy.ok(&["songbook", "remove", "pv3300", "--yes"]);
        say(&format!("{} after {:?}", removed.text, removed.took));
        if pause {
            std::thread::sleep(Duration::from_secs(2));
        }
        done.store(true, Ordering::Relaxed);
        asking.join().expect("the status asked for")
    });
    // The songs that stay are all written before it quits.
    let quitting = Instant::now();
    let quitted = copy.quit_within(Duration::from_secs(600));
    say(&format!("quit after {:?}, with a pause before it: {pause}", quitting.elapsed()));
    let line = quitted.log.lines().find(|line| line.contains("removed pv3300")).unwrap_or("no line in the log");
    say(&format!("in another library too: {listed}; {line}; the longest sp status took {longest:?}"));
}

/// A song deleted while it plays on the Announcements layer comes off it, `sp` having said so
/// first; the slide on screen, another song's, stays. Another song deleted leaves the layer on.
#[test]
fn a_song_deleted_comes_off_the_announcements_layer() {
    let Some(run) = Run::new("a_song_deleted_comes_off_the_announcements_layer") else { return };
    let copy = run.start(&[]);
    for title in ["Alpha", "Notices", "Spare"] {
        copy.ok(&["song", "new", title, "--words", "Some words"]);
    }
    copy.ok(&["go", "Alpha"]);
    copy.ok(&["announce", "Notices"]);
    let up = || {
        let status = copy.status();
        (status["live"]["song"].clone(), status["announcements"].clone())
    };
    let both = (Value::from("Alpha"), Value::from("Notices, slide 1"));
    assert_eq!(up(), both);
    copy.ok(&["song", "delete", "Spare", "--yes"]);
    assert_eq!(up(), both, "another song's delete leaves both up");
    copy.refused(&["song", "delete", "Notices"], "playing on the Announcements layer; that stops.");
    copy.refused(&["song", "delete", "Alpha"], "on the screens now; it comes off.");
    assert_eq!(up(), both, "asking changes nothing");
    // Nor does something refused there hide what plays from the delete.
    copy.ok(&["song", "new", "Silent", "--words", "Some words"]);
    copy.ok(&["slide", "disable", "Silent", "1"]);
    copy.refused(&["announce", "Silent"], "has no slide that is on");
    assert_eq!(up(), both, "refused, it changes nothing");
    copy.ok(&["song", "delete", "Notices", "--yes"]);
    assert_eq!(up(), (Value::from("Alpha"), Value::Null));
    copy.quit().assert_clean(&run);
}

#[test]
fn undo_of_an_all_songs_import_is_refused_while_a_playlist_lists_its_song() {
    let Some(run) = Run::new("undo_of_an_all_songs_import_is_refused_while_a_playlist_lists_its_song") else {
        return;
    };
    let file = run.file("Listed import.txt");
    std::fs::write(&file, "[Verse 1]\nWords kept for Sunday").expect("the song");
    let copy = run.start(&[("SOFTPRESENTER_IMPORT_FILES", &file.to_string_lossy())]);
    // A change before the import, for Undo to come to after it.
    copy.ok(&["playlist", "new", "Earlier"]);
    copy.ok(&["playlist", "delete", "Earlier"]);
    copy.ok(&["library", "open", "all"]);
    copy.ok(&["menu", "Import"]);
    copy.wait_for("the song picked", Duration::from_secs(15), |status| status["selected_song"] == "Listed import");
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "Listed import", "to", "Sunday"]);
    copy.refused(&["undo"], "Listed import is in the playlist Sunday now, so the import can't be undone.");
    // Refused, the step is taken as any refused one is: Redo puts back nothing, writing no file
    // over the one kept, and Undo is refused again.
    copy.ok(&["redo"]);
    copy.refused(&["undo"], "Listed import is in the playlist Sunday now");
    // What came before the import can still be undone.
    let undone = copy.ok(&["undo"]);
    assert!(undone.text.contains("Earlier"));
    assert_eq!(undone.text, "Put the playlist Earlier back. The original change was made from the command line.");
    assert_eq!(undone.data["by"], "from the command line");
    assert!(copy.ok(&["playlists"]).text.contains("Earlier"));
    let sunday = || copy.ok(&["playlist", "Sunday"]).data.to_string();
    assert!(copy.ok(&["songs"]).text.contains("Listed import"));
    assert!(sunday().contains("Listed import"), "{}", sunday());
    let quitted = copy.quit();
    quitted.assert_clean(&run);
    assert!(!quitted.log.contains("did not save over"), "the Redo wrote over the song's file: {}", quitted.log);
    // Its file was never deleted: the next start has the song, and Sunday finds it.
    let copy = run.start(&[]);
    assert!(copy.ok(&["songs"]).text.contains("Listed import"));
    copy.ok(&["playlist", "open", "Sunday"]);
    copy.ok(&["playlist", "go", "1", "1"]);
    assert_eq!(copy.status()["live"]["song"], "Listed import", "{}", copy.status());
    copy.quit().assert_clean(&run);
}

#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_mixed_drop_imports_the_song_pdf_and_ordered_picture_slides_without_a_question() {
    let Some(run) = Run::new("a_mixed_drop_imports_the_song_pdf_and_ordered_picture_slides_without_a_question") else {
        return;
    };
    let song = run.file("Welcome.sppres");
    let pdf = run.file("Sermon.pdf");
    let pictures = run.file("Picture Slides");
    std::fs::create_dir(&pictures).expect("picture folder");
    let first = pictures.join("Zebra.png");
    let second = pictures.join("Apple.png");
    std::fs::write(&song, sp_model::to_json(&sp_model::parse_song_text("Welcome import", "[Verse 1]\nWe welcome you")))
        .expect("the song document");
    write_import_pdf(&pdf);
    write_png(&first, [0, 0, 255]);
    write_png(&second, [255, 0, 0]);
    let paths = std::env::join_paths([song, pdf, first, second]).unwrap();
    let copy = run.start(&[]);
    copy.ok(&["playlist", "new", "Mixed files"]);
    copy.ok(&["playlist", "header", "Opening", "in", "Mixed files"]);
    copy.ok(&["playlist", "open", "Mixed files"]);
    copy.quit().assert_clean(&run);

    let copy = run.start(&[("SOFTPRESENTER_DROP", paths.to_str().unwrap()), ("SOFTPRESENTER_DROP_AT", "500,200")]);
    let status = copy.wait_for("the mixed drop picked", Duration::from_secs(25), |status| {
        status["selected_song"] == "Welcome import"
    });
    assert_eq!(status["playlist"]["listed"], true);
    assert_eq!(status["playlist"]["name"], "Mixed files");
    assert_eq!(status["playlist"]["item_last_opened"], "Welcome import");
    assert!(status["live"].is_null());
    let titles = || {
        copy.ok(&["playlist", "Mixed files"])
            .data
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item["title"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(titles(), ["Opening", "Welcome import", "Sermon", "Picture Slides"]);
    copy.ok(&["undo"]);
    assert_eq!(titles(), ["Opening"]);
    copy.quit().assert_clean(&run);
    let sermon = sp_model::from_json(&song_file_with(&run.data, "Sermon").expect("the PDF deck")).unwrap();
    assert_eq!(sermon.slide_count(), 1);
    assert!(matches!(sermon.groups[0].slides[0].objects[0].kind, sp_model::ObjectKind::Image { .. }));
    let photos = sp_model::from_json(&song_file_with(&run.data, "Picture Slides").expect("the picture deck")).unwrap();
    let names: Vec<_> = photos.slides().map(|(_, slide)| slide.objects[0].name.as_str()).collect();
    assert_eq!(names, ["Zebra", "Apple"]);
}

/// Waits until `ready` holds, asking again every tenth of a second, for at most `within`.
fn wait_until(run: &Run, what: &str, within: Duration, mut ready: impl FnMut() -> bool) {
    let began = Instant::now();
    while !ready() {
        assert!(began.elapsed() < within, "{what}: not within {within:?}{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// An OpenLyrics song comes in where you are, as any song file does: picked with the import key
/// into the playlist listed, and dropped on the window.
#[test]
fn openlyrics_songs_come_in_where_you_are_from_the_import_key_and_a_drop() {
    let Some(run) = Run::new("openlyrics_songs_come_in_where_you_are_from_the_import_key_and_a_drop") else { return };
    let song = |title: &str, words: &str| {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <song xmlns=\"http://openlyrics.info/namespace/2009/song\" version=\"0.9\">\n\
             <properties><titles><title>{title}</title></titles>\n\
             <authors><author>John Newton</author></authors><verseOrder>v1 c v1</verseOrder></properties>\n\
             <lyrics><verse name=\"v1\"><lines>{words}</lines></verse>\n\
             <verse name=\"c\"><lines>A chorus written for this test</lines></verse></lyrics></song>\n"
        )
    };
    let picked = run.file("Picked.xml");
    std::fs::write(&picked, song("Amazing Grace", "Amazing grace how sweet the sound<br/>That saved a wretch like me"))
        .expect("the picked song");
    let dropped = run.file("Dropped.xml");
    std::fs::write(&dropped, song("Dropped Hymn", "Words written for this test")).expect("the dropped song");
    let titles = |copy: &Copy<'_>| -> Vec<String> {
        copy.ok(&["playlist", "Sunday"])
            .data
            .as_array()
            .map(|items| items.iter().filter_map(|item| item["title"].as_str().map(str::to_owned)).collect())
            .unwrap_or_default()
    };

    let copy = run.start(&[("SOFTPRESENTER_IMPORT_FILES", &picked.to_string_lossy())]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "header", "Opening", "in", "Sunday"]);
    copy.ok(&["playlist", "open", "Sunday"]);
    copy.ok(&["menu", "Import"]);
    wait_until(&run, "the picked song in the playlist", Duration::from_secs(15), || titles(&copy).len() == 2);
    assert!(titles(&copy).contains(&"Amazing Grace".to_owned()), "{:?}", titles(&copy));
    let words = copy.ok(&["song", "text", "Amazing Grace"]).text;
    assert!(words.contains("That saved a wretch like me"), "{words}");
    assert_eq!(copy.status()["playlist"]["name"], "Sunday", "the left column stays on the playlist");
    copy.quit().assert_clean(&run);

    let copy = run.start(&[("SOFTPRESENTER_DROP", &dropped.to_string_lossy()), ("SOFTPRESENTER_DROP_AT", "none")]);
    wait_until(&run, "the dropped song in the playlist", Duration::from_secs(25), || titles(&copy).len() == 3);
    assert!(titles(&copy).contains(&"Dropped Hymn".to_owned()), "{:?}", titles(&copy));
    copy.quit().assert_clean(&run);
}

/// A song pack imported with All Presentations listed comes in as a pack always has: its songs
/// into the library and its playlist as a new playlist; the left column stays where it was.
#[test]
fn a_pack_imported_with_all_songs_listed_brings_its_own_playlist() {
    let Some(run) = Run::new("a_pack_imported_with_all_songs_listed_brings_its_own_playlist") else { return };
    // The pack, made by a copy of its own (another computer's library).
    let elsewhere = run.beside();
    let words = elsewhere.file("Harbour Hymn.txt");
    std::fs::write(&words, "[Verse 1]\nA lantern on the harbour wall").expect("the song");
    let pack = run.file("Harbour.sppack");
    let other = elsewhere.start(&[]);
    other.ok(&["song", "import", &words.to_string_lossy()]);
    other.ok(&["playlist", "new", "Harbour Evening"]);
    other.ok(&["playlist", "add", "Harbour Hymn", "to", "Harbour Evening"]);
    other.ok(&["song", "export", "Harbour Hymn", "--playlist", "Harbour Evening", "--to", &pack.to_string_lossy()]);
    other.quit().assert_clean(&elsewhere);

    let copy = run.start(&[("SOFTPRESENTER_IMPORT_FILES", &pack.to_string_lossy())]);
    copy.ok(&["library", "open", "all"]);
    copy.ok(&["menu", "Import"]);
    let playlists = || copy.ok(&["playlists"]).data.to_string();
    wait_until(&run, "the pack's playlist", Duration::from_secs(15), || playlists().contains("Harbour Evening"));
    let items: Vec<String> = copy
        .ok(&["playlist", "Harbour Evening"])
        .data
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["title"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(items, ["Harbour Hymn"]);
    assert!(copy.ok(&["songs"]).text.contains("Harbour Hymn"));
    let notices = copy.ok(&["notices"]).text;
    assert!(notices.contains("Imported 1 song: Harbour Hymn."), "{notices}");
    assert!(!notices.contains("Skipped"), "{notices}");
    assert_eq!(copy.status()["playlist"]["listed"], false, "All Presentations stays listed");
    copy.quit().assert_clean(&run);
}

/// More than thirty songs imported with a playlist listed wait for the operator's word, as a
/// drop's do: the notices ask, they are in the library meanwhile, and Add puts them in.
#[test]
fn more_than_thirty_songs_imported_into_a_playlist_wait_for_add() {
    let Some(run) = Run::new("more_than_thirty_songs_imported_into_a_playlist_wait_for_add") else { return };
    let files: Vec<PathBuf> = (1..=31)
        .map(|n| {
            let file = run.file(&format!("Hymn {n:02}.txt"));
            std::fs::write(&file, format!("[Verse 1]\nA line written for hymn {n}")).expect("a song");
            file
        })
        .collect();
    let paths = std::env::join_paths(&files).unwrap();
    let copy = run.start(&[("SOFTPRESENTER_IMPORT_FILES", paths.to_str().unwrap())]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "header", "Opening", "in", "Sunday"]);
    copy.ok(&["playlist", "open", "Sunday"]);
    copy.ok(&["menu", "Import"]);
    let asked = "Add 31 songs to the playlist Sunday?";
    let question =
        || copy.ok(&["notices"]).data.as_array().unwrap().iter().find(|notice| notice["text"] == asked).cloned();
    wait_until(&run, "the question", Duration::from_secs(20), || question().is_some());
    let count = |list: &str| copy.ok(&["playlist", list]).data.as_array().map_or(0, Vec::len);
    assert_eq!(count("Sunday"), 1, "only the header until Add");
    let songs = copy.ok(&["songs"]).text;
    assert!(songs.contains("Hymn 01") && songs.contains("Hymn 31"), "in the library meanwhile");
    assert_eq!(copy.status()["playlist"]["name"], "Sunday");
    let id = question().unwrap()["id"].to_string();
    copy.ok(&["notices", "answer", &id, "drop:add"]);
    assert_eq!(count("Sunday"), 32, "Add puts them in");
    copy.quit().assert_clean(&run);
}

/// Pictures dropped where the system doesn't say where the pointer is (Windows and X11, which
/// the switch stands in for) go into the media bin, as they always did there, not into the list
/// in front as slides.
#[test]
fn pictures_dropped_with_no_pointer_go_into_the_media_bin() {
    let Some(run) = Run::new("pictures_dropped_with_no_pointer_go_into_the_media_bin") else { return };
    let (lake, hills) = (run.file("Lake.png"), run.file("Hills.png"));
    write_png(&lake, [0, 0, 255]);
    write_png(&hills, [0, 255, 0]);
    let copy = run.start(&[]);
    copy.ok(&["playlist", "new", "Evening"]);
    copy.ok(&["playlist", "header", "Opening", "in", "Evening"]);
    copy.ok(&["playlist", "open", "Evening"]);
    let presentations = copy.ok(&["songs"]).data.as_array().map_or(0, Vec::len);
    copy.quit().assert_clean(&run);

    let paths = std::env::join_paths([lake, hills]).unwrap();
    let copy = run.start(&[("SOFTPRESENTER_DROP", paths.to_str().unwrap()), ("SOFTPRESENTER_DROP_AT", "none")]);
    let bin = || copy.ok(&["media"]).text;
    wait_until(&run, "the pictures in the media bin", Duration::from_secs(25), || {
        let bin = bin();
        bin.contains("Lake.png") && bin.contains("Hills.png")
    });
    assert_eq!(copy.ok(&["playlist", "Evening"]).data.as_array().map_or(0, Vec::len), 1, "the playlist as it was");
    assert_eq!(copy.ok(&["songs"]).data.as_array().map_or(0, Vec::len), presentations, "no slides made of them");
    copy.quit().assert_clean(&run);
}

/// A file whose reading panics is said, naming it, and the song imported beside it and the next
/// import still come in. (Its file is a PDF, which only the Mac and Windows import.)
#[cfg(any(target_os = "macos", windows))]
#[test]
fn a_file_whose_reading_panics_is_said_and_the_rest_of_its_import_and_the_next_arrive() {
    let Some(run) = Run::new("a_file_whose_reading_panics_is_said_and_the_rest_of_its_import_and_the_next_arrive")
    else {
        return;
    };
    let deck = run.file("Broken slides.pdf");
    write_import_pdf(&deck);
    let song = run.file("Arriving song.txt");
    std::fs::write(&song, "[Verse 1]\nWords of the first import").expect("the song");
    let paths = std::env::join_paths([deck, song.clone()]).unwrap();
    let copy = run.start(&[
        ("SOFTPRESENTER_IMPORT_FILES", paths.to_str().unwrap()),
        ("SOFTPRESENTER_IMPORT_PANIC", "Broken slides.pdf"),
    ]);
    copy.ok(&["library", "open", "all"]);
    let arrived =
        || copy.ok(&["songs"]).data.as_array().unwrap().iter().filter(|song| song["title"] == "Arriving song").count();
    let failed = || copy.ok(&["notices"]).text.matches("Something went wrong while reading Broken slides.pdf").count();
    // The song waits for the deck in its own import, which never comes: it comes in all the same,
    // with the deck's failure said, naming the file.
    copy.ok(&["menu", "Import"]);
    wait_until(&run, "the song beside the failed deck", Duration::from_secs(15), || arrived() == 1);
    assert_eq!(failed(), 1, "{}", copy.ok(&["notices"]).text);
    // Nor is the next import held: changed, so it is a song of its own, not one already here.
    std::fs::write(&song, "[Verse 1]\nWords of the second import").expect("the song changed");
    copy.ok(&["menu", "Import"]);
    wait_until(&run, "the next import", Duration::from_secs(15), || arrived() == 2);
    let quitted = copy.quit();
    assert!(quitted.status.success(), "the copy exited with {}{}", quitted.status, run.context());
    // The two panics are the testing aid's, and nothing else went wrong.
    assert_eq!(quitted.log.matches("[crash]").count(), 2, "{}", quitted.log);
    assert_eq!(
        quitted.log.matches("Testing aid: reading Broken slides.pdf to import panics here").count(),
        2,
        "{}",
        quitted.log
    );
    for bad in ["Graphics error", "still unwritten"] {
        assert!(!quitted.log.contains(bad), "the copy's log says {bad:?}{}", run.context());
    }
}

/// A file whose ending says nothing the import knows is looked into, as a dropped one is: a
/// Bible in it is installed, rather than the file being refused as no kind of song.
#[test]
fn an_imported_file_of_no_known_kind_is_looked_into_for_a_bible() {
    let Some(run) = Run::new("an_imported_file_of_no_known_kind_is_looked_into_for_a_bible") else { return };
    let book = run.file("Genesis.bk");
    std::fs::write(
        &book,
        "\\id GEN A book written for this test\n\\h Genesis\n\\c 1\n\\v 1 Words written for this test.\n",
    )
    .expect("the book");
    let copy = run.start(&[("SOFTPRESENTER_IMPORT_FILES", &book.to_string_lossy())]);
    copy.ok(&["menu", "Import"]);
    let notices = || copy.ok(&["notices"]).text;
    wait_until(&run, "the Bible read", Duration::from_secs(15), || notices().contains("Reading Genesis.bk"));
    assert!(!notices().contains("isn't a kind of file songs come in"), "{}", notices());
    copy.quit().assert_clean(&run);
}

#[test]
fn playlist_json_follows_a_song_title_at_start_and_after_rename() {
    let Some(run) = Run::new("playlist_json_follows_a_song_title_at_start_and_after_rename") else { return };
    let song = run.file("Harbour.txt");
    std::fs::write(&song, song_text(&[("Verse 1", "Words for this test")])).expect("the song");
    let copy = run.start(&[]);
    copy.ok(&["song", "import", &song.to_string_lossy()]);
    let names = ["Morning", "Evening"];
    let before = names.map(|name| {
        copy.ok(&["playlist", "new", name]);
        copy.ok(&["playlist", "add", "Harbour", "to", name]);
        copy.ok(&["playlist", name]).data[0].clone()
    });
    copy.quit().assert_clean(&run);

    let path = run.data.join("services.json");
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for name in names {
        let list = saved["list"].as_array_mut().unwrap().iter_mut().find(|list| list["name"] == name).unwrap();
        list["items"][0]["title"] = serde_json::json!("Stale title");
    }
    std::fs::write(&path, serde_json::to_vec(&saved).unwrap()).unwrap();

    let copy = run.start(&[]);
    let check_titles = |title: &str| {
        for (name, before) in names.iter().zip(&before) {
            let reply = copy.ok(&["playlist", name]);
            let now = &reply.data[0];
            assert_eq!(now["text"], title);
            assert_eq!(now["title"], title);
            for field in ["item", "uid", "id", "number"] {
                assert_eq!(now[field], before[field], "{field}");
            }
        }
    };
    check_titles("Harbour");
    assert!(run.log().contains("playlists read at start: 2 song titles brought up to date"));
    copy.ok(&["song", "rename", "Harbour", "to", "Harbour Lights"]);
    check_titles("Harbour Lights");
    copy.quit().assert_clean(&run);
    let saved: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for name in names {
        let list = saved["list"].as_array().unwrap().iter().find(|list| list["name"] == name).unwrap();
        assert_eq!(list["items"][0]["title"], "Harbour Lights");
    }
}

/// A presentation saved with no slides (the church computer had one, "NDI Pulpit") is read
/// at start, with no "can't be read" notice, and nothing done to it puts anything on screen or
/// stops the app; once it has a slide it goes on screen as any other.
#[test]
fn a_presentation_saved_without_slides_loads_and_nothing_breaks_on_it() {
    let Some(run) = Run::new("a_presentation_saved_without_slides_loads_and_nothing_breaks_on_it") else { return };
    let songs = run.data.join("Songs");
    std::fs::create_dir_all(&songs).unwrap();
    std::fs::write(
        songs.join("dd0cda94-fa34-4def-afbb-d02f75691323.sppres"),
        r#"{
  "format": "softpresenter-presentation",
  "version": 1,
  "id": "dd0cda94-fa34-4def-afbb-d02f75691323",
  "title": "NDI Pulpit",
  "groups": []
}"#,
    )
    .unwrap();

    let copy = run.start(&[]);
    assert_eq!(copy.ok(&["slides", "NDI Pulpit"]).data, serde_json::json!([]));
    assert!(!copy.ok(&["notices"]).text.contains("can't be read"));
    copy.ok(&["select", "NDI Pulpit"]);
    for args in [&["go", "NDI Pulpit"][..], &["go", "NDI Pulpit", "1"], &["next"], &["previous"]] {
        copy.sp(args);
        assert!(copy.live().is_none(), "sp {args:?} put something on screen");
    }
    copy.ok(&["playlist", "new", "Empty Test"]);
    copy.ok(&["playlist", "add", "NDI Pulpit", "to", "Empty Test"]);
    copy.sp(&["playlist", "go", "1", "in", "Empty Test"]);
    for args in [
        &["go", "--aim", "1"][..],
        &["go", "--aim", "1", "1"],
        &["playlist", "go", "1", "1"],
        &["next"],
        &["next", "--aim", "1"],
    ] {
        copy.sp(args);
        assert!(copy.live().is_none(), "sp {args:?} put something on screen");
    }
    copy.ok(&["songs", "report"]);

    copy.ok(&["select", "NDI Pulpit"]);
    copy.ok(&["menu", "Add Slide"]);
    copy.wait_for("the first slide added", Duration::from_secs(5), |_| {
        copy.ok(&["slides", "NDI Pulpit"]).data.as_array().is_some_and(|slides| slides.len() == 1)
    });
    copy.ok(&["go", "NDI Pulpit"]);
    copy.assert_live("NDI Pulpit", 1);
    copy.quit().assert_clean(&run);
}

#[test]
fn a_playlist_is_made_and_run_from_item_to_item() {
    let Some(run) = Run::new("a_playlist_is_made_and_run_from_item_to_item") else { return };
    let alpha = run.file("Alpha.txt");
    let delta = run.file("Delta.txt");
    std::fs::write(&alpha, song_text(&[("Verse 1", "Alpha one"), ("Chorus", "Alpha two"), ("Verse 2", "Alpha three")]))
        .expect("Alpha");
    std::fs::write(&delta, song_text(&[("Verse 1", "Delta one"), ("Verse 2", "Delta two")])).expect("Delta");
    let copy = run.start(&[]);
    copy.ok(&["song", "import", &alpha.to_string_lossy(), &delta.to_string_lossy()]);
    copy.ok(&["bible", "rows", "KJV"]);
    copy.ok(&["playlist", "new", "Evening Test"]);
    copy.ok(&["playlist", "header", "Worship", "in", "Evening Test"]);
    copy.ok(&["playlist", "add", "Alpha", "to", "Evening Test"]);
    copy.ok(&["playlist", "add", "Delta", "to", "Evening Test"]);
    copy.ok(&["playlist", "passage", "John 3:16-17", "in", "Evening Test"]);
    let items = copy.ok(&["playlist", "Evening Test"]).data;
    let kinds: Vec<&str> = items.as_array().into_iter().flatten().filter_map(|item| item["kind"].as_str()).collect();
    assert_eq!(kinds, ["header", "song", "song", "passage"], "{items}");
    copy.ok(&["playlist", "open", "Evening Test"]);
    copy.ok(&["continuous", "on"]);

    // From the first song's first slide to the end of the playlist, and back.
    copy.ok(&["playlist", "go", "2", "1"]);
    copy.assert_live("Alpha", 1);
    let status = copy.status();
    assert_eq!(status["live"]["playlist"], "Evening Test", "opened from the playlist: {status}");
    assert_eq!(status["live"]["item"], 2, "{status}");
    let mut seen = vec![copy.live().expect("on screen")];
    loop {
        let next = copy.ok(&["next"]);
        if next.data["at_end"] == true {
            assert!(next.text.contains("last slide of the playlist"), "{}", next.text);
            break;
        }
        seen.push(copy.live().unwrap_or_else(|| panic!("nothing on screen after {next:?}")));
        assert!(seen.len() < 20, "Next never came to the end: {seen:?}");
    }
    let names: Vec<String> = seen.iter().map(|(song, slide)| format!("{song} {slide}")).collect();
    // Alpha's chorus, written once, is sung again after its second verse.
    assert_eq!(names[..6], ["Alpha 1", "Alpha 2", "Alpha 3", "Alpha 2", "Delta 1", "Delta 2"], "{names:?}");
    assert_eq!(names.len(), 8, "the passage's two verses after the songs: {names:?}");
    let status = copy.status();
    assert_eq!(status["live"]["kind"], "passage", "{status}");
    assert_eq!(status["live"]["item"], 4, "{status}");
    assert!(status["live"]["words"].as_str().unwrap_or_default().starts_with("For God sent not his Son"), "{status}");
    // Back, into the last slide of the item before.
    copy.ok(&["previous"]);
    copy.ok(&["previous"]);
    copy.assert_live("Delta", 2);
    assert_eq!(copy.status()["live"]["item"], 3);
    // With Continuous off, Next stays at the end of the song, and says why.
    copy.ok(&["continuous", "off"]);
    let stayed = copy.ok(&["next"]);
    assert_eq!(stayed.data["at_end"], true, "{stayed:?}");
    assert!(stayed.text.contains("Continuous is off"), "{}", stayed.text);
    copy.assert_live("Delta", 2);
    // Items moved and taken out.
    copy.ok(&["playlist", "move", "4", "to", "2", "in", "Evening Test"]);
    copy.ok(&["playlist", "remove", "Delta", "from", "Evening Test"]);
    let items = copy.ok(&["playlist", "Evening Test"]).data;
    let titles: Vec<&str> = items.as_array().into_iter().flatten().filter_map(|item| item["title"].as_str()).collect();
    assert_eq!(titles, ["Worship", "John 3:16-17", "Alpha"], "{items}");

    copy.quit().assert_clean(&run);
    let saved = std::fs::read_to_string(run.data.join("services.json")).unwrap_or_default();
    assert!(saved.contains("Evening Test") && saved.contains("John 3:16-17"), "the playlist was saved: {saved}");
}

/// A song sung again later in the service: `sp playlist add` of a song the playlist has already
/// adds it again, as an item of its own, and says where both are. Each copy is run as its own
/// item: Next at the end of the first goes on to the song after it, not to the second copy, and
/// `status` says which copy is on screen. Taking one copy out leaves the other, and the playlist
/// is read back with both after a restart.
#[test]
fn a_song_added_twice_is_two_items_run_and_kept_each_in_its_place() {
    let Some(run) = Run::new("a_song_added_twice_is_two_items_run_and_kept_each_in_its_place") else { return };
    let alpha = run.file("Alpha.txt");
    let beta = run.file("Beta.txt");
    std::fs::write(&alpha, song_text(&[("Verse 1", "Alpha one"), ("Verse 2", "Alpha two")])).expect("Alpha");
    std::fs::write(&beta, song_text(&[("Verse 1", "Beta one")])).expect("Beta");
    let copy = run.start(&[]);
    copy.ok(&["song", "import", &alpha.to_string_lossy(), &beta.to_string_lossy()]);
    copy.ok(&["playlist", "new", "Concert"]);
    let first = copy.ok(&["playlist", "add", "Alpha", "to", "Concert"]);
    assert_eq!(first.text, "Added Alpha to Concert.");
    copy.ok(&["playlist", "add", "Beta", "to", "Concert"]);
    let again = copy.ok(&["playlist", "add", "Alpha", "to", "Concert"]);
    assert_eq!(again.text, "Added Alpha to Concert again: it is items 1 and 3 now.");
    let items = copy.ok(&["playlist", "Concert"]).data;
    let titles: Vec<&str> = items.as_array().into_iter().flatten().filter_map(|item| item["title"].as_str()).collect();
    assert_eq!(titles, ["Alpha", "Beta", "Alpha"], "{items}");
    let uid = |items: &serde_json::Value, at: usize| items[at]["uid"].as_str().unwrap_or_default().to_owned();
    assert_ne!(uid(&items, 0), uid(&items, 2), "two items, each its own: {items}");
    copy.ok(&["playlist", "open", "Concert"]);
    copy.ok(&["continuous", "on"]);
    // A title names both: refused, with their numbers.
    copy.refused(&["playlist", "go", "Alpha"], "Give its number instead");
    // The first copy to its end: Next goes on to Beta, then to the second copy.
    copy.ok(&["playlist", "go", "1", "1"]);
    assert_eq!(copy.status()["live"]["item"], 1);
    copy.ok(&["next"]);
    copy.assert_live("Alpha", 2);
    copy.ok(&["next"]);
    copy.assert_live("Beta", 1);
    assert_eq!(copy.status()["live"]["item"], 2);
    copy.ok(&["next"]);
    copy.assert_live("Alpha", 1);
    assert_eq!(copy.status()["live"]["item"], 3, "the second copy, from its own place");
    copy.ok(&["next"]);
    let end = copy.ok(&["next"]);
    assert_eq!(end.data["at_end"], true, "the second copy is the last item: {end:?}");
    // Back from the second copy's first slide: into Beta, not into the first copy.
    copy.ok(&["previous"]);
    copy.ok(&["previous"]);
    copy.assert_live("Beta", 1);
    // The second copy, on screen again, stays it when the first is taken out (by its number).
    copy.ok(&["playlist", "go", "3", "1"]);
    copy.ok(&["playlist", "remove", "1", "from", "Concert"]);
    let items = copy.ok(&["playlist", "Concert"]).data;
    let titles: Vec<&str> = items.as_array().into_iter().flatten().filter_map(|item| item["title"].as_str()).collect();
    assert_eq!(titles, ["Beta", "Alpha"], "{items}");
    assert_eq!(copy.status()["live"]["item"], 2, "the copy on screen, where it is now");
    copy.ok(&["undo"]);
    assert_eq!(copy.status()["live"]["item"], 3, "put back above it, it is the third again");
    copy.quit().assert_clean(&run);
    // Both copies are read back, in their places.
    let copy = run.start(&[]);
    let items = copy.ok(&["playlist", "Concert"]).data;
    let titles: Vec<&str> = items.as_array().into_iter().flatten().filter_map(|item| item["title"].as_str()).collect();
    assert_eq!(titles, ["Alpha", "Beta", "Alpha"], "after a restart: {items}");
    copy.quit().assert_clean(&run);
}

/// A playlist's items moved just before a quit come back in their new order at the next start,
/// and the log says the same of the playlists written at the quit and read at the start.
#[test]
fn chooser_moves_through_sp_are_saved_and_stale_places_are_refused() {
    let Some(run) = Run::new("chooser_moves_through_sp_are_saved_and_stale_places_are_refused") else { return };
    let copy = run.start(&[]);
    let first = copy.ok(&["playlists"]).data[0].as_str().expect("the first playlist").to_owned();
    copy.ok(&["playlist", "new", "Evening"]);
    copy.ok(&["playlist", "new", "Youth"]);
    copy.ok(&["playlist", "open", "Evening"]);
    let before = copy.ok(&["playlists", "--rev"]).data;
    let rev = before["rev"].as_str().expect("the order revision");
    assert_eq!(copy.ok(&["playlist", "move", "3", "1", "--rev", rev]).text, "Moved the playlist Youth to place 1.");
    copy.refused(&["playlist", "open", "2", "--rev", rev], "playlist order has changed");
    assert_eq!(copy.status()["playlist"]["name"], "Evening");
    assert_eq!(copy.ok(&["playlist", "list"]).data, serde_json::json!(["Youth", first, "Evening"]));
    copy.refused(&["playlist", "move", "missing", "2"], "No playlist called");
    copy.refused(&["playlist", "move", "Youth", "up"], "no place 0");
    copy.refused(&["playlist", "move", "Evening", "4"], "no place 4");

    copy.ok(&["library", "new", "Hymns"]);
    copy.ok(&["library", "new", "Readings"]);
    assert_eq!(copy.ok(&["library", "move", "Hymns", "down"]).text, "Moved the library Hymns to place 2.");
    assert_eq!(copy.ok(&["library", "move", "2", "up"]).text, "Moved the library Hymns to place 1.");
    assert_eq!(copy.ok(&["library", "move", "Readings", "1"]).text, "Moved the library Readings to place 1.");
    copy.refused(&["library", "move", "missing", "2"], "No library called");
    copy.refused(&["library", "move", "Hymns", "3"], "no place 3");
    let libraries = copy.ok(&["library", "list"]).data;
    assert_eq!(libraries[0]["name"], "Readings");
    assert_eq!(libraries[1]["name"], "Hymns");
    copy.quit().assert_clean(&run);

    let copy = run.start(&[]);
    assert_eq!(copy.ok(&["playlists"]).data, serde_json::json!(["Youth", first, "Evening"]));
    assert_eq!(copy.ok(&["libraries"]).data, libraries);
    copy.quit().assert_clean(&run);
}

#[test]
fn a_playlist_reordered_keeps_its_order_after_a_restart() {
    let Some(run) = Run::new("a_playlist_reordered_keeps_its_order_after_a_restart") else { return };
    let mut files = Vec::new();
    for title in ["Alpha", "Beta", "Gamma"] {
        let file = run.file(&format!("{title}.txt"));
        std::fs::write(&file, song_text(&[("Verse 1", &format!("{title} one"))])).expect("a song");
        files.push(file.to_string_lossy().into_owned());
    }
    let titles = |copy: &Copy<'_>| -> Vec<String> {
        let items = copy.ok(&["playlist", "Sunday"]).data;
        items.as_array().into_iter().flatten().filter_map(|item| item["title"].as_str().map(str::to_owned)).collect()
    };
    let copy = run.start(&[]);
    let mut import = vec!["song", "import"];
    import.extend(files.iter().map(String::as_str));
    copy.ok(&import);
    copy.ok(&["playlist", "new", "Sunday"]);
    for title in ["Alpha", "Beta", "Gamma"] {
        copy.ok(&["playlist", "add", title, "to", "Sunday"]);
    }
    copy.ok(&["playlist", "open", "Sunday"]);
    copy.ok(&["playlist", "move", "3", "to", "1", "in", "Sunday"]);
    assert_eq!(titles(&copy), ["Gamma", "Alpha", "Beta"]);
    copy.quit().assert_clean(&run);
    let copy = run.start(&[]);
    assert_eq!(titles(&copy), ["Gamma", "Alpha", "Beta"], "the order after the restart");
    // The log says the same of the playlists last written and of those read at the start.
    let log = run.log();
    let last =
        |said: &str| log.lines().filter_map(|line| line.split_once(said).map(|(_, rest)| rest.to_owned())).next_back();
    let written = last("playlists written: ").unwrap_or_else(|| panic!("no playlists written in the log:\n{log}"));
    let read = last("playlists read at start: ").expect("the playlists read at the start");
    assert_eq!(written, read, "{log}");
    assert!(!written.contains("Sunday") && !written.contains("Gamma"), "names stay out of the log: {written}");
    // And of the move, by places and counts.
    let moved: Vec<&str> = log.lines().filter(|line| line.contains("[playlist] moved")).collect();
    assert_eq!(moved.len(), 1, "{log}");
    assert!(moved[0].ends_with("[playlist] moved 1 item from 3 to 1 of 3"), "{}", moved[0]);
    copy.quit().assert_clean(&run);
}

/// `sp search` with a hymn's number lists that song first, then the songs whose numbers begin
/// with it in number order, then the other matches; of two songs with the same number, the one
/// in the library shown first. Each keeps its number in `sp songs`.
#[test]
fn sp_search_lists_a_hymns_number_first() {
    let Some(run) = Run::new("sp_search_lists_a_hymns_number_first") else { return };
    let copy = run.start(&[]);
    for (title, words) in [
        ("Morning Hymn", "[Verse 1]\nPsalm 105 sings of the morning"),
        ("1059 Evening", "[Verse 1]\nThe evening"),
        ("105 Holy Holy Holy", "[Verse 1]\nHoly holy holy"),
        ("1105 Grace", "[Verse 1]\nGrace"),
        ("1050. Rock of Ages", "[Verse 1]\nRock of ages"),
        ("105. The First Noel", "[Verse 1]\nThe first Noel"),
    ] {
        copy.ok(&["song", "new", title, "--words", words]);
    }
    copy.ok(&["library", "new", "Red Hymnal"]);
    copy.ok(&["library", "new", "Blue Hymnal"]);
    copy.ok(&["library", "add", "105 Holy Holy Holy", "to", "Red Hymnal"]);
    copy.ok(&["library", "add", "105. The First Noel", "to", "Blue Hymnal"]);
    let songs = copy.ok(&["songs"]).data;
    let found = |typed: &str| -> Vec<String> {
        let found = copy.ok(&["search", typed]).data;
        let found = found.as_array().expect("a list").clone();
        found
            .iter()
            .map(|song| {
                let title = song["song"].as_str().expect("a title").to_owned();
                let number = song["number"].as_u64().expect("its number") as usize;
                assert_eq!(songs[number - 1]["title"], title, "the song's number in sp songs");
                title
            })
            .collect()
    };
    copy.ok(&["library", "open", "Blue Hymnal"]);
    let blue = found("105");
    assert_eq!(blue[..4], ["105. The First Noel", "105 Holy Holy Holy", "1050. Rock of Ages", "1059 Evening"]);
    // Then the other matches, each once: a title holding 105, and words holding it.
    let others = &blue[4..];
    assert!(others.iter().any(|title| title == "1105 Grace"), "{blue:?}");
    assert!(others.iter().any(|title| title == "Morning Hymn"), "{blue:?}");
    assert!(!others.iter().any(|title| blue[..4].contains(title)), "{blue:?}");
    copy.ok(&["library", "open", "Red Hymnal"]);
    assert_eq!(found("105.")[..2], ["105 Holy Holy Holy", "105. The First Noel"]);
    // Words are searched as before.
    assert_eq!(found("noel"), ["105. The First Noel"]);
    copy.quit().assert_clean(&run);
}

/// A song deleted goes out of every playlist at once, and the playlist listed stays listed, with
/// the song below it open, else the one above, else nothing: never a library. An undo after it
/// brings none of it back.
#[test]
fn a_song_deleted_leaves_the_playlist_listed_without_it() {
    let Some(run) = Run::new("a_song_deleted_leaves_the_playlist_listed_without_it") else { return };
    let titles = |copy: &Copy<'_>, list: &str| -> Vec<String> {
        let items = copy.ok(&["playlist", list]).data;
        items.as_array().into_iter().flatten().filter_map(|item| item["title"].as_str().map(str::to_owned)).collect()
    };
    let copy = run.start(&[]);
    for title in ["Alpha", "Beta", "Gamma", "Delta"] {
        copy.ok(&["song", "new", title, "--words", "Some words"]);
    }
    for (list, songs) in [("Evening", &["Beta", "Alpha"][..]), ("Sunday", &["Beta", "Gamma", "Delta", "Beta"])] {
        copy.ok(&["playlist", "new", list]);
        for song in songs {
            copy.ok(&["playlist", "add", song, "to", list]);
        }
    }
    copy.ok(&["playlist", "go", "1", "1", "in", "Sunday"]);
    let now = |copy: &Copy<'_>| {
        let status = copy.status();
        assert_eq!(status["playlist"]["name"], "Sunday", "{status}");
        assert_eq!(status["playlist"]["listed"], true, "the playlist stays listed: {status}");
        status["playlist"]["item_last_opened"].as_str().map(str::to_owned)
    };
    assert_eq!(now(&copy).as_deref(), Some("Beta"));
    // On screen from its item, which another item just taken out stands beside.
    copy.ok(&["playlist", "remove", "4", "from", "Sunday"]);
    // Before it is deleted, `sp` says what the window's question says of the playlists.
    let refused = copy.refused(&["song", "delete", "Beta"], "It comes out of 2 playlists too.");
    assert!(refused.text.contains("Add --yes to do it."), "{}", refused.text);
    copy.refused(&["song", "delete", "Gamma"], "It comes out of the playlist “Sunday” too.");
    copy.ok(&["song", "delete", "Beta", "--yes"]);
    assert_eq!(
        (titles(&copy, "Sunday"), titles(&copy, "Evening")),
        (vec!["Gamma".to_owned(), "Delta".to_owned()], vec!["Alpha".to_owned()])
    );
    run.sp(&["undo"]);
    assert_eq!(titles(&copy, "Sunday"), ["Gamma", "Delta"], "nothing of the song comes back");
    // The song on screen came off with it, and nothing is lined up in its place: no show key puts
    // a song nobody chose on screen. The list stays.
    let nothing_comes = |copy: &Copy<'_>| {
        for key in ["next", "previous", "first", "last"] {
            run.sp(&[key]);
            let status = copy.status();
            assert!(status["live"].is_null(), "{key} put nothing on screen: {status}");
            assert!(status["selected_song"].is_null(), "{key}: {status}");
            assert_eq!(now(copy), None, "{key}");
        }
    };
    nothing_comes(&copy);
    // With no slide for Next to go on from, the next song down is opened, else the one above; a
    // picture on screen is no such slide.
    copy.ok(&["playlist", "go", "Gamma"]);
    assert_eq!(now(&copy).as_deref(), Some("Gamma"));
    let picture = run.file("Blue.png");
    write_png(&picture, [30, 90, 200]);
    copy.ok(&["media", "add", &picture.to_string_lossy()]);
    copy.ok(&["media", "show", "Blue"]);
    copy.ok(&["song", "delete", "Gamma", "--yes"]);
    assert_eq!(now(&copy).as_deref(), Some("Delta"), "the next is open");
    copy.ok(&["song", "delete", "Delta", "--yes"]);
    assert!(titles(&copy, "Sunday").is_empty());
    nothing_comes(&copy);
    // A song the operator opens that the playlist doesn't have is shown from a library, as ever.
    copy.ok(&["select", "Alpha"]);
    wait_until(&run, "the library listed", Duration::from_secs(10), || copy.status()["playlist"]["listed"] == false);
    copy.quit().assert_clean(&run);
}

/// What `sp status` says, line by line, but when the computer was last asked to stay awake.
fn status_lines(copy: &Copy<'_>) -> Vec<String> {
    let text = copy.ok(&["status"]).text;
    text.lines().filter(|line| !line.starts_with("Display kept awake:")).map(str::to_owned).collect()
}

/// Next goes on from the slide on screen, or last on screen before it was cleared, whatever song
/// is deleted beside it: the song open deleted lines up nothing in its place, so Next, Previous
/// and what `sp status` says of them are as after Remove from Playlist, with that slide from the
/// playlist, from a library or from the Bible page, and with a picture up since. In a library
/// too, no show key starts a song nobody chose.
#[test]
fn a_song_deleted_beside_what_is_on_screen_leaves_what_comes_next() {
    let Some(run) = Run::new("a_song_deleted_beside_what_is_on_screen_leaves_what_comes_next") else { return };
    let picture = run.file("Blue.png");
    write_png(&picture, [30, 90, 200]);
    let files = ["Alpha", "Delta"].map(|title| {
        let file = run.file(&format!("{title}.txt"));
        let words = song_text(&[("Verse 1", &format!("{title} one")), ("Verse 2", &format!("{title} two"))]);
        std::fs::write(&file, words).expect("the song's file");
        file.to_string_lossy().into_owned()
    });
    let copy = run.start(&[]);
    copy.ok(&["song", "import", &files[0], &files[1]]);
    copy.ok(&["song", "new", "Gamma", "--words", "Gamma words"]);
    copy.ok(&["bible", "rows", "KJV"]);
    copy.ok(&["media", "add", &picture.to_string_lossy()]);
    let (page, mut socket, ..) = page_for_confirmation_test(&copy);
    let mut asked = 0;
    // All `sp status` says but the song shown in the window, which one only taken out of the
    // playlist still is.
    let said = |copy: &Copy<'_>| -> Vec<String> {
        status_lines(copy).into_iter().filter(|line| !line.starts_with("Song shown in the window:")).collect()
    };
    let places = [("the playlist", "Alpha"), ("a library", "Delta"), ("the Bible page", "Psalm")];
    // As it is, cleared, and cleared with a picture shown after it.
    let afterwards = ["on screen", "cleared", "a picture"];
    for ((place, title), since) in places.into_iter().flat_map(|place| afterwards.map(|since| (place, since))) {
        let mut after = Vec::new();
        for delete in [false, true] {
            copy.ok(&["song", "new", "Beta", "--words", "Beta words"]);
            copy.ok(&["playlist", "new", "Sunday"]);
            for song in ["Alpha", "Beta", "Gamma"] {
                copy.ok(&["playlist", "add", song, "to", "Sunday"]);
            }
            match place {
                "the playlist" => copy.ok(&["playlist", "go", "1", "1", "in", "Sunday"]),
                "a library" => copy.ok(&["go", "Delta", "1"]),
                // Two verses, the whole chapter's slides.
                _ => copy.ok(&["bible", "Psalm 117:1", "--show"]),
            };
            if since != "on screen" {
                copy.ok(&["clear", "all"]);
            }
            if since == "a picture" {
                copy.ok(&["media", "show", "Blue"]);
            }
            copy.ok(&["view", "service"]);
            copy.ok(&["playlist", "open", "Sunday"]);
            copy.ok(&["playlist", "go", "Beta"]);
            let status = copy.status();
            assert_eq!(status["playlist"]["item_last_opened"], "Beta", "{place}: {status}");
            assert_eq!(status["live"].is_null(), since != "on screen", "{place}, {since}: {status}");
            if delete {
                copy.ok(&["song", "delete", "Beta", "--yes"]);
            } else {
                copy.ok(&["playlist", "remove", "2", "from", "Sunday"]);
            }
            let status = copy.status();
            assert_eq!(status["playlist"]["listed"], true, "{place}: {status}");
            let mut all = vec![said(&copy)];
            for key in ["next", "next", "previous", "previous"] {
                // From a phone, as from the keys.
                asked += 1;
                let reply = page.command(&mut socket, asked, &[key]);
                all.push(vec![key.to_owned(), reply["text"].to_string()]);
                all.push(said(&copy));
            }
            after.push((all, copy.live()));
            copy.ok(&["clear", "all"]);
            copy.ok(&["playlist", "delete", "Sunday"]);
            if !delete {
                copy.ok(&["song", "delete", "Beta", "--yes"]);
            }
        }
        let (removed, deleted) = (&after[0], &after[1]);
        assert!(removed.1.as_ref().is_some_and(|(live, slide)| live.contains(title) && *slide == 1), "{removed:?}");
        assert!(removed.0[0].iter().any(|line| line.starts_with("Next: ")), "{removed:?}");
        assert_eq!(deleted, removed, "from {place}, {since}");
    }
    // A library listed, its song open deleted: none is opened in its place.
    copy.ok(&["song", "new", "Beta", "--words", "Beta words"]);
    copy.ok(&["go", "Delta", "1"]);
    copy.ok(&["select", "Beta"]);
    wait_until(&run, "the library listed", Duration::from_secs(10), || copy.status()["playlist"]["listed"] == false);
    copy.ok(&["song", "delete", "Beta", "--yes"]);
    let status = copy.status();
    assert!(status["selected_song"].is_null(), "{status}");
    for (key, slide) in [("first", 1), ("next", 2), ("last", 2), ("previous", 1)] {
        copy.ok(&[key]);
        copy.assert_live("Delta", slide);
    }
    // Cleared first: the same, and Next goes on from where Delta was.
    copy.ok(&["song", "new", "Beta", "--words", "Beta words"]);
    copy.ok(&["clear"]);
    copy.ok(&["select", "Beta"]);
    let next = copy.status()["next_slide"].clone();
    copy.ok(&["song", "delete", "Beta", "--yes"]);
    let status = copy.status();
    assert!(status["selected_song"].is_null(), "{status}");
    assert_eq!(status["next_slide"], next, "{status}");
    copy.ok(&["next"]);
    assert_eq!(copy.live().map(|(song, _)| song).as_deref(), Some("Delta"));
    copy.quit().assert_clean(&run);
}

/// A song made, copied or brought in from the command line goes into the library while a playlist
/// is listed, and the playlist stays open on what it had: the song shown, the item open, what is
/// on screen and what comes next. With the library listed that shows it, it is opened.
#[test]
fn a_song_made_copied_or_imported_leaves_the_playlist_open() {
    let Some(run) = Run::new("a_song_made_copied_or_imported_leaves_the_playlist_open") else { return };
    let write = |title: &str, folder: &Path| {
        std::fs::create_dir_all(folder).expect("the folder");
        let file = folder.join(format!("{title}.txt"));
        let words = song_text(&[("Verse 1", &format!("{title} one")), ("Verse 2", &format!("{title} two"))]);
        std::fs::write(&file, words).expect("the song's file");
        file.to_string_lossy().into_owned()
    };
    let (songs, hymns) = (run.file("songs"), run.file("Hymns"));
    let [alpha, beta, epsilon] = ["Alpha", "Beta", "Epsilon"].map(|title| write(title, &songs));
    write("Zeta", &hymns);
    let copy = run.start(&[]);
    copy.ok(&["song", "import", &alpha, &beta]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "Alpha", "to", "Sunday"]);
    copy.ok(&["playlist", "add", "Beta", "to", "Sunday"]);
    for on_screen in [false, true] {
        copy.ok(&["playlist", "open", "Sunday"]);
        copy.ok(&["playlist", "go", "Alpha"]);
        if on_screen {
            copy.ok(&["playlist", "go", "1", "1", "in", "Sunday"]);
        }
        let before = status_lines(&copy);
        assert!(before.iter().any(|line| line == "Song shown in the window: Alpha"), "{before:?}");
        let hymns = hymns.to_string_lossy().into_owned();
        for (args, done) in [
            (&["song", "new", "Gamma", "--words", "Gamma words"][..], true),
            (&["song", "duplicate", "Alpha"], true),
            (&["song", "duplicate", "Beta", "as", "Delta"], true),
            (&["song", "import", &epsilon], !on_screen),
            // In a library of its own, and one here already that the playlist has.
            (&["song", "import", &hymns], !on_screen),
            (&["song", "import", &beta], false),
        ] {
            let reply = run.sp(args);
            assert_eq!(reply.ok, done, "{args:?}: {}", reply.text);
            assert_eq!(status_lines(&copy), before, "{args:?}");
            // The left column follows the song shown as the window is next drawn.
            std::thread::sleep(Duration::from_millis(300));
            assert_eq!(status_lines(&copy), before, "{args:?}");
        }
        copy.ok(&["next"]);
        copy.assert_live("Alpha", if on_screen { 2 } else { 1 });
        copy.ok(&["clear", "all"]);
    }
    // All Presentations listed: what is made is opened, as it always was.
    copy.ok(&["library", "open", "all"]);
    copy.ok(&["song", "new", "Theta", "--words", "Theta words"]);
    assert_eq!(copy.status()["selected_song"], "Theta");
    copy.ok(&["song", "duplicate", "Theta"]);
    assert_eq!(copy.status()["selected_song"], "Theta copy");
    // `--library` says where a song goes, not which library is listed: one that the library
    // listed doesn't show isn't opened, one that it does is.
    copy.ok(&["library", "new", "Other"]);
    for (listed, into, title, opens) in [
        ("Hymns", "Other", "Iota", false),
        ("Hymns", "none", "Kappa", false),
        ("Hymns", "Hymns", "Lambda", true),
        ("all", "Other", "Omicron", true),
    ] {
        let (file, made) = (write(title, &songs), format!("New {title}"));
        copy.ok(&["library", "open", listed]);
        for (song, args) in
            [(made.as_str(), ["new", &made, "--words", "Some words"].as_slice()), (title, ["import", &file].as_slice())]
        {
            copy.ok(&["select", "Theta"]);
            copy.ok(&[&["song"], args, &["--library", into]].concat());
            let open = copy.status()["selected_song"].clone();
            assert_eq!(open, if opens { song } else { "Theta" }, "{listed} listed, {song} into {into}");
        }
    }
    let in_other = copy.ok(&["library", "Other"]).text;
    assert!(in_other.contains("New Iota") && in_other.contains("Omicron"), "{in_other}");
    copy.quit().assert_clean(&run);
}

/// `sp song new` makes the song in the library only, even with a playlist listed in the left
/// column: only the window's New Presentation sheet puts a new one into the playlist listed too.
#[test]
fn a_song_made_from_the_command_line_goes_into_no_playlist() {
    let Some(run) = Run::new("a_song_made_from_the_command_line_goes_into_no_playlist") else { return };
    let titles = |copy: &Copy<'_>| -> Vec<String> {
        let items = copy.ok(&["playlist", "Sunday"]).data;
        items.as_array().into_iter().flatten().filter_map(|item| item["title"].as_str().map(str::to_owned)).collect()
    };
    let copy = run.start(&[]);
    copy.ok(&["song", "new", "Alpha"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "Alpha", "to", "Sunday"]);
    copy.ok(&["playlist", "open", "Sunday"]);
    let status = copy.status();
    assert_eq!(status["playlist"]["name"], "Sunday", "{status}");
    assert_eq!(status["playlist"]["listed"], true, "the left column lists the playlist: {status}");
    copy.ok(&["song", "new", "Gamma"]);
    assert_eq!(titles(&copy), ["Alpha"], "the playlist is as it was");
    let songs = copy.ok(&["songs"]);
    assert!(songs.text.contains("Gamma"), "the song is made: {}", songs.text);
    assert!(copy.live().is_none(), "nothing went on screen");
    copy.quit().assert_clean(&run);
}

/// A song of the library is noted as the start reads it (its file's time and size, taken with the
/// read: no second look at every file), and saves are checked against that note: changed on
/// screen after a start, it is saved over its file with nothing read again; its file changed
/// outside after a start, while it is on screen, it is never saved over.
#[test]
fn a_song_read_at_start_is_saved_and_a_change_made_outside_after_it_is_kept() {
    let Some(run) = Run::new("a_song_read_at_start_is_saved_and_a_change_made_outside_after_it_is_kept") else {
        return;
    };
    let copy = run.start(&[]);
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    copy.quit().assert_clean(&run);
    // Read at the start, put on screen and changed: saved, and nothing taken for a change outside.
    let copy = run.start(&[]);
    copy.ok(&["go", "River", "1"]);
    let changed = copy.ok(&["slide", "text", "River", "1", "The river runs on"]);
    assert!(!changed.text.contains("Not saved"), "{}{}", changed.text, run.context());
    copy.quit().assert_clean(&run);
    assert!(song_file_with(&run.data, "The river runs on").is_some(), "the change was saved{}", run.context());
    assert!(!run.log().contains("[outside]"), "a file was taken for one changed outside{}", run.context());
    // Read at the start and put on screen, then changed outside: the app's change isn't saved
    // over it.
    let copy = run.start(&[LOOK_OFF]);
    copy.ok(&["go", "River", "1"]);
    let file = std::fs::read_dir(run.data.join("Songs"))
        .expect("the Songs folder")
        .flatten()
        .map(|entry| entry.path())
        .find(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains("The river runs on")))
        .expect("River's file");
    let text = std::fs::read_to_string(&file).expect("River's file");
    std::fs::write(&file, text.replace("The river runs on", "The river turned, outside")).expect("changed outside");
    copy.refused(&["slide", "text", "River", "1", "The river runs again"], "changed outside SoftPresenter");
    copy.quit().assert_clean(&run);
    let kept = std::fs::read_to_string(&file).unwrap_or_default();
    assert!(kept.contains("The river turned, outside"), "the change made outside was saved over: {kept}");
}

#[test]
fn sp_creates_blank_presentations_and_accepts_both_presentation_aliases() {
    let Some(run) = Run::new("sp_creates_blank_presentations_and_accepts_both_presentation_aliases") else { return };
    let copy = run.start(&[]);
    let blank = copy.ok(&["song", "new", "Blank Sermon Slides", "--blank"]);
    assert!(blank.text.starts_with("Made the presentation Blank Sermon Slides."), "{}", blank.text);
    let empty = copy.ok(&["song", "new", "Empty Sermon Slides"]);
    assert!(empty.text.starts_with("Made the presentation Empty Sermon Slides."), "{}", empty.text);
    let words = copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    assert!(words.text.starts_with("Made the song River."), "{}", words.text);
    let reply = copy.ok(&["presentation", "new", "River", "--words", "The river rises"]);
    assert!(reply.text.starts_with("Made the song River."), "{}", reply.text);
    assert!(reply.text.contains("There was already a presentation called River"), "{}", reply.text);
    copy.refused(&["presentation", "delete", "Blank Sermon Slides"], "a presentation made in SoftPresenter");
    let old_list = copy.ok(&["songs"]);
    let list = copy.ok(&["presentations"]);
    assert_eq!(list.data, old_list.data);
    assert_eq!(list.text, old_list.text);
    assert!(list.text.contains("Blank Sermon Slides") && list.text.contains("River"));
    let file = run.file("River Song.txt");
    std::fs::write(&file, "[Verse 1]\nThe river turns").expect("words in a file");
    copy.ok(&["library", "new", "Hymns"]);
    let words = copy.ok(&["song", "new", "River Song", &file.to_string_lossy(), "--library", "Hymns"]);
    assert!(words.text.starts_with("Made the song River Song into the library Hymns."), "{}", words.text);
    copy.quit().assert_clean(&run);
    let saved = song_file_with(&run.data, "Blank Sermon Slides").expect("the blank presentation's file");
    let blank = sp_model::from_json(&saved).expect("the presentation");
    assert_eq!(blank.title, "Blank Sermon Slides");
    assert_eq!(blank.slide_count(), 1);
    assert_eq!(blank.groups[0].slides[0].template, Some(sp_model::BUILTIN_TEMPLATES[3].0));
    assert!(blank.groups[0].slides[0].objects.is_empty());
}

/// Command-D on a song picked in a playlist (here Edit › Duplicate, which hands the window
/// Command-D): the copy goes into the playlist just after the item, a song of its own with the
/// same slides, and into the library; the left column stays on the playlist. A click on an
/// item's row can't be made with `sp`, so a capture run picks the second item with its testing
/// aids (`SOFTPRESENTER_OPEN_ITEM`, `SOFTPRESENTER_PICK`) and chooses the menu item
/// (`SOFTPRESENTER_MENU`); its quit saves as the app's own Quit does, and the next start reads
/// what it saved.
#[test]
fn command_d_on_a_song_picked_in_a_playlist_puts_its_copy_just_after_it() {
    let Some(run) = Run::new("command_d_on_a_song_picked_in_a_playlist_puts_its_copy_just_after_it") else { return };
    let mut files = Vec::new();
    for title in ["Alpha", "Beta", "Gamma"] {
        let file = run.file(&format!("{title}.txt"));
        let words = song_text(&[("Verse 1", &format!("{title} one")), ("Chorus", &format!("{title} two"))]);
        std::fs::write(&file, words).expect("a song");
        files.push(file.to_string_lossy().into_owned());
    }
    let items = |copy: &Copy| copy.ok(&["playlist", "Sunday"]).data;
    let titles = |items: &Value| -> Vec<String> {
        items.as_array().into_iter().flatten().filter_map(|item| item["title"].as_str().map(str::to_owned)).collect()
    };
    let song_count = |copy: &Copy| copy.ok(&["songs"]).data.as_array().map_or(0, Vec::len);
    let copy = run.start(&[]);
    let mut import = vec!["song", "import"];
    import.extend(files.iter().map(String::as_str));
    copy.ok(&import);
    copy.ok(&["playlist", "new", "Sunday"]);
    for title in ["Alpha", "Beta", "Gamma"] {
        copy.ok(&["playlist", "add", title, "to", "Sunday"]);
    }
    copy.ok(&["playlist", "open", "Sunday"]);
    let songs_before = song_count(&copy);
    copy.quit().assert_clean(&run);

    // The second item opened and picked, as a click on its row leaves it, then Command-D.
    let picture = run.file("home.png");
    let mut command = run.program();
    command
        .arg("--capture-home")
        .arg(&picture)
        .env("SOFTPRESENTER_OPEN_ITEM", "1")
        .env("SOFTPRESENTER_PICK", "items:1")
        .env("SOFTPRESENTER_MENU", "ShowView,Duplicate");
    let (status, _, stderr, _) = run_to_end(command, None, START_WITHIN);
    let Some(status) = status else { panic!("the capture run didn't finish within {START_WITHIN:?}{}", run.context()) };
    assert!(status.success(), "the capture run exited with {status}: {stderr}{}", run.context());
    assert!(stderr.contains("menu Duplicate"), "Duplicate was chosen: {stderr}{}", run.context());

    let copy = run.start(&[]);
    let after = items(&copy);
    assert_eq!(titles(&after), ["Alpha", "Beta", "Beta copy", "Gamma"], "{after}{}", run.context());
    assert_ne!(after[2]["id"], after[1]["id"], "a song of its own: {after}");
    assert_eq!(after[2]["missing"], false, "{after}");
    let words = |song: &str| -> Vec<Value> {
        let slides = copy.ok(&["slides", song]).data;
        slides.as_array().into_iter().flatten().map(|slide| slide["words"].clone()).collect()
    };
    assert_eq!(words("Beta copy"), words("Beta"), "the same slides");
    assert_eq!(song_count(&copy), songs_before + 1, "one more song in the library");
    let status = copy.status();
    assert_eq!(status["playlist"]["listed"], true, "the left column stayed on the playlist: {status}");
    copy.quit().assert_clean(&run);
}

/// Command-D (Edit › Duplicate) on the playlist's item whose song is on screen, at its third
/// slide: the copy goes into the playlist just after it without being opened, so Next goes on
/// to the song's fourth slide instead of starting the copy at its first. A capture run puts the
/// sample song's third slide on screen (as every capture run does), opens and picks its item
/// with its testing aids, then chooses Duplicate and Next Slide; the log says what went on
/// screen.
#[test]
fn command_d_on_the_song_on_screen_in_a_playlist_leaves_next_going_on_in_it() {
    let Some(run) = Run::new("command_d_on_the_song_on_screen_in_a_playlist_leaves_next_going_on_in_it") else {
        return;
    };
    let titles = |copy: &Copy<'_>| -> Vec<String> {
        let items = copy.ok(&["playlist", "Sunday"]).data;
        items.as_array().into_iter().flatten().filter_map(|item| item["title"].as_str().map(str::to_owned)).collect()
    };
    let copy = run.start(&[]);
    copy.ok(&["song", "new", "Alpha"]);
    copy.ok(&["song", "new", "Gamma"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    for title in ["Alpha", "Sample song", "Gamma"] {
        copy.ok(&["playlist", "add", title, "to", "Sunday"]);
    }
    copy.ok(&["playlist", "open", "Sunday"]);
    copy.quit().assert_clean(&run);

    let picture = run.file("home.png");
    let mut command = run.program();
    command
        .arg("--capture-home")
        .arg(&picture)
        .env("SOFTPRESENTER_OPEN_ITEM", "1")
        .env("SOFTPRESENTER_PICK", "items:1")
        .env("SOFTPRESENTER_MENU", "ShowView,Duplicate,NextSlide");
    let (status, _, stderr, _) = run_to_end(command, None, START_WITHIN);
    let Some(status) = status else { panic!("the capture run didn't finish within {START_WITHIN:?}{}", run.context()) };
    assert!(status.success(), "the capture run exited with {status}: {stderr}{}", run.context());
    assert!(stderr.contains("menu Duplicate") && stderr.contains("menu NextSlide"), "{stderr}{}", run.context());
    let log = run.log();
    let went: Vec<&str> = log
        .lines()
        .filter_map(|line| line.split_once("[live] ").map(|(_, what)| what))
        .filter(|what| *what != "cleared")
        .collect();
    assert_eq!(went.first(), Some(&"Sample song slide 3 (Chorus)"), "{went:?}{}", run.context());
    assert_eq!(went.last(), Some(&"Sample song slide 4 (Chorus)"), "Next went on in the song: {went:?}");
    assert!(!went.iter().any(|what| what.contains("copy")), "the copy never went on screen: {went:?}");

    let copy = run.start(&[]);
    assert_eq!(titles(&copy), ["Alpha", "Sample song", "Sample song copy", "Gamma"], "{}", run.context());
    copy.quit().assert_clean(&run);
}

/// Words typed in Edit Words, with the app quit before Done, are the song's at the next start:
/// the quit keeps them as Done does.
#[test]
fn words_typed_in_edit_words_and_never_finished_are_saved_at_quit() {
    let Some(run) = Run::new("words_typed_in_edit_words_and_never_finished_are_saved_at_quit") else { return };
    let file = run.file("Harbour.txt");
    std::fs::write(&file, song_text(&[("Verse 1", "Harbour one"), ("Verse 2", "Harbour two")])).expect("the song");
    let other = run.file("Lantern.txt");
    std::fs::write(&other, song_text(&[("Verse 1", "Lantern one")])).expect("the other song");
    let copy = run.start(&[]);
    copy.ok(&["song", "import", &file.to_string_lossy()]);
    copy.ok(&["song", "import", &other.to_string_lossy()]);
    copy.quit().assert_clean(&run);
    // The words of a song, from its first slide as Next goes.
    let sung = |copy: &Copy, song: &str| {
        copy.ok(&["go", song]);
        let words = |copy: &Copy| copy.status()["live"]["words"].as_str().unwrap_or_default().to_owned();
        let mut seen = vec![words(copy)];
        loop {
            if copy.ok(&["next"]).data["at_end"] == true {
                break;
            }
            seen.push(words(copy));
            assert!(seen.len() < 10, "Next never came to the end: {seen:?}");
        }
        seen
    };
    // Edit Words opened on it with a verse typed after its own words (the testing aid types
    // it), then on another song: the words typed are left with the song, not put in it, so the
    // song on screen shows its own words. The app then quits with Done never pressed.
    let typed = "\n\n[Verse 3]\nHarbour typed and never finished\n";
    let copy = run.start(&[("SOFTPRESENTER_WORDS_TYPED", typed)]);
    copy.ok(&["view", "words", "Harbour"]);
    copy.ok(&["view", "words", "Lantern"]);
    assert_eq!(sung(&copy, "Harbour"), ["Harbour one", "Harbour two"], "not put in the song before the quit");
    copy.quit().assert_clean(&run);
    // Kept at the quit, as Done keeps them.
    let copy = run.start(&[]);
    assert_eq!(sung(&copy, "Harbour"), ["Harbour one", "Harbour two", "Harbour typed and never finished"]);
    copy.quit().assert_clean(&run);
}

/// The slides a song shows, by their numbers, from its first as Next goes until it says it is at
/// the end.
fn sung_order(copy: &Copy, song: &str) -> Vec<u64> {
    copy.ok(&["go", song]);
    let mut seen = vec![copy.live().expect("on screen").1];
    loop {
        let next = copy.ok(&["next"]);
        if next.data["at_end"] == true {
            break seen;
        }
        seen.push(copy.live().expect("on screen").1);
        assert!(seen.len() < 12, "Next never came to the end: {seen:?}");
    }
}

/// A song whose chorus is written once, as SoftProjector keeps a song, is sung with it after
/// each verse: imported, chosen again after As written, followed when its words change as
/// text, and left alone once it is set by hand.
#[test]
fn a_chorus_written_once_is_sung_after_each_verse() {
    let Some(run) = Run::new("a_chorus_written_once_is_sung_after_each_verse") else { return };
    // Written for this test.
    let two = "Куплет 1\nСвет над рекой\n\nПрипев\nДомой, домой\n\nКуплет 2\nВечер настал\n";
    let file = run.file("River Road.txt");
    std::fs::write(&file, two).expect("the song");
    // `song text` takes song text, as Edit Words shows a song's words.
    let words = [("Куплет 1", "Свет над рекой"), ("Припев", "Домой, домой"), ("Куплет 2", "Вечер настал")];
    let back = run.file("two verses.txt");
    std::fs::write(&back, song_text(&words)).expect("the words");
    let three = run.file("three verses.txt");
    std::fs::write(&three, song_text(&[words[0], words[1], words[2], ("Куплет 3", "Ночь пришла")])).expect("the words");
    let copy = run.start(&[]);
    copy.ok(&["song", "import", &file.to_string_lossy()]);
    let listed = copy.ok(&["song", "arrangements", "River Road"]);
    assert!(
        listed
            .text
            .contains("Chorus after each verse (in use, follows the song's parts): Куплет 1, Припев, Куплет 2, Припев"),
        "{}",
        listed.text
    );
    // Next goes Verse 1, Chorus, Verse 2, Chorus, and then says it is at the end.
    let sung = |copy: &Copy| sung_order(copy, "River Road");
    assert_eq!(sung(&copy), [1, 2, 3, 2]);
    // As written, then Chorus After Each Verse again.
    copy.ok(&["song", "arrangement", "River Road", "use", "none"]);
    assert_eq!(sung(&copy), [1, 2, 3]);
    let said = copy.ok(&["song", "arrangement", "River Road", "chorus-after"]);
    assert!(said.text.contains("sings the chorus after each verse"), "{}", said.text);
    assert_eq!(sung(&copy), [1, 2, 3, 2]);
    // Its words changed as text: the arrangement follows the new verse.
    copy.ok(&["song", "text", "River Road", &three.to_string_lossy()]);
    assert_eq!(sung(&copy), [1, 2, 3, 2, 4, 2]);
    // Set by hand, it is the operator's: changing the words again leaves it as set.
    copy.ok(&["song", "arrangement", "River Road", "set", "Chorus after each verse", "Куплет 1", "Припев"]);
    copy.ok(&["song", "text", "River Road", &back.to_string_lossy()]);
    let listed = copy.ok(&["song", "arrangements", "River Road"]);
    assert_eq!(listed.data.as_array().map(Vec::len), Some(1), "no second one made: {}", listed.text);
    assert!(
        listed.text.lines().any(|line| line == "  Chorus after each verse (in use): Куплет 1, Припев"),
        "{}",
        listed.text
    );
    // A new song from pasted words: the same, at once.
    let pasted = "Verse 1\nOne for a test\n\nChorus\nSung for a test\n\nVerse 2\nTwo for a test\n";
    copy.ok(&["song", "new", "Pasted Song", "--words", pasted]);
    assert_eq!(sung_order(&copy, "Pasted Song"), [1, 2, 3, 2]);
    // A song with no chorus can't be sung so, and says why.
    let verses = run.file("Verses Only.txt");
    std::fs::write(&verses, song_text(&[("Verse 1", "One for a test"), ("Verse 2", "Two for a test")]))
        .expect("verses");
    copy.ok(&["song", "import", &verses.to_string_lossy()]);
    copy.refused(&["song", "arrangement", "Verses Only", "chorus-after"], "has no verse and chorus");
    copy.quit().assert_clean(&run);
}

/// The owner's rule for the keys (docs/cli.md, `running.rs`): once another item of the playlist
/// is opened, the next Next starts it at its first slide. After a verse from the Bible page was
/// shown and cleared, that is the song opened, not the next verse (the owner, 2026-11-25).
#[test]
fn after_a_reading_is_cleared_next_starts_the_song_opened_in_the_playlist() {
    let Some(run) = Run::new("after_a_reading_is_cleared_next_starts_the_song_opened_in_the_playlist") else { return };
    let song = run.file("Alpha.txt");
    std::fs::write(&song, song_text(&[("Verse 1", "Alpha one"), ("Verse 2", "Alpha two")])).expect("Alpha");
    let copy = run.start(&[]);
    copy.ok(&["song", "import", &song.to_string_lossy()]);
    copy.ok(&["playlist", "add", "Alpha"]);
    copy.ok(&["bible", "rows", "KJV"]);
    copy.ok(&["bible", "John 3:16", "--show"]);
    copy.ok(&["clear"]);
    copy.ok(&["view", "service"]);
    copy.ok(&["playlist", "go", "Alpha"]);
    copy.ok(&["next"]);
    copy.assert_live("Alpha", 1);
    copy.quit().assert_clean(&run);
}

/// The owner's rule (2026-11-25): Next always moves what the audience sees, and opening an item
/// only lines it up. A reading from the Bible page still on screen at its last verse: Next starts
/// the song opened in the playlist at its first slide.
#[test]
fn at_a_readings_last_verse_next_starts_the_song_opened_in_the_playlist() {
    let Some(run) = Run::new("at_a_readings_last_verse_next_starts_the_song_opened_in_the_playlist") else { return };
    let song = run.file("Alpha.txt");
    std::fs::write(&song, song_text(&[("Verse 1", "Alpha one"), ("Verse 2", "Alpha two")])).expect("Alpha");
    let copy = run.start(&[]);
    copy.ok(&["song", "import", &song.to_string_lossy()]);
    copy.ok(&["playlist", "add", "Alpha"]);
    copy.ok(&["bible", "rows", "KJV"]);
    // The Bible page makes the slides of the passage's whole chapter; Psalm 117 has two verses.
    copy.ok(&["bible", "Psalm 117:1", "--show"]);
    let (reading, first) = copy.live().expect("the reading on screen");
    assert_eq!(first, 1, "{reading}");
    copy.ok(&["next"]);
    copy.assert_live(&reading, 2);
    let status = copy.status();
    assert_eq!(status["live"]["slides"], 2, "{status}");
    assert!(status["next_slide"].is_null(), "at the reading's last verse: {status}");
    // What `status` says Next will do is what the line under the window's preview says, and
    // what Next then does: nothing more of the reading, then the song lined up.
    let said = copy.ok(&["status"]).text;
    assert!(!said.contains("Next:"), "{said}");
    copy.ok(&["view", "service"]);
    copy.ok(&["playlist", "go", "Alpha"]);
    copy.assert_live(&reading, 2);
    let said = copy.ok(&["status"]).text;
    assert!(said.contains("\nNext: Alpha, slide 1\n"), "{said}");
    copy.ok(&["next"]);
    copy.assert_live("Alpha", 1);
    let said = copy.ok(&["status"]).text;
    assert!(said.contains("\nNext: Verse 2\n"), "{said}");
    copy.quit().assert_clean(&run);
}

#[test]
fn audio_is_added_played_moved_through_and_stopped() {
    let Some(run) = Run::new("audio_is_added_played_moved_through_and_stopped") else { return };
    let tone = run.file("Tone.wav");
    write_wav(&tone, 6);
    let copy = run.start(&[]);
    let added = copy.ok(&["audio", "add", &tone.to_string_lossy()]);
    assert!(added.text.contains("Tone"), "{}", added.text);
    assert_eq!(copy.ok(&["audio"]).data, serde_json::json!(["Tone"]));
    if play_or_skip(&copy, "tone", "audio_is_added_played_moved_through_and_stopped: playing, seeking and stopping") {
        let status = copy.wait_for("the track playing", Duration::from_secs(10), |s| {
            s["audio"]["track"] == "Tone" && s["audio"]["seconds"].as_u64().is_some_and(|at| at >= 1)
        });
        assert_eq!(status["audio"]["length"], 6, "{status}");
        let sought = copy.ok(&["audio", "seek", "3"]);
        assert_eq!(sought.text, "Tone: at 0:03 of 0:06.");
        let at = copy.status()["audio"]["seconds"].as_u64().unwrap_or_default();
        assert!((3..=4).contains(&at), "at {at} s after a seek to 3 s");
        copy.refused(&["audio", "seek", "9"], "past its end");
        copy.ok(&["audio", "pause"]);
        let paused = copy.status()["audio"].clone();
        assert_eq!(paused["paused"], true, "{paused}");
        std::thread::sleep(Duration::from_millis(1200));
        assert_eq!(copy.status()["audio"]["seconds"], paused["seconds"], "the place is held while paused");
        copy.ok(&["audio", "pause"]);
        assert_eq!(copy.status()["audio"]["paused"], false);
        copy.ok(&["audio", "stop"]);
        let stopped = copy.status()["audio"].clone();
        assert!(stopped["track"].is_null(), "{stopped}");
    }
    copy.ok(&["audio", "volume", "40"]);
    copy.refused(&["audio", "volume", "150"], "goes from 0 to 100");
    assert_eq!(copy.status()["audio"]["volume"], 40);

    copy.quit().assert_clean(&run);
    let saved = std::fs::read_to_string(run.data.join("audio.json")).unwrap_or_default();
    assert!(saved.contains("Tone.wav"), "the audio playlist was saved: {saved}");
}

/// A track slow to open holds up neither the window nor other commands. `audio play` still waits
/// to say whether the track plays, as it always has (done once it is heard, refused with why for
/// one that can't be played), but on its own: `status` is answered meanwhile, and the window's
/// thread is never busy for long. (It waited on the window's thread, up to five seconds, with
/// every command and every drawing of the window waiting behind it.)
#[test]
fn a_track_slow_to_open_holds_up_neither_the_window_nor_other_commands() {
    let name = "a_track_slow_to_open_holds_up_neither_the_window_nor_other_commands";
    let Some(run) = Run::new(name) else { return };
    let tone = run.file("Tone.wav");
    write_wav(&tone, 30);
    let broken = run.file("Broken.wav");
    std::fs::write(&broken, b"RIFF, but not a sound at all").expect("the broken file");
    // Testing aid: SOFTPRESENTER_AUDIO_OPEN_SLOW makes every track this slow to open.
    const SLOW: Duration = Duration::from_millis(3000);
    // And the timing switch, for the log's word on each held reply.
    let copy = run.start(&[("SOFTPRESENTER_AUDIO_OPEN_SLOW", "3000"), ("SOFTPRESENTER_TRACE_CLI", "1")]);
    copy.ok(&["audio", "add", &tone.to_string_lossy(), &broken.to_string_lossy()]);
    // How long `sp` takes on this computer with nothing to wait for, and what counts as held up:
    // far longer than that, and well short of the track's opening.
    let usual = copy.ok(&["status"]).took;
    let held_up = (usual * 10).clamp(Duration::from_millis(1500), SLOW / 2);
    // Plays a track with `sp` on a thread of its own, asking `status` meanwhile: the reply, how
    // many times `status` was answered while it waited, and the slowest of those. And whether any
    // said the sound output was waited for (as it is for a few milliseconds where the output
    // starts at once), and how long after the play one first said that it no longer was.
    let (output_waited, output_ran) = (std::cell::Cell::new(false), std::cell::Cell::new(None));
    let play = |track: &str| {
        std::thread::scope(|scope| {
            let playing = scope.spawn(|| copy.sp(&["audio", "play", track]));
            let (mut asked, mut longest) = (0, Duration::ZERO);
            let began = Instant::now();
            while !playing.is_finished() {
                let status = copy.ok(&["status"]);
                asked += 1;
                longest = longest.max(status.took);
                if status.data["audio"]["waiting_for_sound_output"] == true {
                    output_waited.set(true);
                } else if output_waited.get() && output_ran.get().is_none() {
                    output_ran.set(Some(began.elapsed()));
                }
            }
            (playing.join().expect("audio play"), asked, longest)
        })
    };
    let (mut played, mut asked, mut longest) = play("tone");
    if !played.ok && played.text.contains("sound output") {
        say_skipped(name, &format!("this computer has no sound output ({})", played.text));
        copy.quit().assert_clean(&run);
        return;
    }
    // Where the computer's sound output itself is slow to start (GitHub's Macs, now and then),
    // the first play says that, in these words, once it has waited for it half a second
    // (`audio::REPLY_WAITING_AFTER`). That is taken only where the output was waited for, and
    // is no word on the track: it is played again once the output runs, and all below holds.
    let output_slow =
        played.ok && played.text == "Tone is waiting for the sound output to start. It plays once the output starts.";
    if output_slow {
        say(&format!("{name}: the sound output was slow to start; audio play said so in {:?}", played.took));
        // Every status answered in that half second agrees; a slow computer answers few, or none.
        assert!(
            output_waited.get() || asked < 4,
            "said, but none of {asked} statuses says the sound output was waited for{}",
            run.context()
        );
        assert!(
            output_ran.get().is_none_or(|ran| ran >= Duration::from_millis(500)),
            "said, but the sound output ran already after {:?}{}",
            output_ran.get(),
            run.context()
        );
        assert!(played.took >= Duration::from_millis(500), "said after only {:?}{}", played.took, run.context());
        assert!(longest < held_up, "a status waited {longest:?} while the output started{}", run.context());
        let began = Instant::now();
        while copy.status()["audio"]["waiting_for_sound_output"] == true {
            if began.elapsed() > Duration::from_secs(30) {
                say_skipped(name, "this computer's sound output didn't start within 30 s");
                copy.quit().assert_clean(&run);
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        // It plays, as it was said to: heard for a second, not only named (a track is as soon as
        // it is asked for).
        copy.wait_for("the track plays once the output runs", Duration::from_secs(20), |status| {
            status["audio"]["track"] == "Tone" && status["audio"]["seconds"].as_u64() >= Some(1)
        });
        (played, asked, longest) = play("tone");
    }
    say(&format!(
        "{name}: audio play answered in {:?}; status answered {asked} times meanwhile, the slowest in {longest:?}",
        played.took
    ));
    assert!(played.ok, "audio play tone was refused: {}{}", played.text, run.context());
    assert_eq!(played.text, "Playing Tone.");
    assert!(
        played.took >= SLOW - Duration::from_millis(100),
        "audio play answered after {:?}, before the track could have opened ({SLOW:?}){}",
        played.took,
        run.context()
    );
    assert!(
        played.took < Duration::from_millis(4500),
        "audio play answered after {:?}: at the five seconds' end, not once the track was heard{}",
        played.took,
        run.context()
    );
    assert!(asked >= 2, "status was answered {asked} times while the track opened{}", run.context());
    assert!(
        longest < held_up,
        "a status waited {longest:?} while the track opened (usually {usual:?}){}",
        run.context()
    );
    assert_eq!(copy.status()["audio"]["track"], "Tone");

    // One that can't be played: refused with why, once that is known; what plays goes on.
    let (refused, asked, longest) = play("broken");
    assert!(!refused.ok, "audio play broken was done: {}{}", refused.text, run.context());
    assert!(refused.text.contains("Broken"), "refused saying {:?}", refused.text);
    assert!(
        refused.took >= SLOW - Duration::from_millis(100),
        "audio play broken answered after {:?}, before the track could have opened{}",
        refused.took,
        run.context()
    );
    assert!(asked >= 2, "status was answered {asked} times while the broken track opened{}", run.context());
    assert!(longest < held_up, "a status waited {longest:?} while the broken track opened{}", run.context());
    let status = copy.status();
    assert_eq!(status["audio"]["track"], "Tone", "what played goes on: {}{}", status["audio"], run.context());
    copy.ok(&["audio", "stop"]);
    copy.quit().assert_clean(&run);
    // From the first track asked for on, the window's thread was never busy for long with a
    // command (as it was, "inside: a command from sp, …", for as long as the track took to open).
    let log = run.log();
    let after = log.find("[audio] play ").map_or("", |at| &log[at..]);
    assert!(!after.is_empty(), "the log says a track was asked for{}", run.context());
    let long: Vec<&str> = stalls(after)
        .into_iter()
        .filter(|(seconds, line)| *seconds >= 1.0 && line.contains("inside: a command"))
        .map(|(_, line)| line)
        .collect();
    assert!(long.is_empty(), "the window's thread was held up while a track opened: {long:?}");
    // With the timing switch set (`cli_timing`), the log says of each `audio play` when it was
    // read and when its held reply was written, the hold apart from the main thread's own work.
    let timed: Vec<&str> =
        log.lines().filter(|line| line.contains(r#"[control] timing of ["audio", "play", "#)).collect();
    // One more where the output was slow: its reply waited for the output, not for the track.
    let output_slow = usize::from(output_slow);
    assert_eq!(timed.len(), 2 + output_slow, "the log times every play: {timed:?}{}", run.context());
    for line in &timed[output_slow..] {
        assert!(line.contains("its reply, held to hear whether the track plays, was handed back"), "{line}");
        let whole = ms_before(line, "from the request read to the reply written").unwrap_or_default();
        assert!(whole >= (SLOW - Duration::from_millis(100)).as_secs_f64() * 1000.0, "{line}");
        let work: f64 = line
            .split_once("carried it out in ")
            .and_then(|(_, after)| after.split(' ').next()?.parse().ok())
            .unwrap_or(f64::INFINITY);
        assert!(work < 1000.0, "the main thread was busy with the play itself: {line}");
    }
}

#[test]
fn a_big_import_on_a_slow_disk_keeps_answering_and_quitting_keeps_every_song() {
    const SONGS: usize = 300;
    /// Each file the library's writer writes takes this much longer (SOFTPRESENTER_SLOW_WRITES),
    /// so writing them all takes 12 s at the least.
    const SLOW_MS: u64 = 40;
    let Some(run) = Run::new("a_big_import_on_a_slow_disk_keeps_answering_and_quitting_keeps_every_song") else {
        return;
    };
    let folder = run.file("Import Test");
    std::fs::create_dir_all(&folder).expect("the folder of songs");
    for n in 1..=SONGS {
        let words = song_text(&[
            ("Verse 1", &format!("The first verse of test song {n}")),
            ("Verse 2", &format!("The second verse of test song {n}")),
        ]);
        std::fs::write(folder.join(format!("Test Song {n:03}.txt")), words).expect("a song");
    }
    let copy = run.start(&[("SOFTPRESENTER_SLOW_WRITES", &SLOW_MS.to_string())]);
    // What is timed here is the import's files, so the copy first finishes drawing its first
    // pictures. On a computer that draws in software (GitHub's Windows machines, on WARP) those
    // take seconds after it first answers: the window's first drawings took 8.7, 1.4 and 2.9 s
    // there, each beside the screens' thread's first paints of the operator's preview, and sp
    // waited behind them; an import sent at once took one of those waits and the status after
    // it the next. On a Mac it answers at once from the start.
    let settled = Instant::now();
    let mut prompt = 0;
    while prompt < 3 {
        let took = copy.ok(&["status"]).took;
        prompt = if took < Duration::from_millis(500) { prompt + 1 } else { 0 };
        assert!(settled.elapsed() < START_WITHIN, "the copy never answered promptly{}", run.context());
    }
    say(&format!("the copy answered promptly after another {:.1} s", settled.elapsed().as_secs_f64()));
    let imported = copy.ok(&["song", "import", &folder.to_string_lossy()]);
    assert_eq!(imported.data["imported"].as_array().map(Vec::len), Some(SONGS), "{}", imported.text);
    // The import doesn't wait for its files: they are written one by one, behind it.
    let whole_save = Duration::from_millis(SLOW_MS * SONGS as u64);
    assert!(imported.took < whole_save / 2, "the import took {:?}: it waited for its files", imported.took);
    say(&format!("importing {SONGS} songs took {:.2} s to answer", imported.took.as_secs_f64()));
    // While they are written, the copy answers at once.
    let mut slowest = Duration::ZERO;
    for _ in 0..10 {
        let status = copy.ok(&["status"]);
        slowest = slowest.max(status.took);
        assert_eq!(status.data["selected_song"].as_str().map(|s| s.starts_with("Test Song")), Some(true));
        std::thread::sleep(Duration::from_millis(100));
    }
    let (written, _) = song_files(&run.data);
    say(&format!("slowest status while saving: {} ms; {written} of {SONGS} songs written", slowest.as_millis()));
    // Far less than waiting for the files still to be written (some 250, 40 ms each) and far more
    // than a status takes at rest (some 75 ms on GitHub's Windows machine).
    assert!(slowest < Duration::from_secs(2), "status took {slowest:?} while the songs were saved{}", run.context());
    // Quit part way through: it waits until every song is written.
    assert!(
        written < SONGS,
        "all {SONGS} songs were written before quitting, so quitting part way wasn't tried (SLOW_MS too small?)"
    );
    let quitted = copy.quit_within(Duration::from_secs(300));
    quitted.assert_clean(&run);
    assert!(
        quitted.log.contains("files to be written before quitting"),
        "the log says the quit waited for the files: {}",
        run.context()
    );
    let (written, half) = song_files(&run.data);
    assert_eq!(written, SONGS, "every song was written before the copy went{}", run.context());
    assert!(half.is_empty(), "half-written files left: {half:?}");
    let libraries = std::fs::read_to_string(run.data.join("libraries.json")).unwrap_or_default();
    assert!(libraries.contains("Import Test"), "the folder's library was saved: {libraries}");
    // Started again, every song is there, in its library.
    let copy = run.start(&[]);
    let songs = copy.ok(&["songs"]).data;
    assert_eq!(songs.as_array().map(Vec::len), Some(SONGS + 1), "the songs and the sample");
    let libraries = copy.ok(&["libraries"]).data;
    let library = libraries.as_array().into_iter().flatten().find(|l| l["name"] == "Import Test");
    assert_eq!(library, Some(&serde_json::json!({"name": "Import Test", "songs": SONGS, "missing": 0})), "{libraries}");
    copy.ok(&["go", "Test Song 300", "2"]);
    assert_eq!(copy.status()["live"]["words"], "The second verse of test song 300");
    copy.quit().assert_clean(&run);
}

#[test]
fn songs_found_on_the_computer_are_listed_and_only_their_new_songs_come_in() {
    let Some(run) = Run::new("songs_found_on_the_computer_are_listed_and_only_their_new_songs_come_in") else {
        return;
    };
    // The copy's home folder for the search (SOFTPRESENTER_FIND_SONGS_HOME): a songbook in
    // Documents, a copy of it in Downloads beside a damaged one, a folder of songs on the
    // Desktop, and a songbook in a hidden folder; and a folder of the test's own, added.
    let songbook: &[u8] = include_bytes!("../../sp-model/tests/songbooks/songbook.sps");
    let home = run.file("home");
    let put = |path: &str, bytes: &[u8]| {
        let path = home.join(path);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("the folder");
        std::fs::write(path, bytes).expect("the file");
    };
    put("Documents/Old laptop/Zkouška.sps", songbook);
    put("Downloads/Zkouška.sps", songbook);
    put("Downloads/Broken.sps", &songbook[..5 * 1024]);
    put("Documents/.hidden/Secret.sps", songbook);
    for title in ["Morning Light", "River Song", "Evening Hymn"] {
        let words = song_text(&[("Verse 1", &format!("A line written for {title}"))]);
        put(&format!("Desktop/Hymns/{title}.txt"), words.as_bytes());
    }
    let added = run.file("Added");
    std::fs::create_dir_all(&added).expect("the folder added");
    std::fs::write(
        added.join("One.cho"),
        "{title: Lantern}\n{start_of_verse}\nA lantern in the window\n{end_of_verse}\n",
    )
    .expect("a ChordPro song");
    let copy = run.start(&[("SOFTPRESENTER_FIND_SONGS_HOME", &home.to_string_lossy())]);
    let songs_now = || copy.ok(&["songs"]).data.as_array().map_or(0, Vec::len);
    // One of the hymns is in the library already, imported by hand.
    copy.ok(&["song", "import", &home.join("Desktop/Hymns/River Song.txt").to_string_lossy()]);
    let before = songs_now();
    // The dry run: every source, numbered, with what is new; nothing comes in.
    let found = copy.ok(&["songs", "find", "--in", &added.to_string_lossy()]);
    let rows = found.data["sources"].as_array().cloned().unwrap_or_default();
    let row = |rows: &[Value], name: &str, place: &str| -> Value {
        rows.iter()
            .find(|row| row["name"] == name && row["where"] == place)
            .cloned()
            .unwrap_or_else(|| panic!("{name} in {place}: {}", found.text))
    };
    assert_eq!(rows.len(), 5, "{}", found.text);
    let first = row(&rows, "Zpěvník pro zkoušku", "Documents \u{203a} Old laptop");
    assert_eq!(
        (first["kind"].as_str(), first["songs"].as_u64(), first["new"].as_u64()),
        (Some("library"), Some(7), Some(7))
    );
    assert_eq!(first["softprojector"], true);
    let shown = "Library \u{b7} from SoftProjector \u{b7} Documents \u{203a} Old laptop \u{b7} 7 songs";
    assert!(found.text.contains(shown), "{}", found.text);
    let copied = row(&rows, "Zpěvník pro zkoušku", "Downloads");
    assert_eq!(copied["new"].as_u64(), Some(7));
    let broken = row(&rows, "Broken.sps", "Downloads");
    assert!(broken["why"].as_str().is_some_and(|why| why.contains("cut short or damaged")), "{broken}");
    let hymns = row(&rows, "Hymns", "Desktop");
    let counts = |row: &Value| (row["songs"].as_u64(), row["new"].as_u64(), row["here"].as_u64());
    assert_eq!(hymns["kind"].as_str(), Some("song files"));
    assert_eq!(counts(&hymns), (Some(3), Some(2), Some(1)), "River Song is here already");
    let lantern = row(&rows, "Added", "Added");
    assert_eq!(lantern["new"].as_u64(), Some(1));
    assert!(!found.text.contains("Secret"), "the hidden folder is passed over: {}", found.text);
    assert!(found.text.contains("be read: the file is cut short or damaged"), "{}", found.text);
    assert_eq!(songs_now(), before, "nothing came in");
    // A source that can't be read can't be brought in.
    let number = |row: &Value| row["number"].as_u64().expect("a number").to_string();
    copy.refused(&["songs", "find", "--import", &number(&broken)], "couldn't be read");
    // Bringing in the songbook and its copy together brings its seven songs once, into a
    // library of its name; the copy's are the songs just brought, never "already in your
    // library".
    let brought = copy.ok(&["songs", "find", "--import", &number(&first), &number(&copied)]);
    assert_eq!(
        brought.text, "7 songs came in: Zpěvník pro zkoušku (7). 7 found in more than one place came in once.",
        "{}",
        brought.text
    );
    assert_eq!(songs_now(), before + 7);
    let libraries = copy.ok(&["libraries"]).data;
    let library = libraries.as_array().into_iter().flatten().find(|l| l["name"] == "Zpěvník pro zkoušku");
    assert_eq!(library.and_then(|l| l["songs"].as_u64()), Some(7), "{libraries}");
    // Found again, the copy has nothing new, and can't be brought in.
    let again = copy.ok(&["songs", "find"]);
    let rows = again.data["sources"].as_array().cloned().unwrap_or_default();
    let copied = row(&rows, "Zpěvník pro zkoušku", "Downloads");
    assert_eq!((copied["new"].as_u64(), copied["here"].as_u64()), (Some(0), Some(7)), "{}", again.text);
    copy.refused(&["songs", "find", "--import", &number(&copied)], "already in your library");
    // The hymns, by name, bring their two new ones only, into a library of their own; the one
    // here already stays where it was.
    let brought = copy.ok(&["songs", "find", "--import", "Hymns"]);
    assert_eq!(brought.text, "2 songs came in: Hymns (2). 1 already in your library was left out.", "{}", brought.text);
    assert_eq!(songs_now(), before + 9);
    let libraries = copy.ok(&["libraries"]).data;
    let library = libraries.as_array().into_iter().flatten().find(|l| l["name"] == "Hymns");
    assert_eq!(library.and_then(|l| l["songs"].as_u64()), Some(2), "{libraries}");
    // With the window in Russian, `sp` and the log still say in English why the damaged one
    // couldn't be read (the window's own words are checked in find_songs' tests).
    copy.ok(&["settings", "set", "language=ru"]);
    let russian = copy.ok(&["songs", "find"]);
    let rows = russian.data["sources"].as_array().cloned().unwrap_or_default();
    let broken = row(&rows, "Broken.sps", "Downloads");
    let why = "the file is cut short or damaged (a row is longer than the file)";
    assert_eq!(broken["why"].as_str(), Some(why), "{}", russian.text);
    assert!(russian.text.contains(&format!("be read: {why}")), "{}", russian.text);
    // The log names neither the file nor its folder, which the search only came across.
    let log = run.log();
    let said: Vec<&str> = log.lines().filter(|line| line.contains("[find] a .sps file it found")).collect();
    assert!(said.len() >= 2, "a line each time it was found: {log}");
    for line in said {
        assert!(line.ends_with(&format!("couldn't be read (5 KB, SQLite): {why}")), "{line}");
    }
    assert!(!log.lines().any(|line| line.contains("[find]") && line.contains("Broken")), "{log}");
    copy.quit().assert_clean(&run);
}

// ---------------------------------------------------------------------------------------------
// Remote Control, over HTTPS on 127.0.0.1 (a quiet copy listens there only)

mod remote {
    use std::sync::Arc;
    use std::time::Duration;

    use futures_util::{SinkExt, StreamExt};
    use serde_json::Value;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;
    use tokio_rustls::client::TlsStream;
    use tokio_rustls::rustls;
    use tokio_tungstenite::WebSocketStream;
    use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

    pub const COOKIE: &str = "__Host-sp_device";

    /// A page's WebSocket to the copy.
    pub type Socket = WebSocketStream<TlsStream<TcpStream>>;

    /// A page's connection to the copy, trusting only the certificate the copy made.
    pub struct Page {
        pub port: u16,
        tls: Arc<rustls::ClientConfig>,
        pub runtime: tokio::runtime::Runtime,
    }

    /// An HTTP answer.
    pub struct Answer {
        pub status: u16,
        pub headers: Vec<(String, String)>,
        pub body: String,
    }

    impl Answer {
        pub fn header(&self, name: &str) -> Option<&str> {
            self.headers.iter().find(|(have, _)| have == name).map(|(_, value)| value.as_str())
        }
    }

    impl Page {
        pub fn new(port: u16, certificate: Vec<u8>) -> Page {
            let mut roots = rustls::RootCertStore::empty();
            roots.add(rustls::pki_types::CertificateDer::from(certificate)).expect("the copy's certificate");
            let mut config =
                rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
                    .with_safe_default_protocol_versions()
                    .expect("TLS versions")
                    .with_root_certificates(roots)
                    .with_no_client_auth();
            config.alpn_protocols = vec![b"http/1.1".to_vec()];
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
            Page { port, tls: Arc::new(config), runtime }
        }

        pub fn host(&self) -> String {
            format!("127.0.0.1:{}", self.port)
        }

        pub fn origin(&self) -> String {
            format!("https://{}", self.host())
        }

        async fn connect(&self) -> std::io::Result<TlsStream<TcpStream>> {
            let tcp = TcpStream::connect(("127.0.0.1", self.port)).await?;
            // The certificate names localhost (and the computer's name), never an address.
            let name = rustls::pki_types::ServerName::try_from("localhost").map_err(std::io::Error::other)?.to_owned();
            tokio_rustls::TlsConnector::from(self.tls.clone()).connect(name, tcp).await
        }

        /// One HTTP request, on a connection of its own, answered to its end.
        pub fn http(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &str) -> Answer {
            self.runtime.block_on(async {
                let mut stream = self.connect().await.expect("a TLS connection to the copy");
                let mut request = format!(
                    "{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: {}\r\n",
                    self.host(),
                    body.len()
                );
                for (name, value) in headers {
                    request.push_str(&format!("{name}: {value}\r\n"));
                }
                request.push_str("\r\n");
                request.push_str(body);
                stream.write_all(request.as_bytes()).await.expect("sent");
                stream.flush().await.expect("sent");
                let mut bytes = Vec::new();
                let _ = tokio::time::timeout(Duration::from_secs(20), stream.read_to_end(&mut bytes)).await;
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
                let mut lines = head.lines();
                let status = lines.next().and_then(|l| l.split_whitespace().nth(1)).and_then(|s| s.parse().ok());
                let headers = lines
                    .filter_map(|line| line.split_once(':'))
                    .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
                    .collect();
                Answer { status: status.unwrap_or(0), headers, body: body.to_owned() }
            })
        }

        /// The page's WebSocket, with its device's cookie.
        pub fn socket(&self, token: &str) -> WebSocketStream<TlsStream<TcpStream>> {
            self.runtime.block_on(async {
                let stream = self.connect().await.expect("a TLS connection to the copy");
                let mut request = format!("wss://{}/api/ws", self.host()).into_client_request().expect("request");
                request.headers_mut().insert("Origin", self.origin().parse().expect("header"));
                request.headers_mut().insert("Cookie", format!("{COOKIE}={token}").parse().expect("header"));
                tokio_tungstenite::client_async(request, stream).await.expect("the WebSocket").0
            })
        }

        pub fn send(&self, socket: &mut WebSocketStream<TlsStream<TcpStream>>, message: Value) {
            self.runtime.block_on(socket.send(Message::text(message.to_string()))).expect("sent");
        }

        /// The next JSON message the server sends (pictures passed over), or how it closed.
        pub fn receive(&self, socket: &mut WebSocketStream<TlsStream<TcpStream>>) -> Result<Value, Option<u16>> {
            self.runtime.block_on(async {
                loop {
                    let next = tokio::time::timeout(Duration::from_secs(20), socket.next()).await;
                    match next {
                        Ok(Some(Ok(Message::Text(text)))) => {
                            return Ok(serde_json::from_str(&text).expect("JSON from the server"));
                        }
                        Ok(Some(Ok(Message::Close(frame)))) => return Err(frame.map(|f| u16::from(f.code))),
                        Ok(Some(Ok(_))) => {}
                        Ok(Some(Err(_)) | None) => return Err(None),
                        Err(_) => panic!("the server sent nothing for 20 s"),
                    }
                }
            })
        }

        /// Reads and drops what has come already, as a browser does by itself all the time: that
        /// answers the server's pings, and a page that answers none for 45 s is let go.
        pub fn hear(&self, socket: &mut Socket) {
            self.come(socket);
        }

        /// The same, with the JSON messages that had come.
        pub fn come(&self, socket: &mut Socket) -> Vec<Value> {
            self.runtime.block_on(async {
                let mut all = Vec::new();
                while let Ok(Some(Ok(next))) = tokio::time::timeout(Duration::from_millis(5), socket.next()).await {
                    if let Message::Text(text) = next {
                        all.push(serde_json::from_str(&text).expect("JSON from the server"));
                    }
                }
                all
            })
        }

        /// Hears all that has happened, asking twice as `AimingPage::catch_up` does; `id` is the last
        /// one used.
        pub fn catch_up(&self, socket: &mut Socket, id: &mut u64) {
            for _ in 0..2 {
                *id += 1;
                self.command(socket, *id, &["status"]);
            }
            self.receive_all(socket);
        }

        /// Every JSON message until none has come for a while, so that the server has had this
        /// page's answers to its pings too.
        pub fn receive_all(&self, socket: &mut Socket) -> Vec<Value> {
            self.runtime.block_on(async {
                let mut all = Vec::new();
                while let Ok(next) = tokio::time::timeout(Duration::from_millis(400), socket.next()).await {
                    if let Message::Text(text) = next.expect("open").expect("a message") {
                        all.push(serde_json::from_str(&text).expect("JSON from the server"));
                    }
                }
                all
            })
        }

        /// The next picture of the live preview the server sends (a JPEG), if one comes in
        /// time.
        pub fn receive_preview(
            &self,
            socket: &mut WebSocketStream<TlsStream<TcpStream>>,
            within: Duration,
        ) -> Option<Vec<u8>> {
            self.runtime.block_on(async {
                let until = tokio::time::Instant::now() + within;
                loop {
                    match tokio::time::timeout_at(until, socket.next()).await {
                        Ok(Some(Ok(Message::Binary(bytes)))) if bytes.first() == Some(&1) => {
                            return Some(bytes[1..].to_vec());
                        }
                        Ok(Some(Ok(Message::Close(_)) | Err(_)) | None) | Err(_) => return None,
                        Ok(Some(Ok(_))) => {}
                    }
                }
            })
        }

        /// The next message of this type (beats and changes in between passed over).
        pub fn receive_type(&self, socket: &mut WebSocketStream<TlsStream<TcpStream>>, kind: &str) -> Value {
            for _ in 0..200 {
                let message = self.receive(socket).unwrap_or_else(|code| panic!("closed ({code:?}) before a {kind}"));
                if message["type"] == kind {
                    return message;
                }
            }
            panic!("no {kind} came");
        }

        /// Sends a command with this id and gives its reply (`ok`, `text`, `data`), the beats and
        /// changes that come before it passed over.
        pub fn command(&self, socket: &mut Socket, id: u64, args: &[&str]) -> Value {
            self.command_with_ask(socket, id, args, &Value::Null)
        }

        pub fn command_with_ask(&self, socket: &mut Socket, id: u64, args: &[&str], ask: &Value) -> Value {
            let mut message = serde_json::json!({"type": "command", "id": id, "args": args});
            if !ask.is_null() {
                message["ask"] = ask.clone();
            }
            self.send(socket, message);
            for _ in 0..500 {
                let message = self.receive(socket).unwrap_or_else(|code| panic!("closed ({code:?}) before {args:?}"));
                if message["type"] == "reply" && message["id"] == id {
                    return message["reply"].clone();
                }
            }
            panic!("no reply to {args:?}");
        }

        /// A program paired with `code` (one `sp remote pair` opened), as a Companion module
        /// pairs: its token.
        pub fn pair(&self, code: &str, name: &str) -> String {
            let body = serde_json::json!({"code": code, "name": name}).to_string();
            let paired = self.http("POST", "/api/pair", &[("Content-Type", "application/json")], &body);
            assert_eq!(paired.status, 200, "{}", paired.body);
            let answer: Value = serde_json::from_str(&paired.body).expect("JSON");
            answer["token"].as_str().expect("a token").to_owned()
        }
    }
}

fn page_for_confirmation_test(copy: &Copy<'_>) -> (remote::Page, remote::Socket, String, String) {
    const PASSWORD: &str = "a password for this test";
    let run = copy.run;
    let password = run.sp_with_input(&["remote", "password"], Some(PASSWORD));
    assert!(password.ok, "{}", password.text);
    let port = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("port").port();
    copy.ok(&["remote", "port", &port.to_string()]);
    copy.ok(&["remote", "on"]);
    let certificate = std::fs::read(run.data.join("remote").join("cert.der")).expect("the certificate it made");
    let page = remote::Page::new(port, certificate);
    let signed = page.http(
        "POST",
        "/api/login",
        &[
            ("Origin", &page.origin()),
            ("Content-Type", "application/json"),
            ("User-Agent", "Mozilla/5.0 (iPad) Safari/604.1"),
        ],
        &serde_json::json!({"password": PASSWORD}).to_string(),
    );
    assert_eq!(signed.status, 200, "{}", signed.body);
    let cookie = signed.header("set-cookie").expect("a cookie");
    let token = cookie
        .strip_prefix(&format!("{}=", remote::COOKIE))
        .and_then(|rest| rest.split(';').next())
        .expect("the device's token");
    let mut socket = page.socket(token);
    page.send(&mut socket, serde_json::json!({"type": "hello"}));
    let snapshot = page.receive_type(&mut socket, "snapshot");
    let name = snapshot["you"]["device"].as_str().expect("the device's name").to_owned();
    (page, socket, name, token.to_owned())
}

/// Aims each command by the served page's rule (its `remoteOpen`), written again here: at the item
/// on screen, as the change after its last command said. It never loads `page/app.js`, so it pins the
/// app's side only: what the app does with such commands, and what it sends back. What the page
/// itself does is checked by `remote-page/sample/remotetest.js`.
struct AimingPage<'p> {
    page: &'p remote::Page,
    socket: remote::Socket,
    /// The parts it was sent, the newest of each.
    parts: serde_json::Value,
    id: u64,
}

impl AimingPage<'_> {
    fn new<'p>(page: &'p remote::Page, token: &str) -> AimingPage<'p> {
        let mut socket = page.socket(token);
        page.send(&mut socket, serde_json::json!({"type": "hello"}));
        let snapshot = page.receive_type(&mut socket, "snapshot");
        AimingPage { page, socket, parts: snapshot["parts"].clone(), id: 0 }
    }

    /// The id of item `number` (from 1) of the playlist in front.
    fn uid(&self, number: u64) -> String {
        let items = self.parts["playlist"]["items"].as_array().expect("the playlist's items");
        let item = items.iter().find(|item| item["item"] == number).expect("the item");
        item["uid"].as_str().expect("the item's id").to_owned()
    }

    /// The number of the item on screen.
    fn on_screen(&self) -> u64 {
        self.parts["live"]["live_item"].as_u64().expect("an item on screen")
    }

    /// What is on screen, as "Alpha 1".
    fn shown(&self) -> String {
        let live = &self.parts["live"]["live"];
        format!("{} {}", live["song"].as_str().unwrap_or("-"), live["slide"])
    }

    /// Sends a command and reads on until what it did has come: its reply, and the change of what is
    /// on screen (there is none when the reply says an end was reached).
    fn send(&mut self, args: &[&str]) -> serde_json::Value {
        self.id += 1;
        self.page.send(&mut self.socket, serde_json::json!({"type": "command", "id": self.id, "args": args}));
        let (before, mut reply) = (self.shown(), None);
        for _ in 0..500 {
            let message = self.page.receive(&mut self.socket).unwrap_or_else(|code| panic!("closed: {code:?}"));
            if message["type"] == "reply" && message["id"] == self.id {
                assert_eq!(message["reply"]["ok"], true, "{args:?}: {message}");
                reply = Some(message["reply"].clone());
            } else if message["type"] == "change" {
                for (part, value) in message["parts"].as_object().into_iter().flatten() {
                    self.parts[part] = value.clone();
                }
            }
            if let Some(reply) = reply.take_if(|reply| reply["data"]["at_end"] == true || self.shown() != before) {
                return reply;
            }
        }
        panic!("nothing came of {args:?}");
    }
}

/// A Next, a Clear and a Next pressed on a phone whose Wi-Fi was silent, delivered together ten
/// seconds later, leave the screens as they are; a Next pressed now moves them.
#[test]
fn presses_a_phone_delivers_late_leave_the_screens_as_they_are() {
    let Some(run) = Run::new("presses_a_phone_delivers_late_leave_the_screens_as_they_are") else { return };
    let copy = run.start(&[]);
    copy.ok(&["song", "new", "Alpha", "--words", "Alpha one\n\nAlpha two\n\nAlpha three"]);
    copy.ok(&["go", "Alpha", "1"]);
    let (page, mut phone, _, _) = page_for_confirmation_test(&copy);
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("a clock").as_millis();
    let before = copy.status()["live"].clone();
    for (id, word) in [(1, "next"), (2, "clear"), (3, "next")] {
        let sent = u64::try_from(now()).expect("ms") - 10_000;
        page.send(&mut phone, serde_json::json!({"type": "command", "id": id, "args": [word], "sent": sent}));
    }
    for id in 1..=3 {
        let reply = page.receive_type(&mut phone, "reply");
        assert_eq!((&reply["id"], &reply["reply"]["data"]["late"]), (&id.into(), &true.into()), "{reply}");
    }
    assert_eq!(copy.status()["live"], before, "nothing moved{}", run.context());
    let sent = u64::try_from(now()).expect("ms");
    page.send(&mut phone, serde_json::json!({"type": "command", "id": 4, "args": ["next"], "sent": sent}));
    let reply = page.receive_type(&mut phone, "reply");
    assert_eq!(reply["reply"]["ok"], true, "{reply}");
    assert_eq!(copy.status()["live"]["slide"], 2, "{}", run.context());
}

/// Continuous carries a page's Next through a whole playlist, and Previous back through it. The page
/// used to stay aimed at the first song, so at the end of the second one Next began the first again.
#[test]
fn next_aimed_as_the_page_aims_it_goes_through_the_playlist_and_never_back() {
    let Some(run) = Run::new("next_aimed_as_the_page_aims_it_goes_through_the_playlist_and_never_back") else {
        return;
    };
    let copy = run.start(&[]);
    copy.ok(&["playlist", "new", "Evening"]);
    for title in ["Alpha", "Beta", "Gamma"] {
        copy.ok(&["song", "new", title, "--words", &format!("{title} one\n\n{title} two")]);
        copy.ok(&["playlist", "add", title, "to", "Evening"]);
    }
    copy.ok(&["playlist", "open", "Evening"]);
    copy.ok(&["continuous", "on"]);
    let (page, _socket, _, token) = page_for_confirmation_test(&copy);
    let mut phone = AimingPage::new(&page, &token);

    // Alpha's first slide is tapped, and Next pressed to the end of the playlist and past it.
    phone.send(&["go", "--aim", &phone.uid(1), "1"]);
    let mut seen = vec![phone.shown()];
    for _ in 0..6 {
        let reply = phone.send(&["next", "--aim", &phone.uid(phone.on_screen())]);
        assert_eq!(reply["data"]["at_end"] == true, seen.len() == 6, "{seen:?}: {reply}");
        if reply["data"]["at_end"] != true {
            seen.push(phone.shown());
        }
    }
    assert_eq!(seen, ["Alpha 1", "Alpha 2", "Beta 1", "Beta 2", "Gamma 1", "Gamma 2"]);
    let live = copy.status()["live"].clone();
    assert_eq!((&live["song"], &live["slide"]), (&"Gamma".into(), &2.into()), "the end stays on screen");
    for back in ["Gamma 1", "Beta 2", "Beta 1", "Alpha 2", "Alpha 1"] {
        phone.send(&["previous", "--aim", &phone.uid(phone.on_screen())]);
        assert_eq!(phone.shown(), back);
    }

    // The computer moves the show: the page hears of it and its next Next goes on from there.
    copy.ok(&["playlist", "go", "2", "1"]);
    while phone.shown() != "Beta 1" {
        let change = page.receive_type(&mut phone.socket, "change");
        for (part, value) in change["parts"].as_object().into_iter().flatten() {
            phone.parts[part] = value.clone();
        }
    }
    phone.send(&["next", "--aim", &phone.uid(phone.on_screen())]);
    assert_eq!(phone.shown(), "Beta 2");

    // An item opened on the page is lined up: Next starts it, and goes on in it from then on.
    phone.send(&["next", "--aim", &phone.uid(1)]);
    assert_eq!(phone.shown(), "Alpha 1");
    phone.send(&["next", "--aim", &phone.uid(phone.on_screen())]);
    assert_eq!(phone.shown(), "Alpha 2");

    // A page that connects now is told which item is on screen, so it can open that one.
    copy.ok(&["playlist", "go", "3", "1"]);
    let late = AimingPage::new(&page, &token);
    assert_eq!((late.on_screen(), late.shown()), (3, "Gamma 1".to_owned()));
}

impl AimingPage<'_> {
    /// Sends a command and gives its reply, without waiting for what is on screen to change.
    fn ask(&mut self, args: &[&str]) -> Value {
        self.id += 1;
        self.page.send(&mut self.socket, serde_json::json!({"type": "command", "id": self.id, "args": args}));
        loop {
            let message = self.page.receive(&mut self.socket).unwrap_or_else(|code| panic!("closed: {code:?}"));
            for (part, value) in message["parts"].as_object().into_iter().flatten() {
                self.parts[part] = value.clone();
            }
            if message["type"] == "reply" && message["id"] == self.id {
                assert_eq!(message["reply"]["ok"], true, "{args:?}: {message}");
                return message["reply"].clone();
            }
        }
    }

    /// Takes in what has come already, as a browser does by itself all the time (`Page::come`).
    fn take_in(&mut self) {
        for message in self.page.come(&mut self.socket) {
            if message["type"] == "change" {
                for (part, value) in message["parts"].as_object().into_iter().flatten() {
                    self.parts[part] = value.clone();
                }
            }
        }
    }

    /// Reads on until the page's parts satisfy `ready`, what has come already first: a page whose
    /// parts did so all along would else read nothing, and be let go.
    fn until(&mut self, what: &str, ready: impl Fn(&Value) -> bool) {
        self.take_in();
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(20) {
            if ready(&self.parts) {
                return;
            }
            let message = self.page.receive(&mut self.socket).unwrap_or_else(|code| panic!("closed: {code:?}"));
            if message["type"] == "change" {
                for (part, value) in message["parts"].as_object().into_iter().flatten() {
                    self.parts[part] = value.clone();
                }
            }
        }
        panic!("{what} never came: {}", self.parts["live"]);
    }

    /// Presses Next as the page does (aimed at the item on screen, bare with none), and checks that
    /// it does what the `live` part's `next` said it would. Gives what it said.
    fn next_as_said(&mut self) -> Value {
        let before = self.parts["live"].clone();
        let said = before["next"].clone();
        let mut args = vec!["next".to_owned()];
        if let Some(item) = before["live_item"].as_u64() {
            args.extend(["--aim".to_owned(), self.uid(item)]);
        }
        self.id += 1;
        let id = self.id;
        self.page.send(&mut self.socket, serde_json::json!({"type": "command", "id": id, "args": args}));
        let mut reply = Value::Null;
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(20) {
            let live = &self.parts["live"];
            let done = match said["kind"].as_str() {
                Some("slide") => {
                    let words = live["live"]["words"].as_str().unwrap_or_default();
                    // A slide sung twice running looks the same: then only `next` differs.
                    *live != before
                        && live["live"]["song"] == said["title"]
                        && words.split(" / ").next().map(str::trim) == said["words"].as_str()
                }
                Some("build") => {
                    live["live"] == before["live"]
                        && live["build"].as_u64() == before["build"].as_u64().map(|at| at + 1)
                }
                Some("end") => live["live"] == before["live"] && reply["data"]["at_end"] == true,
                _ => panic!("Next said nothing of what it would do: {before}"),
            };
            if done && !reply.is_null() {
                assert_eq!(reply["data"]["at_end"] == true, said["kind"] == "end", "{said}: {reply}");
                return said;
            }
            let message = self.page.receive(&mut self.socket).unwrap_or_else(|code| panic!("closed: {code:?}"));
            if message["type"] == "reply" && message["id"] == id {
                assert_eq!(message["reply"]["ok"], true, "{args:?}: {message}");
                reply = message["reply"].clone();
            } else if message["type"] == "change" {
                for (part, value) in message["parts"].as_object().into_iter().flatten() {
                    self.parts[part] = value.clone();
                }
            }
        }
        panic!("Next said {said}, and did otherwise: {}", self.parts["live"]);
    }
}

/// A whole playlist gone through on a page: before each press the `live` part's `next` says what
/// Next then does, over a missing picture, a click build, a chorus sung twice running, a Bible
/// passage and a slide switched off, to the end; and it is sent again when Continuous, the
/// playlist, an arrangement or a slide's switch changes what Next will do.
#[test]
fn a_page_is_told_what_next_will_do_and_next_does_it() {
    let Some(run) = Run::new("a_page_is_told_what_next_will_do_and_next_does_it") else { return };
    let copy = run.start(&[]);
    let words = "Verse 1\nLight on the river\nAnd on the hill\n\nChorus\nSing it home\n\nVerse 2\nEvening is come\n";
    copy.ok(&["song", "new", "Alpha", "--words", words]);
    let mut built = sp_model::parse_song_text(
        "Harbour Lights",
        "[Verse 1]\nBring the boats home\n\n[Chorus]\nSteady ground beneath us\n",
    );
    let click = sp_model::Build { on_click: true, ..sp_model::Build::of(sp_model::BuildEffect::Dissolve) };
    built.groups[0].slides[0].objects[0].build_in = Some(click);
    let file = run.file("Harbour Lights.sppres");
    std::fs::write(&file, sp_model::to_json(&built)).expect("the song");
    copy.ok(&["song", "import", &file.to_string_lossy()]);
    copy.ok(&["song", "arrangement", "Harbour Lights", "set", "Twice", "Verse 1", "Chorus", "Chorus"]);
    copy.ok(&["song", "new", "Beta", "--words", "Beta one\n\nBeta two\n\nBeta three"]);
    copy.ok(&["slide", "disable", "Beta", "1"]);
    let gone = run.file("Gone.png");
    write_png(&gone, [200, 40, 30]);
    copy.ok(&["media", "add", &gone.to_string_lossy()]);
    copy.ok(&["bible", "rows", "KJV"]);
    copy.ok(&["playlist", "new", "Evening"]);
    copy.ok(&["playlist", "add", "Alpha", "to", "Evening"]);
    copy.ok(&["playlist", "open", "Evening"]);
    copy.ok(&["playlist", "media", "Gone.png"]);
    copy.ok(&["playlist", "add", "Harbour Lights", "to", "Evening"]);
    copy.ok(&["playlist", "passage", "John 3:16-17", "in", "Evening"]);
    copy.ok(&["playlist", "add", "Beta", "to", "Evening"]);
    copy.quit().assert_clean(&run);
    std::fs::remove_file(&gone).expect("the picture goes");
    let copy = run.start(&[]);
    wait_until(&run, "the picture found missing", Duration::from_secs(15), || {
        copy.ok(&["notices"]).data.to_string().contains("1 picture or video in the media bin")
    });
    copy.ok(&["playlist", "open", "Evening"]);
    copy.ok(&["continuous", "on"]);
    // Has the Bible read, as the page does when it is opened.
    copy.ok(&["bible", "text", "John 3:16"]);
    let (page, _socket, _, token) = page_for_confirmation_test(&copy);
    let mut phone = AimingPage::new(&page, &token);
    phone.send(&["go", "--aim", &phone.uid(1), "1"]);

    let mut said: Vec<String> = Vec::new();
    while said.last().is_none_or(|last| !last.starts_with("end")) {
        assert!(said.len() < 20, "Next never came to the end: {said:?}");
        let next = phone.next_as_said();
        said.push(match next["kind"].as_str() {
            Some("slide") if next["title"] == "Alpha" || next["title"] == "Harbour Lights" => format!(
                "{}, {}: {}",
                next["title"].as_str().unwrap_or("-"),
                next["group"].as_str().unwrap_or("-"),
                next["words"].as_str().unwrap_or("-")
            ),
            Some("slide") => next["words"].as_str().unwrap_or("-").chars().take(12).collect(),
            Some("end") => format!("end of the {}", next["of"].as_str().unwrap_or("-")),
            _ => next["kind"].as_str().unwrap_or("-").to_owned(),
        });
    }
    assert_eq!(
        said,
        [
            "Alpha, Chorus: Sing it home",
            "Alpha, Verse 2: Evening is come",
            "Alpha, Chorus: Sing it home",
            "Harbour Lights, Verse 1: Bring the boats home",
            "build",
            "Harbour Lights, Chorus: Steady ground beneath us",
            "Harbour Lights, Chorus: Steady ground beneath us",
            "For God so l",
            "For God sent",
            "Beta two",
            "Beta three",
            "end of the service",
        ]
    );

    // Sent again when something it depends on changes, with the same slide on screen.
    copy.ok(&["playlist", "go", "3", "1"]);
    phone.until("Harbour Lights' build", |parts| {
        parts["live"]["live"]["song"] == "Harbour Lights" && parts["live"]["next"]["kind"] == "build"
    });
    let next_is = |words: &'static str| move |parts: &Value| parts["live"]["next"]["words"] == words;
    copy.ok(&["song", "arrangement", "Alpha", "use", "none"]);
    copy.ok(&["go", "--aim", "1", "2"]);
    phone.until("the verse after the chorus", next_is("Evening is come"));
    copy.ok(&["slide", "disable", "Alpha", "3"]);
    phone.until("the next song, the verse switched off", next_is("Bring the boats home"));
    copy.ok(&["continuous", "off"]);
    let item = serde_json::json!({"kind": "end", "of": "item"});
    phone.until("the end of the song", |parts| parts["live"]["next"] == item);
    assert_eq!(phone.next_as_said(), item);
    copy.ok(&["continuous", "on"]);
    phone.until("the next song again", next_is("Bring the boats home"));
    copy.ok(&["playlist", "remove", "3", "from", "Evening"]);
    phone.until("the passage after it", |parts| {
        parts["live"]["next"]["words"].as_str().is_some_and(|words| words.starts_with("For God so loved"))
    });
    copy.quit().assert_clean(&run);
}

/// With a song from outside the playlist on screen, and none of its items opened, `next` says what
/// the page's bare Next does.
#[test]
fn a_page_is_told_what_next_will_do_with_a_song_from_outside_the_playlist() {
    let name = "a_page_is_told_what_next_will_do_with_a_song_from_outside_the_playlist";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[]);
    copy.ok(&["song", "new", "Loose", "--words", "Loose one\n\nLoose two"]);
    let mut looped = sp_model::parse_song_text("Notices", "First notice\n\nLast notice\n");
    looped.loops = true;
    let file = run.file("Notices.sppres");
    std::fs::write(&file, sp_model::to_json(&looped)).expect("the song");
    copy.ok(&["song", "import", &file.to_string_lossy()]);
    let (page, _socket, _, token) = page_for_confirmation_test(&copy);
    let mut phone = AimingPage::new(&page, &token);
    copy.ok(&["go", "Loose", "1"]);
    phone.until("Loose on screen", |parts| parts["live"]["live"]["song"] == "Loose");
    assert_eq!(phone.parts["live"]["live_item"], Value::Null);
    assert_eq!(phone.next_as_said()["words"], "Loose two");
    assert_eq!(phone.next_as_said(), serde_json::json!({"kind": "end", "of": "item"}));
    copy.ok(&["go", "Notices", "2"]);
    phone.until("Notices on screen", |parts| parts["live"]["live"]["song"] == "Notices");
    assert_eq!(phone.next_as_said()["words"], "First notice", "a loop goes round");
    copy.quit().assert_clean(&run);
}

/// With an item open at the computer, `next` says what a bare Next does with a song or a passage a
/// command put up that is none of the playlist's: in the middle of it, at its end, and once it is
/// cleared. And with a song of the playlist put up and cleared, it says the song's next slide until
/// the item open is clicked again, which changes nothing else: then that item's first.
#[test]
fn a_page_is_told_what_next_will_do_with_an_item_open_and_something_else_put_up() {
    let name = "a_page_is_told_what_next_will_do_with_an_item_open_and_something_else_put_up";
    let Some(run) = Run::new(name) else { return };
    let click = run.file("Open this item");
    let copy = run.start(&[("SOFTPRESENTER_OPEN_ITEM_WHEN", &click.to_string_lossy())]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["song", "new", "Loose", "--words", "Loose one\n\nLoose two"]);
    let (page, _socket, _, token) = page_for_confirmation_test(&copy);
    let mut phone = AimingPage::new(&page, &token);
    let cleared = |phone: &mut AimingPage<'_>| {
        copy.ok(&["clear", "slide"]);
        phone.until("the slide cleared", |parts| parts["live"]["live"].is_null());
    };
    for (put_up, title) in [(&["go", "Loose", "1"][..], "Loose"), (&["bible", "Psalm 117", "--show"], "Psalms 117:1-2")]
    {
        for at_end in [true, false] {
            copy.ok(&["playlist", "go", "Alpha"]);
            phone.send(put_up);
            copy.assert_live(title, 1);
            assert_eq!(phone.parts["live"]["live_item"], Value::Null, "{title} is no item of the playlist");
            assert_eq!(phone.next_as_said()["title"], title, "in the middle of {title}");
            copy.assert_live(title, 2);
            if !at_end {
                cleared(&mut phone);
            }
            assert_eq!(phone.next_as_said()["words"], "Alpha one", "{title}, at its end: {at_end}");
            copy.assert_live("Alpha", 1);
        }
    }
    for clicked in [false, true] {
        copy.ok(&["playlist", "go", "Alpha"]);
        phone.send(&["go", "Beta", "1"]);
        copy.assert_live("Beta", 1);
        cleared(&mut phone);
        assert_eq!(phone.parts["live"]["next"]["words"], "Beta two", "{}", phone.parts["live"]);
        if clicked {
            std::fs::write(&click, "0").expect("the click");
            wait_until(&run, "Alpha to be clicked", Duration::from_secs(10), || {
                copy.sp(&["status"]).ok && !click.exists()
            });
            phone.until("Alpha to be next", |parts| parts["live"]["next"]["words"] == "Alpha one");
        }
        let then = if clicked { ("Alpha", 1) } else { ("Beta", 2) };
        phone.next_as_said();
        copy.assert_live(then.0, then.1);
    }
    copy.quit().assert_clean(&run);
}

/// With a passage a phone put on screen, `next` says the next verse, though the playlist has the
/// same passage and another item is open; at its end the item open; and, when the item open is that
/// same passage, the item after it.
#[test]
fn a_page_is_told_what_next_will_do_in_a_passage_a_command_put_up() {
    let Some(run) = Run::new("a_page_is_told_what_next_will_do_in_a_passage_a_command_put_up") else { return };
    let copy = run.start(&[]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["playlist", "passage", "Psalm 117", "at", "2", "in", "Sunday"]);
    copy.ok(&["continuous", "on"]);
    let (page, _socket, _, token) = page_for_confirmation_test(&copy);
    let mut phone = AimingPage::new(&page, &token);
    phone.send(&["bible", "Psalm 117", "--show"]);
    copy.assert_live("Psalms 117:1-2", 1);
    assert_eq!(phone.parts["live"]["live_item"], Value::Null, "it is no item of the playlist");
    assert_eq!(phone.next_as_said()["title"], "Psalms 117:1-2");
    copy.assert_live("Psalms 117:1-2", 2);
    assert_eq!(phone.next_as_said()["words"], "Alpha one", "the item open, not the one after the playlist's copy");
    copy.assert_live("Alpha", 1);

    // Only a verse of the passage open: it is not that item. The window is on the Bible page, where
    // Next stays at the end of a reading: the page is told so, and the computer's Next does the same.
    copy.ok(&["playlist", "go", "2"]);
    phone.send(&["bible", "Psalm 117:2", "--show"]);
    copy.assert_live("Psalms 117:1-2", 2);
    phone.until("the verse, from no item", |parts| {
        parts["live"]["live"]["slide"] == 2 && parts["live"]["live_item"].is_null()
    });
    assert_eq!(phone.parts["live"]["next"], serde_json::json!({"kind": "end", "of": "item"}));
    // (Not `next_as_said`: the Bible page's Next steps the show, and its reply has no `at_end`.)
    let said = phone.page.command(&mut phone.socket, 900, &["next"]);
    assert_eq!(said["ok"], true, "{said}");
    copy.assert_live("Psalms 117:1-2", 2);
    copy.sp(&["next"]);
    copy.assert_live("Psalms 117:1-2", 2);
    assert_eq!(copy.status()["live"]["item"], Value::Null);

    phone.send(&["go", "--aim", &phone.uid(1), "1"]);
    copy.assert_live("Alpha", 1);
    copy.ok(&["playlist", "go", "2"]);
    phone.send(&["bible", "Psalm 117", "--show"]);
    phone.until("the passage taken as the item open", |parts| parts["live"]["live_item"] == 2);
    phone.next_as_said();
    copy.assert_live("Psalms 117:1-2", 2);
    let next = phone.next_as_said();
    assert!(next["title"].as_str().is_some_and(|title| title.starts_with("John 3:16")), "the item after it: {next}");
    assert_eq!(copy.status()["live"]["item"], 3);
    copy.quit().assert_clean(&run);
}

/// A phone puts up one verse of the passage open in the Service view: it is not that item, so at
/// its end Next starts the item, from its first verse. The page is told so, and its Next and the
/// computer's both do it. Off a Mac the window may be covered and never change its view
/// (`settled_window`): then this isn't checked, and is said.
#[test]
fn at_the_end_of_a_verse_of_the_passage_open_next_starts_the_passage_in_the_service_view() {
    let name = "at_the_end_of_a_verse_of_the_passage_open_next_starts_the_passage_in_the_service_view";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[("SOFTPRESENTER_STATUS_WINDOW", "1"), ("SOFTPRESENTER_HOME_ON_TOP", "1")]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["playlist", "passage", "Psalm 117", "at", "2", "in", "Sunday"]);
    let (page, _socket, _, token) = page_for_confirmation_test(&copy);
    let mut phone = AimingPage::new(&page, &token);
    for by_page in [true, false] {
        copy.ok(&["playlist", "go", "2"]);
        copy.ok(&["view", "service"]);
        let in_service = settled_window(&copy)["view"].as_str().is_some_and(|view| view.starts_with("(false, None"));
        if !in_service && !cfg!(target_os = "macos") {
            eprintln!("the window never went to the Service view: Next there is not checked");
            break;
        }
        assert!(in_service, "{}", copy.status()["window"]);
        assert_eq!(copy.status()["playlist"]["item"], 2, "the passage is still the item open");
        phone.send(&["bible", "Psalm 117:2", "--show"]);
        copy.assert_live("Psalms 117:1-2", 2);
        phone.until("the item open, next", |parts| {
            parts["live"]["live_item"].is_null() && parts["live"]["next"]["title"] == "Psalms 117:1-2"
        });
        if by_page {
            phone.next_as_said();
        } else {
            copy.ok(&["menu", "NextSlide"]);
        }
        copy.assert_live("Psalms 117:1-2", 1);
        assert_eq!(copy.status()["live"]["item"], 2, "by the page: {by_page}");
    }
    copy.quit().assert_clean(&run);
}

impl AimingPage<'_> {
    /// Reads everything sent to it, as a page does that has had the time.
    fn catch_up(&mut self) {
        // A slow computer takes longer over a press than any pause worth waiting for, so the page
        // asks something and has the answer: what was sent before it is done by then. Twice, as
        // its answer to a ping goes out with the second question.
        for _ in 0..2 {
            self.id += 1;
            let asked = self.id;
            self.page.send(&mut self.socket, serde_json::json!({"type": "command", "id": asked, "args": ["status"]}));
            loop {
                let message = self.page.receive(&mut self.socket).unwrap_or_else(|code| panic!("closed: {code:?}"));
                self.take(&message);
                if message["type"] == "reply" && message["id"] == asked {
                    break;
                }
            }
        }
        for message in self.page.receive_all(&mut self.socket) {
            self.take(&message);
        }
    }

    fn take(&mut self, message: &serde_json::Value) {
        if message["type"] == "reply" {
            assert_eq!(message["reply"]["ok"], true, "{message}");
        }
        for (part, value) in message["parts"].as_object().into_iter().flatten() {
            self.parts[part] = value.clone();
        }
    }

    /// Next or Previous aimed at an item, and nothing read after it.
    fn press(&mut self, key: &str, item: u64) {
        let args = [key, "--aim", &self.uid(item)];
        self.id += 1;
        self.page.send(&mut self.socket, serde_json::json!({"type": "command", "id": self.id, "args": args}));
    }
}

/// A page a moment behind (a slow connection, two presses at once, another phone's press, a
/// connection lost under it) still aims at the item the show has just left. Its press goes on from
/// what is on screen, never back into that item; an item really opened on it is started all the
/// same, also when it was on screen before.
#[test]
fn a_press_from_a_page_that_is_behind_never_throws_the_show_back() {
    let Some(run) = Run::new("a_press_from_a_page_that_is_behind_never_throws_the_show_back") else { return };
    let copy = run.start(&[]);
    copy.ok(&["bible", "rows", "KJV"]);
    copy.ok(&["playlist", "new", "Evening"]);
    for (title, words) in [
        ("Alpha", "Alpha one\n\nAlpha two"),
        ("Beta", "Beta one\n\nBeta two"),
        ("Solo", "Solo"),
        ("Gamma", "Gamma one\n\nGamma two"),
    ] {
        copy.ok(&["song", "new", title, "--words", words]);
        copy.ok(&["playlist", "add", title, "to", "Evening"]);
    }
    copy.ok(&["playlist", "open", "Evening"]);
    copy.ok(&["continuous", "on"]);
    let (page, _socket, _, token) = page_for_confirmation_test(&copy);
    let mut phone = AimingPage::new(&page, &token);
    let mut other = AimingPage::new(&page, &token);
    let mut wrong = Vec::new();
    let mut check = |what: &str, shown: String, wanted: &str| {
        say(&format!("{what}: {shown}"));
        if shown != wanted {
            wrong.push(format!("{what}: {shown}, not {wanted}"));
        }
    };
    macro_rules! start_at {
        ($item:expr, $slide:expr) => {
            copy.ok(&["playlist", "go", $item, $slide]);
            phone.catch_up();
            other.catch_up();
        };
    }

    start_at!("1", "2");
    phone.press("next", 1);
    phone.press("next", 1);
    phone.catch_up();
    check("Next twice across a song's end", phone.shown(), "Beta 2");

    start_at!("2", "2");
    for _ in 0..3 {
        phone.press("next", 2);
    }
    phone.catch_up();
    check("Next three times, over a song with one slide", phone.shown(), "Gamma 2");

    start_at!("2", "1");
    phone.press("previous", 2);
    phone.press("previous", 2);
    phone.catch_up();
    check("Previous twice across a song's start", phone.shown(), "Alpha 1");

    start_at!("1", "2");
    phone.press("next", 1);
    phone.catch_up();
    other.press("next", 1);
    phone.catch_up();
    check("two phones, the second not yet told", phone.shown(), "Beta 2");

    // The song opened on the page is started, and gone past before it has heard.
    start_at!("1", "1");
    for _ in 0..3 {
        phone.press("next", 3);
    }
    phone.catch_up();
    check("a song of one slide opened, Next three times", phone.shown(), "Gamma 2");

    // The connection goes under a press: the page connects again, and it is pressed again at once.
    start_at!("1", "2");
    let mut before = page.socket(&token);
    page.send(&mut before, serde_json::json!({"type": "hello"}));
    let had = page.receive_type(&mut before, "snapshot");
    page.receive_all(&mut before);
    let press = serde_json::json!({"type": "command", "id": 1, "args": ["next", "--aim", phone.uid(1)]});
    page.send(&mut before, press.clone());
    phone.catch_up();
    assert_eq!(phone.shown(), "Beta 1", "the press got through before the connection went");
    drop(before);
    let mut again = page.socket(&token);
    let resume = serde_json::json!({"epoch": had["epoch"], "version": had["version"]});
    page.send(&mut again, serde_json::json!({"type": "hello", "resume": resume}));
    page.send(&mut again, press);
    phone.catch_up();
    check("the same press again after the connection dropped", phone.shown(), "Beta 2");
    drop(again);

    // Really opened on the page, with the song after it on screen: started again.
    start_at!("1", "2");
    phone.press("next", 1);
    phone.catch_up();
    assert_eq!(phone.shown(), "Beta 1");
    phone.press("next", 1);
    phone.catch_up();
    check("the song before opened again, and Next", phone.shown(), "Alpha 1");

    // The same while another phone, unseen, takes the show on.
    start_at!("2", "2");
    other.press("next", 2);
    other.catch_up();
    phone.press("next", 1);
    phone.catch_up();
    check("the song before opened, the show gone on unseen", phone.shown(), "Alpha 1");

    // A phone that slept, or was out of reach, for longer than an answer usually takes.
    start_at!("1", "2");
    other.press("next", 1);
    std::thread::sleep(Duration::from_secs(12));
    phone.press("next", 1);
    phone.catch_up();
    check("Next after 12 s out of reach", phone.shown(), "Beta 2");

    // The show has gone into a reading of the playlist, unseen, and is at its only verse.
    copy.ok(&["playlist", "passage", "John 3:16", "in", "Evening"]);
    copy.ok(&["playlist", "add", "Alpha", "to", "Evening"]);
    start_at!("4", "2");
    other.press("next", 4);
    other.catch_up();
    assert_eq!(other.shown(), "John 3:16 1");
    phone.press("next", 4);
    phone.catch_up();
    check("Next at the end of a reading of the playlist", phone.shown(), "Alpha 1");

    // A verse from outside the playlist, put up by name, with another item open at the computer:
    // what the page does once it knows (a bare Next), it does before it knows as well. Within a
    // chapter, and at a chapter's last verse.
    for (verse, chapter, slide) in [("John 3:17", "John 3:1-36", 17), ("Psalm 117:2", "Psalms 117:1-2", 2)] {
        let mut after = Vec::new();
        for knows in [true, false] {
            start_at!("3", "1");
            phone.press("go", 1);
            phone.catch_up();
            other.catch_up();
            assert_eq!(phone.shown(), "Alpha 1");
            copy.ok(&["bible", verse, "--show"]);
            copy.assert_live(chapter, slide);
            if knows {
                phone.catch_up();
                phone.id += 1;
                page.send(&mut phone.socket, serde_json::json!({"type": "command", "id": phone.id, "args": ["next"]}));
            } else {
                phone.press("next", 1);
            }
            phone.catch_up();
            after.push(phone.shown());
        }
        let known = after[0].clone();
        assert_ne!(known, "Alpha 1", "{verse}: Next goes elsewhere than the aim");
        check(&format!("Next with {verse} on screen from outside the playlist"), after[1].clone(), &known);
    }

    // Taken on by another phone and cleared: where the show is stays said, for a page that was away.
    start_at!("1", "2");
    assert_eq!(phone.parts["live"]["last_item"], 1);
    other.press("next", 1);
    copy.ok(&["clear", "all"]);
    phone.catch_up();
    let live = &phone.parts["live"];
    assert_eq!((&live["live"], &live["live_item"], &live["last_item"]), (&Value::Null, &Value::Null, &Value::from(2)));
    phone.press("next", 2);
    phone.catch_up();
    check("Next after the show went on and was cleared, aimed at the item last on screen", phone.shown(), "Beta 2");

    // A program that never answers a ping (this one never reads): its aim stands, as in 1.0.0.
    start_at!("1", "2");
    let mut deaf = page.socket(&token);
    page.send(&mut deaf, serde_json::json!({"type": "hello"}));
    std::thread::sleep(Duration::from_millis(500));
    phone.press("next", 1);
    phone.catch_up();
    assert_eq!(phone.shown(), "Beta 1");
    let press = serde_json::json!({"type": "command", "id": 1, "args": ["next", "--aim", phone.uid(1)]});
    page.send(&mut deaf, press);
    phone.catch_up();
    check("a program that never answers a ping", phone.shown(), "Alpha 1");
    assert!(wrong.is_empty(), "{wrong:#?}");
    copy.quit().assert_clean(&run);
}

#[test]
fn a_page_is_asked_before_deleting_a_song_and_nothing_changes() {
    let Some(run) = Run::new("a_page_is_asked_before_deleting_a_song_and_nothing_changes") else { return };
    let copy = run.start(&[LOOK_OFF]);
    let added = copy.ok(&["song", "new", "Old Hymn", "--words", "The old hymn"]);
    let id = added.data["id"].as_str().expect("the song's id");
    let file = run.data.join("Songs").join(format!("{id}.sppres"));
    wait_until(&run, "the song's file", Duration::from_secs(10), || file.is_file());
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "Old Hymn", "to", "Sunday"]);
    let (page, mut socket, name, _) = page_for_confirmation_test(&copy);
    let asked = page.command(&mut socket, 1, &["song", "delete", "Old Hymn"]);
    assert_eq!(asked["ok"], false, "{asked}");
    assert_eq!(asked["text"], asked["data"]["ask"]["question"], "{asked}");
    assert_eq!(asked["data"]["ask"]["yes"], "Delete", "{asked}");
    assert!(
        asked["text"].as_str().is_some_and(|text| text.starts_with("Delete “Old Hymn”?") && text.contains("Trash")),
        "{asked}"
    );
    let playlists = "It comes out of the playlist “Sunday” too.";
    assert!(asked["text"].as_str().is_some_and(|text| text.contains(playlists)), "{asked}");
    assert!(copy.ok(&["songs"]).text.contains("Old Hymn") && file.is_file(), "the song is still in the library");
    let declined = page.command(&mut socket, 5, &["song", "delete", "Old Hymn", "--yes"]);
    assert_eq!(declined["ok"], false, "{declined}");
    assert_ne!(declined["data"]["ask"]["token"], asked["data"]["ask"]["token"]);
    assert!(copy.ok(&["songs"]).text.contains("Old Hymn") && file.is_file(), "the song is still in the library");
    let done =
        page.command_with_ask(&mut socket, 2, &["song", "delete", "Old Hymn", "--yes"], &asked["data"]["ask"]["token"]);
    assert_eq!(done["ok"], true, "{done}");
    assert!(!copy.ok(&["songs"]).text.contains("Old Hymn"), "the song left the library");

    let added = copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    let id = added.data["id"].as_str().expect("the song's id");
    let river = run.data.join("Songs").join(format!("{id}.sppres"));
    wait_until(&run, "the song's file", Duration::from_secs(10), || river.is_file());
    copy.ok(&["go", "River", "1"]);
    let original = std::fs::read_to_string(&river).expect("River's file");
    std::fs::write(&river, original.replace("\"River\"", "\"River from the page\"")).expect("changed outside");
    let asked = page.command(&mut socket, 3, &["song", "reload", "River", "--now"]);
    assert_eq!(asked["ok"], false, "{asked}");
    assert_eq!(asked["text"], asked["data"]["ask"]["question"], "{asked}");
    assert_eq!(asked["data"]["ask"]["yes"], "Reload", "{asked}");
    assert!(!copy.ok(&["songs"]).text.contains("River from the page"), "the file has yet to be read");
    let done = page.command_with_ask(
        &mut socket,
        4,
        &["song", "reload", "River", "--now", "--yes"],
        &asked["data"]["ask"]["token"],
    );
    assert_eq!(done["ok"], true, "{done}");
    assert!(copy.ok(&["songs"]).text.contains("River from the page"), "the page reloaded the file");
    std::fs::write(&river, original.replace("\"River\"", "\"River from the CLI\"")).expect("changed outside again");
    copy.ok(&["song", "reload", "River from the page", "--now"]);
    assert!(copy.ok(&["songs"]).text.contains("River from the CLI"), "sp reloaded the file");

    let stopped = copy.quit();
    stopped.assert_clean(&run);
    assert!(!file.exists(), "the song's file went to the Trash");
    assert!(!stopped.log.contains("Could not move the presentation to the Trash"), "{}", stopped.log);
    assert!(
        stopped.log.lines().any(|line| line.contains(&format!("[remote] {name} ("))
            && line.contains(r#"["song", "delete", "Old Hymn", "--yes"] -> done"#)),
        "{}",
        stopped.log
    );
}

/// What a job started at the computer said may name the computer's folders: a page is told only that
/// it is done.
#[test]
fn a_page_is_told_no_folders_of_a_job_started_at_the_computer() {
    let Some(run) = Run::new("a_page_is_told_no_folders_of_a_job_started_at_the_computer") else { return };
    let home = run.file("Home");
    let folder = run.file("Private folder");
    for made in [&home, &folder] {
        std::fs::create_dir_all(made).expect("the folder");
    }
    std::fs::write(folder.join("River.txt"), "The river flows").expect("a song file");
    let copy = run.start(&[LOOK_OFF, ("SOFTPRESENTER_FIND_SONGS_HOME", &home.to_string_lossy())]);
    let found = copy.ok(&["songs", "find", "--in", &folder.to_string_lossy()]);
    let job = found.data["job"].as_u64().unwrap_or(1).to_string();
    let here = copy.ok(&["job", &job]);
    assert!(here.data.to_string().contains("Private folder"), "the computer is told: {} {}", here.text, here.data);
    let (page, mut socket, _, _) = page_for_confirmation_test(&copy);
    let told = page.command(&mut socket, 1, &["job", &job]);
    assert_eq!((&told["ok"], &told["data"]["done"]), (&Value::Bool(true), &Value::Bool(true)), "{told}");
    assert_eq!(told["text"], format!("Job {job} is done."), "{told}");
    assert!(!told.to_string().contains("Private folder") && told["data"]["sources"].is_null(), "{told}");
    copy.quit().assert_clean(&run);
}

#[test]
fn page_ask_binds_device_and_song() {
    let Some(run) = Run::new("page_ask_binds_device_and_song") else { return };
    let copy = run.start(&[]);
    copy.ok(&["song", "new", "First Hymn", "--words", "The first hymn"]);
    copy.ok(&["song", "new", "Second Hymn", "--words", "The second hymn"]);
    let (page, mut a, _, _) = page_for_confirmation_test(&copy);
    let pairing = copy.ok(&["remote", "pair", "--editing"]);
    let device = page.pair(pairing.data["code"].as_str().expect("pairing code"), "Other device");
    let mut b = page.socket(&device);
    page.send(&mut b, serde_json::json!({"type": "hello"}));
    page.receive_type(&mut b, "snapshot");

    let command = ["song", "delete", "First Hymn", "--yes"];
    let asked = page.command(&mut a, 1, &command);
    let token = &asked["data"]["ask"]["token"];
    let wrong_device = page.command_with_ask(&mut b, 2, &command, token);
    assert_eq!(wrong_device["ok"], false, "{wrong_device}");
    assert!(wrong_device["data"]["ask"]["token"].is_string(), "{wrong_device}");
    let spent = page.command_with_ask(&mut a, 3, &command, token);
    assert_eq!(spent["ok"], false, "{spent}");
    let token = &spent["data"]["ask"]["token"];
    assert!(token.is_string(), "{spent}");

    copy.ok(&["song", "rename", "First Hymn", "to", "Moved Hymn"]);
    copy.ok(&["song", "rename", "Second Hymn", "to", "First Hymn"]);
    let replaced = page.command_with_ask(&mut a, 4, &command, token);
    assert_eq!(replaced["ok"], false, "{replaced}");
    assert_eq!(replaced["data"]["ask"]["question"], asked["data"]["ask"]["question"]);
    assert!(replaced["data"]["ask"]["token"].is_string(), "{replaced}");
    assert_ne!(replaced["data"]["ask"]["token"], *token);
    let songs = copy.ok(&["songs"]).text;
    assert!(songs.contains("Moved Hymn") && songs.contains("First Hymn"), "{songs}");
    copy.quit().assert_clean(&run);
}

#[test]
fn page_history_keeps_computer_steps() {
    let Some(run) = Run::new("page_history_keeps_computer_steps") else { return };
    let picture = run.file("Backdrop.png");
    write_png(&picture, [40, 160, 60]);
    let song = run.file("Imported Hymn.txt");
    std::fs::write(&song, "[Verse 1]\nThe imported hymn").expect("the song to import");
    let copy = run.start(&[("SOFTPRESENTER_IMPORT_FILES", song.to_str().unwrap())]);
    let (page, mut socket, _, device) = page_for_confirmation_test(&copy);

    let next = |direction: &str| {
        // A new page's first hello publishes on the app thread before taking its snapshot.
        let mut snapshot_socket = page.socket(&device);
        page.send(&mut snapshot_socket, serde_json::json!({"type": "hello"}));
        let snapshot = page.receive_type(&mut snapshot_socket, "snapshot");
        let step = snapshot["parts"]["undo"][direction].clone();
        assert_eq!(step["can"], true, "{step}");
        assert_eq!(step["at_computer"], true, "{step}");
        step
    };
    let refused = |socket: &mut remote::Socket, id, direction: &str, reason: &str| {
        let before = next(direction);
        let reply = page.command(socket, id, &[direction]);
        assert_eq!(reply["ok"], false, "{reply}");
        assert!(reply["text"].as_str().is_some_and(|text| text.contains(reason)), "{reply}");
        assert_eq!(next(direction), before);
    };

    copy.ok(&["backdrop", "set", picture.to_str().unwrap()]);
    refused(&mut socket, 1, "undo", "Changing the backdrop is done at the computer");
    assert!(!copy.status()["backdrop"].is_null());
    copy.ok(&["undo"]);
    assert!(copy.status()["backdrop"].is_null());

    let added = copy.ok(&["media", "samples"]).data["added"].clone();
    let first = added.as_array().unwrap()[0].as_str().unwrap();
    copy.ok(&["undo"]);
    refused(&mut socket, 2, "redo", "The sample backgrounds are added at the computer");
    assert!(!copy.ok(&["media"]).text.contains(first));
    copy.ok(&["redo"]);
    assert!(copy.ok(&["media"]).text.contains(first));

    // Undo in All Songs removes the imported copy from disk. Undo in a named
    // library only removes the song from that library's list.
    copy.ok(&["library", "open", "all"]);
    copy.ok(&["menu", "Import"]);
    copy.wait_for("the imported hymn", Duration::from_secs(15), |status| status["selected_song"] == "Imported Hymn");
    let imported = copy.ok(&["song", "info", "Imported Hymn"]);
    let id = imported.data["id"].as_str().expect("the imported song's id");
    let saved = run.data.join("Songs").join(format!("{id}.sppres"));
    wait_until(&run, "the imported song file", Duration::from_secs(10), || saved.is_file());
    refused(&mut socket, 3, "undo", "Importing songs is done at the computer");
    assert!(copy.ok(&["songs"]).text.contains("Imported Hymn"));
    assert!(saved.is_file(), "the refused Undo leaves the imported file in place");
    copy.ok(&["undo"]);
    assert!(!copy.ok(&["songs"]).text.contains("Imported Hymn"));
    wait_until(&run, "the imported song file removed", Duration::from_secs(10), || !saved.exists());
    copy.quit().assert_clean(&run);
}

#[test]
fn the_question_is_in_the_apps_language() {
    let Some(run) = Run::new("the_question_is_in_the_apps_language") else { return };
    let copy = run.start(&[("SOFTPRESENTER_LANGUAGE", "ru")]);
    copy.ok(&["song", "new", "Quiet River", "--words", "The river flows"]);
    let (page, mut socket, _, _) = page_for_confirmation_test(&copy);
    let asked = page.command(&mut socket, 1, &["song", "delete", "Quiet River"]);
    let question = "Удалить «Quiet River»? Презентация, созданная в SoftPresenter, попадёт в Корзину. Презентация, открытая из другого места, останется там, где лежит на вашем Mac. Это нельзя отменить.";
    let token = &asked["data"]["ask"]["token"];
    assert!(token.as_str().is_some_and(|token| token.len() >= 22), "{asked}");
    assert_eq!(
        asked,
        serde_json::json!({"ok": false, "text": question, "data": {"ask": {"question": question, "yes": "Удалить", "token": token}}})
    );
    copy.quit().assert_clean(&run);
}

/// Thirty large pictures at once, dropped on the window or added by a command, go in the bin in
/// one go, in their order, without the window's thread reading any of them; a file among them
/// that can't be read is said and isn't in the bin.
#[test]
fn thirty_large_pictures_at_once_leave_the_window_free_and_keep_their_order() {
    let Some(run) = Run::new("thirty_large_pictures_at_once_leave_the_window_free_and_keep_their_order") else {
        return;
    };
    let large = run.file("Large.png");
    image::RgbImage::from_pixel(4000, 3000, image::Rgb([30, 90, 200])).save(&large).expect("a large picture");
    // How long the adding held the window's thread: from the first file's line in the log to the
    // last one's, as they are all added in one pass.
    let pass = |log: &str| {
        let times: Vec<f64> = (log.lines().filter(|line| line.contains("[media] added ")))
            .map(|line| {
                let time = line.split(' ').nth(1).expect("the line's time");
                time.split(':').fold(0.0, |all, part| all * 60.0 + part.parse::<f64>().expect("a time"))
            })
            .collect();
        assert!(times.len() >= 30, "each is logged as it is added{}", run.context());
        (times[times.len() - 1] - times[0]).rem_euclid(86_400.0)
    };
    for way in ["Dropped", "Added"] {
        let names: Vec<String> = (1..=30).map(|n| format!("{way} {n:02}.png")).collect();
        let mut files: Vec<PathBuf> = names.iter().map(|name| run.file(name)).collect();
        for file in &files {
            std::fs::copy(&large, file).expect("a copy of it");
        }
        let broken = run.file(&format!("{way} Broken.png"));
        std::fs::write(&broken, "not a picture").expect("the broken one");
        files.insert(15, broken);
        let from = if way == "Dropped" { 0 } else { run.log().len() };
        let copy = if way == "Dropped" {
            let paths = std::env::join_paths(&files).expect("the paths");
            run.start(&[("SOFTPRESENTER_DROP", paths.to_str().unwrap()), ("SOFTPRESENTER_DROP_AT", "none")])
        } else {
            run.start(&[])
        };
        if way == "Added" {
            let mut words = vec!["media".to_owned(), "add".to_owned()];
            words.extend(files.iter().map(|file| file.to_string_lossy().into_owned()));
            let reply = copy.ok(&words.iter().map(String::as_str).collect::<Vec<_>>());
            assert_eq!(reply.data["problems"].as_array().map(Vec::len), Some(1), "{}", reply.text);
        }
        let told = format!("[notice] {way} Broken.png: could not be opened");
        wait_until(&run, "the broken file is said and gone", Duration::from_secs(30), || {
            run.log()[from..].contains(&told) && !copy.ok(&["media"]).text.contains("Broken")
        });
        let bin: Vec<String> = serde_json::from_value(copy.ok(&["media"]).data).expect("the bin's names");
        let bin: Vec<String> = bin.into_iter().filter(|name| name.starts_with(way)).collect();
        assert_eq!(bin, names, "in the order they were given");
        let quitted = copy.quit();
        quitted.assert_clean(&run);
        let took = pass(&run.log()[from..]);
        assert!(took < 0.1, "{way}: adding them held the window {took:.3} s{}", run.context());
        println!("{way}: the files added in {:.0} ms of the window's thread", took * 1000.0);
    }
}

/// A PNG's start and one byte of its pixels, saying it is 40000 by 30000: a tiny file that would
/// unpack to a gigabyte.
fn huge_png() -> Vec<u8> {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR\0\0\x9c\x40\0\0\x75\x30\x08\0\0\0\0".to_vec();
    png.extend(b"\xe9\x7d\xbf\xdc\0\0\0\x01IDAT\x78");
    png
}

/// A picture added is read away from the window, and `media add` still says whether it could be:
/// one that couldn't is said with why, and is in neither the bin nor a playlist.
#[test]
fn pictures_added_are_read_away_from_the_window_and_refused_with_a_reason() {
    let Some(run) = Run::new("pictures_added_are_read_away_from_the_window_and_refused_with_a_reason") else { return };
    let (good, huge, cut) = (run.file("Good.png"), run.file("Huge.png"), run.file("Cut.jpg"));
    write_png(&good, [30, 90, 200]);
    std::fs::write(&huge, huge_png()).expect("the huge picture's start");
    std::fs::write(&cut, b"\xff\xd8\xff\xe0 not much of a photo").expect("a damaged photo");
    let copy = run.start(&[]);
    let paths = [&good, &huge, &cut].map(|file| file.to_string_lossy().into_owned());
    let refused = copy.refused(&["media", "add", &paths[1]], "Huge.png: too large to open (40000 × 30000 pixels)");
    assert!(!refused.ok);
    let added = copy.ok(&["media", "add", &paths[0], &paths[1], &paths[2]]);
    assert_eq!(added.data["added"], serde_json::json!(["Good.png"]), "{}", added.text);
    let problems = added.data["problems"].as_array().expect("the problems");
    assert_eq!(problems.len(), 2, "{}", added.text);
    assert_eq!(copy.ok(&["media"]).data, serde_json::json!(["Good.png"]));
    // Shown at once: its picture is there when the reply comes.
    copy.ok(&["media", "show", "Good.png"]);
    let log = std::fs::read_to_string(run.data.join("SoftPresenter.log")).expect("the log");
    assert!(log.contains("Good.png (its picture is read on a reader)"), "{log}");
    assert!(log.contains("Cut.jpg: could not be opened"), "{log}");
    assert!(!log.contains("much of a photo"), "the log holds a file's words: {log}");
}

/// Pictures keep the order they were added in, however long each takes to read, and one the app
/// quits in the middle of reading is in the bin when it starts again.
#[test]
fn pictures_still_being_read_keep_their_order_and_are_there_after_a_quit() {
    let Some(run) = Run::new("pictures_still_being_read_keep_their_order_and_are_there_after_a_quit") else { return };
    let (slow, second, third) = (run.file("Slow.png"), run.file("Second.png"), run.file("Third.png"));
    image::GrayImage::new(9000, 9000).save(&slow).expect("a picture that takes a while");
    write_png(&second, [30, 90, 200]);
    write_png(&third, [200, 40, 40]);
    let names = serde_json::json!(["Slow.png", "Second.png", "Third.png"]);
    let copy = run.start(&[]);
    let paths = [&slow, &second, &third].map(|file| file.to_string_lossy().into_owned());
    let (reply, quitted) = std::thread::scope(|scope| {
        let adding = scope.spawn(|| run.sp(&["media", "add", &paths[0], &paths[1], &paths[2]]));
        wait_until(&run, "the slow picture was added", Duration::from_secs(20), || {
            run.log().contains("Slow.png (its picture is read on a reader)")
        });
        let quitted = copy.quit();
        (adding.join().expect("media add"), quitted)
    });
    quitted.assert_clean(&run);
    assert!(reply.ok, "the command was answered as the app quit: {}", reply.text);
    assert_eq!(reply.data["added"], names, "{}", reply.text);
    let again = run.start(&[]);
    assert_eq!(again.ok(&["media"]).data, names);
    again.ok(&["media", "show", "Slow.png"]);
    again.quit().assert_clean(&run);
}

#[test]
fn remote_control_signs_in_takes_a_snapshot_runs_a_command_and_signs_out() {
    const PASSWORD: &str = "a password for this test";
    let Some(run) = Run::new("remote_control_signs_in_takes_a_snapshot_runs_a_command_and_signs_out") else { return };
    let pictures: Vec<_> = ["Blue.png", "Green.png", "Red.png"].iter().map(|name| run.file(name)).collect();
    for (file, colour) in pictures.iter().zip([[30, 90, 200], [40, 160, 60], [200, 40, 40]]) {
        write_png(file, colour);
    }
    let copy = run.start(&[]);
    copy.ok(&["playlist", "new", "Evening"]);
    copy.ok(&["playlist", "add", "Sample song", "to", "Service"]);
    copy.ok(&["playlist", "add", "Sample song", "to", "Service"]);
    copy.ok(&["playlist", "header", "2", "in", "Service"]);
    let mut add = vec!["media".to_owned(), "add".to_owned()];
    add.extend(pictures.iter().map(|file| file.to_string_lossy().into_owned()));
    copy.ok(&add.iter().map(String::as_str).collect::<Vec<_>>());
    for name in ["Welcome Picture", "Loop", "Empty"] {
        copy.ok(&["media-playlist", "new", name]);
    }
    copy.ok(&["media-playlist", "add", "blue", "to", "Welcome Picture"]);
    copy.ok(&["media-playlist", "add", "red", "green", "blue", "to", "Loop"]);
    copy.ok(&["media-playlist", "off", "green", "in", "Loop"]);
    copy.refused(&["remote", "on"], "password");
    let set = run.sp_with_input(&["remote", "password"], Some(PASSWORD));
    assert!(set.ok, "{}", set.text);
    // A free port of this computer's, never the usual 4316 (the owner's copy may use it).
    let port = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("port").port();
    copy.ok(&["remote", "port", &port.to_string()]);
    let on = copy.ok(&["remote", "on"]);
    assert_eq!(on.data["on"], true, "{on:?}");
    assert_eq!(on.data["address"], format!("https://127.0.0.1:{port}"), "a quiet copy listens on 127.0.0.1");
    assert_eq!(on.data["address_by_ip"], Value::Null);
    copy.ok(&["message", "new", "Welcome", "Welcome to the service"]);
    copy.ok(&["message", "show", "--text", "Please take a seat"]);
    let messages = copy.ok(&["messages"]).data;
    let messages_list = messages.as_array().expect("the messages list");
    for (words, quick) in [("Welcome to the service", false), ("Please take a seat", true)] {
        let message = messages_list.iter().find(|message| message["text"] == words).expect("the message");
        assert_eq!(message["quick"], quick, "{message}");
        assert_eq!(message["showing"], quick, "{message}");
    }
    let certificate = std::fs::read(run.data.join("remote").join("cert.der")).expect("the certificate it made");
    let page = remote::Page::new(port, certificate);
    let origin = page.origin();

    // Not signed in: the page sends the browser to sign in.
    let answer = page.http("GET", "/", &[], "");
    assert_eq!((answer.status, answer.header("location")), (303, Some("/login")), "{}", answer.body);
    // A wrong password, then the right one.
    let sign_in = |password: &str| {
        let body = serde_json::json!({ "password": password }).to_string();
        page.http(
            "POST",
            "/api/login",
            &[
                ("Origin", &origin),
                ("Content-Type", "application/json"),
                ("User-Agent", "Mozilla/5.0 (iPad) Safari/604.1"),
            ],
            &body,
        )
    };
    let wrong = sign_in("not the password at all");
    assert_eq!(wrong.status, 401, "{}", wrong.body);
    let right = sign_in(PASSWORD);
    assert_eq!(right.status, 200, "{}", right.body);
    let cookie = right.header("set-cookie").expect("a cookie").to_owned();
    let token = cookie
        .strip_prefix(&format!("{}=", remote::COOKIE))
        .and_then(|rest| rest.split(';').next())
        .expect("the device's token")
        .to_owned();
    let with_cookie = format!("{}={token}", remote::COOKIE);
    assert_eq!(page.http("GET", "/", &[("Cookie", &with_cookie)], "").status, 200, "the page, signed in");
    let devices = copy.ok(&["remote"]).data["devices"].clone();
    assert_eq!(devices.as_array().map(Vec::len), Some(1), "the device is remembered: {devices}");

    // The page's WebSocket: hello, the whole state, then a command and the change it makes.
    let mut socket = page.socket(&token);
    page.send(&mut socket, serde_json::json!({"type": "hello"}));
    let snapshot = page.receive_type(&mut socket, "snapshot");
    for part in ["app", "live", "playlist", "playlists", "library", "bin", "audio", "timers", "messages", "props"] {
        assert!(snapshot["parts"].get(part).is_some(), "the snapshot has {part}: {snapshot}");
    }
    assert_eq!(snapshot["parts"]["messages"], messages);
    assert_eq!(snapshot["you"]["role"], "control", "{snapshot}");
    page.send(&mut socket, serde_json::json!({"type": "command", "id": 7, "args": ["go", "Sample song", "2"]}));
    // Its reply, and the change it made to what is on screen, in whichever order they come.
    let (mut reply, mut change) = (None, None);
    for _ in 0..200 {
        let message = page.receive(&mut socket).unwrap_or_else(|code| panic!("closed ({code:?}) before the reply"));
        match message["type"].as_str() {
            Some("reply") => reply = Some(message),
            Some("change") if message["parts"].get("live").is_some() => change = Some(message),
            _ => {}
        }
        if reply.is_some() && change.is_some() {
            break;
        }
    }
    let reply = reply.expect("the command's reply");
    assert_eq!(reply["id"], 7);
    assert_eq!(reply["reply"]["ok"], true, "{reply}");
    assert!(change.is_some(), "a change carrying what is on screen came");
    copy.assert_live("Sample song", 2);
    // What a page may not do is refused before it reaches the app.
    page.send(&mut socket, serde_json::json!({"type": "command", "id": 8, "args": ["remote", "off"]}));
    let refused = page.receive_type(&mut socket, "reply");
    assert_eq!(refused["reply"]["ok"], false, "{refused}");
    assert_eq!(copy.ok(&["remote"]).data["on"], true);

    // The media bin: the page is told it may name items by their ids, and does, so a tap acts on
    // the picture it showed whatever the bin's order has become meanwhile.
    let bin = &snapshot["parts"]["bin"];
    assert_eq!(bin["by_id"], true, "{bin}");
    let id_of = |name: &str| {
        let items = bin["items"].as_array().expect("the bin's items");
        let item = items.iter().find(|item| item["name"] == name).unwrap_or_else(|| panic!("{name} in {bin}"));
        item["id"].as_str().expect("an id").to_owned()
    };
    let (green, red) = (id_of("Green.png"), id_of("Red.png"));
    let blue = id_of("Blue.png");
    let media_playlists = bin["playlists"].as_array().expect("the media playlists");
    let media_playlist = |name: &str| {
        media_playlists.iter().find(|list| list["name"] == name).unwrap_or_else(|| panic!("{name} in {bin}"))
    };
    assert_eq!(media_playlist("Welcome Picture")["items"], serde_json::json!([blue]));
    assert_eq!(media_playlist("Loop")["items"], serde_json::json!([red, green, blue]));
    assert_eq!(media_playlist("Loop")["off"], serde_json::json!([green]));
    assert_eq!(media_playlist("Empty")["items"], serde_json::json!([]));
    // The bin is put in another order behind the page's back: Red, which the page has as
    // number 3, is first now.
    copy.ok(&["media", "move", "red", "to", "1"]);
    // Sends a command and gives its reply, with the `bin` part of any change that came by then.
    let ask = |socket: &mut _, id: u64, args: &[&str]| {
        page.send(socket, serde_json::json!({"type": "command", "id": id, "args": args}));
        let mut bin = None;
        for _ in 0..200 {
            let message = page.receive(socket).unwrap_or_else(|code| panic!("closed ({code:?}) before the reply"));
            match message["type"].as_str() {
                Some("reply") if message["id"] == id => return (message, bin),
                Some("change") if message["parts"].get("bin").is_some() => bin = Some(message["parts"]["bin"].clone()),
                _ => {}
            }
        }
        panic!("no reply to {args:?}");
    };
    let (shown, _) = ask(&mut socket, 9, &["media", "show", &green]);
    assert_eq!(shown["reply"]["ok"], true, "{shown}");
    assert_eq!(copy.status()["media"], "Green.png", "the picture named by its id, not the one at its old number");
    // A move from the page, by id: the bin part with the new order comes to the page.
    let (moved, mut bin_after) = ask(&mut socket, 10, &["media", "move", &green, "to", "1"]);
    assert_eq!(moved["reply"]["ok"], true, "{moved}");
    for _ in 0..200 {
        if bin_after.is_some() {
            break;
        }
        let message = page.receive(&mut socket).unwrap_or_else(|code| panic!("closed ({code:?}) before the bin came"));
        if message["type"] == "change" && message["parts"].get("bin").is_some() {
            bin_after = Some(message["parts"]["bin"].clone());
        }
    }
    let bin_after = bin_after.expect("the bin part came after the move");
    let names: Vec<&str> =
        bin_after["items"].as_array().into_iter().flatten().filter_map(|item| item["name"].as_str()).collect();
    assert_eq!(names, ["Green.png", "Red.png", "Blue.png"], "{bin_after}");
    assert_eq!(copy.status()["media"], "Green.png", "and what is on screen stayed on screen");
    // Deleting by id takes that picture out, wherever it is.
    let confirmation = page.command(&mut socket, 11, &["media", "delete", &red]);
    assert_eq!(confirmation["ok"], false, "{confirmation}");
    assert_eq!(confirmation["data"]["ask"]["yes"], "Delete", "{confirmation}");
    let ask_token = &confirmation["data"]["ask"]["token"];
    assert!(ask_token.is_string(), "{confirmation}");
    assert_eq!(copy.ok(&["media"]).data, serde_json::json!(["Green.png", "Red.png", "Blue.png"]));
    let deleted = page.command_with_ask(&mut socket, 19, &["media", "delete", &red, "--yes"], ask_token);
    assert_eq!(deleted["ok"], true, "{deleted}");
    assert_eq!(copy.ok(&["media"]).data, serde_json::json!(["Green.png", "Blue.png"]));
    // An id of something gone is refused, never taken for a number.
    let (gone, _) = ask(&mut socket, 12, &["media", "show", &red]);
    assert_eq!(gone["reply"]["ok"], false, "{gone}");

    let rev = snapshot["parts"]["playlists"][1]["order_rev"].as_str().expect("the order revision");
    let (moved, _) = ask(&mut socket, 13, &["playlist", "move", "2", "1", "--rev", rev]);
    assert_eq!(moved["reply"]["ok"], true, "{moved}");
    let (stale, _) = ask(&mut socket, 14, &["playlist", "open", "1", "--rev", rev]);
    assert_eq!(stale["reply"]["ok"], false, "{stale}");
    assert!(stale["reply"]["text"].as_str().unwrap_or_default().contains("playlist order has changed"), "{stale}");
    assert_eq!(copy.ok(&["playlists"]).data, serde_json::json!(["Evening", "Service"]));
    assert_eq!(copy.status()["playlist"]["name"], "Service");

    // The same number names a playlist on the CLI and a place when sent with the order revision.
    copy.ok(&["playlist", "new", "2"]);
    copy.ok(&["playlist", "open", "2"]);
    assert_eq!(copy.status()["playlist"]["name"], "2");
    let order = copy.ok(&["playlists", "--rev"]).data;
    let rev = order["rev"].as_str().expect("the current order revision");
    let (opened, _) = ask(&mut socket, 15, &["playlist", "open", "2", "--rev", rev]);
    assert_eq!(opened["reply"]["ok"], true, "{opened}");
    assert_eq!(copy.status()["playlist"]["name"], "Service");

    // All three aimed commands use the item's place with a revision, even with a header named 2.
    let rev = snapshot["parts"]["playlist"]["rev"].as_str().expect("the Service items' revision");
    copy.refused(&["go", "--aim", "2", "1"], "2 has nothing to show");
    let (shown, _) = ask(&mut socket, 16, &["go", "--aim", "2", "1", "--rev", rev]);
    assert_eq!(shown["reply"]["ok"], true, "{shown}");
    assert_eq!(copy.status()["live"]["item"], 2);
    for (id, command) in [(17, "next"), (18, "previous")] {
        copy.ok(&["playlist", "go", "1", "1"]);
        // The page hears of it first: pressed before that, it would go on from item 1.
        page.receive_all(&mut socket);
        let (stepped, _) = ask(&mut socket, id, &[command, "--aim", "2", "--rev", rev]);
        assert_eq!(stepped["reply"]["ok"], true, "{stepped}");
        assert_eq!(copy.status()["live"]["item"], 2, "{command}");
    }

    // The command's reply and a separate status read both omit the page as it closes.
    let mut other = page.socket(&token);
    page.send(&mut other, serde_json::json!({"type": "hello"}));
    let joined = page.receive_type(&mut other, "snapshot");
    let joined_id = joined["you"]["client"].as_u64().expect("the page number").to_string();
    assert_eq!(copy.ok(&["remote"]).data["pages"].as_array().map(Vec::len), Some(2));
    let mut command = run.program();
    command.arg("remote");
    let (status, stdout, stderr, _) = run_to_end(command, None, COMMAND_WITHIN);
    assert!(status.is_some_and(|status| status.success()), "sp remote: {status:?} {stdout:?} {stderr:?}");
    let (id, details) = stdout
        .lines()
        .skip_while(|line| !line.starts_with("Pages connected: 2 "))
        .skip(1)
        .map_while(|line| line.strip_prefix("  page "))
        .filter_map(|line| line.split_once(": "))
        .find(|(id, _)| *id == joined_id)
        .unwrap_or_else(|| panic!("missing page {joined_id} in {stdout:?}"));
    assert!(details.starts_with("Safari on an iPad (127.0.0.1), since "), "{details}");
    let disconnected = copy.ok(&["remote", "disconnect", id]);
    for reply in [disconnected, copy.ok(&["remote"])] {
        assert!(reply.text.contains("Pages connected: 1   Devices remembered: 1"), "{reply:?}");
        assert_eq!(reply.data["pages"][0]["id"], snapshot["you"]["client"]);
    }
    let closed = loop {
        if let Err(code) = page.receive(&mut other) {
            break code;
        }
    };
    assert_eq!(closed, Some(4000), "the page's socket closes with 4000 (disconnected)");
    copy.refused(&["remote", "disconnect", id], "See Pages connected in sp remote.");

    // Signing out forgets the device, closes its pages, and clears the cookie.
    let out = page.http("POST", "/api/logout", &[("Origin", &origin), ("Cookie", &with_cookie)], "");
    assert_eq!(out.status, 200, "{}", out.body);
    assert!(out.header("set-cookie").is_some_and(|c| c.contains("Max-Age=0")), "{:?}", out.headers);
    let closed = loop {
        match page.receive(&mut socket) {
            Ok(_) => continue,
            Err(code) => break code,
        }
    };
    assert_eq!(closed, Some(4401), "the page's socket closes with 4401 (signed out)");
    let answer = page.http("GET", "/", &[("Cookie", &with_cookie)], "");
    assert_eq!(answer.status, 303, "the old cookie no longer signs in: {}", answer.body);
    let devices = copy.ok(&["remote"]).data["devices"].clone();
    assert_eq!(devices, serde_json::json!([]), "no device is remembered after signing out");

    copy.ok(&["remote", "off"]);
    let off = Instant::now();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
        assert!(off.elapsed() < Duration::from_secs(10), "something still listens on {port} after remote off");
        std::thread::sleep(Duration::from_millis(100));
    }
    copy.quit().assert_clean(&run);
}

#[test]
fn a_page_command_expecting_an_old_playlist_is_refused() {
    use serde_json::json;

    let Some(run) = Run::new("a_page_command_expecting_an_old_playlist_is_refused") else { return };
    let copy = run.start(&[]);
    copy.ok(&["playlist", "new", "Before"]);
    copy.ok(&["playlist", "open", "Before"]);

    const PASSWORD: &str = "a password for this test";
    assert!(run.sp_with_input(&["remote", "password"], Some(PASSWORD)).ok);
    let port = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("port").port();
    copy.ok(&["remote", "port", &port.to_string()]);
    copy.ok(&["remote", "on"]);
    let certificate = std::fs::read(run.data.join("remote").join("cert.der")).expect("the certificate it made");
    let page = remote::Page::new(port, certificate);
    let signed = page.http(
        "POST",
        "/api/login",
        &[("Origin", &page.origin()), ("Content-Type", "application/json")],
        &json!({"password": PASSWORD}).to_string(),
    );
    assert_eq!(signed.status, 200, "{}", signed.body);
    let token = signed
        .header("set-cookie")
        .and_then(|cookie| cookie.strip_prefix(&format!("{}=", remote::COOKIE)))
        .and_then(|rest| rest.split(';').next())
        .expect("the device's token");
    let mut a = page.socket(token);
    let mut b = page.socket(token);
    page.send(&mut a, json!({"type": "hello"}));
    page.receive_type(&mut a, "snapshot");
    page.send(&mut b, json!({"type": "hello"}));
    let snapshot = page.receive_type(&mut b, "snapshot");
    let playlist = &snapshot["parts"]["playlist"];
    assert_eq!(playlist["name"], "Before");
    let old = snapshot["version"].as_u64().expect("the old version");
    let number = playlist["number"].as_u64().expect("the playlist number").to_string();

    let renamed = page.command(&mut a, 1, &["playlist", "rename", "Before", "to", "Page A"]);
    assert_eq!(renamed["ok"], true, "{renamed}");
    let rename_on_b = |b: &mut remote::Socket, id, version| {
        page.send(
            b,
            json!({
                "type": "command", "id": id, "args": ["playlist", "rename", &number, "to", "Page B"],
                "expect": {"version": version, "epoch": snapshot["epoch"], "parts": ["playlist"]}
            }),
        );
    };
    rename_on_b(&mut b, 2, old);
    let (mut refused, mut new) = (None, None);
    for _ in 0..200 {
        let message = page.receive(&mut b).expect("page B is connected");
        if message["type"] == "reply" && message["id"] == 2 {
            refused = Some(message);
        } else if message["type"] == "change" && message["parts"]["playlist"]["name"] == "Page A" {
            new = message["version"].as_u64();
        }
        if refused.is_some() && new.is_some() {
            break;
        }
    }
    let refused = refused.expect("a reply to page B");
    assert_eq!(refused["reply"]["ok"], false, "{refused}");
    assert_eq!(refused["reply"]["text"], "That changed since this page last showed it. Look again, then try.");
    assert_eq!(refused["reply"]["data"]["moved"], json!(["playlist"]));
    assert_eq!(copy.status()["playlist"]["name"], "Page A");

    let new = new.expect("the version with page A's rename");
    assert!(new > old);
    for expect in [
        json!({"version": new, "parts": ["playlist", "live"]}),
        json!({"version": new, "parts": ["playlist", "live"], "epoch": "old-start"}),
    ] {
        page.send(&mut b, json!({"type": "command", "id": 4, "args": ["playlist", "rename", &number, "to", "Page B"], "expect": expect}));
        let reply = page.receive_type(&mut b, "reply");
        assert_eq!(reply["id"], 4);
        assert_eq!(reply["reply"]["ok"], false, "{reply}");
        assert_eq!(reply["reply"]["data"]["moved"], json!(["playlist", "live"]));
    }
    assert_eq!(copy.status()["playlist"]["name"], "Page A");
    rename_on_b(&mut b, 3, new);
    let reply = page.receive_type(&mut b, "reply");
    assert_eq!(reply["id"], 3);
    assert_eq!(reply["reply"]["ok"], true, "{reply}");
    assert_eq!(copy.status()["playlist"]["name"], "Page B");
    copy.quit().assert_clean(&run);
}

#[test]
fn remote_control_sends_a_change_at_once_and_one_that_happens_by_itself_with_it() {
    const PASSWORD: &str = "a password for this test";
    let name = "remote_control_sends_a_change_at_once_and_one_that_happens_by_itself_with_it";
    let Some(run) = Run::new(name) else { return };
    // Each drawing of the operator's window takes a second and a half longer, on every computer
    // (`SOFTPRESENTER_SLOW_DRAWING`): a computer drawing with its processor (GitHub's Windows
    // runners) takes half a second to a second and a half for one, and a change must not wait
    // for it.
    const DRAWING: Duration = Duration::from_millis(1500);
    let copy = run.start(&[("SOFTPRESENTER_SLOW_DRAWING", &DRAWING.as_millis().to_string())]);
    // How many drawings of the window have been held back so far.
    let drawn = || run.log().matches("a drawing of the window held back").count();
    assert!(run.sp_with_input(&["remote", "password"], Some(PASSWORD)).ok);
    let port = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("port").port();
    copy.ok(&["remote", "port", &port.to_string()]);
    copy.ok(&["remote", "on"]);
    let certificate = std::fs::read(run.data.join("remote").join("cert.der")).expect("the certificate it made");
    let page = remote::Page::new(port, certificate);
    let body = serde_json::json!({ "password": PASSWORD }).to_string();
    let signed = page.http(
        "POST",
        "/api/login",
        &[
            ("Origin", &page.origin()),
            ("Content-Type", "application/json"),
            ("User-Agent", "Mozilla/5.0 (iPad) Safari/604.1"),
        ],
        &body,
    );
    assert_eq!(signed.status, 200, "{}", signed.body);
    let cookie = signed.header("set-cookie").expect("a cookie").to_owned();
    let token = cookie
        .strip_prefix(&format!("{}=", remote::COOKIE))
        .and_then(|rest| rest.split(';').next())
        .expect("the device's token")
        .to_owned();
    let mut socket = page.socket(&token);
    page.send(&mut socket, serde_json::json!({"type": "hello"}));
    page.receive_type(&mut socket, "snapshot");

    // How long the page is given to hear of a change, rather than waiting for ever: a page told
    // of it only after the window's next drawing never hears of a message that leaves by itself
    // sooner than that drawing ends, as it has gone again by then.
    const GIVE_UP: Duration = Duration::from_secs(20);
    // The next change that says whether a message is on the screens (`want`), and how long after
    // `since` it came; nothing if none came in `GIVE_UP`.
    let message_layer = |socket: &mut _, want: bool, since: Instant| {
        while since.elapsed() < GIVE_UP {
            let said = page.receive(socket).unwrap_or_else(|code| panic!("closed ({code:?})"));
            let layer = &said["parts"]["live"]["layers"]["messages"];
            if said["type"] == "change" && layer.as_bool() == Some(want) {
                return Some(since.elapsed());
            }
        }
        None
    };
    // The page's own command, sent with `id`: how long after its reply the change saying
    // whether a message is on the screens (`want`) came (none when the change came first);
    // nothing if they hadn't both come in `GIVE_UP`.
    let page_command = |socket: &mut _, id: u64, args: &[&str], want: bool| {
        let sent = Instant::now();
        page.send(socket, serde_json::json!({"type": "command", "id": id, "args": args}));
        let (mut replied, mut changed) = (None, None);
        while sent.elapsed() < GIVE_UP {
            let said = page.receive(socket).unwrap_or_else(|code| panic!("closed ({code:?})"));
            let layer = &said["parts"]["live"]["layers"]["messages"];
            match said["type"].as_str() {
                Some("reply") if said["id"] == id => {
                    assert_eq!(said["reply"]["ok"], true, "{said}");
                    replied = Some(Instant::now());
                }
                Some("change") if changed.is_none() && layer.as_bool() == Some(want) => changed = Some(Instant::now()),
                _ => {}
            }
            if let (Some(replied), Some(changed)) = (replied, changed) {
                return Some(changed.saturating_duration_since(replied));
            }
        }
        None
    };
    // Keeping the display awake changes `status` by itself soon after the start: settled first,
    // so the token below waits for the message alone.
    copy.keep_awake_settled();
    // A command's change goes to the page as soon as the command is done, right after its
    // reply, before the window is drawn again: the window asks to be drawn for what the command
    // changed, and the loop draws it before it would come round to the state for pages
    // (`App::run_control`, `remote/state.rs`). Each change is timed from the command's reply
    // (`sp`'s answer, as a slow computer takes a while just to start `sp`; the page's own), and
    // must come within a third of a drawing, three times over: from `sp`, from the page, and
    // from `sp` again. One sent after the window's next drawing would come a drawing later, and
    // one sent only at the backstop (`SLOW_EVERY`, a second, which waits for the drawing too)
    // later still.
    const AT_ONCE: Duration = Duration::from_millis(500);
    copy.ok(&["message", "new", "Notice", "Welcome"]);
    copy.ok(&["message", "new", "Parking", "Car with lights on"]);
    // Parking leaves by itself a while after it is shown (below): longer than a drawing and
    // `sp`'s start, so it is still up when `status` answers after it: where the window is drawn
    // with the processor a held-back drawing takes over four seconds (one drawing took 2.8 s on
    // GitHub's Windows runners, and 1.5 s more is held back).
    const LEAVES: Duration = Duration::from_secs(8);
    copy.ok(&["message", "set", "Parking", &format!("leaves={}", LEAVES.as_secs())]);
    let drawn_before = drawn();
    copy.ok(&["message", "show", "Notice"]);
    let mut heard = vec![message_layer(&mut socket, true, Instant::now())];
    heard.push(page_command(&mut socket, 30, &["message", "hide"], false));
    let shown = Instant::now();
    copy.ok(&["message", "show", "Parking"]);
    heard.push(message_layer(&mut socket, true, Instant::now()));
    let drawn_meanwhile = drawn() - drawn_before;
    say(&format!(
        "{name}: the page heard each change {heard:?} after its command's reply (sp's, the page's, sp's; None: not \
         in {GIVE_UP:?}); {drawn_meanwhile} drawings of the window held back {DRAWING:?} meanwhile"
    ));
    assert!(
        heard.iter().all(|after| after.is_some_and(|after| after < AT_ONCE)),
        "a change reached the page later than at once: {heard:?} after its command's reply{}",
        run.context()
    );
    // The window was drawn for the changes, each drawing held back: a window that was never
    // drawn would hold nothing up, and prove nothing. A command is carried out once the drawing
    // before it is done, so the first two changes' drawings were over by the third's answer.
    // On Windows, a copy started from an SSH session isn't drawn for the changes (one in a
    // desktop session, as on GitHub's runners, is), and that is said; on a GitHub run it is a
    // failure, as a skip is there.
    if drawn_meanwhile < 2 {
        assert!(
            std::env::var_os("GITHUB_ACTIONS").is_none(),
            "only {drawn_meanwhile} drawings of the window were held back while the changes were made{}",
            run.context()
        );
        say_skipped(
            &format!("{name}: a change not held up by the window's drawing"),
            &format!("the copy's window was drawn {drawn_meanwhile} times while the changes were made"),
        );
    }
    // The message leaves by itself, on a pass of the loop that no event asked for. `status
    // --wait` is answered on that same pass, so the page must be told within a moment of it: not
    // on a window's next drawing or the backstop's time.
    let token = copy.ok(&["status"]).data["token"].as_str().expect("status has a token").to_owned();
    let (gone, status_said) = std::thread::scope(|scope| {
        let waiting = scope.spawn(|| {
            let said = copy.ok(&["status", "--wait", "20", "--since", &token]);
            assert!(!said.text.starts_with("Nothing changed"), "the message never left: {}", said.text);
            shown.elapsed()
        });
        let gone = message_layer(&mut socket, false, shown).expect("the page heard the message leave");
        (gone, waiting.join().expect("the wait"))
    });
    assert!(status_said >= LEAVES - Duration::from_millis(100), "status said the message left after {status_said:?}");
    let gap = gone.abs_diff(status_said);
    assert!(gap < Duration::from_millis(150), "the page heard {gap:?} from the screens ({gone:?}, {status_said:?})");
    copy.quit().assert_clean(&run);
}

/// `sp remote pair` opens a one-time code a program pairs with, as a Companion module or a
/// Stream Deck plugin will: refused while Remote Control is off; the code, the role and the key
/// fingerprint said in words and JSON; the program then listed with its role, and forgotten as
/// any device is; `pair off` and switching Remote Control off and on close the pairing.
#[test]
fn remote_pair_opens_a_code_a_program_pairs_with_until_it_is_closed() {
    const PASSWORD: &str = "a password for this test";
    let Some(run) = Run::new("remote_pair_opens_a_code_a_program_pairs_with_until_it_is_closed") else { return };
    let copy = run.start(&[]);
    assert!(run.sp_with_input(&["remote", "password"], Some(PASSWORD)).ok);
    // Off, nothing could pair.
    copy.refused(&["remote", "pair"], "Switch Remote Control on first: sp remote on.");
    let port = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("port").port();
    copy.ok(&["remote", "port", &port.to_string()]);
    let on = copy.ok(&["remote", "on"]);
    let fingerprint = on.data["fingerprint"].as_str().expect("the key fingerprint").to_owned();
    assert_eq!(on.data["pairing"], Value::Null, "{on:?}");
    let certificate = std::fs::read(run.data.join("remote").join("cert.der")).expect("the certificate it made");
    let page = remote::Page::new(port, certificate);

    // The code, for two minutes, to run the show only.
    let opened = copy.ok(&["remote", "pair"]);
    let code = opened.data["code"].as_str().expect("the code").to_owned();
    assert_eq!(
        opened.text,
        format!(
            "Pairing is open for 2 minutes: type {code} into the program being paired. It runs the show \
             only. Key fingerprint (SHA-256): {fingerprint}"
        )
    );
    assert_eq!(
        opened.data,
        serde_json::json!({"code": code, "seconds_left": 120, "role": "buttons", "fingerprint": fingerprint})
    );
    let status = copy.ok(&["remote"]);
    assert_eq!(status.data["pairing"]["role"], "buttons", "{status:?}");
    let left = status.data["pairing"]["seconds_left"].as_u64().expect("seconds left");
    assert!((60..=120).contains(&left), "{left}");
    assert!(status.text.contains("Pairing is open: "), "{}", status.text);
    // The log has the pairing, never its code (as figures of their own, not inside a longer number).
    let log = run.log();
    assert!(log.contains("A pairing was opened"), "{log}");
    assert!(!log.split(|c: char| !c.is_ascii_digit()).any(|figures| figures == code), "the code is in the log: {log}");

    // A program pairs: no Origin, no cookie; its token in the answer.
    let pair = |code: &str, name: &str| {
        let body = serde_json::json!({"code": code, "name": name}).to_string();
        page.http("POST", "/api/pair", &[("Content-Type", "application/json")], &body)
    };
    let paired = pair(&code, "Companion on studio-pc");
    assert_eq!(paired.status, 200, "{}", paired.body);
    assert!(paired.header("set-cookie").is_none(), "{:?}", paired.headers);
    let answer: Value = serde_json::from_str(&paired.body).expect("JSON");
    let token = answer["token"].as_str().expect("a token").to_owned();
    let deck = answer["device"]["id"].as_str().expect("its id").to_owned();
    let with_cookie = format!("{}={token}", remote::COOKIE);
    assert_eq!(page.http("GET", "/", &[("Cookie", &with_cookie)], "").status, 200, "the token lets it in");
    // Listed with its role, in words and JSON; the code spent, the pairing over.
    let listed = copy.ok(&["remote"]);
    let devices = listed.data["devices"].as_array().cloned().unwrap_or_default();
    let found = devices.iter().find(|d| d["id"] == deck.as_str()).unwrap_or_else(|| panic!("{devices:?}"));
    assert_eq!((found["role"].as_str(), found["paired"].as_bool()), (Some("buttons"), Some(true)), "{found}");
    assert_eq!(found["name"], "Companion on studio-pc");
    assert!(listed.text.contains(&format!("Device {deck}: Companion on studio-pc (runs the show)")), "{}", listed.text);
    assert_eq!(listed.data["pairing"], Value::Null, "the code was used");
    assert_eq!(pair(&code, "Another program").status, 410, "a code works once");
    // Forgotten as any device is: it is let in no more.
    copy.ok(&["remote", "forget", &deck]);
    assert_eq!(copy.ok(&["remote"]).data["devices"], serde_json::json!([]));
    assert_eq!(page.http("GET", "/", &[("Cookie", &with_cookie)], "").status, 303, "its token is forgotten");

    // With editing allowed: Control, and said so beside its name.
    let editing = copy.ok(&["remote", "pair", "--editing"]);
    assert!(editing.text.contains(". It may also edit, as the phone remote does. Key fingerprint"), "{}", editing.text);
    assert_eq!(editing.data["role"], "control");
    let paired = pair(editing.data["code"].as_str().expect("the code"), "Stream Deck plugin on Windows");
    assert_eq!(paired.status, 200, "{}", paired.body);
    let answer: Value = serde_json::from_str(&paired.body).expect("JSON");
    let editing_cookie = format!("{}={}", remote::COOKIE, answer["token"].as_str().expect("a token"));
    assert_eq!(page.http("GET", "/", &[("Cookie", &editing_cookie)], "").status, 200, "the token lets it in");
    let listed = copy.ok(&["remote"]);
    assert_eq!(listed.data["devices"][0]["role"], "control");
    assert!(listed.text.contains(": Stream Deck plugin on Windows (may edit)"), "{}", listed.text);

    // Closed at the computer: the code lets nobody in.
    let closing = copy.ok(&["remote", "pair"]);
    assert_eq!(copy.ok(&["remote", "pair", "off"]).text, "Pairing is closed.");
    assert_eq!(pair(closing.data["code"].as_str().expect("the code"), "Too late").status, 409);
    copy.refused(&["remote", "pair", "now"], "remote pair [--editing] | remote pair off");

    // Switched off and on again: the pairing open before is gone.
    let before = copy.ok(&["remote", "pair"]);
    copy.ok(&["remote", "off"]);
    copy.refused(&["remote", "pair"], "Switch Remote Control on first: sp remote on.");
    let off = Instant::now();
    while std::net::TcpStream::connect(("127.0.0.1", port)).is_ok() {
        assert!(off.elapsed() < Duration::from_secs(10), "something still listens on {port} after remote off");
        std::thread::sleep(Duration::from_millis(100));
    }
    let on = copy.ok(&["remote", "on"]);
    assert_eq!(on.data["pairing"], Value::Null, "{on:?}");
    assert_eq!(pair(before.data["code"].as_str().expect("the code"), "Too late").status, 409);
    // Forget All reaches the paired device too: it is let in no more.
    assert_eq!(page.http("GET", "/", &[("Cookie", &editing_cookie)], "").status, 200, "still paired");
    copy.ok(&["remote", "forget", "all"]);
    assert_eq!(copy.ok(&["remote"]).data["devices"], serde_json::json!([]));
    assert_eq!(page.http("GET", "/", &[("Cookie", &editing_cookie)], "").status, 303, "its token is forgotten");
    copy.ok(&["remote", "off"]);
    copy.quit().assert_clean(&run);
}

/// A device forgotten while Remote Control's settings can't be written (here a folder stands where
/// they are written first): the reply and the notices say so, it is refused at once, and it is
/// saved by itself once it can be, so a start after a crash doesn't let it in again.
#[test]
fn a_device_forgotten_that_couldnt_be_saved_isnt_let_in_after_a_start() {
    let Some(run) = Run::new("a_device_forgotten_that_couldnt_be_saved_isnt_let_in_after_a_start") else { return };
    let mut copy = run.start(&[]);
    assert!(run.sp_with_input(&["remote", "password"], Some("a password for this test")).ok);
    let port = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("port").port();
    copy.ok(&["remote", "port", &port.to_string()]);
    copy.ok(&["remote", "on"]);
    let folder = run.data.join("remote");
    let page = remote::Page::new(port, std::fs::read(folder.join("cert.der")).expect("the certificate it made"));
    let code = copy.ok(&["remote", "pair"]).data["code"].as_str().expect("the code").to_owned();
    let token = page.pair(&code, "Companion on studio-pc");
    let cookie = format!("{}={token}", remote::COOKIE);
    let answers = || page.http("GET", "/", &[("Cookie", &cookie)], "").status;
    assert_eq!(answers(), 200, "paired");
    let id = copy.ok(&["remote"]).data["devices"][0]["id"].as_str().expect("its id").to_owned();
    let kept = || std::fs::read_to_string(folder.join("settings.json")).expect("the settings").contains(&id);
    let in_the_way = folder.join(".settings.json.partial");
    std::fs::create_dir(&in_the_way).expect("a folder in the way");

    copy.refused(&["remote", "forget", &id], "Forgotten devices are refused now, but");
    assert_eq!(answers(), 303, "let in after it was forgotten");
    assert!(kept(), "the settings were written after all");
    wait_for(&run, "the notices never said so", &|| {
        copy.ok(&["notices"]).data.to_string().contains("Forgotten devices are refused now, but")
    });
    std::fs::remove_dir(&in_the_way).expect("the folder taken away");
    wait_for(&run, "it was never saved again", &|| !kept());
    copy.kill();

    let copy = run.start(&[]);
    assert_eq!(copy.ok(&["remote"]).data["devices"], serde_json::json!([]));
    wait_for(&run, "Remote Control never came on again", &|| std::net::TcpStream::connect(("127.0.0.1", port)).is_ok());
    assert_eq!(answers(), 303, "let in again after a start");
    copy.quit().assert_clean(&run);
}

/// Remote Control switched off while its settings can't be written (here a folder stands where they
/// are written first): the reply and the notices say so, it is off at once, and it is saved by
/// itself once it can be, so a start after a crash doesn't listen again.
#[test]
fn remote_control_switched_off_that_couldnt_be_saved_stays_off_after_a_start() {
    let Some(run) = Run::new("remote_control_switched_off_that_couldnt_be_saved_stays_off_after_a_start") else {
        return;
    };
    let mut copy = run.start(&[]);
    assert!(run.sp_with_input(&["remote", "password"], Some("a password for this test")).ok);
    let port = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("port").port();
    copy.ok(&["remote", "port", &port.to_string()]);
    copy.ok(&["remote", "on"]);
    let folder = run.data.join("remote");
    let kept_on = || {
        let settings = std::fs::read(folder.join("settings.json")).expect("the settings");
        serde_json::from_slice::<Value>(&settings).expect("JSON")["on"] == true
    };
    let listens = || std::net::TcpStream::connect(("127.0.0.1", port)).is_ok();
    assert!(kept_on() && listens());
    let in_the_way = folder.join(".settings.json.partial");
    std::fs::create_dir(&in_the_way).expect("a folder in the way");

    copy.refused(&["remote", "off"], "Remote Control is off now, but that couldn't be saved.");
    wait_for(&run, "it still listens", &|| !listens());
    assert!(kept_on(), "the settings were written after all");
    wait_for(&run, "the notices never said so", &|| {
        copy.ok(&["notices"]).data.to_string().contains("Remote Control is off now, but that couldn't be saved.")
    });
    std::fs::remove_dir(&in_the_way).expect("the folder taken away");
    wait_for(&run, "it was never saved again", &|| !kept_on());
    copy.kill();

    let copy = run.start(&[]);
    std::thread::sleep(Duration::from_secs(3));
    assert!(!listens(), "on again after a start{}", run.context());
    copy.quit().assert_clean(&run);
}

/// Remote Control switched on, with two programs paired: one to run the show only (the Buttons
/// role) and one with editing allowed (Control). The page's connection, and each one's socket.
fn two_programs_paired(run: &Run, copy: &Copy<'_>) -> (remote::Page, remote::Socket, remote::Socket) {
    const PASSWORD: &str = "a password for this test";
    assert!(run.sp_with_input(&["remote", "password"], Some(PASSWORD)).ok);
    let port = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("port").port();
    copy.ok(&["remote", "port", &port.to_string()]);
    copy.ok(&["remote", "on"]);
    let certificate = std::fs::read(run.data.join("remote").join("cert.der")).expect("the certificate it made");
    let page = remote::Page::new(port, certificate);
    let code = |words: &[&str]| copy.ok(words).data["code"].as_str().expect("the code").to_owned();
    let buttons = page.pair(&code(&["remote", "pair"]), "Companion on studio-pc");
    let editing = page.pair(&code(&["remote", "pair", "--editing"]), "Stream Deck plugin on Windows");
    let roles: Vec<Value> = copy.ok(&["remote"]).data["devices"].as_array().cloned().unwrap_or_default();
    let mut roles: Vec<&str> = roles.iter().filter_map(|device| device["role"].as_str()).collect();
    roles.sort_unstable();
    assert_eq!(roles, ["buttons", "control"]);
    let (buttons, editing) = (page.socket(&buttons), page.socket(&editing));
    (page, buttons, editing)
}

#[test]
fn a_page_cannot_undo_while_a_song_is_edited_at_the_computer() {
    const PASSWORD: &str = "a password for this test";
    let Some(run) = Run::new("a_page_cannot_undo_while_a_song_is_edited_at_the_computer") else { return };
    let copy = run.start(&[]);
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    assert!(run.sp_with_input(&["remote", "password"], Some(PASSWORD)).ok);
    let port = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("port").port();
    copy.ok(&["remote", "port", &port.to_string()]);
    copy.ok(&["remote", "on"]);
    let certificate = std::fs::read(run.data.join("remote").join("cert.der")).expect("the certificate it made");
    let page = remote::Page::new(port, certificate);
    let signed = page.http(
        "POST",
        "/api/login",
        &[
            ("Origin", &page.origin()),
            ("Content-Type", "application/json"),
            ("User-Agent", "Mozilla/5.0 (iPad) Safari/604.1"),
        ],
        &serde_json::json!({"password": PASSWORD}).to_string(),
    );
    assert_eq!(signed.status, 200, "{}", signed.body);
    let token = signed
        .header("set-cookie")
        .and_then(|cookie| cookie.strip_prefix(&format!("{}=", remote::COOKIE)))
        .and_then(|rest| rest.split(';').next())
        .expect("the device's token");
    let mut socket = page.socket(token);
    page.send(&mut socket, serde_json::json!({"type": "hello"}));
    let snapshot = page.receive_type(&mut socket, "snapshot");
    assert_eq!(snapshot["parts"]["undo"]["editing"], false);

    let change = page.command(&mut socket, 1, &["slide", "text", "River", "1", "The river runs on"]);
    assert_eq!(change["ok"], true, "{change}");
    for (id, command, verb) in [(2, "undo", "Undid"), (3, "redo", "Redid")] {
        let reply = page.command(&mut socket, id, &[command]);
        assert_eq!(reply["ok"], true, "{reply}");
        assert_eq!(reply["data"]["by"], "from Safari on an iPad");
        assert_eq!(reply["text"], format!("{verb} a change to River, slide 1, made from Safari on an iPad."));
    }

    copy.ok(&["timer", "new", "Countdown", "countdown", "5:00"]);
    copy.ok(&["timer", "delete", "Countdown"]);
    copy.ok(&["select", "River"]);
    let wait_for_editing = |socket: &mut remote::Socket, editing: bool| {
        let until = Instant::now() + Duration::from_secs(20);
        loop {
            let message = page.receive(socket).expect("the page stays connected");
            let undo = &message["parts"]["undo"];
            if undo["editing"] == editing {
                return undo.clone();
            }
            assert!(Instant::now() < until, "no undo part with editing={editing}");
        }
    };
    copy.ok(&["menu", "EditView"]);
    let before = wait_for_editing(&mut socket, true);
    assert_eq!(before["undo"]["what"], "the timer Countdown deleted");
    for (id, command) in [(4, "undo"), (5, "redo")] {
        let reply = page.command(&mut socket, id, &[command]);
        assert_eq!(reply["ok"], false, "{reply}");
        assert_eq!(
            reply["text"],
            "A song is being edited at the computer; Undo there, or once the Edit view is closed."
        );
    }
    assert!(!copy.ok(&["timers"]).text.contains("Countdown"));
    assert_eq!(copy.ok(&["undo"]).text, "Took the Edit view's undo step (as Cmd-Z does there).");
    copy.ok(&["menu", "ShowView"]);
    let after = wait_for_editing(&mut socket, false);
    assert_eq!(after["undo"], before["undo"]);
    assert_eq!(after["redo"], before["redo"]);

    let put_back = page.command(&mut socket, 6, &["undo"]);
    assert_eq!(put_back["ok"], true, "{put_back}");
    assert_eq!(put_back["data"]["by"], "from the command line");
    assert!(copy.ok(&["timers"]).text.contains("Countdown"));
    copy.quit().assert_clean(&run);
}

/// A playlist in front with the song Alpha, John 3:16 and the song Beta, Alpha opened.
fn a_reading_among_songs(run: &Run, copy: &Copy<'_>) {
    for name in ["Alpha", "Beta"] {
        let song = run.file(&format!("{name}.txt"));
        let (one, two) = (format!("{name} one"), format!("{name} two"));
        std::fs::write(&song, song_text(&[("Verse 1", &one), ("Verse 2", &two)])).expect(name);
        copy.ok(&["song", "import", &song.to_string_lossy()]);
    }
    copy.ok(&["bible", "rows", "KJV"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "open", "Sunday"]);
    copy.ok(&["playlist", "add", "Alpha", "to", "Sunday"]);
    copy.ok(&["playlist", "passage", "John 3:16", "in", "Sunday"]);
    copy.ok(&["playlist", "add", "Beta", "to", "Sunday"]);
    copy.ok(&["playlist", "go", "Alpha"]);
}

/// The owner's rule (2026-12-20): no command moves the operator elsewhere. A passage put on
/// screen from a page, with a song open in the Edit view and a change made there, leaves the
/// editor open with its change and its undo steps, and the song and playlist open as they were;
/// Next and Previous step through the passage on the screens.
#[test]
fn a_passage_shown_from_a_page_leaves_the_song_being_edited_open() {
    let Some(run) = Run::new("a_passage_shown_from_a_page_leaves_the_song_being_edited_open") else { return };
    let copy = run.start(&[]);
    a_reading_among_songs(&run, &copy);
    let (page, mut socket, _, _) = page_for_confirmation_test(&copy);
    let objects = || copy.ok(&["slide", "Alpha", "1"]).data["objects"].as_array().map_or(0, Vec::len);
    let editing = || copy.sp(&["redo"]).text.contains("Edit view");
    let until = |what: &str, holds: &dyn Fn() -> bool| {
        let began = Instant::now();
        while !holds() {
            assert!(began.elapsed() < Duration::from_secs(20), "{what}{}", run.context());
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let before = objects();
    copy.ok(&["menu", "EditView"]);
    until("the Edit view never opened", &editing);
    copy.ok(&["menu", "SelectAll"]);
    copy.ok(&["menu", "Duplicate"]);
    until("the slide being edited never changed", &|| objects() > before);
    let changed = objects();
    let window = || {
        let status = copy.status();
        (status["playlist"].clone(), status["selected_song"].clone())
    };
    let open = window();

    let shown = page.command(&mut socket, 101, &["bible", "John 3:16", "--show"]);
    assert_eq!(shown["ok"], true, "{shown}");
    copy.assert_live("John 3:1-36", 16);
    assert!(editing(), "the Edit view is still open");
    assert_eq!(objects(), changed, "with its change");
    assert_eq!(window(), open, "the song and the playlist open are as they were");
    for (id, step, verse) in [(102, "next", 17), (103, "next", 18), (104, "previous", 17)] {
        let reply = page.command(&mut socket, id, &[step]);
        assert_eq!(reply["ok"], true, "{reply}");
        copy.assert_live("John 3:1-36", verse);
    }
    assert!(editing(), "the Edit view is still open after stepping");
    assert_eq!(window(), open);
    // Its own undo steps are still there: the change made before the passage went up goes back.
    copy.ok(&["undo"]);
    until("the change could not be undone in the Edit view", &|| objects() == before);
    copy.quit().assert_clean(&run);
}

/// The same with the Service view open on another item of the playlist, which has the same
/// passage: Next goes on verse by verse, from `sp`, for the item lined up on a page, and at the
/// computer, before the item opened starts; `first` and `last` are the reading's.
#[test]
fn a_passage_shown_by_a_command_steps_on_with_another_item_open_and_the_view_stays() {
    let name = "a_passage_shown_by_a_command_steps_on_with_another_item_open_and_the_view_stays";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[]);
    a_reading_among_songs(&run, &copy);
    let open = |status: &Value| (status["playlist"].clone(), status["selected_song"].clone());
    let before = open(&copy.status());
    copy.ok(&["bible", "John 3:16", "--show"]);
    copy.assert_live("John 3:1-36", 16);
    assert_eq!(open(&copy.status()), before, "what the window has open");
    let said = copy.ok(&["status"]).text;
    assert!(said.contains("Next: John 3:17"), "{said}");
    // It is not the playlist's copy: nothing is marked there. A page that has that item open aims
    // Next at it, and it goes on verse by verse too.
    assert!(copy.status()["live"]["item"].is_null(), "{}", copy.status()["live"]);
    copy.ok(&["next", "--aim", "2"]);
    copy.assert_live("John 3:1-36", 17);
    copy.ok(&["previous"]);
    copy.assert_live("John 3:1-36", 16);
    copy.ok(&["next"]);
    copy.assert_live("John 3:1-36", 17);
    copy.ok(&["next", "--aim", "Beta"]);
    copy.assert_live("John 3:1-36", 18);
    copy.ok(&["previous", "--aim", "Beta"]);
    copy.assert_live("John 3:1-36", 17);
    copy.ok(&["menu", "NextSlide"]);
    copy.assert_live("John 3:1-36", 18);
    copy.ok(&["last"]);
    copy.assert_live("John 3:1-36", 36);
    copy.ok(&["first"]);
    copy.assert_live("John 3:1-36", 1);
    copy.ok(&["next"]);
    copy.assert_live("John 3:1-36", 2);
    copy.ok(&["last"]);
    copy.assert_live("John 3:1-36", 36);
    assert_eq!(open(&copy.status()), before, "still as it was");
    // At its last verse, Next starts the item opened, as after any reading.
    copy.ok(&["bible", "Psalm 117:1", "--show"]);
    copy.ok(&["next"]);
    assert_eq!(copy.live().map(|(_, slide)| slide), Some(2));
    copy.ok(&["next"]);
    copy.assert_live("Alpha", 1);
    // Cleared, Next starts the item opened: the Service view's Next, not the Bible view's, which
    // would go on from the verse cleared.
    copy.ok(&["bible", "John 3:16", "--show"]);
    copy.ok(&["clear"]);
    copy.ok(&["next"]);
    copy.assert_live("Alpha", 1);
    // The passage started from the playlist is the playlist's again.
    copy.ok(&["go", "--aim", "2", "1"]);
    assert_eq!(copy.status()["live"]["item"], 2);
    copy.ok(&["next", "--aim", "Beta"]);
    copy.assert_live("Beta", 1);
    copy.quit().assert_clean(&run);
}

/// What the window has open and holds unfinished (`SOFTPRESENTER_STATUS_WINDOW`), once its own
/// frames have settled: it has drawn what is on screen now (kept in view with
/// `SOFTPRESENTER_HOME_ON_TOP`, as a window covered is not drawn), and said the same for a second.
/// Only a Mac keeps it in view: elsewhere a window not drawn within five seconds is taken as covered,
/// and said to be, and only what the commands themselves changed is checked. `drawn` is left out of
/// what is returned.
fn settled_window(copy: &Copy<'_>) -> Value {
    let window = || copy.status()["window"].clone();
    let (began, mut since, mut said) = (Instant::now(), Instant::now(), window());
    assert!(!said.is_null(), "a copy started without SOFTPRESENTER_STATUS_WINDOW");
    loop {
        let covered = !cfg!(target_os = "macos") && began.elapsed() > Duration::from_secs(5);
        if since.elapsed() >= Duration::from_secs(1) && (said["drawn"] == true || covered) {
            break;
        }
        assert!(began.elapsed() < Duration::from_secs(20), "the window never settled: {said}{}", copy.run.context());
        std::thread::sleep(Duration::from_millis(100));
        let now = window();
        if now != said {
            (since, said) = (Instant::now(), now);
        }
    }
    if said["drawn"] != true {
        eprintln!("the window is covered: what drawing it would change is not checked");
    }
    said.as_object_mut().expect("what the window has open").remove("drawn");
    said
}

/// A phone shows a passage and steps through it with bare `next` and `previous`, and the window at
/// the computer stays exactly as it was: the view, the playlist and its open item, the Bible page
/// and the reference begun there, the slide open in the editor with its change, and the words
/// typed in Edit Words.
#[test]
fn a_phone_showing_a_passage_and_stepping_through_it_changes_nothing_in_the_window() {
    let name = "a_phone_showing_a_passage_and_stepping_through_it_changes_nothing_in_the_window";
    let Some(run) = Run::new(name) else { return };
    let typed = "\n\n[Verse 9]\nTyped and never finished\n";
    let copy = run.start(&[
        ("SOFTPRESENTER_STATUS_WINDOW", "1"),
        ("SOFTPRESENTER_HOME_ON_TOP", "1"),
        ("SOFTPRESENTER_REFERENCE_TYPED", "ps 11"),
        ("SOFTPRESENTER_WORDS_TYPED", typed),
    ]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["bible", "Psalm 23:4"]);
    let (page, mut socket, _, _) = page_for_confirmation_test(&copy);
    let window = || copy.status()["window"].clone();
    let says = |part: &str, words: &str| window()[part].as_str().is_some_and(|said| said.contains(words));
    let settled = || settled_window(&copy);
    let until = |what: &str, holds: &dyn Fn() -> bool| {
        let began = Instant::now();
        while !holds() {
            assert!(began.elapsed() < Duration::from_secs(20), "{what}: {}{}", window(), run.context());
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let mut id = 100;
    for view in ["service", "bible", "edit", "words"] {
        // (`playlist go` opens nothing over a reference begun on the Bible page.)
        copy.ok(&["view", "service"]);
        copy.ok(&["playlist", "go", "Alpha"]);
        match view {
            "edit" => {
                copy.ok(&["menu", "EditView"]);
                until("the Edit view never opened", &|| says("editor", "Alpha one"));
                let before = settled();
                copy.ok(&["menu", "SelectAll"]);
                copy.ok(&["menu", "Duplicate"]);
                until("the slide being edited never changed", &|| window()["editor"] != before["editor"]);
            }
            "words" => {
                copy.ok(&["view", "words", "Alpha"]);
                until("Edit Words never opened", &|| says("words", "Typed and never finished"));
            }
            _ => {
                copy.ok(&["view", view]);
            }
        }
        let before = settled();
        // What is compared is there: the reference begun, over the passage the page shows.
        assert!(says("bible", "ps 11") && says("bible", "Psalm 23"), "{view}: {before}");
        let mut phone = |args: &[&str], passage: &str, slide: u64| {
            id += 1;
            let reply = page.command(&mut socket, id, args);
            assert_eq!(reply["ok"], true, "{view}: {args:?}: {reply}");
            copy.assert_live(passage, slide);
            assert_eq!(settled(), before, "{view}: the window after {args:?}");
        };
        phone(&["bible", "John 3:16", "--show"], "John 3:1-36", 16);
        phone(&["next"], "John 3:1-36", 17);
        phone(&["next"], "John 3:1-36", 18);
        phone(&["previous"], "John 3:1-36", 17);
        phone(&["bible", "Psalm 117", "--show"], "Psalms 117:1-2", 1);
        phone(&["next"], "Psalms 117:1-2", 2);
        phone(&["previous"], "Psalms 117:1-2", 1);
    }
    // (The words typed are still unfinished, so Quit's reply may say they aren't kept.)
    copy.sp(&["menu", "Quit"]);
    copy.wait_for_quit(QUIT_WITHIN);
}

/// The commands that put a song on screen leave the window exactly as it was, from a phone and from
/// `sp`, in each view: its playlist and open item, the song chosen, the Bible page and the reference
/// begun there, the slide open in the editor with its change, and the words typed in Edit Words.
#[test]
fn a_song_shown_by_a_command_changes_nothing_in_the_window() {
    let Some(run) = Run::new("a_song_shown_by_a_command_changes_nothing_in_the_window") else { return };
    let copy = run.start(&[
        ("SOFTPRESENTER_STATUS_WINDOW", "1"),
        ("SOFTPRESENTER_HOME_ON_TOP", "1"),
        ("SOFTPRESENTER_REFERENCE_TYPED", "ps 11"),
        ("SOFTPRESENTER_WORDS_TYPED", "\n\n[Verse 9]\nTyped and never finished\n"),
    ]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["song", "new", "Delta", "--words", "[Verse 1]\nDelta one\n\n[Verse 2]\nDelta two\n"]);
    copy.ok(&["macro", "new", "To Beta"]);
    copy.ok(&["macro", "add", "To Beta", "song", "Beta"]);
    copy.ok(&["bible", "Psalm 23:4"]);
    let (page, mut socket, _, _) = page_for_confirmation_test(&copy);
    let mut id = 100;
    for view in ["service", "bible", "edit", "words"] {
        match view {
            "edit" => {
                copy.ok(&["view", "service"]);
                copy.ok(&["menu", "EditView"]);
                wait_until(&run, "the Edit view", Duration::from_secs(20), || {
                    copy.status()["window"]["editor"].as_str().is_some_and(|said| said.contains("Alpha one"))
                });
                let before = settled_window(&copy);
                copy.ok(&["menu", "SelectAll"]);
                copy.ok(&["menu", "Duplicate"]);
                wait_until(&run, "the slide being edited changed", Duration::from_secs(20), || {
                    copy.status()["window"]["editor"] != before["editor"]
                });
            }
            "words" => {
                copy.ok(&["view", "words", "Alpha"]);
            }
            _ => {
                copy.ok(&["view", view]);
            }
        }
        let before = settled_window(&copy);
        for (args, song, slide) in [
            (&["go", "Beta"][..], "Beta", 1),
            (&["go", "Delta", "2"], "Delta", 2),
            (&["group", "verse 1"], "Delta", 1),
            (&["group", "verse 2", "in", "Beta"], "Beta", 2),
            // A group's letter in a song that isn't the one on screen.
            (&["group", "a", "in", "Delta"], "Delta", 1),
            (&["macro", "run", "To Beta"], "Beta", 1),
            (&["next"], "Beta", 2),
            (&["previous"], "Beta", 1),
            (&["last"], "Beta", 2),
            (&["first"], "Beta", 1),
        ] {
            for phone in [true, false] {
                // `next` and `previous` step on from the call before: once each.
                if !phone && matches!(args[0], "next" | "previous") {
                    continue;
                }
                if phone {
                    id += 1;
                    let reply = page.command(&mut socket, id, args);
                    assert_eq!(reply["ok"], true, "{view}: {args:?}: {reply}");
                } else {
                    copy.ok(args);
                }
                copy.assert_live(song, slide);
                assert_eq!(settled_window(&copy), before, "{view}, from a phone {phone}: the window after {args:?}");
            }
        }
    }
    // (The words typed are still unfinished, so Quit's reply may say they aren't kept.)
    copy.sp(&["menu", "Quit"]);
    copy.wait_for_quit(QUIT_WITHIN);
}

/// A page puts the playlist's items on screen one after another, a passage among them, and the
/// window stays exactly as it was, the Bible page with the reference begun there included; so it
/// does as Continuous goes on from a song a command put up into the passage after it.
#[test]
fn an_item_started_from_a_page_changes_nothing_in_the_window() {
    let Some(run) = Run::new("an_item_started_from_a_page_changes_nothing_in_the_window") else { return };
    let copy = run.start(&[
        ("SOFTPRESENTER_STATUS_WINDOW", "1"),
        ("SOFTPRESENTER_HOME_ON_TOP", "1"),
        ("SOFTPRESENTER_REFERENCE_TYPED", "ps 11"),
    ]);
    a_reading_among_songs(&run, &copy);
    // (Next from the item open in the window opens the one after it, as at the computer.)
    copy.ok(&["playlist", "go", "Beta"]);
    copy.ok(&["bible", "Psalm 23:4"]);
    copy.ok(&["continuous", "on"]);
    for view in ["service", "bible"] {
        copy.ok(&["view", view]);
        let before = settled_window(&copy);
        for (args, item) in [
            (&["go", "--aim", "2", "1"][..], 2),
            (&["go", "--aim", "1"], 1),
            (&["next", "--aim", "1"], 1),
            (&["next", "--aim", "1"], 2),
            (&["next", "--aim", "2"], 3),
            (&["previous", "--aim", "3"], 2),
            (&["go", "Alpha", "2"], 1),
            (&["next"], 2),
            (&["next"], 3),
        ] {
            copy.ok(args);
            assert_eq!(copy.status()["live"]["item"], item, "{view}: {args:?}: {}", copy.status()["live"]);
            assert_eq!(settled_window(&copy), before, "{view}: the window after {args:?}");
        }
    }
    copy.quit().assert_clean(&run);
}

/// `playlist go` opens nothing over a reference begun on the Bible page, and says so: a slide asked
/// for still goes on screen, of the playlist in front (Next going on from it) and of another.
#[test]
fn playlist_go_leaves_a_reference_begun_on_the_bible_page() {
    let Some(run) = Run::new("playlist_go_leaves_a_reference_begun_on_the_bible_page") else { return };
    let copy = run.start(&[
        ("SOFTPRESENTER_STATUS_WINDOW", "1"),
        ("SOFTPRESENTER_HOME_ON_TOP", "1"),
        ("SOFTPRESENTER_REFERENCE_TYPED", "ps 11"),
    ]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["playlist", "new", "Evening"]);
    copy.ok(&["playlist", "add", "Beta", "to", "Evening"]);
    copy.ok(&["playlist", "passage", "Psalm 117", "in", "Evening"]);
    copy.ok(&["playlist", "open", "Sunday"]);
    copy.ok(&["playlist", "go", "Alpha"]);
    copy.ok(&["bible", "Psalm 23:4"]);
    copy.ok(&["view", "bible"]);
    let why = "Not opened: a reference is being typed on the Bible page at the computer (ps 11).";
    let before = settled_window(&copy);
    // Nor is another passage looked up over it.
    copy.refused(&["bible", "Psalm 117"], why);
    assert_eq!(settled_window(&copy), before, "the window after a passage looked up");
    for item in ["Beta", "2"] {
        copy.refused(&["playlist", "go", item], why);
        assert_eq!(settled_window(&copy), before, "the window after playlist go {item}");
    }
    for (args, song, slide, item) in [
        (&["Beta", "2"][..], "Beta", 2, Some(3)),
        (&["2", "1"], "John 3:16", 1, Some(2)),
        (&["1", "1", "in", "Evening"], "Beta", 1, None),
        (&["2", "2", "in", "Evening"], "Psalm", 2, None),
    ] {
        let said = copy.ok(&[&["playlist", "go"], args].concat()).text;
        assert!(said.contains(why), "{args:?}: {said}");
        let (title, on) = copy.live().expect("on screen");
        assert!(title.starts_with(song) && on == slide, "{args:?}: {title}, slide {on}");
        if let Some(item) = item {
            assert_eq!(copy.status()["live"]["item"], item, "{args:?}");
        }
        assert_eq!(settled_window(&copy), before, "the window after playlist go {args:?}");
    }
    // From the Service view a song opens as ever, the reference still there; a passage doesn't.
    // (Used, then begun again: a reference is begun for a minute only.)
    copy.ok(&["bible", "Psalm 11", "--show"]);
    copy.ok(&["bible", "Psalm 23:4"]);
    copy.ok(&["view", "service"]);
    copy.refused(&["playlist", "go", "2"], why);
    let bible = settled_window(&copy)["bible"].clone();
    let said = copy.ok(&["playlist", "go", "Beta", "1"]).text;
    assert!(!said.contains(why), "{said}");
    let status = copy.status();
    assert_eq!((&status["playlist"]["item"], &status["selected_song"]), (&3.into(), &"Beta".into()), "{status}");
    assert_eq!(settled_window(&copy)["bible"], bible);
    // Once its passage has been on screen the reference left in the field holds nothing up.
    copy.ok(&["bible", "Psalm 11", "--show"]);
    copy.ok(&["bible", "Psalm 23:4"]);
    copy.ok(&["view", "bible"]);
    copy.refused(&["playlist", "go", "Alpha"], why);
    copy.ok(&["bible", "Psalm 117", "--show"]);
    copy.refused(&["playlist", "go", "Alpha"], why);
    copy.ok(&["bible", "Psalm 11", "--show"]);
    copy.ok(&["playlist", "go", "Alpha"]);
    assert_eq!(copy.status()["selected_song"], "Alpha");
    copy.quit().assert_clean(&run);
}

/// A song made or brought in by a command isn't opened over a slide changed in the editor, words
/// being typed or a reference begun, and the reply says so; a copy made and a placeholder filled
/// open as documented, and take none of that away.
#[test]
fn a_song_made_by_a_command_is_not_opened_over_something_unfinished() {
    let Some(run) = Run::new("a_song_made_by_a_command_is_not_opened_over_something_unfinished") else { return };
    let copy = run.start(&[
        ("SOFTPRESENTER_STATUS_WINDOW", "1"),
        ("SOFTPRESENTER_HOME_ON_TOP", "1"),
        ("SOFTPRESENTER_REFERENCE_TYPED", "ps 11"),
        ("SOFTPRESENTER_WORDS_TYPED", "\n\n[Verse 9]\nTyped and never finished\n"),
    ]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["bible", "Psalm 23:4"]);
    for view in ["bible", "edit", "words"] {
        let why = if view == "bible" {
            "Not opened: a reference is being typed on the Bible page at the computer (ps 11)."
        } else {
            "Not opened: something is unfinished at the computer."
        };
        copy.ok(&["view", "service"]);
        copy.ok(&["library", "open", "all"]);
        copy.ok(&["select", "Alpha"]);
        match view {
            "edit" => {
                copy.ok(&["menu", "EditView"]);
                wait_until(&run, "the Edit view", Duration::from_secs(20), || {
                    copy.status()["window"]["editor"].as_str().is_some_and(|said| said.contains("Alpha one"))
                });
                let before = settled_window(&copy);
                copy.ok(&["menu", "SelectAll"]);
                copy.ok(&["menu", "Duplicate"]);
                wait_until(&run, "the slide being edited changed", Duration::from_secs(20), || {
                    copy.status()["window"]["editor"] != before["editor"]
                });
            }
            "words" => {
                copy.ok(&["view", "words", "Alpha"]);
            }
            _ => {
                copy.ok(&["view", view]);
            }
        }
        let before = settled_window(&copy);
        let file = run.file(&format!("Brought {view}.txt"));
        std::fs::write(&file, song_text(&[("Verse 1", &format!("Brought {view}"))])).expect("a song file");
        for args in [
            &["song", "new", &format!("New {view}"), "--words", "Some words"][..],
            &["song", "import", &file.to_string_lossy()],
        ] {
            let said = copy.ok(args).text;
            assert!(said.contains(why), "{view}: {args:?}: {said}");
            assert_eq!(settled_window(&copy), before, "{view}: the window after {args:?}");
        }
        // The rest move the song or item chosen, and nothing that is unfinished.
        let rest = |after: Value| ["view", "bible", "editor", "words"].map(|part| after[part].clone());
        copy.ok(&["song", "duplicate", "Beta"]);
        assert_eq!(rest(settled_window(&copy)), rest(before.clone()), "{view}: after a copy");
        copy.ok(&["playlist", "placeholder", &format!("Later {view}"), "in", "Sunday"]);
        copy.ok(&["playlist", "fill", &format!("Later {view}"), "with", "Beta", "in", "Sunday"]);
        assert_eq!(rest(settled_window(&copy)), rest(before), "{view}: after a placeholder was filled");
    }
    // (The words typed are still unfinished, so Quit's reply may say they aren't kept.)
    copy.sp(&["menu", "Quit"]);
    copy.wait_for_quit(QUIT_WITHIN);
}

/// `undo` from a page or `sp` puts a playlist or library deleted back in its list, and the window
/// stays on the playlist, item or library it has open.
#[test]
fn a_playlist_or_library_put_back_from_a_page_is_not_opened_in_the_window() {
    let Some(run) = Run::new("a_playlist_or_library_put_back_from_a_page_is_not_opened_in_the_window") else { return };
    let copy = run.start(&[("SOFTPRESENTER_STATUS_WINDOW", "1"), ("SOFTPRESENTER_HOME_ON_TOP", "1")]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["playlist", "new", "Evening"]);
    copy.ok(&["library", "new", "Hymns"]);
    let (page, mut socket, _, _) = page_for_confirmation_test(&copy);
    let mut id = 100;
    for listed in ["playlist", "library"] {
        if listed == "library" {
            copy.ok(&["library", "open", "all"]);
        }
        for (kind, name) in [("playlist", "Evening"), ("library", "Hymns")] {
            copy.ok(&[kind, "delete", name]);
            let before = settled_window(&copy);
            for word in ["undo", "redo", "undo"] {
                id += 1;
                let reply = page.command(&mut socket, id, &[word]);
                assert_eq!(reply["ok"], true, "{listed}: {word} {name}: {reply}");
                assert_eq!(settled_window(&copy), before, "{listed} listed: the window after {word} of {name}");
            }
            let lists = copy.ok(&[if kind == "playlist" { "playlists" } else { "libraries" }]).text;
            assert!(lists.contains(name), "{name} is back: {lists}");
        }
    }
    copy.quit().assert_clean(&run);
}

/// A song a phone put on screen goes on by itself, and with Continuous on into the item after it,
/// while the operator has opened another item: the window stays on that one, and Next starts it.
#[test]
fn a_timed_slide_of_a_commands_song_leaves_the_item_opened_since() {
    let Some(run) = Run::new("a_timed_slide_of_a_commands_song_leaves_the_item_opened_since") else { return };
    const SOON: Duration = Duration::from_secs(20);
    let click = run.file("Open this item");
    let copy = run.start(&[
        ("SOFTPRESENTER_STATUS_WINDOW", "1"),
        ("SOFTPRESENTER_HOME_ON_TOP", "1"),
        ("SOFTPRESENTER_OPEN_ITEM_WHEN", &click.to_string_lossy()),
    ]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["playlist", "passage", "Psalm 117", "in", "Sunday"]);
    copy.ok(&["playlist", "go", "Alpha"]);
    copy.ok(&["continuous", "on"]);
    for slide in ["1", "2"] {
        copy.ok(&["slide", "go-next", "Beta", slide, "6"]);
    }
    copy.ok(&["go", "Beta", "1"]);
    std::fs::write(&click, "1").expect("the click");
    copy.wait_for("the reading to be opened", SOON, |status| status["playlist"]["item"] == 2);
    copy.assert_live("Beta", 1);
    let opened = settled_window(&copy);
    for (item, slide) in [(3, 2), (4, 1)] {
        copy.wait_for("the slide to go on by itself", SOON, |status| {
            status["live"]["item"] == item && status["live"]["slide"] == slide
        });
        assert_eq!(settled_window(&copy), opened, "the window once item {item} slide {slide} is on screen");
    }
    copy.ok(&["menu", "NextSlide"]);
    let status = copy.status();
    assert_eq!((&status["live"]["item"], &status["playlist"]["item"]), (&2.into(), &2.into()), "{status}");
    // No song has been chosen since: still the command's.
    copy.ok(&["first"]);
    copy.assert_live("Beta", 1);
    copy.quit().assert_clean(&run);
}

/// A phone puts a song up, and the operator opens a picture, a media playlist, a passage, a
/// placeholder or a header: `first`, `last` and `group` are still that song's, on screen or cleared
/// (they put up the song chosen before it). 1.0.0 answered with the phone's song each time, as `go`
/// chose it in the window and none of these items chooses another. A song opened is meant instead,
/// there and here.
#[test]
fn first_last_and_group_are_the_commands_song_whatever_else_is_opened() {
    let Some(run) = Run::new("first_last_and_group_are_the_commands_song_whatever_else_is_opened") else { return };
    let click = run.file("Open this item");
    let copy = run.start(&[("SOFTPRESENTER_OPEN_ITEM_WHEN", &click.to_string_lossy())]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["song", "new", "Delta", "--words", "[Verse 1]\nDelta one\n\n[Verse 2]\nDelta two\n"]);
    let picture = run.file("Picture.png");
    write_png(&picture, [30, 90, 200]);
    copy.ok(&["media", "add", &picture.to_string_lossy()]);
    copy.ok(&["media-playlist", "new", "Loop"]);
    copy.ok(&["media-playlist", "add", "Picture.png", "to", "Loop"]);
    copy.ok(&["playlist", "media", "Picture.png", "in", "Sunday"]);
    copy.ok(&["playlist", "media-playlist", "Loop", "in", "Sunday"]);
    copy.ok(&["playlist", "placeholder", "Later", "in", "Sunday"]);
    copy.ok(&["playlist", "header", "Close", "in", "Sunday"]);
    let opened = |item: usize| {
        std::fs::write(&click, (item - 1).to_string()).expect("the click");
        copy.wait_for("the item to be opened", Duration::from_secs(20), |status| {
            status["playlist"]["item"] == item && !click.exists()
        });
    };
    for item in [2, 4, 5, 6, 7] {
        for cleared in [false, true] {
            for (args, slide) in [(&["first"][..], 1), (&["last"], 2), (&["group", "verse 2"], 2)] {
                copy.ok(&["playlist", "go", "Alpha"]);
                copy.ok(&["go", "Delta", if slide == 1 { "2" } else { "1" }]);
                opened(item);
                if cleared {
                    copy.ok(&["clear", "slide"]);
                }
                copy.ok(args);
                let now = copy.live();
                assert!(
                    now.as_ref().is_some_and(|(title, on)| title == "Delta" && *on == slide),
                    "item {item} opened, cleared {cleared}, {args:?}: {now:?}{}",
                    run.context()
                );
            }
        }
    }
    copy.ok(&["go", "Delta"]);
    opened(3);
    copy.ok(&["last"]);
    copy.assert_live("Beta", 2);
    copy.quit().assert_clean(&run);
}

/// What a command asks for just as a chain of slides setting each other going is stopped is dropped
/// with the chain, and the answer says so: a macro, a message, a prop and a timer. (The chain's limit
/// is 0 here, so each of them meets it.)
#[test]
fn what_is_dropped_with_a_chain_of_slides_is_not_said_to_be_done() {
    let Some(run) = Run::new("what_is_dropped_with_a_chain_of_slides_is_not_said_to_be_done") else { return };
    let copy = run.start(&[("SOFTPRESENTER_CHAIN_LIMIT", "0")]);
    copy.ok(&["timer", "new", "Walk", "countdown", "5:00"]);
    copy.ok(&["macro", "new", "Opening"]);
    copy.ok(&["macro", "add", "Opening", "start", "timer", "Walk"]);
    copy.ok(&["message", "new", "Parking", "Move the blue car"]);
    copy.ok(&["prop", "new", "Banner"]);
    let stopped = || run.log().matches("stopped a chain of slides").count();
    assert_eq!(stopped(), 0);
    let why = "Slides were setting each other going, and were stopped just then; try again.";
    for (dropped, (args, said)) in [
        (&["macro", "run", "Opening"][..], "The macro Opening didn't run."),
        (&["message", "show", "Parking"], "Not done."),
        (&["prop", "show", "Banner"], "Not done."),
        (&["prop", "hide", "Banner"], "Not done."),
        (&["timer", "start", "Walk"], "Not done."),
    ]
    .into_iter()
    .enumerate()
    {
        copy.refused(args, &format!("{said} {why}"));
        assert_eq!(stopped(), dropped + 1, "{args:?} was dropped{}", run.context());
    }
    assert!(!timer_runs(&copy.status(), "Walk"), "{}", copy.status());
    copy.quit().assert_clean(&run);
}

/// A page aims at an item (`go --aim`), or steps on into one (`next --aim`), with another open in
/// the window: Next at the computer goes on in it, a song or a passage, and never starts the open
/// item halfway through.
#[test]
fn next_at_the_computer_goes_on_in_an_item_a_page_aimed_at() {
    let Some(run) = Run::new("next_at_the_computer_goes_on_in_an_item_a_page_aimed_at") else { return };
    let copy = run.start(&[("SOFTPRESENTER_STATUS_WINDOW", "1"), ("SOFTPRESENTER_HOME_ON_TOP", "1")]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["playlist", "passage", "Psalm 117", "in", "Sunday"]);
    copy.ok(&["playlist", "go", "Alpha"]);
    copy.ok(&["continuous", "on"]);
    let before = settled_window(&copy);
    for (sent, item) in [
        (&[&["go", "--aim", "3", "1"][..]][..], 3),
        (&[&["go", "--aim", "3"]], 3),
        (&[&["go", "--aim", "4", "1"]], 4),
        (&[&["go", "--aim", "4"]], 4),
        (&[&["go", "--aim", "2", "1"], &["next", "--aim", "2"]], 3),
        (&[&["go", "--aim", "3", "2"], &["next", "--aim", "3"]], 4),
    ] {
        for args in sent {
            copy.ok(args);
        }
        for slide in [1, 2] {
            if slide == 2 {
                copy.ok(&["menu", "NextSlide"]);
            }
            let live = copy.status()["live"].clone();
            assert_eq!((&live["item"], &live["slide"]), (&item.into(), &slide.into()), "{sent:?}: {live}");
            assert_eq!(settled_window(&copy), before, "{sent:?}: the window at slide {slide}");
        }
    }
    // With a picture opened at the computer since, a page's step within the song, or `first`, leads
    // again: Next is the song's next slide, not the picture.
    let picture = run.file("Garden.png");
    write_png(&picture, [30, 90, 200]);
    copy.ok(&["media", "add", &picture.to_string_lossy()]);
    copy.ok(&["playlist", "media", "Garden.png", "in", "Sunday"]);
    let live = || {
        let live = copy.status()["live"].clone();
        (live["item"].as_u64(), live["slide"].as_u64())
    };
    for sent in [&["previous", "--aim", "3"][..], &["first"]] {
        copy.ok(&["go", "--aim", "3", "2"]);
        copy.ok(&["playlist", "go", "5"]);
        copy.ok(sent);
        assert_eq!(live(), (Some(3), Some(1)), "{sent:?}");
        copy.ok(&["menu", "NextSlide"]);
        assert_eq!(live(), (Some(3), Some(2)), "{sent:?}, then Next");
        assert!(copy.status()["media"].is_null(), "{sent:?}: the picture stays off");
    }
    // Everything cleared, and the picture, open already, opened again with `playlist go`: Next puts
    // it on, as after a click on it, and doesn't bring back the song a page put up.
    copy.ok(&["go", "--aim", "3", "1"]);
    copy.ok(&["clear", "all"]);
    copy.ok(&["playlist", "go", "5"]);
    copy.ok(&["menu", "NextSlide"]);
    let status = copy.status();
    assert!(status["live"].is_null() && status["media"].is_string(), "opened again, then Next: {status}");
    copy.quit().assert_clean(&run);
}

/// Next after a song a command put on screen: on in that song and, with Continuous on, into the
/// item after it in the playlist, the window's own open item staying open; after a song of the
/// library, the window's open item starts. An item opened in the window since is what comes next.
#[test]
fn next_goes_on_from_a_song_a_command_put_on_screen_beside_the_window() {
    let Some(run) = Run::new("next_goes_on_from_a_song_a_command_put_on_screen_beside_the_window") else { return };
    let copy = run.start(&[("SOFTPRESENTER_STATUS_WINDOW", "1"), ("SOFTPRESENTER_HOME_ON_TOP", "1")]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["song", "new", "Delta", "--words", "[Verse 1]\nDelta one\n\n[Verse 2]\nDelta two\n"]);
    let step = |word: &str, song: &str, slide: u64, open: u64| {
        copy.ok(&[word]);
        copy.assert_live(song, slide);
        // Drawn since: a window that followed the slide would have its item open now.
        settled_window(&copy);
        assert_eq!(copy.status()["playlist"]["item"], open, "the open item after {word} to {song} {slide}");
    };
    copy.ok(&["continuous", "off"]);
    copy.ok(&["go", "Beta", "1"]);
    assert_eq!(copy.status()["live"]["item"], 3);
    settled_window(&copy);
    step("next", "Beta", 2, 1);
    // At the end of the playlist it stays, and never goes to the item open in the window.
    step("next", "Beta", 2, 1);
    step("previous", "Beta", 1, 1);
    copy.ok(&["playlist", "go", "Beta"]);
    copy.ok(&["go", "Alpha", "2"]);
    step("next", "Alpha", 2, 3);
    copy.ok(&["continuous", "on"]);
    copy.ok(&["next"]);
    let status = copy.status();
    assert_eq!((&status["live"]["item"], &status["playlist"]["item"]), (&2.into(), &3.into()), "{status}");
    step("next", "Beta", 1, 3);
    // A song of the library, then the item open.
    copy.ok(&["playlist", "go", "Alpha"]);
    copy.ok(&["go", "Delta", "1"]);
    assert!(copy.status()["live"]["item"].is_null());
    step("next", "Delta", 2, 1);
    step("next", "Alpha", 1, 1);
    // Another item opened while the song is on screen: it is what Next starts.
    copy.ok(&["go", "Alpha", "1"]);
    copy.ok(&["playlist", "go", "Beta"]);
    step("next", "Beta", 1, 3);
    // Cleared, `group` means the command's song still, not the one the window has chosen.
    copy.ok(&["playlist", "go", "Alpha"]);
    copy.ok(&["go", "Delta", "2"]);
    copy.ok(&["clear"]);
    copy.ok(&["group", "a"]);
    copy.assert_live("Delta", 1);
    // A picture a page starts leaves the song on screen: Next at the computer goes on in it.
    let lake = run.file("Lake.png");
    write_png(&lake, [0, 0, 255]);
    copy.ok(&["media", "add", &lake.to_string_lossy()]);
    copy.ok(&["playlist", "media", "Lake"]);
    copy.ok(&["playlist", "go", "Alpha"]);
    copy.ok(&["go", "Beta", "1"]);
    copy.ok(&["go", "--aim", "4"]);
    assert!(copy.status()["media"].as_str().is_some_and(|up| up.contains("Lake")), "{}", copy.status());
    copy.assert_live("Beta", 1);
    copy.ok(&["menu", "NextSlide"]);
    copy.assert_live("Beta", 2);
    // Nor does it make the song on screen lead: the item opened since is still what Next starts.
    copy.ok(&["playlist", "go", "Beta", "1"]);
    copy.ok(&["playlist", "go", "Alpha"]);
    copy.ok(&["go", "--aim", "4"]);
    copy.ok(&["menu", "NextSlide"]);
    copy.assert_live("Alpha", 1);
    copy.quit().assert_clean(&run);
}

/// The one exception: the item open is that same passage. It is taken as the playlist's copy, so
/// at its end Next never shows the reading again: it goes on into the item after it with
/// Continuous on, and stays with it off.
#[test]
fn a_passage_shown_by_a_command_is_the_open_items_when_it_is_the_same() {
    let Some(run) = Run::new("a_passage_shown_by_a_command_is_the_open_items_when_it_is_the_same") else { return };
    let copy = run.start(&[]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["playlist", "passage", "Psalm 117", "at", "2", "in", "Sunday"]);
    copy.ok(&["playlist", "go", "2"]);
    copy.ok(&["clear"]);
    copy.ok(&["bible", "Psalm 117", "--show"]);
    let status = copy.status();
    assert_eq!((&status["live"]["item"], &status["playlist"]["item"]), (&2.into(), &2.into()), "{status}");
    copy.ok(&["next"]);
    copy.assert_live("Psalms 117:1-2", 2);
    copy.sp(&["next"]);
    copy.assert_live("Psalms 117:1-2", 2);
    copy.ok(&["continuous", "on"]);
    copy.ok(&["next"]);
    assert_eq!(copy.status()["live"]["item"], 3, "the item after it: {}", copy.status()["live"]);
    copy.quit().assert_clean(&run);
}

/// `--add` keeps a passage in a playlist and changes nothing else, `undo` after it brings back what
/// was removed before it, as after `playlist add`, and a playlist or a passage that isn't there is
/// said before anything changes, on screen or off.
#[test]
fn a_passage_added_by_a_command_can_be_undone_and_a_wrong_playlist_changes_nothing() {
    let name = "a_passage_added_by_a_command_can_be_undone_and_a_wrong_playlist_changes_nothing";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[("SOFTPRESENTER_STATUS_WINDOW", "1"), ("SOFTPRESENTER_HOME_ON_TOP", "1")]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["next"]);
    copy.assert_live("Alpha", 1);
    let now = || {
        let status = copy.status();
        let list = copy.ok(&["playlist", "Sunday"]).text;
        (status["live"].clone(), status["playlist"].clone(), list, settled_window(&copy)["bible"].clone())
    };
    let before = now();
    for wrong in [
        &["bible", "Psalm 117", "--show", "--add", "to", "No Such List"][..],
        &["bible", "Psalm 117", "--add", "to", "No Such List"],
        &["bible", "Hezekiah 3:16", "--show"],
        &["bible", "Hezekiah 3:16", "--add", "to", "Sunday"],
    ] {
        let refused = copy.sp(wrong);
        assert!(!refused.ok, "{wrong:?}: {}", refused.text);
        assert_eq!(now(), before, "{wrong:?}");
    }
    let items = || copy.ok(&["playlist", "Sunday"]).data.as_array().map_or(0, Vec::len);
    copy.ok(&["playlist", "remove", "2", "from", "Sunday"]);
    copy.ok(&["bible", "Psalm 117", "--add", "to", "Sunday"]);
    let added = now();
    assert!(added.2.contains("Psalm"), "{}", added.2);
    assert_eq!((&added.0, &added.3), (&before.0, &before.3), "nothing on screen or the Bible page changed");
    assert_eq!(items(), 3);
    copy.ok(&["undo"]);
    let back = now().2;
    assert!(back.contains("John 3:16") && back.contains("Psalm"), "the reading is back beside the new one: {back}");
    assert_eq!(items(), 4);
    copy.quit().assert_clean(&run);
}

/// A reading put up by a command whose slides are the same as those of a passage of the playlist
/// listed: the item open stays the open one, as the reading steps on.
#[test]
fn a_passage_shown_by_a_command_never_opens_its_item_of_the_playlist() {
    let Some(run) = Run::new("a_passage_shown_by_a_command_never_opens_its_item_of_the_playlist") else { return };
    let copy = run.start(&[]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["playlist", "passage", "Psalm 117", "in", "Sunday"]);
    let drawn = || std::thread::sleep(Duration::from_millis(700));
    drawn();
    copy.ok(&["bible", "Psalm 117:1", "--show"]);
    drawn();
    assert_eq!(copy.status()["playlist"]["item"], 1, "Alpha is still the open item");
    copy.ok(&["next"]);
    drawn();
    assert_eq!(copy.live().map(|(_, slide)| slide), Some(2));
    assert_eq!(copy.status()["playlist"]["item"], 1, "and after Next");
    copy.quit().assert_clean(&run);
}

/// Continuous goes on into the next item only from the playlist: a reading put up by a command
/// stays at its last verse, in the Edit and the Bible view, though the playlist has it too.
#[test]
fn continuous_never_goes_on_from_a_passage_shown_by_a_command() {
    let Some(run) = Run::new("continuous_never_goes_on_from_a_passage_shown_by_a_command") else { return };
    let copy = run.start(&[]);
    a_reading_among_songs(&run, &copy);
    copy.ok(&["playlist", "passage", "Psalm 117", "at", "3", "in", "Sunday"]);
    copy.ok(&["continuous", "on"]);
    for view in ["bible", "edit"] {
        copy.ok(&["view", view]);
        std::thread::sleep(Duration::from_millis(700));
        copy.ok(&["bible", "Psalm 117", "--show"]);
        for _ in 0..2 {
            copy.ok(&["next"]);
            assert_eq!(copy.status()["live"]["kind"], "passage", "{view}: {}", copy.status()["live"]);
            assert_eq!(copy.live().map(|(_, slide)| slide), Some(2), "{view}");
        }
        assert_eq!(copy.status()["playlist"]["item"], 1, "{view}: the item open is as it was");
    }
    // Aimed at the playlist's own item of it, as a page that has it open sends Next, it goes on.
    copy.ok(&["view", "service"]);
    copy.ok(&["bible", "Psalm 117", "--show"]);
    copy.ok(&["last"]);
    copy.ok(&["next", "--aim", "3"]);
    copy.assert_live("Beta", 1);
    // From the playlist, it goes on as ever.
    copy.ok(&["playlist", "go", "3", "2"]);
    copy.ok(&["next"]);
    copy.assert_live("Beta", 1);
    copy.quit().assert_clean(&run);
}

/// A passage looked up, or kept in a playlist, without `--show` leaves the Edit view open too.
#[test]
fn a_passage_looked_up_leaves_the_operators_edit_view_open() {
    let Some(run) = Run::new("a_passage_looked_up_leaves_the_operators_edit_view_open") else { return };
    let copy = run.start(&[]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    copy.ok(&["view", "edit"]);
    // `redo` takes the Edit view's step while it is open, and changes nothing either way here.
    let editing = || copy.sp(&["redo"]).text.contains("Edit view");
    let began = Instant::now();
    while !editing() {
        assert!(began.elapsed() < Duration::from_secs(20), "the Edit view never opened");
        std::thread::sleep(Duration::from_millis(100));
    }
    let looked = copy.ok(&["bible", "John 3:16"]);
    assert!(looked.text.contains("on the Bible page"), "{}", looked.text);
    copy.ok(&["bible", "John 3:17", "--add", "to", "Sunday"]);
    assert!(editing(), "the Edit view is still open");
    copy.quit().assert_clean(&run);
}

/// The media bin's file, as the copy last wrote it, once it holds what `ready` looks for.
fn media_file_once(run: &Run, what: &str, ready: impl Fn(&Value) -> bool) -> String {
    let began = Instant::now();
    loop {
        let text = std::fs::read_to_string(run.data.join("media.json")).unwrap_or_default();
        if serde_json::from_str::<Value>(&text).is_ok_and(|kept| ready(&kept)) {
            return text;
        }
        assert!(
            began.elapsed() < Duration::from_secs(15),
            "the media bin's file never {what}: {text}{}",
            run.context()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A device paired to run the show only (the Buttons role) keeps nothing. `video loop on|off`
/// sets the end kept with the media item, so it is refused it, by its words, and the media bin's
/// file is left as it was; from a device that may edit it is kept. Its `video mute` of a video is
/// the video's while it plays (kept nowhere, by anyone). With an NDI item on screen, whose sound
/// is kept with the item, its `video mute` is refused and changes nothing; from a device that may
/// edit it is kept.
#[test]
fn a_device_paired_to_run_the_show_is_refused_the_video_loop_and_an_ndi_items_sound() {
    let name = "a_device_paired_to_run_the_show_is_refused_the_video_loop_and_an_ndi_items_sound";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = video_of_length(&run, name, "Short.mkv", 2) else { return };
    // An NDI item in the bin, its source found.
    std::fs::create_dir_all(&run.data).expect("the copy's data folder");
    let camera = sp_model::Uuid::new_v4();
    let saved = serde_json::json!({"entries": [], "ndi": [{"id": camera, "position": 0, "source": "PC (Lectern)"}]});
    std::fs::write(run.data.join("media.json"), saved.to_string()).expect("the bin's file");
    let copy = run.start(&[("SOFTPRESENTER_NDI_FOUND", "PC (Lectern)")]);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    let (page, mut buttons, mut editing) = two_programs_paired(&run, &copy);
    let media_file = || std::fs::read_to_string(run.data.join("media.json")).unwrap_or_default();
    let end_kept = |kept: &Value| {
        let entries = kept["entries"].as_array().cloned().unwrap_or_default();
        entries
            .iter()
            .find(|entry| entry["path"].as_str().is_some_and(|path| path.ends_with("Short.mkv")))
            .map(|entry| entry["end_action"].clone())
    };

    // At the computer: shown, paused (so it can't end meanwhile), set to clear at its end.
    copy.ok(&["media", "show", "Short"]);
    copy.ok(&["video", "pause"]);
    copy.ok(&["video", "end", "clear"]);
    let before = media_file_once(&run, "kept CLEAR", |kept| end_kept(kept) == Some(Value::from("clear")));

    // The device that runs the show only is refused the loop, in the role's words, and the end
    // stays the one kept, the bin's file as it was.
    for (id, word) in [(1, "on"), (2, "off")] {
        let refused = page.command(&mut buttons, id, &["video", "loop", word]);
        assert_eq!(refused["ok"], false, "{refused}");
        assert_eq!(
            refused["text"],
            "A device paired to run the show can't use \u{201c}video loop\u{201d}; pair it again with editing allowed."
        );
    }
    assert_eq!(copy.ok(&["video", "status"]).data["end_action"], "clear");
    // Its sound, off and on: the video's while it plays, and nothing kept.
    for (id, word) in [(3, "on"), (4, "off")] {
        let muted = page.command(&mut buttons, id, &["video", "mute", word]);
        assert_eq!(muted["ok"], true, "{muted}");
    }
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(media_file(), before, "the bin's file, after the refused loop and the video's sound");

    // From the device that may edit, the end is kept, as from `sp`.
    let kept = page.command(&mut editing, 1, &["video", "loop", "on"]);
    assert_eq!(
        (kept["ok"].as_bool(), kept["text"].as_str()),
        (Some(true), Some("At the end: loop. The video starts again.")),
        "{kept}"
    );
    media_file_once(&run, "kept LOOP", |kept| end_kept(kept) == Some(Value::from("loop")));

    // An NDI item on screen: its sound is kept with it, so the device that runs the show only
    // can't change it, and nothing is written.
    copy.ok(&["media", "show", "Lectern"]);
    copy.wait_for("the NDI item on screen", Duration::from_secs(15), |status| {
        status["media_ndi_source"] == "PC (Lectern)"
    });
    let muted = |kept: &Value| kept["ndi"][0]["muted"].as_bool().unwrap_or(false);
    let before = media_file_once(&run, "held the NDI item, its sound on", |kept| !muted(kept));
    for (id, word) in [(5, "on"), (6, "off")] {
        let refused = page.command(&mut buttons, id, &["video", "mute", word]);
        assert_eq!(refused["ok"], false, "{refused}");
        assert_eq!(
            refused["text"],
            "A device paired to run the show can't use \u{201c}video mute\u{201d}; pair it again with editing allowed."
        );
    }
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(media_file(), before, "the bin's file, after the refused NDI mute");
    let kept = page.command(&mut editing, 2, &["video", "mute", "on"]);
    assert_eq!(kept["ok"], true, "{kept}");
    media_file_once(&run, "kept the NDI item's sound off", muted);
    copy.ok(&["remote", "off"]);
    copy.quit().assert_clean(&run);
}

/// `voxlive screens` gives a remote page, and a device paired to run the show, each screen's name,
/// language and kind, but not VoxLive's id for it (the screen's live display address may be made
/// of it); `sp`, at the computer, still has it. Both show and look at a screen by its number or
/// its name.
#[test]
fn voxlive_screens_give_a_remote_page_no_screen_id() {
    let name = "voxlive_screens_give_a_remote_page_no_screen_id";
    let Some(run) = Run::new(name) else { return };
    let voxlive = VoxLiveStandIn::serve();
    let copy = run.start(&[("SOFTPRESENTER_VOXLIVE_API", &voxlive.api())]);
    let said = run.sp_with_input(&["voxlive", "connect"], Some("vxk_test_0123456789abcdef"));
    assert!(said.ok, "{}{}", said.text, run.context());
    let began = Instant::now();
    while copy.ok(&["voxlive"]).data["screens"] != 1 {
        assert!(began.elapsed() < Duration::from_secs(20), "VoxLive's screen wasn't found{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    let at_computer = copy.ok(&["voxlive", "screens"]).data;
    assert_eq!((at_computer[0]["id"].as_str(), at_computer[0]["name"].as_str()), (Some("sp1"), Some("Spanish")));
    let (page, mut buttons, mut editing) = two_programs_paired(&run, &copy);
    for socket in [&mut buttons, &mut editing] {
        let screens = page.command(socket, 1, &["voxlive", "screens"]);
        assert_eq!(screens["ok"], true, "{screens}");
        let screen = &screens["data"][0];
        assert_eq!((screen["name"].as_str(), screen["language"].as_str()), (Some("Spanish"), Some("es")), "{screens}");
        assert!(screen.get("id").is_none(), "the screen's id went to the page: {screens}");
        assert!(!screens.to_string().contains("sp1"), "{screens}");
        for (id, words) in [(2, ["voxlive", "look", "1"]), (3, ["voxlive", "look", "spanish"])] {
            let looked = page.command(socket, id, &words);
            assert_eq!(looked["ok"], true, "{words:?}: {looked}");
        }
        for (id, words) in [(4, ["voxlive", "show", "1"]), (5, ["voxlive", "show", "spanish"])] {
            let shown = page.command(socket, id, &words);
            assert_eq!(shown["text"], "On screen: VoxLive, Spanish \u{b7} ES.", "{words:?}: {shown}");
            copy.ok(&["clear", "slide"]);
        }
    }
    copy.ok(&["remote", "off"]);
    copy.quit().assert_clean(&run);
}

/// `sp remote listen this-computer` keeps Remote Control on this computer only, for a remote that
/// runs on it: kept in its settings file and through off and on, the address given as
/// `https://127.0.0.1:PORT` (the figures it listens on, never `localhost`) with none for other
/// devices, and a page connected disconnected as it starts again there (and said so); `remote
/// listen network` goes back. A quiet copy listens on 127.0.0.1 whichever is chosen, so the page
/// connects in both.
#[test]
fn remote_listen_this_computer_is_kept_and_disconnects_the_pages() {
    const PASSWORD: &str = "a password for this test";
    const THIS_COMPUTER: &str =
        "Remote Control listens on this computer only: a program here can connect; other devices can't.";
    const NETWORK: &str = "Remote Control listens on every network this computer is on.";
    let Some(run) = Run::new("remote_listen_this_computer_is_kept_and_disconnects_the_pages") else { return };
    let copy = run.start(&[]);
    assert!(run.sp_with_input(&["remote", "password"], Some(PASSWORD)).ok);
    // Off: every network unless chosen, and said so.
    let off = copy.ok(&["remote"]);
    assert_eq!(off.data["listen"], "network", "{off:?}");
    assert!(off.text.lines().any(|line| line == NETWORK), "{}", off.text);
    copy.refused(&["remote", "listen"], "remote listen this-computer | remote listen network");
    copy.refused(&["remote", "listen", "everywhere"], "remote listen this-computer | remote listen network");
    // Said while off: where it listens, and that it is off.
    let kept_off = copy.ok(&["remote", "listen", "network"]);
    let first_two: Vec<&str> = kept_off.text.lines().take(2).collect();
    assert_eq!(first_two, [NETWORK, "Remote Control is off."], "{}", kept_off.text);
    let port = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("port").port();
    copy.ok(&["remote", "port", &port.to_string()]);
    copy.ok(&["remote", "on"]);
    let on = copy.ok(&["remote", "status"]);
    assert_eq!(on.data["listen"], "this-computer", "{on:?}");
    assert_eq!(on.data["address"], format!("https://127.0.0.1:{port}"), "{on:?}");
    assert_eq!(on.data["address_by_ip"], Value::Null);
    assert!(on.text.lines().any(|line| line == THIS_COMPUTER), "{}", on.text);
    assert!(on.text.contains(&format!("Remote Control is on: open https://127.0.0.1:{port}")), "{}", on.text);
    assert!(!on.text.contains("By address"), "{}", on.text);
    let settings = || -> Value {
        let text = std::fs::read_to_string(run.data.join("remote").join("settings.json")).expect("the settings");
        serde_json::from_str(&text).expect("JSON")
    };
    assert_eq!(settings().get("this_computer_only"), None, "left out of the file while false");

    // A page signs in and connects.
    let certificate = std::fs::read(run.data.join("remote").join("cert.der")).expect("the certificate it made");
    let page = remote::Page::new(port, certificate);
    let body = serde_json::json!({ "password": PASSWORD }).to_string();
    let signed = page.http(
        "POST",
        "/api/login",
        &[
            ("Origin", &page.origin()),
            ("Content-Type", "application/json"),
            ("User-Agent", "Mozilla/5.0 (iPad) Safari/604.1"),
        ],
        &body,
    );
    assert_eq!(signed.status, 200, "{}", signed.body);
    let cookie = signed.header("set-cookie").expect("a cookie").to_owned();
    let token = cookie
        .strip_prefix(&format!("{}=", remote::COOKIE))
        .and_then(|rest| rest.split(';').next())
        .expect("the device's token")
        .to_owned();
    let mut socket = page.socket(&token);
    page.send(&mut socket, serde_json::json!({"type": "hello"}));
    page.receive_type(&mut socket, "snapshot");
    assert_eq!(copy.ok(&["remote"]).data["pages"].as_array().map(Vec::len), Some(1), "the page is connected");

    // This computer only: started again there at once, the page's connection closed, and said.
    let here = copy.ok(&["remote", "listen", "this-computer"]);
    assert_eq!(here.text.lines().next(), Some(format!("{THIS_COMPUTER} 1 connection was closed.").as_str()));
    assert!(here.text.contains(&format!("Remote Control is on: open https://127.0.0.1:{port}")), "{}", here.text);
    assert!(!here.text.contains("By address"), "{}", here.text);
    assert_eq!(here.data["listen"], "this-computer");
    assert_eq!(here.data["on"], true);
    assert_eq!(here.data["address"], format!("https://127.0.0.1:{port}"));
    assert_eq!(here.data["address_by_ip"], Value::Null, "no address as figures: no other device can open it");
    let mut closed = false;
    for _ in 0..400 {
        if page.receive(&mut socket).is_err() {
            closed = true;
            break;
        }
    }
    assert!(closed, "the page's connection stayed open");
    assert_eq!(settings()["this_computer_only"], true, "kept in the file");
    let status = copy.ok(&["remote"]);
    assert!(status.text.lines().any(|line| line == THIS_COMPUTER), "{}", status.text);
    assert_eq!(status.data["pages"], serde_json::json!([]));

    // Off and on again: still on this computer only.
    copy.ok(&["remote", "off"]);
    assert_eq!(copy.ok(&["remote"]).data["listen"], "this-computer", "kept while off");
    let again = copy.ok(&["remote", "on"]);
    assert_eq!(again.data["address"], format!("https://127.0.0.1:{port}"), "{again:?}");
    assert_eq!(again.data["address_by_ip"], Value::Null);

    // Keep the choice of every network again. The running quiet copy still listens here.
    let back = copy.ok(&["remote", "listen", "network"]);
    assert_eq!(back.text.lines().next(), Some(THIS_COMPUTER), "{}", back.text);
    assert_eq!(back.data["listen"], "this-computer");
    assert_eq!(back.data["address"], format!("https://127.0.0.1:{port}"));
    assert_eq!(back.data["address_by_ip"], Value::Null);
    assert_eq!(settings().get("this_computer_only"), None);
    copy.ok(&["remote", "off"]);
    copy.quit().assert_clean(&run);
}

/// Every command the copy's own `help` names, sent with a word missing: each command word
/// alone, and each of its words that takes more after it, alone (`theme`, `theme box`, `slide
/// text`…); a word of the list that is no command is sent too. Each gets a reply, done or
/// refused with its usage, and the copy goes on: a bare `theme`, from `sp` or a phone, once
/// took the words after a second word there wasn't and stopped the window's thread
/// mid-service.
#[test]
fn every_command_with_a_word_missing_gets_a_reply_and_never_stops_the_app() {
    let Some(run) = Run::new("every_command_with_a_word_missing_gets_a_reply_and_never_stops_the_app") else { return };
    let mut copy = run.start(&[]);
    let help = copy.ok(&["help"]).text;
    let a_word = |word: &str| {
        let mut letters = word.chars();
        letters.next().is_some_and(|c| c.is_ascii_lowercase()) && letters.all(|c| c.is_ascii_lowercase() || c == '-')
    };
    // A line of the list is two spaces, then the commands (alternatives between " | "), then,
    // after a gap of two spaces or more, what they do.
    let mut commands: Vec<Vec<String>> = Vec::new();
    let listed = help.lines().filter_map(|line| line.strip_prefix("  "));
    for line in listed.filter(|line| line.starts_with(|c: char| c.is_ascii_lowercase())) {
        let shapes = line.split("  ").next().unwrap_or_default();
        for shape in shapes.split(" | ") {
            let words: Vec<&str> = shape.split_whitespace().collect();
            let Some(first) = words.first().filter(|word| a_word(word)) else { continue };
            for command in [vec![first.to_string()]].into_iter().chain(
                words
                    .get(1)
                    .filter(|word| a_word(word) && words.len() > 2)
                    .map(|second| vec![first.to_string(), second.to_string()]),
            ) {
                if !commands.contains(&command) {
                    commands.push(command);
                }
            }
        }
    }
    assert!(commands.len() > 150, "help named only {} commands to try: {help}", commands.len());
    let mut before = String::new();
    for command in &commands {
        // Through `ctl`, so each goes to the app as the phone's and `sp`'s commands do, a word
        // that is no command among them (the app says so).
        let words: Vec<&str> = std::iter::once("ctl").chain(command.iter().map(String::as_str)).collect();
        let reply = copy.sp(&words);
        assert!(
            reply.ok || !reply.text.trim().is_empty(),
            "sp {} was refused with no words{}",
            reply.words,
            run.context()
        );
        // A copy that stops may still be going as the next command is sent.
        if let Ok(Some(status)) = copy.child.try_wait() {
            copy.exit = Some(status);
            panic!("sp {} or sp {before} stopped the copy ({status}){}", reply.words, run.context());
        }
        before = reply.words;
    }
    say(&format!("{}: {} commands tried with a word missing", run.name, commands.len()));
    copy.ok(&["status"]);
    copy.quit().assert_clean(&run);
}

// ---------------------------------------------------------------------------------------------
// Check for Updates, against a stand-in for GitHub on this computer

/// A stand-in for GitHub's list of releases: answers each request with the next of its answers,
/// and keeps what it was asked.
struct StandIn {
    port: u16,
    asked: std::sync::Arc<Mutex<Vec<String>>>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl StandIn {
    fn serve(answers: Vec<(u16, String)>) -> StandIn {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port for the stand-in");
        listener.set_nonblocking(true).expect("non-blocking");
        let port = listener.local_addr().expect("its port").port();
        let asked = std::sync::Arc::new(Mutex::new(Vec::new()));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (kept, stopping) = (asked.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut answers = answers.into_iter();
            while !stopping.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                };
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                    head.push(byte[0]);
                }
                if let Ok(mut asked) = kept.lock() {
                    asked.push(String::from_utf8_lossy(&head).into_owned());
                }
                let (status, body) = answers.next().unwrap_or((500, "no more answers".to_owned()));
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} Answer\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        StandIn { port, asked, stop, thread: Some(thread) }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().map(|asked| asked.clone()).unwrap_or_default()
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A release as GitHub lists it.
fn release(tag: &str, page: &str) -> Value {
    serde_json::json!({ "tag_name": tag, "html_url": page, "draft": false, "prerelease": tag.contains('-') })
}

#[test]
fn check_for_updates_asks_for_the_releases_and_says_what_it_found() {
    let Some(run) = Run::new("check_for_updates_asks_for_the_releases_and_says_what_it_found") else { return };
    const PAGES: &str = "https://github.com/esraell/SoftPresenter/releases/tag/";
    let answers = vec![
        // Only older versions, and the Bibles' release, which isn't a version.
        (200, serde_json::json!([release("v0.1.0", &format!("{PAGES}v0.1.0")), release("bibles-4", "")]).to_string()),
        // A newer one.
        (200, serde_json::json!([release("v99.0.0", &format!("{PAGES}v99.0.0"))]).to_string()),
        // Not a list of releases.
        (200, "<html>not this</html>".to_owned()),
        // A newer one whose page is somewhere else: its page is made from its tag instead.
        (200, serde_json::json!([release("v99.1.0", "https://example.com/elsewhere")]).to_string()),
        // GitHub taking fewer checks.
        (429, "{}".to_owned()),
    ];
    let stand_in = StandIn::serve(answers);
    let address = format!("http://127.0.0.1:{}/repos/releases", stand_in.port);
    let copy = run.start(&[("SOFTPRESENTER_RELEASES_URL", &address)]);
    let version = copy.ok(&["update"]).data["version"].as_str().unwrap_or_default().to_owned();
    let newest = copy.sp(&["update", "check"]);
    if stand_in.asked().is_empty() {
        // A development build (SOFTPRESENTER_DEV_VERSION) may ask its own updater instead.
        let why = format!("this build ({version}) didn't ask for the releases: {}", newest.text);
        say_skipped("check_for_updates_asks_for_the_releases_and_says_what_it_found", &why);
        return;
    }
    assert!(newest.ok, "{}", newest.text);
    assert_eq!(newest.text, format!("SoftPresenter {version} is the newest."));
    let newer = copy.ok(&["update", "check"]);
    assert_eq!(newer.text, format!("SoftPresenter 99.0.0 is out. {PAGES}v99.0.0"));
    let status = copy.ok(&["update"]).data;
    assert_eq!(
        (status["newer"].as_str(), status["page"].as_str()),
        (Some("99.0.0"), Some(&*format!("{PAGES}v99.0.0")))
    );
    let notices = copy.ok(&["notices"]).text;
    assert!(notices.contains("SoftPresenter 99.0.0 is out."), "the answer is in the notices too: {notices}");
    copy.refused(&["update", "check"], "list of releases");
    let elsewhere = copy.ok(&["update", "check"]);
    assert_eq!(elsewhere.text, format!("SoftPresenter 99.1.0 is out. {PAGES}v99.1.0"));
    copy.refused(&["update", "check"], "fewer checks");
    let asked = stand_in.asked();
    assert_eq!(asked.len(), 5, "one request for each check: {asked:?}");
    for head in &asked {
        let lower = head.to_ascii_lowercase();
        assert!(head.starts_with("GET /repos/releases HTTP/1.1"), "{head}");
        assert!(
            lower.contains(&format!("user-agent: softpresenter/{version}\r\n")),
            "only the app and its version: {head}"
        );
        assert!(!lower.contains("cookie") && !lower.contains("authorization"), "nothing that tells who asks: {head}");
    }
    copy.quit().assert_clean(&run);
}

#[test]
fn capture_home_saves_a_picture_of_the_window_and_quits() {
    let Some(run) = Run::new("capture_home_saves_a_picture_of_the_window_and_quits") else { return };
    let picture = run.file("home.png");
    let mut command = run.program();
    command.arg("--capture-home").arg(&picture);
    let (status, stdout, stderr, took) = run_to_end(command, None, START_WITHIN);
    let Some(status) = status else { panic!("the capture run didn't finish within {START_WITHIN:?}{}", run.context()) };
    say(&format!("the capture run took {:.1} s", took.as_secs_f64()));
    assert!(status.success(), "the capture run exited with {status}: {stderr}{}", run.context());
    assert!(stdout.contains("saved"), "{stdout}");
    let image =
        image::open(&picture).unwrap_or_else(|e| panic!("the picture it saved: {e}{}", run.context())).to_rgba8();
    assert!(image.width() >= 800 && image.height() >= 500, "a picture of the whole window: {:?}", image.dimensions());
    let colours: std::collections::HashSet<[u8; 4]> = image.pixels().step_by(7).map(|p| p.0).collect();
    assert!(colours.len() > 50, "the window, drawn ({} colours), not a blank picture", colours.len());
    // What the home window must hold, whatever its size: the accent orange of the live slide's
    // outline and of the Clear All button (about 1.7% of the picture), the slides' black
    // pictures (about 20%) and the white of their words (about 0.4%). A window showing an error
    // dialog, or a picture of the wrong thing, has many colours and none of these.
    let total = (image.width() * image.height()) as usize;
    let share = |count: usize| count as f64 / total as f64;
    let (mut orange, mut black, mut white) = (0, 0, 0);
    for p in image.pixels() {
        let [r, g, b, _] = p.0;
        orange += usize::from(r > 200 && (40..120).contains(&g) && b < 70);
        black += usize::from(r < 6 && g < 6 && b < 6);
        white += usize::from(r > 235 && g > 235 && b > 235);
    }
    assert!(
        share(orange) > 0.005,
        "the accent orange (Clear All, the live slide) is in the picture: {:.3}",
        share(orange)
    );
    assert!(share(black) > 0.05, "the slides' black pictures are in it: {:.3}", share(black));
    assert!(share(white) > 0.001, "and the white of their words: {:.4}", share(white));
    let log = run.log();
    for bad in ["[crash]", "panicked", "Graphics error"] {
        assert!(!log.contains(bad) && !stderr.contains(bad), "the capture run said {bad:?}{}", run.context());
    }
    assert!(!run.data.join("running").exists(), "the capture run left its running note behind{}", run.context());
}

// ---------------------------------------------------------------------------------------------
// VoxLive, against a stand-in on this computer

/// A stand-in for VoxLive on this computer: its church API lists one screen (made up for the
/// test) whose live display and test pattern are its own plain pages; it keeps the first line of
/// every request (`GET /listen/… HTTP/1.1`), so a test can see which pages were opened.
struct VoxLiveStandIn {
    port: u16,
    asked: std::sync::Arc<Mutex<Vec<String>>>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl VoxLiveStandIn {
    const SCREEN: &str = "/listen/test-church/screen/sp1";

    fn serve() -> VoxLiveStandIn {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port for the stand-in");
        listener.set_nonblocking(true).expect("non-blocking");
        let port = listener.local_addr().expect("its port").port();
        let site = format!("http://127.0.0.1:{port}");
        let screens = serde_json::json!({ "screens": [{
            "id": "sp1", "name": "Spanish", "language": "es", "mode": "captions", "version": "1", "style": {},
            "url": format!("{site}{}", Self::SCREEN), "demo_url": format!("{site}{}?demo=1", Self::SCREEN),
        }]})
        .to_string();
        let asked = std::sync::Arc::new(Mutex::new(Vec::new()));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (kept, stopping) = (asked.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                };
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let line = head.lines().next().unwrap_or_default().to_owned();
                let path = line.split_whitespace().nth(1).unwrap_or_default().to_owned();
                if let Ok(mut asked) = kept.lock() {
                    asked.push(line);
                }
                let (status, kind, body) = if path.starts_with("/api/v1/screens") {
                    (200, "application/json", screens.clone())
                } else if path.starts_with("/api/v1/screen-style") {
                    (200, "application/json", r#"{"fields":{}}"#.to_owned())
                } else if path.starts_with("/listen/") {
                    (
                        200,
                        "text/html",
                        "<html><body style=\"background:#000;color:#fff\">Captions</body></html>".to_owned(),
                    )
                } else {
                    (404, "text/plain", "not here".to_owned())
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} Answer\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        VoxLiveStandIn { port, asked, stop, thread: Some(thread) }
    }

    /// The API's address, for `SOFTPRESENTER_VOXLIVE_API`.
    fn api(&self) -> String {
        format!("http://127.0.0.1:{}/api/v1", self.port)
    }

    /// How many times the screen's live display (the page that joins the captions, and can
    /// start a paid translation) was asked for; its test pattern (`demo=1`) costs nothing.
    fn live_display_asked(&self) -> usize {
        let live = format!("GET {} ", Self::SCREEN);
        self.asked.lock().map(|asked| asked.iter().filter(|line| line.starts_with(&live)).count()).unwrap_or_default()
    }
}

impl Drop for VoxLiveStandIn {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The video keeps playing on the audience screen while the operator looks at the Program
/// preview and then opens Edit. The VoxLive account stays connected and answers its usual polls.
#[test]
fn idle_announcement_video_with_voxlive_stays_within_the_repaint_budget() {
    let name = "idle_announcement_video_with_voxlive_stays_within_the_repaint_budget";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = video_of_length(&run, name, "Idle Loop.mkv", 10) else { return };
    if let Err(reason) = idle_announcement_video_repaint_attempt(&run, &video) {
        say(&format!("{name}: {reason}; retrying once with a fresh quiet copy"));
        let retry = run.beside();
        if let Err(reason) = idle_announcement_video_repaint_attempt(&retry, &video) {
            panic!("cannot measure the repaint budget after one retry: {reason}{}", retry.context());
        }
    }
}

fn idle_announcement_video_repaint_attempt(run: &Run, video: &Path) -> Result<(), String> {
    let name = run.name;
    let voxlive = VoxLiveStandIn::serve();
    std::fs::create_dir_all(&run.data).expect("the test's data folder");
    std::fs::write(
        run.data.join("screens.json"),
        r#"{"format":"softpresenter-screens","version":1,"screens":[
            {"id":"6f0e1c52-8d1e-4d39-9f38-1a2b3c4d5e01","name":"Audience","output":"window"}]}"#,
    )
    .expect("an audience screen");
    // A covered operator window can spend most of the minute asleep, invalidating the sample.
    let copy = run.start(&[
        ("SOFTPRESENTER_LOG_REPAINTS", "1"),
        ("SOFTPRESENTER_HOME_ON_TOP", "1"),
        ("SOFTPRESENTER_VOXLIVE_API", &voxlive.api()),
    ]);
    let said = run.sp_with_input(&["voxlive", "connect"], Some("vxk_test_0123456789abcdef"));
    assert!(said.ok, "{}{}", said.text, run.context());
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    copy.ok(&["announce", "media", "idle loop"]);

    let ready_by = Instant::now() + Duration::from_secs(30);
    loop {
        let vox = copy.ok(&["voxlive"]).data;
        if vox["connected"] == true
            && vox["screens"] == 1
            && run.log().contains("the first picture of Idle Loop.mkv came")
        {
            break;
        }
        assert!(Instant::now() < ready_by, "VoxLive or the video didn't start{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }

    let minute = |number, view, max_draws, (min_preview, max_preview), max_wakes| -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(75);
        loop {
            let log = run.log();
            let drawings = log
                .lines()
                .filter_map(|line| line.split_once("[repaints] ").map(|(_, words)| words))
                .filter(|words| words.contains(" drawings of the operator's window in "))
                .nth(number);
            let wakes = log
                .lines()
                .filter_map(|line| line.split_once("[repaints] the loop woke ").map(|(_, words)| words))
                .nth(number);
            let visibility = log
                .lines()
                .filter_map(|line| line.split_once("[repaints] window visibility: ").map(|(_, words)| words))
                .nth(number);
            if let (Some(drawings), Some(wakes), Some(visibility)) = (drawings, wakes, visibility) {
                say(&format!("{name} ({view}): {drawings}"));
                say(&format!("{name} ({view}): the loop woke {wakes}"));
                say(&format!("{name} ({view}): {visibility}"));
                let (_, times) = visibility.split_once(" Occluded events, ").unwrap();
                let (times, frames) = times.split_once(" ms occluded, ").unwrap();
                let (occluded, elapsed) = times.split_once('/').unwrap();
                let count = |line: &str| line.split_whitespace().next().unwrap().parse::<u64>().unwrap();
                if count(occluded) > count(elapsed) / 2 {
                    return Err(format!(
                        "the operator's window was occluded for most of the {view} sample ({visibility})"
                    ));
                }
                if count(frames) == 0 {
                    return Err(format!(
                        "the operator's window presented no frames in the {view} sample ({visibility})"
                    ));
                }
                // The drawings a new picture of the Program preview asked for follow the video
                // (see below); every other is counted against the limit.
                let for_preview = drawings
                    .split_once("asked for by ")
                    .and_then(|(_, by)| {
                        by.split(", ").find_map(|one| one.strip_suffix(" a new Program preview picture"))
                    })
                    .map_or(0, |n| n.trim().parse::<u64>().unwrap());
                let each_ms = drawings
                    .split_once(" ms each")
                    .and_then(|(before, _)| before.rsplit(' ').next()?.parse::<f64>().ok())
                    .unwrap_or(f64::MAX);
                assert!(
                    count(drawings) - for_preview <= max_draws,
                    "too many window drawings in {view} that no new preview picture asked for (limit \
                     {max_draws}): {drawings}{}",
                    run.context()
                );
                assert!(
                    for_preview <= max_preview,
                    "more window drawings for the preview in {view} than the video has pictures (limit \
                     {max_preview}): {drawings}{}",
                    run.context()
                );
                // The preview keeps the video's pace: the window is drawn for each picture of
                // it, where a drawing takes the few milliseconds it does with a GPU (drawn in
                // software, each takes longer than a picture lasts, and fewer can be drawn).
                // (For the part of the minute the window wasn't covered: covered, it is left asleep.)
                let min_preview = min_preview * (count(elapsed) - count(occluded)) / count(elapsed).max(1);
                if min_preview > 0 && each_ms <= 8.0 {
                    assert!(
                        for_preview >= min_preview,
                        "the Program preview didn't follow the video in {view} (at least {min_preview} drawings \
                         for its pictures in the minute): {drawings}{}",
                        run.context()
                    );
                } else if min_preview > 0 {
                    say(&format!(
                        "{name} ({view}): a drawing of the window takes {each_ms} ms here, so whether the preview \
                         keeps the video's pace wasn't checked"
                    ));
                }
                assert!(
                    count(wakes) <= max_wakes,
                    "too many loop wakes in {view} (limit {max_wakes}): the loop woke {wakes}{}",
                    run.context()
                );
                return Ok(());
            }
            assert!(Instant::now() < deadline, "no minute of repaint counts in {view}{}", run.context());
            std::thread::sleep(Duration::from_millis(100));
        }
    };

    // Service has the clock and the video's time, and the Program preview, in view, shows the
    // video: the window is drawn for each of its pictures (30 a second; the preview showed six
    // of them a second while they were gathered for 150 ms, which this test's limit of 12
    // drawings a second then allowed and now would not), and at least 20 a second of them where
    // a drawing is quick. Every other drawing keeps the limit Edit has. The loop wakes for each
    // picture and its drawing besides. Leave room for startup.
    let measured = minute(0, "Service", 4 * 60, (20 * 60, 31 * 60), SERVICE_WAKES * 60).and_then(|()| {
        copy.ok(&["menu", "EditView"]);
        // Edit has the clock, and FFmpeg's ready player checks in five times/s. Allow for native
        // events, display checks, VoxLive's two polls, and the change of view. The preview is
        // out of view: no drawing is for its pictures, but the few as the view changes. (On
        // Linux, with Mesa's graphics, the window system's answers to the screens' graphics
        // wake the loop as well, about once for each picture of the video, with no event: the
        // loop sleeps through those without a pass, and the line says them apart, outside the
        // count.)
        minute(1, "Edit", 4 * 60, (0, 30), 20 * 60)
    });
    if measured.is_err() {
        copy.quit().assert_clean(run);
        return measured;
    }

    let log = run.log();
    assert!(
        log.lines()
            .filter(|line| line.contains("[output]") && line.contains("screen drawings"))
            .filter_map(|line| line.split_once(" video pictures,"))
            .filter_map(|(before, _)| before.split_whitespace().last()?.parse::<u64>().ok())
            .any(|pictures| pictures > 300),
        "the screens didn't keep drawing the video{}",
        run.context()
    );
    assert_eq!(copy.ok(&["voxlive"]).data["connected"], true);
    let screen_requests =
        voxlive.asked.lock().unwrap().iter().filter(|line| line.starts_with("GET /api/v1/screens ")).count();
    assert!((3..=5).contains(&screen_requests), "expected VoxLive's 30-second polls, got {screen_requests}");
    copy.quit().assert_clean(run);
    Ok(())
}

/// How often the app's loop may wake in a second of the Service minute above: for each picture
/// of the video and the window's drawing of it, and what the Edit minute is allowed.
const SERVICE_WAKES: u64 = 80;

/// The Program preview looking at the stage, with a stage screen whose layout has a picture of
/// the audience screen, while a video plays there: the preview is the stage screen's own
/// picture, drawn by the screens' thread again for the video's pictures, and the window is
/// woken for them. (It was the window's own drawing of the layout once, from the video's small
/// still, drawn again each second: the video never moved in it. And while a video's pictures
/// were gathered for the window, the stage's preview was woken for none.)
#[test]
fn the_stage_preview_plays_the_video_a_stage_screen_shows() {
    let name = "the_stage_preview_plays_the_video_a_stage_screen_shows";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = video_of_length(&run, name, "Stage Loop.mkv", 10) else { return };
    if let Err(reason) = stage_preview_attempt(&run, &video) {
        say(&format!("{name}: {reason}; retrying once with a fresh quiet copy"));
        let retry = run.beside();
        if let Err(reason) = stage_preview_attempt(&retry, &video) {
            panic!("the stage preview didn't follow the video, after one retry: {reason}{}", retry.context());
        }
    }
}

/// The phone pages' live preview while the operator's Program preview looks at the stage: it
/// is the audience's picture still, the one there was and the next one shown. (The stage
/// screen's picture was drawn into the textures the phone pages read, so they showed the stage
/// for as long as the operator looked at it.)
///
/// Nothing here is waited for by the clock alone. A computer that draws with its processor
/// (GitHub's Windows machines) takes seconds to set its screens' windows up, and draws the
/// picture shown only after that: a page that began to watch a few seconds after the picture
/// was shown was sent the black the screens had before it, as right as the red a moment later.
/// So the page watches first and is sent the red, then the stage screen comes, and the stage
/// screen's own picture must have been drawn for the operator's preview several times before
/// the page's pictures are looked at.
#[test]
fn the_phone_pages_live_preview_stays_the_audiences_while_the_operator_looks_at_the_stage() {
    let name = "the_phone_pages_live_preview_stays_the_audiences_while_the_operator_looks_at_the_stage";
    let Some(run) = Run::new(name) else { return };
    if let Err(reason) = phone_preview_attempt(&run) {
        say(&format!("{name}: {reason}; retrying once with a fresh quiet copy"));
        let retry = run.beside();
        if let Err(reason) = phone_preview_attempt(&retry) {
            panic!("the phone pages' preview couldn't be checked, after one retry: {reason}{}", retry.context());
        }
    }
}

fn phone_preview_attempt(run: &Run) -> Result<(), String> {
    const PASSWORD: &str = "a password for this test";
    /// How long this computer may take over one thing waited for, drawing with its processor.
    const WITHIN: Duration = Duration::from_secs(90);
    let copy = run.start(&[("SOFTPRESENTER_TRACE_PREVIEW", "1"), ("SOFTPRESENTER_PREVIEW", "stage")]);
    // A red picture on the audience screens. There is no stage screen yet, so the operator's
    // preview, set to the stage, has only the audience's picture to show.
    let (red, blue) = (run.root.join("Phone Red.png"), run.root.join("Phone Blue.png"));
    write_png(&red, [255, 0, 0]);
    write_png(&blue, [0, 0, 255]);
    copy.ok(&["media", "add", &red.to_string_lossy()]);
    copy.ok(&["media", "add", &blue.to_string_lossy()]);
    copy.ok(&["media", "show", "Phone Red"]);
    // A page signs in and watches the live preview.
    assert!(run.sp_with_input(&["remote", "password"], Some(PASSWORD)).ok);
    let port = std::net::TcpListener::bind("127.0.0.1:0").expect("a free port").local_addr().expect("port").port();
    copy.ok(&["remote", "port", &port.to_string()]);
    copy.ok(&["remote", "on"]);
    let certificate = std::fs::read(run.data.join("remote").join("cert.der")).expect("the certificate it made");
    let page = remote::Page::new(port, certificate);
    let body = serde_json::json!({ "password": PASSWORD }).to_string();
    let signed = page.http(
        "POST",
        "/api/login",
        &[
            ("Origin", &page.origin()),
            ("Content-Type", "application/json"),
            ("User-Agent", "Mozilla/5.0 (iPhone) Safari/604.1"),
        ],
        &body,
    );
    assert_eq!(signed.status, 200, "{}", signed.body);
    let cookie = signed.header("set-cookie").expect("a cookie").to_owned();
    let token = cookie
        .strip_prefix(&format!("{}=", remote::COOKIE))
        .and_then(|rest| rest.split(';').next())
        .expect("the device's token")
        .to_owned();
    let mut socket = page.socket(&token);
    page.send(&mut socket, serde_json::json!({"type": "hello", "preview": true}));
    // The middle of a picture it is sent: its colour.
    let colour = |jpeg: &[u8]| {
        let picture = image::load_from_memory(jpeg).expect("a picture of the live preview").to_rgb8();
        let (w, h) = picture.dimensions();
        let mut sum = [0u64; 3];
        for y in h / 4..h * 3 / 4 {
            for x in w / 4..w * 3 / 4 {
                for (sum, part) in sum.iter_mut().zip(picture.get_pixel(x, y).0) {
                    *sum += u64::from(part);
                }
            }
        }
        let pixels = u64::from((h * 3 / 4 - h / 4) * (w * 3 / 4 - w / 4)).max(1);
        sum.map(|sum| (sum / pixels) as u8)
    };
    let is_red = |[r, g, b]: &[u8; 3]| *r > 150 && *g < 90 && *b < 90;
    let is_blue = |[r, g, b]: &[u8; 3]| *r < 90 && *g < 90 && *b > 150;
    // The audience's red picture reaches the page, once this computer has drawn it (the black
    // the screens had before it, and the fade from that, may come first).
    let began = Instant::now();
    let mut before: Vec<[u8; 3]> = Vec::new();
    while !before.last().is_some_and(is_red) {
        if began.elapsed() > WITHIN {
            copy.quit().assert_clean(run);
            return Err(format!("the page was sent {before:?} in {WITHIN:?}, never the audience's red picture"));
        }
        before.extend(page.receive_preview(&mut socket, Duration::from_secs(2)).map(|jpeg| colour(&jpeg)));
    }
    // Now a stage screen with its usual layout (words and the time on black, no picture of the
    // audience screen). The operator's preview looks at it (said whether or not the window is
    // in view), and that screen's picture has been drawn for the preview several times since
    // (it shows the time; the window says so each second it is woken for one).
    copy.ok(&["screen", "add", "stage", "Band"]);
    let looks_at_stage = || {
        let said = std::fs::read_to_string(&copy.err).unwrap_or_default();
        said.lines().filter_map(|line| line.strip_prefix("preview asks the screens for ")).next_back()
            == Some("a stage screen")
    };
    let stage_pictures = || preview_said(&copy).iter().rev().find(|said| said.3).map_or(0, |said| said.2);
    let began = Instant::now();
    while !(looks_at_stage() && stage_pictures() >= 3) {
        if began.elapsed() > WITHIN {
            let (looks, drawn) = (looks_at_stage(), stage_pictures());
            copy.quit().assert_clean(run);
            return Err(format!(
                "the operator's preview did not come to show the stage screen in {WITHIN:?} (it looks at the \
                 stage: {looks}; pictures of the stage screen its window was woken for: {drawn})"
            ));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    // All that time the page was sent the audience's red picture and nothing else: never one of
    // the stage screen's, black with its words.
    let mut meanwhile: Vec<[u8; 3]> = Vec::new();
    while let Some(jpeg) = page.receive_preview(&mut socket, Duration::from_millis(1500)) {
        meanwhile.push(colour(&jpeg));
        if meanwhile.len() >= 200 {
            break;
        }
    }
    assert!(
        meanwhile.iter().all(is_red),
        "the phone page was sent {meanwhile:?} while the operator's preview looked at the stage, not only the \
         audience's red picture{}",
        run.context()
    );
    // A page that begins to watch now is sent the picture there is: the audience's red one,
    // not the stage screen's black.
    page.send(&mut socket, serde_json::json!({"type": "preview", "on": false}));
    page.send(&mut socket, serde_json::json!({"type": "preview", "on": true}));
    let now = page.receive_preview(&mut socket, WITHIN).map(|jpeg| colour(&jpeg));
    assert!(
        now.as_ref().is_some_and(is_red),
        "a phone page that began to watch was sent {now:?} while the operator's preview looked at the stage, not \
         the audience's red picture{}",
        run.context()
    );
    // The next one on the audience screens comes too: the pictures end on blue.
    copy.ok(&["media", "show", "Phone Blue"]);
    let began = Instant::now();
    let mut sent: Vec<[u8; 3]> = Vec::new();
    while began.elapsed() < WITHIN && !sent.last().is_some_and(is_blue) {
        sent.extend(page.receive_preview(&mut socket, Duration::from_secs(2)).map(|jpeg| colour(&jpeg)));
    }
    assert!(
        sent.last().is_some_and(is_blue),
        "the phone page was sent {sent:?} after the audience screens went to a blue picture{}",
        run.context()
    );
    // The stage's pictures were among none of them: every one is the red, the blue, or the
    // fade from one to the other, never the stage's black with green in its words.
    assert!(sent.iter().all(|[r, g, b]| *g < 90 && u16::from(*r) + u16::from(*b) > 100), "{sent:?}");
    // And the operator's preview looked at the stage to the end.
    assert!(looks_at_stage(), "the preview went back to the audience's{}", run.context());
    copy.quit().assert_clean(run);
    Ok(())
}

/// What a copy started with `SOFTPRESENTER_TRACE_PREVIEW` said, each second its window was
/// woken for a picture of the Program preview: how many times, in how long, how many pictures
/// have been drawn in all, and whether the newest is a stage screen's.
fn preview_said(copy: &Copy<'_>) -> Vec<(u64, f64, u64, bool)> {
    std::fs::read_to_string(&copy.err)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (wakes, rest) = line.strip_prefix("preview wakes ")?.split_once(" in ")?;
            let (seconds, rest) = rest.split_once("s, ")?;
            let (drawn, of) = rest.split_once(" drawn, the newest of ")?;
            Some((wakes.parse().ok()?, seconds.parse().ok()?, drawn.parse().ok()?, of == "a stage screen"))
        })
        .collect()
}

/// Six seconds of what the window said of the preview from its line `from` on: it must have been
/// woken in at least three of them (or the window may be covered: an error, for another try),
/// and well more pictures than one a second (the time on a stage screen draws its preview
/// that often) must have been drawn, on the slowest computer too: a playing video's.
///
/// A computer that draws in software (`software`) takes longer over one drawing than a picture
/// of the video lasts: there the window must only have been woken for the preview at all.
fn preview_follows_the_video(
    run: &Run,
    copy: &Copy<'_>,
    from: usize,
    what: &str,
    software: bool,
) -> Result<(), String> {
    std::thread::sleep(Duration::from_secs(6));
    let lines = preview_said(copy);
    let lines = lines.get(from..).unwrap_or_default();
    say(&format!("{} ({what}): {lines:?}", run.name));
    if software {
        say(&format!(
            "{} ({what}): this computer draws in software, too slowly to tell a video's pictures from the \
             time's: only that the window was woken for the preview was checked",
            run.name
        ));
        return if lines.is_empty() {
            Err(format!("{what}: the window was never woken for the preview in six seconds"))
        } else {
            Ok(())
        };
    }
    if lines.len() < 3 {
        return Err(format!("{what}: the window was woken for the preview in only {} of six seconds", lines.len()));
    }
    let seconds: f64 = lines[1..].iter().map(|(_, seconds, ..)| seconds).sum();
    let drawn = lines[lines.len() - 1].2 - lines[0].2;
    assert!(
        drawn as f64 >= 2.0 * seconds,
        "{what}: the preview was drawn {drawn} times in {seconds:.1} s while a video played in it: not for the \
         video's pictures{}",
        run.context()
    );
    assert!(lines.iter().all(|(wakes, ..)| *wakes >= 1));
    Ok(())
}

fn stage_preview_attempt(run: &Run, video: &Path) -> Result<(), String> {
    // A covered operator window stops asking for new Program preview pictures.
    let copy = run.start(&[
        ("SOFTPRESENTER_HOME_ON_TOP", "1"),
        ("SOFTPRESENTER_TRACE_PREVIEW", "1"),
        ("SOFTPRESENTER_PREVIEW", "stage"),
    ]);
    let software = draws_in_software(&copy);
    copy.ok(&["screen", "add", "stage", "Band"]);
    copy.ok(&["screen", "set", "Band", "layout=Words Only"]);
    copy.ok(&["stage", "picture", "Words Only", "main"]);
    copy.ok(&["media", "add", &video.to_string_lossy()]);
    copy.ok(&["media", "show", "Stage Loop"]);
    copy.ok(&["video", "loop", "on"]);
    // Once the preview is the stage's, six more seconds of it.
    let began = Instant::now();
    let from = loop {
        if let Some(at) = preview_said(&copy).iter().position(|(.., stage)| *stage) {
            break at + 1;
        }
        if began.elapsed() > Duration::from_secs(30) {
            copy.quit().assert_clean(run);
            return Err("the window was never woken for a picture of the stage screen's preview \
                        (its window may be covered)"
                .to_owned());
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let followed = preview_follows_the_video(run, &copy, from, "the stage's preview", software);
    let all_stage = preview_said(&copy).get(from..).unwrap_or_default().iter().all(|(.., stage)| *stage);
    assert!(all_stage, "the preview went back to the audience's{}", run.context());
    copy.quit().assert_clean(run);
    followed
}

/// The audience screens switched off while a video plays: they are black (told from what an
/// audience screen on NDI is sent), and the Program preview goes on playing the video (it stood
/// still on the picture it had, or went black).
#[test]
fn the_preview_plays_the_video_on_while_the_audience_screens_are_off() {
    let name = "the_preview_plays_the_video_on_while_the_audience_screens_are_off";
    let Some(run) = Run::new(name) else { return };
    let Some(video) = video_of_length(&run, name, "Off Loop.mkv", 10) else { return };
    let attempt = |run: &Run| -> Result<(), String> {
        let copy = run.start(&[
            ("SOFTPRESENTER_HOME_ON_TOP", "1"),
            ("SOFTPRESENTER_TRACE_PREVIEW", "1"),
            ("SOFTPRESENTER_NDI", "Stream"),
            ("SOFTPRESENTER_PRETEND_NDI", "2"),
            ("SOFTPRESENTER_NDI_SAMPLE", "560,200,800,560"),
        ]);
        let software = draws_in_software(&copy);
        copy.ok(&["media", "add", &video.to_string_lossy()]);
        copy.ok(&["media", "show", "Off Loop"]);
        copy.ok(&["video", "loop", "on"]);
        // The grey video is on the screens.
        let began = Instant::now();
        while !audience_pictures(&run.log()).last().is_some_and(|mean| *mean > 60.0) {
            assert!(began.elapsed() < Duration::from_secs(30), "the video never went on screen{}", run.context());
            std::thread::sleep(Duration::from_millis(100));
        }
        copy.ok(&["audience", "off"]);
        // The fade to black is over, and what was said of the preview until then is left out.
        std::thread::sleep(Duration::from_millis(2500));
        assert_eq!(copy.status()["audience_on"], false);
        let (from, sent) = (preview_said(&copy).len(), run.log().len());
        let followed = preview_follows_the_video(run, &copy, from, "the audience screens off", software);
        // Black is all the audience screen was sent meanwhile, and what it rests on.
        let log = run.log();
        let meanwhile = audience_pictures(log.get(sent..).unwrap_or_default());
        assert!(meanwhile.iter().all(|mean| *mean < 2.0), "an audience screen switched off was sent {meanwhile:?}");
        let rests_on = audience_pictures(&log).last().copied();
        assert!(rests_on.is_some_and(|mean| mean < 2.0), "the audience screen rests on {rests_on:?}, not black");
        copy.quit().assert_clean(run);
        followed
    };
    if let Err(reason) = attempt(&run) {
        say(&format!("{name}: {reason}; retrying once with a fresh quiet copy"));
        let retry = run.beside();
        if let Err(reason) = attempt(&retry) {
            panic!("the preview didn't go on playing the video, after one retry: {reason}{}", retry.context());
        }
    }
}

/// VoxLive's captions put on screen while the only screen leaves them out: the screen's live
/// display is never opened (it can start a paid translation), until the screen's switch is
/// turned on, when it is opened at once. Web pages on slides are opened on macOS only.
#[test]
fn voxlives_live_display_is_never_opened_while_no_screen_shows_the_captions() {
    let name = "voxlives_live_display_is_never_opened_while_no_screen_shows_the_captions";
    if !cfg!(target_os = "macos") {
        return say_skipped(name, "web pages on slides are opened on macOS only");
    }
    let Some(run) = Run::new(name) else { return };
    let voxlive = VoxLiveStandIn::serve();
    // The one screen: a stream, in a window, that leaves VoxLive's captions out.
    let screens = r#"{"format":"softpresenter-screens","version":1,"screens":[
        {"id":"6f0e1c52-8d1e-4d39-9f38-1a2b3c4d5e01","name":"Stream","output":"window","look":{"voxlive":false}}]}"#;
    std::fs::create_dir_all(&run.data).expect("the copy's data folder");
    std::fs::write(run.data.join("screens.json"), screens).expect("the screens' file");
    let copy = run.start(&[("SOFTPRESENTER_VOXLIVE_API", &voxlive.api())]);
    let said = run.sp_with_input(&["voxlive", "connect"], Some("vxk_test_0123456789abcdef"));
    assert!(said.ok, "{}{}", said.text, run.context());
    let began = Instant::now();
    while copy.ok(&["voxlive"]).data["screens"] != 1 {
        assert!(began.elapsed() < Duration::from_secs(20), "VoxLive's screen wasn't found{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    // The captions on screen: the stream leaves them out, so nothing opens the live display.
    copy.ok(&["voxlive", "show", "1"]);
    std::thread::sleep(Duration::from_secs(3));
    assert_eq!(voxlive.live_display_asked(), 0, "the live display was opened{}", run.context());
    // The switch turned on with the captions up: opened at once. Not waited for on the computers
    // the automatic checks run on, whose web view may not load a page in time, or at all.
    if std::env::var_os("GITHUB_ACTIONS").is_some() || std::env::var_os("CI").is_some() {
        say_skipped(
            &format!("{name}: the live display opened once a screen shows the captions"),
            "a web page isn't waited for on the computers of the automatic checks",
        );
        copy.quit().assert_clean(&run);
        return;
    }
    copy.ok(&["screen", "Stream", "voxlive", "on"]);
    let began = Instant::now();
    while voxlive.live_display_asked() == 0 {
        assert!(began.elapsed() < Duration::from_secs(15), "the live display wasn't opened{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    copy.quit().assert_clean(&run);
}

/// VoxLive's captions taken off the screens and put back start fresh, with none of the earlier
/// lines: their live display is closed as soon as they leave every screen (it isn't asked for
/// again meanwhile), and put back it is a new page, opened anew. The log says what put them on.
/// Web pages on slides are opened on macOS only.
#[test]
fn voxlive_put_back_on_screen_starts_a_fresh_page() {
    let name = "voxlive_put_back_on_screen_starts_a_fresh_page";
    if !cfg!(target_os = "macos") {
        return say_skipped(name, "web pages on slides are opened on macOS only");
    }
    if std::env::var_os("GITHUB_ACTIONS").is_some() || std::env::var_os("CI").is_some() {
        return say_skipped(name, "a web page isn't waited for on the computers of the automatic checks");
    }
    let Some(run) = Run::new(name) else { return };
    let voxlive = VoxLiveStandIn::serve();
    // The one screen, in a window, shows VoxLive's captions.
    let screens = r#"{"format":"softpresenter-screens","version":1,"screens":[
        {"id":"6f0e1c52-8d1e-4d39-9f38-1a2b3c4d5e02","name":"Main","output":"window"}]}"#;
    std::fs::create_dir_all(&run.data).expect("the copy's data folder");
    std::fs::write(run.data.join("screens.json"), screens).expect("the screens' file");
    let copy = run.start(&[("SOFTPRESENTER_VOXLIVE_API", &voxlive.api())]);
    let said = run.sp_with_input(&["voxlive", "connect"], Some("vxk_test_0123456789abcdef"));
    assert!(said.ok, "{}{}", said.text, run.context());
    let began = Instant::now();
    while copy.ok(&["voxlive"]).data["screens"] != 1 {
        assert!(began.elapsed() < Duration::from_secs(20), "VoxLive's screen wasn't found{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    let asked_for = |count: usize, what: &str| {
        let began = Instant::now();
        while voxlive.live_display_asked() < count {
            assert!(began.elapsed() < Duration::from_secs(15), "{what}{}", run.context());
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let logged = |words: &str, what: &str| {
        let began = Instant::now();
        while !run.log().contains(words) {
            assert!(began.elapsed() < Duration::from_secs(10), "{what}{}", run.context());
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    copy.ok(&["voxlive", "show", "1"]);
    asked_for(1, "the live display wasn't opened");
    logged("[voxlive] on screen: Spanish \u{b7} ES, by sp", "the log doesn't say what put it on");
    std::thread::sleep(Duration::from_secs(1));
    // Taken off: closed at once, its window with it.
    copy.ok(&["clear", "slide"]);
    logged("VoxLive's live display left every screen: closed", "the live display wasn't closed");
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(voxlive.live_display_asked(), 1, "nothing asked for it again meanwhile{}", run.context());
    // Put back: a new page.
    copy.ok(&["voxlive", "show", "1"]);
    asked_for(2, "put back, the live display wasn't opened anew");
    copy.quit().assert_clean(&run);
}

/// The first slide shown whose theme has a picture behind the words goes on every screen by
/// its transition, NDI and DeckLink included, as every slide after it does. The screens' thread
/// reads such a picture the first time a slide needs it, on a thread of its own, and is told
/// when it is there; that word used to have every screen drawn whole at once, which ended the
/// dissolve just begun: the slide cut on, on the windows and on NDI and DeckLink alike (seen at
/// a church, on its livestream, after each fresh start, with the start-up announcements playing
/// until that slide took them off).
#[test]
fn the_first_slide_with_a_pictured_theme_dissolves_onto_decklink_too() {
    let name = "the_first_slide_with_a_pictured_theme_dissolves_onto_decklink_too";
    let Some(run) = Run::new(name) else { return };
    // The room's screen in a window, and a livestream on a (pretend) DeckLink output.
    let screens = r#"{"format":"softpresenter-screens","version":1,"screens":[
        {"id":"6f0e1c52-8d1e-4d39-9f38-1a2b3c4d5e11","name":"Room","output":"window"},
        {"id":"6f0e1c52-8d1e-4d39-9f38-1a2b3c4d5e12","name":"Stream",
         "output":{"decklink":{"device":"Pretend DeckLink (1)","mode":"1080p29.97"}}}]}"#;
    std::fs::create_dir_all(&run.data).expect("the copy's data folder");
    std::fs::write(run.data.join("screens.json"), screens).expect("the screens' file");
    let decklink = [("SOFTPRESENTER_PRETEND_DECKLINK", "1")];
    let copy = run.start(&decklink);
    // A computer that draws in software takes seconds over one picture (GitHub's Windows
    // runners: one picture in a dissolve of 5.6 s), so a dissolve can't reach DeckLink step by
    // step there.
    if draws_in_software(&copy) {
        say_skipped(name, "this computer draws in software, too slowly for a dissolve to have steps");
        copy.quit().assert_clean(&run);
        return;
    }
    copy.ok(&["theme", "duplicate", "Built-in", "as", "Pictured"]);
    copy.ok(&["song", "new", "First", "--words", "[Verse 1]\nFirst words\n\nSecond words"]);
    copy.ok(&["song", "theme", "First", "Pictured"]);
    copy.ok(&["song", "new", "Notices", "--words", "[Verse 1]\nWelcome"]);
    copy.quit().assert_clean(&run);

    // The theme's templates get a picture behind the words: a big one, so reading it takes a
    // moment, as a photo does.
    let picture = run.file("behind.png");
    let noise = image::RgbImage::from_fn(1920, 1080, |x, y| {
        let n = (x.wrapping_mul(2_654_435_761) ^ y.wrapping_mul(40_503)).wrapping_mul(2_246_822_519);
        image::Rgb([(n >> 24) as u8, (n >> 16) as u8, (n >> 8) as u8])
    });
    noise.save_with_format(&picture, image::ImageFormat::Png).expect("the picture");
    let themes = run.data.join("Themes");
    let file = std::fs::read_dir(&themes)
        .expect("the themes' folder")
        .flatten()
        .map(|entry| entry.path())
        .find(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains("\"Pictured\"")))
        .unwrap_or_else(|| panic!("the Pictured theme's file{}", run.context()));
    let mut theme: Value = serde_json::from_str(&std::fs::read_to_string(&file).expect("the theme")).expect("JSON");
    for (at, template) in theme["theme"]["templates"].as_array_mut().expect("templates").iter_mut().enumerate() {
        let object = serde_json::json!({
            "id": format!("6f0e1c52-8d1e-4d39-9f38-1a2b3c4d5f{at:02}"),
            "name": "Behind",
            "frame": {"x": 0.0, "y": 0.0, "w": 1920.0, "h": 1080.0},
            "kind": "image",
            "file": picture.to_string_lossy(),
            "fit": "fill"
        });
        template["objects"] = serde_json::json!([object]);
    }
    std::fs::write(&file, serde_json::to_string_pretty(&theme).expect("JSON")).expect("the theme's file");

    // A fresh start, with the announcements playing (a song in the built-in theme) and the
    // livestream's output playing; then the first slide, which takes them off.
    let copy = run.start(&decklink);
    let began = Instant::now();
    while !copy.ok(&["screens"]).text.contains("Stream: Playing") {
        assert!(began.elapsed() < Duration::from_secs(20), "the DeckLink output didn't start{}", run.context());
        std::thread::sleep(Duration::from_millis(100));
    }
    copy.ok(&["announce", "Notices"]);
    std::thread::sleep(Duration::from_secs(2));
    copy.ok(&["go", "First"]);
    copy.assert_live("First", 1);
    // Its dissolve runs to its end on the window and on DeckLink (said in the log once it has).
    let dissolve = || {
        let log = run.log();
        let after = log.split_once("[live] First slide 1").map(|(_, after)| after.to_owned())?;
        after.lines().find(|line| line.contains("[output] A Dissolve fade")).map(str::to_owned)
    };
    let began = Instant::now();
    let line = loop {
        if let Some(line) = dissolve() {
            break line;
        }
        assert!(
            began.elapsed() < Duration::from_secs(10),
            "the first slide didn't dissolve on: no fade ran to its end{}",
            run.context()
        );
        std::thread::sleep(Duration::from_millis(100));
    };
    let to_decklink = line
        .split("; ")
        .find_map(|part| part.strip_suffix(" of its pictures went to NDI and DeckLink"))
        .and_then(|count| count.parse::<u32>().ok());
    assert!(
        to_decklink.is_some_and(|count| count >= 2),
        "the dissolve reached DeckLink step by step, not as one picture: {line}{}",
        run.context()
    );
    copy.quit().assert_clean(&run);
}

/// Whether the timer of that name runs, by `status`.
fn timer_runs(status: &Value, name: &str) -> bool {
    status["timers"].as_array().into_iter().flatten().any(|timer| timer["name"] == name && timer["running"] == true)
}

/// A slide does what was put on it when it goes on screen: it starts the timer dropped on it
/// (the slide's own Start action) and runs the macro dropped on it (the macro's steps, as the
/// macro is then). Put on screen again while it is already there, it does nothing again; gone to
/// from another slide, it does. All of it is in the song's file, so it is there after a restart,
/// and each can be taken off by itself.
#[test]
fn a_slide_starts_its_timer_and_runs_its_macro_when_it_goes_on_screen() {
    let Some(run) = Run::new("a_slide_starts_its_timer_and_runs_its_macro_when_it_goes_on_screen") else { return };
    let copy = run.start(&[]);
    let words = song_text(&[("Verse 1", "First lines"), ("Chorus", "Second lines"), ("Verse 2", "Third lines")]);
    copy.ok(&["song", "new", "Alpha", "--words", &words]);
    copy.ok(&["timer", "new", "Sermon", "up"]);
    copy.ok(&["timer", "new", "Walk-in", "countdown", "5:00"]);
    copy.ok(&["message", "new", "Phones", "Please silence your phone"]);
    copy.ok(&["macro", "new", "Opening"]);
    copy.ok(&["macro", "add", "Opening", "show", "message", "Phones"]);

    let said = copy.ok(&["slide", "timer", "Alpha", "1", "Sermon"]);
    assert!(said.text.contains("starts the timer Sermon when it goes on screen"), "{}", said.text);
    let said = copy.ok(&["slide", "macro", "Alpha", "2", "Opening"]);
    assert!(said.text.contains("runs the macro Opening when it goes on screen"), "{}", said.text);
    let again = copy.ok(&["slide", "macro", "Alpha", "2", "Opening"]);
    assert!(again.text.contains("already"), "asked twice, it still runs it once: {}", again.text);
    let second = copy.ok(&["slide", "Alpha", "2"]);
    assert_eq!(second.data["macros"], serde_json::json!(["Opening"]), "{}", second.text);
    assert_eq!(second.data["actions"], serde_json::json!(["Run Macro: Opening"]), "{}", second.text);
    let first = copy.ok(&["slide", "Alpha", "1"]);
    assert_eq!(first.data["actions"], serde_json::json!(["Start Timer: Sermon"]), "{}", first.text);
    // Songs called Timer and Macro are read by `slide SONG N` as any song is: those words
    // change a slide only with a song, a slide and a timer or macro after them.
    for title in ["Timer", "Macro"] {
        copy.ok(&["song", "new", title, "--words", &song_text(&[("Verse 1", &format!("{title} lines"))])]);
        let read = copy.ok(&["slide", title, "1"]);
        assert_eq!((read.data["song"].as_str(), read.data["slide"].as_u64()), (Some(title), Some(1)), "{}", read.text);
        assert!(read.text.contains(&format!("{title} lines")), "{}", read.text);
    }
    copy.ok(&["slide", "timer", "Timer", "1", "Sermon"]);
    assert_eq!(copy.ok(&["slide", "Timer", "1"]).data["actions"], serde_json::json!(["Start Timer: Sermon"]));
    copy.ok(&["slide", "timer", "Timer", "1", "none"]);
    // A step added to the macro after it was put on the slide is run too: the slide runs the
    // macro, not a copy of its steps.
    copy.ok(&["macro", "add", "Opening", "start", "timer", "Walk-in"]);
    let status = copy.status();
    assert!(!timer_runs(&status, "Sermon") && !timer_runs(&status, "Walk-in"), "nothing runs yet: {status}");
    assert!(status["message"].is_null(), "{status}");

    // The first slide goes on screen: its timer starts. Nothing of the second slide's happens.
    const SOON: Duration = Duration::from_secs(10);
    copy.ok(&["go", "Alpha", "1"]);
    let status = copy.wait_for("the first slide's timer to start", SOON, |status| timer_runs(status, "Sermon"));
    assert!(!timer_runs(&status, "Walk-in") && status["message"].is_null(), "{status}");
    // Put on screen again while it is there (as a click on it does), it does nothing again: a
    // timer stopped by hand meanwhile stays stopped.
    copy.ok(&["timer", "stop", "Sermon"]);
    copy.ok(&["go", "Alpha", "1"]);
    copy.ok(&["go", "Alpha", "1"]);
    std::thread::sleep(Duration::from_millis(700));
    assert!(!timer_runs(&copy.status(), "Sermon"), "a slide already on screen doesn't do its actions again");

    // The second slide: the macro's steps run, the one added since too.
    copy.ok(&["go", "Alpha", "2"]);
    let status = copy.wait_for("the second slide's macro to run", SOON, |status| {
        timer_runs(status, "Walk-in") && !status["message"].is_null()
    });
    assert!(!timer_runs(&status, "Sermon"), "{status}");
    // Back on the first slide, from another: it starts its timer again.
    copy.ok(&["go", "Alpha", "1"]);
    copy.wait_for("the first slide's timer to start again", SOON, |status| timer_runs(status, "Sermon"));

    // Kept in the song's file: there after a restart, and each taken off by itself.
    copy.quit().assert_clean(&run);
    let file = song_file_with(&run.data, "First lines").expect("Alpha's file");
    assert!(file.contains(r#""version": 1"#), "a file an older build still opens: {file}");
    assert!(file.contains(r#""macros": ["#) && file.contains(r#""do": "timer""#), "{file}");
    let copy = run.start(&[]);
    assert_eq!(copy.ok(&["slide", "Alpha", "2"]).data["macros"], serde_json::json!(["Opening"]));
    assert_eq!(copy.ok(&["slide", "Alpha", "1"]).data["actions"], serde_json::json!(["Start Timer: Sermon"]));
    copy.ok(&["slide", "macro", "Alpha", "2", "Opening", "off"]);
    copy.ok(&["slide", "timer", "Alpha", "1", "none"]);
    for slide in ["1", "2"] {
        let facts = copy.ok(&["slide", "Alpha", slide]);
        assert_eq!(facts.data["actions"], serde_json::json!([]), "{}", facts.text);
    }
    copy.ok(&["timer", "reset", "Sermon"]);
    copy.ok(&["go", "Alpha", "2"]);
    copy.ok(&["go", "Alpha", "1"]);
    std::thread::sleep(Duration::from_millis(700));
    let status = copy.status();
    assert!(!timer_runs(&status, "Sermon") && !timer_runs(&status, "Walk-in"), "taken off, nothing starts: {status}");
    copy.quit().assert_clean(&run);
}

/// A slide's own Start starts its timer when the slide goes on screen as the timer's Start does,
/// except that one that has finished begins again from the top: a countdown that has reached
/// zero begins again; a timer stopped by hand goes on from where it stopped (as a song's Start
/// Timer action always did); a timer that is counting is left to count.
#[test]
fn a_slide_starts_a_finished_timer_from_the_top_and_lets_a_stopped_or_running_one_go_on() {
    let name = "a_slide_starts_a_finished_timer_from_the_top_and_lets_a_stopped_or_running_one_go_on";
    let Some(run) = Run::new(name) else { return };
    let copy = run.start(&[]);
    copy.ok(&["song", "new", "Alpha", "--words", &song_text(&[("Verse 1", "First lines"), ("Chorus", "Second")])]);
    copy.ok(&["timer", "new", "Short", "countdown", "0:03"]);
    copy.ok(&["timer", "new", "Sermon", "up"]);
    copy.ok(&["slide", "timer", "Alpha", "1", "Short"]);
    copy.ok(&["slide", "timer", "Alpha", "1", "Sermon"]);
    const SOON: Duration = Duration::from_secs(10);
    // What a timer shows, in seconds.
    let shows = |status: &Value, name: &str| -> u64 {
        let timer = status["timers"].as_array().into_iter().flatten().find(|timer| timer["name"] == name);
        let text = timer.and_then(|timer| timer["shows"].as_str()).unwrap_or_else(|| panic!("{name} in {status}"));
        text.split(':').fold(0, |all, part| all * 60 + part.parse::<u64>().unwrap_or_else(|_| panic!("{text}")))
    };
    copy.ok(&["go", "Alpha", "1"]);
    copy.wait_for("both timers to start", SOON, |status| timer_runs(status, "Short") && timer_runs(status, "Sermon"));
    // The countdown reaches zero; the count up has counted a few seconds by then.
    copy.wait_for("the countdown to end", SOON, |status| shows(status, "Short") == 0);
    std::thread::sleep(Duration::from_millis(1200));
    let before = shows(&copy.status(), "Sermon");
    assert!(before >= 3, "the count up has been counting: {before}");
    // The slide goes on again, from another: the finished countdown begins again from the top,
    // and the count up, still counting, is left alone.
    copy.ok(&["go", "Alpha", "2"]);
    copy.ok(&["go", "Alpha", "1"]);
    let status = copy.wait_for("the countdown to begin again", SOON, |status| shows(status, "Short") > 0);
    assert!(timer_runs(&status, "Short") && shows(&status, "Short") >= 2, "from the top: {status}");
    assert!(timer_runs(&status, "Sermon") && shows(&status, "Sermon") >= before, "left to count: {status}");
    // Stopped by hand, the count up goes on from where it stopped with the slide.
    copy.ok(&["timer", "stop", "Sermon"]);
    let stopped = shows(&copy.status(), "Sermon");
    assert!(stopped >= before, "it had counted on: {stopped}");
    copy.ok(&["go", "Alpha", "2"]);
    assert!(!timer_runs(&copy.status(), "Sermon"));
    copy.ok(&["go", "Alpha", "1"]);
    let status = copy.wait_for("the count up to go on", SOON, |status| timer_runs(status, "Sermon"));
    assert!(shows(&status, "Sermon") >= stopped, "from where it stopped, not from the top: {status}");
    copy.quit().assert_clean(&run);
}

/// A slide that goes on by itself (Go to Next, as a walk-in loop comes round) leaves a countdown
/// it starts that has reached zero at zero; put on by the operator, the same slide starts it
/// again from the top.
#[test]
fn a_slide_that_goes_on_by_itself_leaves_a_finished_countdown_at_zero() {
    let Some(run) = Run::new("a_slide_that_goes_on_by_itself_leaves_a_finished_countdown_at_zero") else { return };
    let copy = run.start(&[]);
    copy.ok(&["song", "new", "Alpha", "--words", &song_text(&[("Verse 1", "Welcome"), ("Chorus", "Countdown")])]);
    copy.ok(&["timer", "new", "Walk", "countdown", "0:02"]);
    copy.ok(&["slide", "timer", "Alpha", "2", "Walk"]);
    const SOON: Duration = Duration::from_secs(10);
    let shows = |status: &Value| -> u64 {
        let timer = status["timers"].as_array().into_iter().flatten().find(|timer| timer["name"] == "Walk");
        let text = timer.and_then(|timer| timer["shows"].as_str()).unwrap_or_else(|| panic!("Walk in {status}"));
        text.split(':').fold(0, |all, part| all * 60 + part.parse::<u64>().unwrap_or_else(|_| panic!("{text}")))
    };
    // The countdown runs to zero.
    copy.ok(&["timer", "start", "Walk"]);
    copy.wait_for("the countdown to end", SOON, |status| shows(status) == 0);
    // The first slide goes on to the second by itself after a second: the countdown stays at zero.
    copy.ok(&["slide", "go-next", "Alpha", "1", "1"]);
    copy.ok(&["go", "Alpha", "1"]);
    copy.wait_for("the second slide to go on by itself", SOON, |status| status["live"]["slide"] == 2);
    std::thread::sleep(Duration::from_millis(800));
    let status = copy.status();
    assert_eq!(shows(&status), 0, "left at zero: {status}{}", run.context());
    // Put on by the operator, from the first slide, it begins again from the top.
    copy.ok(&["slide", "go-next", "Alpha", "1", "none"]);
    copy.ok(&["go", "Alpha", "1"]);
    copy.ok(&["go", "Alpha", "2"]);
    let status = copy.wait_for("the countdown to begin again", SOON, |status| shows(status) > 0);
    assert!(timer_runs(&status, "Walk"), "{status}");
    copy.quit().assert_clean(&run);
}

/// Slides that set each other going through their macros stop after a few steps, and the log
/// says so once: Alpha's first slide runs a macro that goes to Beta, whose first slide runs a
/// macro that goes back to Alpha. Neither the show nor `sp` is held up, and the next slide put
/// on screen by hand works as ever.
#[test]
fn slides_whose_macros_set_each_other_going_stop_and_the_log_says_so_once() {
    let Some(run) = Run::new("slides_whose_macros_set_each_other_going_stop_and_the_log_says_so_once") else { return };
    let copy = run.start(&[]);
    for title in ["Alpha", "Beta"] {
        let words = song_text(&[("Verse 1", &format!("{title} first")), ("Chorus", &format!("{title} second"))]);
        copy.ok(&["song", "new", title, "--words", &words]);
    }
    copy.ok(&["macro", "new", "ToBeta"]);
    copy.ok(&["macro", "add", "ToBeta", "song", "Beta"]);
    copy.ok(&["macro", "new", "ToAlpha"]);
    copy.ok(&["macro", "add", "ToAlpha", "song", "Alpha"]);
    copy.ok(&["slide", "macro", "Alpha", "1", "ToBeta"]);
    copy.ok(&["slide", "macro", "Beta", "1", "ToAlpha"]);
    let stopped = || run.log().lines().filter(|line| line.contains("stopped a chain of slides")).count();
    assert_eq!(stopped(), 0);

    copy.ok(&["go", "Alpha", "1"]);
    let began = Instant::now();
    while stopped() == 0 {
        assert!(began.elapsed() < Duration::from_secs(10), "the chain was never stopped{}", run.context());
        std::thread::sleep(Duration::from_millis(50));
    }
    // It has stopped for good: the same slide stays on screen, and nothing more is said.
    let rests = copy.live();
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(copy.live(), rests, "the show rests where the chain stopped{}", run.context());
    assert_eq!(stopped(), 1, "said once{}", run.context());
    let log = run.log();
    let went = log.lines().filter(|line| line.contains("[live] ")).count();
    assert!(went <= 5, "a few slides went on screen, not slide after slide without end ({went}){}", run.context());

    // A macro that goes to its own slide's song runs once and ends there: the slide is on
    // screen already, so it doesn't go on again.
    copy.ok(&["macro", "new", "Stay"]);
    copy.ok(&["macro", "add", "Stay", "song", "Alpha"]);
    copy.ok(&["slide", "macro", "Alpha", "1", "none"]);
    copy.ok(&["slide", "macro", "Beta", "1", "none"]);
    copy.ok(&["slide", "macro", "Alpha", "1", "Stay"]);
    copy.ok(&["go", "Beta", "2"]);
    copy.ok(&["go", "Alpha", "1"]);
    std::thread::sleep(Duration::from_millis(700));
    copy.assert_live("Alpha", 1);
    assert_eq!(stopped(), 1, "no chain there to stop{}", run.context());
    // And the show goes on by hand as ever.
    copy.ok(&["go", "Alpha", "2"]);
    copy.assert_live("Alpha", 2);
    copy.quit().assert_clean(&run);
}

#[test]
fn song_report_counts_live_playlist_items_and_reprises_only() {
    let Some(run) = Run::new("song_report_counts_live_playlist_items_and_reprises_only") else { return };
    let pictures = run.file("Picture Deck");
    std::fs::create_dir(&pictures).unwrap();
    write_png(&pictures.join("Picture.png"), [30, 90, 200]);

    let copy = run.start(&[]);
    copy.ok(&["settings", "set", "ccli_licence=12345"]);
    copy.ok(&["song", "new", "River", "--words", "[Verse 1]\nThe river\n\n[Chorus]\nThe water"]);
    copy.ok(&["song", "info", "River", "author=River Writer", "publisher=River Press", "year=2020", "ccli=4321"]);
    copy.ok(&["song", "new", "Morning", "--words", "A new morning"]);
    copy.ok(&["song", "import", &pictures.to_string_lossy()]);
    copy.wait_for("the picture deck imported", Duration::from_secs(15), |_| {
        copy.ok(&["songs"]).text.contains("Picture Deck")
    });
    copy.ok(&["bible", "rows", "KJV"]);
    copy.ok(&["playlist", "new", "Sunday"]);
    for song in ["River", "River", "Morning", "Picture Deck"] {
        copy.ok(&["playlist", "add", song, "to", "Sunday"]);
    }
    copy.ok(&["playlist", "passage", "John 3:16-17", "in", "Sunday"]);

    let path = run.data.join("song-uses.jsonl");
    copy.ok(&["playlist", "go", "1", "in", "Sunday"]);
    copy.ok(&["view", "edit"]);
    copy.ok(&["slide", "River", "1"]);
    assert!(copy.status()["live"].is_null(), "the editor and the preview left the screens alone");
    assert!(!path.exists(), "no use was recorded");
    copy.ok(&["view", "service"]);
    copy.ok(&["go", "River", "1"]);
    assert!(!path.exists(), "a direct library show is outside the report");
    copy.ok(&["clear", "slide"]);
    copy.ok(&["test", "bars"]);
    copy.ok(&["playlist", "go", "1", "1", "in", "Sunday"]);
    assert!(!path.exists(), "the audience sees the test pattern");
    copy.ok(&["clear", "slide"]);
    copy.ok(&["test", "off"]);
    copy.ok(&["audience", "off"]);
    copy.ok(&["playlist", "go", "1", "1", "in", "Sunday"]);
    assert!(!path.exists(), "the live slide was only in the preview");
    copy.ok(&["clear", "slide"]);
    copy.ok(&["audience", "on"]);

    copy.ok(&["playlist", "go", "1", "1", "in", "Sunday"]);
    copy.ok(&["playlist", "go", "1", "2", "in", "Sunday"]);
    copy.ok(&["clear", "slide"]);
    copy.ok(&["playlist", "go", "1", "1", "in", "Sunday"]);
    assert_eq!(std::fs::read_to_string(&path).unwrap().lines().count(), 1);
    // The reprise can start on the very slide already on screen.
    copy.ok(&["playlist", "go", "2", "1", "in", "Sunday"]);
    copy.ok(&["playlist", "go", "3", "1", "in", "Sunday"]);
    copy.ok(&["playlist", "go", "4", "1", "in", "Sunday"]);
    copy.ok(&["playlist", "go", "5", "1", "in", "Sunday"]);

    let report = copy.ok(&["songs", "report"]);
    assert_eq!(report.text, "River: 2 (4321)\nMorning: 1 (no CCLI number)");
    let future = copy.ok(&["songs", "report", "--from", "9999-12-31", "--to", "9999-12-31"]);
    assert_eq!(future.text, "No song uses in this range.");
    let saved = std::fs::read_to_string(path).unwrap();
    let uses: Vec<Value> = saved.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
    assert_eq!(uses.len(), 3, "{uses:?}");
    assert_ne!(uses[0]["item"], uses[1]["item"], "{uses:?}");
    assert_eq!(uses[0]["playlist"], "Sunday");
    assert_eq!(uses[0]["authors"], "River Writer");
    assert!(uses[0]["copyright"].as_str().unwrap().contains("© 2020 River Press"));
    assert!(uses[0]["shown_at"].as_str().unwrap().parse::<jiff::Timestamp>().is_ok());
    let mut cli = run.program();
    cli.args(["songs", "report", "--csv"]);
    let (status, stdout, stderr, _) = run_to_end(cli, None, COMMAND_WITHIN);
    assert!(status.is_some_and(|status| status.success()), "{stderr}");
    assert_eq!(
        stdout.lines().collect::<Vec<_>>(),
        [
            "# CCLI licence number: 12345",
            "Title,CCLI Song #,Authors,Count",
            "\"River\",\"4321\",\"River Writer\",2",
            "\"Morning\",\"no CCLI number\",\"\",1",
        ]
    );
    copy.quit().assert_clean(&run);
}

/// The Backdrop: one picture that stands where the audience screens would be black. Set with
/// `sp backdrop set` from the media bin or from a file, it is named by `status` while nothing
/// is on screen, media goes over it and Clear All comes back to it (the first screen's picture
/// is taken then), it keeps a copy of its own, a change of picture is undone, and it is there
/// at the next start with Always Stays Up on and gone with it off. With its copy gone at a
/// start the screens are black, said once.
#[test]
fn the_backdrop_stands_where_the_screens_would_be_black_and_is_kept_or_forgotten_as_set() {
    let name = "the_backdrop_stands_where_the_screens_would_be_black_and_is_kept_or_forgotten_as_set";
    let Some(run) = Run::new(name) else { return };
    let (red, blue, green, notes) =
        (run.file("Red.png"), run.file("Blue.png"), run.file("Green.png"), run.file("Notes.txt"));
    write_png(&red, [220, 20, 20]);
    write_png(&blue, [30, 90, 200]);
    write_png(&green, [20, 200, 40]);
    std::fs::write(&notes, "not a picture").expect("the notes");
    // The copies the app keeps for the backdrop, by their names.
    let copies = || -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(run.data.join("Backdrop"))
            .map(|entries| entries.flatten().map(|entry| entry.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        names.sort();
        names
    };
    let prefs = || -> Value {
        serde_json::from_str(&std::fs::read_to_string(run.data.join("preferences.json")).expect("the settings"))
            .expect("the settings read")
    };

    let copy = run.start(&[]);
    copy.ok(&["media", "add", &red.to_string_lossy(), &blue.to_string_lossy()]);
    let none = copy.ok(&["backdrop"]);
    assert!(none.data["backdrop"].is_null() && none.text.starts_with("No backdrop"), "{}", none.text);
    assert!(copy.status()["backdrop"].is_null());
    // Set from the media bin, by its name: nothing is on screen still, and it is named.
    let set = copy.ok(&["backdrop", "set", "red"]);
    assert!(set.text.starts_with("Red is the backdrop"), "{}", set.text);
    let status = copy.ok(&["status"]);
    assert!(status.text.starts_with("Nothing is on screen."), "{}", status.text);
    assert!(status.text.lines().any(|line| line == "Backdrop: Red"), "{}", status.text);
    assert_eq!(status.data["backdrop"]["name"], "Red");
    assert_eq!(status.data["backdrop"]["missing"], false);
    assert!(status.data["live"].is_null() && status.data["media"].is_null(), "{}", status.data);
    // It keeps a copy of its own, under a name of its own.
    let first = copies();
    assert_eq!(first.len(), 1, "{first:?}");
    assert!(first[0].ends_with(".png") && !first[0].starts_with("Red"), "{first:?}");
    // Media goes over it, and Clear All comes back to it.
    copy.ok(&["media", "show", "blue"]);
    let over = copy.status();
    assert_eq!((&over["media"], &over["backdrop"]["name"]), (&Value::from("Blue.png"), &Value::from("Red")));
    copy.ok(&["clear", "all"]);
    let cleared = copy.status();
    assert!(cleared["media"].is_null() && cleared["backdrop"]["name"] == "Red", "{cleared}");
    // Its size and whether it stays, by themselves.
    copy.ok(&["backdrop", "set", "--fit", "--no-keep"]);
    let now = copy.ok(&["backdrop"]).data["backdrop"].clone();
    assert_eq!(
        (&now["name"], &now["size"], &now["keep"]),
        (&Value::from("Red"), &Value::from("fit"), &Value::from(false))
    );
    // A file from this computer: it is the backdrop without going into the bin, and the size and
    // whether it stays are kept.
    copy.ok(&["backdrop", "set", &green.to_string_lossy()]);
    let now = copy.ok(&["backdrop"]).data["backdrop"].clone();
    assert_eq!(
        (&now["name"], &now["size"], &now["keep"]),
        (&Value::from("Green"), &Value::from("fit"), &Value::from(false))
    );
    assert!(!copy.ok(&["media"]).text.contains("Green"), "the file didn't go into the bin");
    assert_eq!(copies().len(), 2, "the copy before is kept, for Undo, until the app quits");
    // Undo takes the change back, and Redo makes it again.
    copy.ok(&["undo"]);
    assert_eq!(copy.status()["backdrop"]["name"], "Red");
    copy.ok(&["redo"]);
    assert_eq!(copy.status()["backdrop"]["name"], "Green");
    copy.ok(&["undo"]);
    assert_eq!(copy.status()["backdrop"]["name"], "Red");
    // Pictures only, and only what is there.
    copy.refused(&["backdrop", "set", &notes.to_string_lossy()], "not a picture");
    copy.refused(&["backdrop", "set", "no such picture"], "");
    copy.refused(&["backdrop", "frob"], "backdrop has no frob");
    assert_eq!(copy.status()["backdrop"]["name"], "Red", "a refusal leaves the backdrop as it was");
    copy.ok(&["backdrop", "set", "--keep", "--fill"]);
    copy.quit().assert_clean(&run);
    // Kept: the settings name it, and only its own copy is left.
    let kept = prefs();
    assert_eq!((&kept["backdrop"]["name"], &kept["backdrop"]["keep"]), (&Value::from("Red.png"), &Value::from(true)));
    assert_eq!(copies(), first, "the copies of pictures no longer the backdrop went at the quit");

    // The next start has it. Testing aid: SOFTPRESENTER_CAPTURE_OUTPUT saves the first screen's
    // picture once, this long after the screens first drew: here after the blue picture was
    // shown and Clear All took it off, with only the backdrop up.
    let on_screen = run.file("on-screen.png");
    let copy = run.start(&[
        ("SOFTPRESENTER_CAPTURE_OUTPUT", &on_screen.to_string_lossy()),
        ("SOFTPRESENTER_CAPTURE_OUTPUT_AFTER", "4"),
    ]);
    assert_eq!(copy.status()["backdrop"]["name"], "Red", "it is there again{}", run.context());
    copy.ok(&["media", "show", "blue"]);
    assert_eq!(copy.status()["media"], "Blue.png");
    copy.ok(&["clear", "all"]);
    // On a computer too slow to get this far in time, the picture was taken with the blue one up.
    let taken_too_soon = on_screen.exists();
    let status = copy.ok(&["status"]);
    assert!(status.text.starts_with("Nothing is on screen."), "{}", status.text);
    assert_eq!(status.data["backdrop"]["missing"], false, "{}", status.data);
    let asked = Instant::now();
    while !on_screen.exists() && asked.elapsed() < Duration::from_secs(30) {
        std::thread::sleep(Duration::from_millis(100));
    }
    if on_screen.exists() && !taken_too_soon {
        // Read once written in full.
        std::thread::sleep(Duration::from_millis(300));
        let shown = image::open(&on_screen).expect("the picture of the screen").to_rgb8();
        let [r, g, b] = shown.get_pixel(shown.width() / 2, shown.height() / 2).0;
        assert!(
            r > 150 && g < 90 && b < 90,
            "after Clear All the screen's middle was {r},{g},{b}, not the red backdrop's{}",
            run.context()
        );
    } else {
        say_skipped(
            &format!("{name}: what the screens show after Clear All"),
            "this computer was too slow for the screen's picture to be taken at the right moment",
        );
    }
    // With Always Stays Up off it goes with the quit: the settings say nothing of it, and its
    // copy is deleted.
    copy.ok(&["backdrop", "set", "--no-keep"]);
    copy.quit().assert_clean(&run);
    assert!(prefs().get("backdrop").is_none(), "{}", prefs());
    assert_eq!(copies(), Vec::<String>::new());

    // The start after has none. Set again, and kept.
    let copy = run.start(&[]);
    assert!(copy.status()["backdrop"].is_null());
    copy.ok(&["backdrop", "set", "red"]);
    assert_eq!(copy.ok(&["backdrop"]).data["backdrop"]["keep"], true, "a new backdrop always stays up");
    copy.quit().assert_clean(&run);
    let kept = copies();
    assert_eq!(kept.len(), 1, "{kept:?}");

    // Its copy gone at a start: the screens are black, status and the log say so (the log once),
    // and nothing else is wrong.
    std::fs::remove_file(run.data.join("Backdrop").join(&kept[0])).expect("the copy deleted");
    let copy = run.start(&[]);
    let missing = copy.wait_for("the missing picture to be noticed", Duration::from_secs(20), |status| {
        status["backdrop"]["missing"] == true
    });
    assert_eq!(missing["backdrop"]["name"], "Red");
    let status = copy.ok(&["status"]);
    assert!(status.text.starts_with("Nothing is on screen."), "{}", status.text);
    assert!(
        status.text.contains("Backdrop: Red (its picture is missing, so the screens are black)"),
        "{}",
        status.text
    );
    copy.ok(&["media", "show", "blue"]);
    copy.ok(&["clear", "all"]);
    let this_start = run.log().rsplit("[start] SoftPresenter").next().unwrap_or_default().to_owned();
    assert_eq!(this_start.matches("The backdrop's picture is missing").count(), 1, "{this_start}");
    copy.ok(&["backdrop", "clear"]);
    assert!(copy.status()["backdrop"].is_null());
    copy.quit().assert_clean(&run);
    assert!(prefs().get("backdrop").is_none());
}

/// What a stand-in source answers to a request's target, before or after its songs changed: the
/// status line's end and the body.
type SourceAnswer = fn(&str, bool) -> (&'static str, Vec<u8>);

/// A stand-in for a source of songs (TimelyChurch, the song catalog) on a port of this computer,
/// whose songs change when `change` is called. It notes what it was asked for.
struct SourceStandIn {
    port: u16,
    changed: std::sync::Arc<std::sync::atomic::AtomicBool>,
    asked: std::sync::Arc<Mutex<Vec<String>>>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl SourceStandIn {
    fn serve(answer: SourceAnswer) -> SourceStandIn {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port for the stand-in");
        listener.set_nonblocking(true).expect("non-blocking");
        let port = listener.local_addr().expect("its port").port();
        let changed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let asked = std::sync::Arc::new(Mutex::new(Vec::new()));
        let (new, stopping, noted) = (changed.clone(), stop.clone(), asked.clone());
        let thread = std::thread::spawn(move || {
            while !stopping.load(Ordering::Relaxed) {
                let Ok((mut stream, _)) = listener.accept() else {
                    std::thread::sleep(Duration::from_millis(10));
                    continue;
                };
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut head = Vec::new();
                let mut byte = [0u8; 1];
                while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|n| n == 1) {
                    head.push(byte[0]);
                }
                let head = String::from_utf8_lossy(&head).into_owned();
                let length = head
                    .to_lowercase()
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:").and_then(|n| n.trim().parse::<usize>().ok()))
                    .unwrap_or(0);
                let _ = stream.read_exact(&mut vec![0u8; length.min(1 << 20)]);
                let target = head.split_whitespace().nth(1).unwrap_or("").to_owned();
                let newer = new.load(Ordering::Relaxed);
                let (mut status, mut body) = answer(&target, newer);
                // A song pack asked for again and not changed since is answered so, with no body.
                let mut tag = String::new();
                if target.ends_with(".qsp") && status == "200 OK" {
                    let version = if newer { "\"newer\"" } else { "\"first\"" };
                    tag = format!("ETag: {version}\r\n");
                    let has = |line: &str| line.to_lowercase().starts_with("if-none-match:") && line.contains(version);
                    if head.lines().any(has) {
                        (status, body) = ("304 Not Modified", Vec::new());
                    }
                }
                if let Ok(mut noted) = noted.lock() {
                    noted.push(target);
                }
                let length = body.len();
                let _ =
                    write!(stream, "HTTP/1.1 {status}\r\nConnection: close\r\n{tag}Content-Length: {length}\r\n\r\n");
                let _ = stream.write_all(&body);
            }
        });
        SourceStandIn { port, changed, asked, stop, thread: Some(thread) }
    }

    fn change(&self) {
        self.changed.store(true, Ordering::Relaxed);
    }

    /// How many times something ending so was asked for.
    fn asked_for(&self, ending: &str) -> usize {
        self.asked.lock().map_or(0, |asked| asked.iter().filter(|target| target.ends_with(ending)).count())
    }
}

impl Drop for SourceStandIn {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A church with one service of two songs. Every word in it was written for these tests.
fn church_answer(target: &str, changed: bool) -> (&'static str, Vec<u8>) {
    let at = if changed { "2026-11-24T08:00:00Z" } else { "2026-11-20T08:00:00Z" };
    let path = target.split('?').next().unwrap_or("");
    let json = |status: &'static str, value: Value| (status, value.to_string().into_bytes());
    if path.ends_with("/devices/pair") {
        let token = format!("tcw_demo{:036}", 1);
        return json(
            "201 Created",
            serde_json::json!({"token": token, "token_type": "Bearer", "device": {"id": 1, "label": "Test"},
                "church": {"id": 7, "name": "Demo Church"}, "scopes": ["worship:read"], "expires_after_idle_days": 90}),
        );
    }
    let songs = [(101, "Quiet Harbour"), (102, "Open Field")];
    if path.ends_with("/services") {
        let item = |(order, (id, title)): (usize, &(i32, &str))| {
            serde_json::json!({"order": order + 1, "type": "song", "title": title, "song_id": id,
                "arrangement_id": null, "arrangement": null, "key": "G", "capo": null, "notes": null,
                "worship_spot": null, "reference": null, "song_updated_at": at})
        };
        let items: Vec<Value> = songs.iter().enumerate().map(item).collect();
        // The app asks from today on.
        let query = target.split_once('?').map_or("", |(_, query)| query);
        let today = query.split('&').find_map(|part| part.strip_prefix("from=")).unwrap_or("");
        let service = |id: &str, name: &str| {
            serde_json::json!({"id": id, "type": "setlist", "name": name, "date": today, "time": "10:00",
                "event_id": null, "updated_at": at, "items": items})
        };
        let mut services = vec![service("setlist-501", "Sunday (Demo)")];
        if changed {
            services.push(service("setlist-502", "Evening (Demo)"));
        }
        return json(
            "200 OK",
            serde_json::json!({"from": today, "to": today, "next_cursor": null, "services": services}),
        );
    }
    let Some((id, title)) = songs.iter().find(|(id, _)| path.ends_with(&format!("/songs/{id}"))) else {
        return json("404 Not Found", serde_json::json!({"error": "not_found", "message": "Not found."}));
    };
    let line = if changed { "The newer line" } else { "The first line" };
    json(
        "200 OK",
        serde_json::json!({"id": id, "title": title, "artist": "Demo Writer", "composer": null,
            "authors": ["Demo Writer"], "ccli_number": null, "copyright_info": null, "default_key": "G", "key": "G",
            "bpm": null, "arrangement": {"id": id * 10, "name": "Default", "key": "G", "is_default": true},
            "arrangements": [{"id": id * 10, "name": "Default", "key": "G", "is_default": true}],
            "sections": [{"name": "Verse 1", "lines": [line]}], "sequence": ["Verse 1"], "translations": [],
            "updated_at": at}),
    )
}

/// The song catalog's pack of the same two songs (a zip of song files).
fn catalog_answer(target: &str, changed: bool) -> (&'static str, Vec<u8>) {
    if !target.ends_with("/uk.qsp") {
        return ("404 Not Found", Vec::new());
    }
    let line = if changed { "The newer line" } else { "The first line" };
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for title in ["Quiet Harbour", "Open Field"] {
        let section = |name: &str, words: &str| {
            format!("<section title=\"{name}\" capitalise=\"true\"><lyrics>{words}\n</lyrics></section>")
        };
        let words = section("Verse 1", &format!("{title} opens")) + &section("Verse 2", line);
        let song = format!("<song><title>{title}</title><author>Demo Writer</author><lyrics>{words}</lyrics></song>");
        zip.start_file(format!("uk/{title}.xml"), zip::write::SimpleFileOptions::default()).expect("a song file");
        zip.write_all(song.as_bytes()).expect("its words");
    }
    ("200 OK", zip.finish().expect("the pack").into_inner())
}

/// Waits for something to hold, a minute and a half at the most.
fn wait_for(run: &Run, what: &str, holds: &dyn Fn() -> bool) {
    let began = Instant::now();
    while !holds() {
        assert!(began.elapsed() < Duration::from_secs(90), "{what}{}", run.context());
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Whether a song's words hold these.
fn song_says(copy: &Copy<'_>, song: &str, words: &str) -> bool {
    copy.sp(&["song", "text", song]).text.contains(words)
}

/// A song of the person's own, whose Edit Words is opened to leave another song's.
fn import_own_song(run: &Run, copy: &Copy<'_>) {
    let own = run.file("Own Song.txt");
    std::fs::write(&own, song_text(&[("Verse 1", "Words of its own")])).expect("a song");
    copy.ok(&["song", "import", &own.to_string_lossy()]);
}

/// Pairs the copy with the stand-in church and waits for its two songs.
fn pair_with_the_church(run: &Run, copy: &Copy<'_>) {
    let mut pairing = run.program();
    pairing.args(["timelychurch", "connect"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    let mut pairing = pairing.spawn().expect("sp timelychurch connect");
    pairing.stdin.take().expect("its input").write_all(b"DEMO-2026\n").expect("the code");
    assert!(pairing.wait().expect("its end").success());
    wait_for(run, "the church's songs never came", &|| {
        ["Quiet Harbour", "Open Field"].iter().all(|song| song_says(copy, song, "The first line"))
    });
}

const TYPED: &str = "Typed and never finished";
const WORDS_TYPED: &str = "\n\n[Verse 9]\nTyped and never finished\n";

/// An update from TimelyChurch leaves a song alone while words typed for it wait in Edit Words,
/// open or left there without Done, as it does one open in the Edit view. After a quit they are
/// in the song, which the church's version is then only offered for. (The update went in, and the
/// quit then dropped the words left.) Checks meanwhile don't fetch the song again.
#[test]
fn a_timelychurch_update_waits_for_words_typed_in_edit_words() {
    for left in [true, false] {
        let Some(run) = Run::new("a_timelychurch_update_waits_for_words_typed_in_edit_words") else { return };
        let church = SourceStandIn::serve(church_answer);
        let address = format!("http://127.0.0.1:{}/api/v1/worship", church.port);
        let church_at = ("SOFTPRESENTER_TIMELYCHURCH_URL", address.as_str());
        let copy = run.start(&[church_at, ("SOFTPRESENTER_WORDS_TYPED", WORDS_TYPED)]);
        import_own_song(&run, &copy);
        pair_with_the_church(&run, &copy);
        copy.ok(&["view", "words", "Quiet Harbour"]);
        if left {
            copy.ok(&["view", "words", "Own Song"]);
        }
        church.change();
        copy.ok(&["timelychurch", "check"]);
        // The other song takes the update in the same pass.
        wait_for(&run, "the update never came", &|| song_says(&copy, "Open Field", "The newer line"));
        assert!(song_says(&copy, "Quiet Harbour", "The first line"), "left {left}: updated{}", run.context());
        // Two more checks while it waits.
        for _ in 0..2 {
            let lists = || church.asked.lock().map_or(0, |all| all.iter().filter(|t| t.contains("/services")).count());
            let before = lists();
            copy.ok(&["timelychurch", "check"]);
            wait_for(&run, "no check", &|| lists() > before);
        }
        assert_eq!(church.asked_for("/songs/101"), 2, "fetched once before the change and once after");
        copy.quit().assert_clean(&run);
        let copy = run.start(&[church_at]);
        let words = copy.ok(&["song", "text", "Quiet Harbour"]).text;
        assert!(words.contains(TYPED) && words.contains("The first line"), "left {left}: {words}{}", run.context());
        // Its own change: the church's version is offered, and the song stays as it is.
        copy.ok(&["timelychurch", "check"]);
        wait_for(&run, "never offered", &|| copy.ok(&["timelychurch", "newer"]).text.contains("Quiet Harbour"));
        assert!(song_says(&copy, "Quiet Harbour", TYPED), "left {left}: {}", run.context());
        copy.quit().assert_clean(&run);
    }
}

/// Once Edit Words lets go of a song with nothing changed, the update that waited comes in by
/// itself, in the same run.
#[test]
fn a_timelychurch_update_that_waited_comes_once_the_words_are_let_go() {
    let Some(run) = Run::new("a_timelychurch_update_that_waited_comes_once_the_words_are_let_go") else { return };
    let church = SourceStandIn::serve(church_answer);
    let address = format!("http://127.0.0.1:{}/api/v1/worship", church.port);
    let copy = run.start(&[("SOFTPRESENTER_TIMELYCHURCH_URL", address.as_str())]);
    import_own_song(&run, &copy);
    pair_with_the_church(&run, &copy);
    copy.ok(&["view", "words", "Quiet Harbour"]);
    church.change();
    copy.ok(&["timelychurch", "check"]);
    wait_for(&run, "the update never came", &|| song_says(&copy, "Open Field", "The newer line"));
    assert!(song_says(&copy, "Quiet Harbour", "The first line"), "updated under Edit Words{}", run.context());
    // Another song's Edit Words opens: nothing was typed for this one, so nothing is left.
    copy.ok(&["view", "words", "Own Song"]);
    wait_for(&run, "the update that waited never came", &|| song_says(&copy, "Quiet Harbour", "The newer line"));
    assert!(copy.ok(&["timelychurch", "newer"]).text.contains("Nothing"), "taken, not offered");
    copy.quit().assert_clean(&run);
}

/// A playlist that came with an update of which a song still waits, deleted, stays deleted: when
/// what waits is looked at again, and after a restart. (It came back every 20 seconds.)
#[test]
fn a_timelychurch_playlist_deleted_while_an_update_waits_stays_deleted() {
    let Some(run) = Run::new("a_timelychurch_playlist_deleted_while_an_update_waits_stays_deleted") else { return };
    let church = SourceStandIn::serve(church_answer);
    let address = format!("http://127.0.0.1:{}/api/v1/worship", church.port);
    let church_at = [("SOFTPRESENTER_TIMELYCHURCH_URL", address.as_str())];
    let copy = run.start(&church_at);
    pair_with_the_church(&run, &copy);
    let listed = |copy: &Copy<'_>| copy.ok(&["playlists"]).text.contains("Evening (Demo)");
    // Its Edit Words open: this song's update waits.
    copy.ok(&["view", "words", "Quiet Harbour"]);
    church.change();
    copy.ok(&["timelychurch", "check"]);
    wait_for(&run, "the new playlist never came", &|| listed(&copy));
    copy.ok(&["playlist", "delete", "Evening (Demo)"]);
    assert!(!listed(&copy));
    // What waits is looked at every 20 seconds.
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(25) {
        assert!(!listed(&copy), "back after {:?}{}", began.elapsed(), run.context());
        std::thread::sleep(Duration::from_millis(250));
    }
    assert!(song_says(&copy, "Quiet Harbour", "The first line"), "the update still waits");
    copy.quit().assert_clean(&run);
    let copy = run.start(&church_at);
    // This start's check is in once the song's update is.
    wait_for(&run, "the update never came", &|| song_says(&copy, "Quiet Harbour", "The newer line"));
    assert!(!listed(&copy), "back after a restart{}", run.context());
    copy.quit().assert_clean(&run);
}

/// The app ending without a quit straight after a new playlist came from TimelyChurch doesn't make
/// the next start take it for one the church deleted.
#[test]
fn a_timelychurch_playlist_just_come_is_there_after_the_app_is_killed() {
    let Some(run) = Run::new("a_timelychurch_playlist_just_come_is_there_after_the_app_is_killed") else { return };
    let church = SourceStandIn::serve(church_answer);
    let address = format!("http://127.0.0.1:{}/api/v1/worship", church.port);
    let church_at = [("SOFTPRESENTER_TIMELYCHURCH_URL", address.as_str())];
    let listed = |copy: &Copy<'_>| copy.ok(&["playlists"]).text.contains("Evening (Demo)");
    let mut copy = run.start(&church_at);
    pair_with_the_church(&run, &copy);
    church.change();
    copy.ok(&["timelychurch", "check"]);
    wait_for(&run, "the new playlist never came", &|| listed(&copy));
    copy.kill();
    let copy = run.start(&church_at);
    copy.ok(&["timelychurch", "check"]);
    wait_for(&run, "the playlist is gone", &|| listed(&copy));
    copy.quit().assert_clean(&run);
}

/// A new playlist from TimelyChurch whose save fails (here a folder stands where it is written) is
/// made again at the next start, however the app ended meanwhile: the service isn't noted as
/// followed until its playlist is in the file, or that start would take it for one the church
/// deleted, and never make it again. Saved at last, it stays deleted when it is deleted.
#[test]
fn a_timelychurch_playlist_that_couldnt_be_saved_comes_again() {
    for killed in [true, false] {
        let Some(run) = Run::new("a_timelychurch_playlist_that_couldnt_be_saved_comes_again") else { return };
        let church = SourceStandIn::serve(church_answer);
        let address = format!("http://127.0.0.1:{}/api/v1/worship", church.port);
        let church_at = [("SOFTPRESENTER_TIMELYCHURCH_URL", address.as_str())];
        let listed = |copy: &Copy<'_>| copy.ok(&["playlists"]).text.contains("Evening (Demo)");
        let failures = || run.log().matches("[saving] could not write").count();
        let mut copy = run.start(&church_at);
        pair_with_the_church(&run, &copy);
        let saving = run.data.join("services.json.part");
        // (The save of the first check's own playlists is done first.)
        wait_for(&run, "the first playlists were never written", &|| run.data.join("services.json").is_file());
        wait_for(&run, "a save is under way", &|| std::fs::create_dir(&saving).is_ok());
        church.change();
        copy.ok(&["timelychurch", "check"]);
        wait_for(&run, "the new playlist never came", &|| listed(&copy));
        wait_for(&run, "its save never failed", &|| failures() > 0);
        // A second check while it waits, which saves what is known of the church too.
        copy.ok(&["timelychurch", "check"]);
        std::thread::sleep(Duration::from_secs(2));
        if killed {
            copy.kill();
        } else {
            copy.quit().assert_clean(&run);
        }
        std::fs::remove_dir(&saving).expect("the folder taken away");

        let copy = run.start(&church_at);
        copy.ok(&["timelychurch", "check"]);
        wait_for(&run, &format!("killed {killed}: the playlist is gone for good"), &|| listed(&copy));
        copy.ok(&["playlist", "delete", "Evening (Demo)"]);
        copy.quit().assert_clean(&run);
        let copy = run.start(&church_at);
        copy.ok(&["timelychurch", "check"]);
        std::thread::sleep(Duration::from_secs(5));
        assert!(!listed(&copy), "killed {killed}: deleted, it came back{}", run.context());
        copy.quit().assert_clean(&run);
    }
}

/// A song TimelyChurch changed whose save fails (here a folder stands where its file is written) is
/// fetched again at the next start, however the app ended meanwhile: it isn't noted as fetched
/// until its file holds the change, or it would stay as it was until the church changed it again.
/// Saved, it isn't asked for again.
#[test]
fn a_timelychurch_song_whose_update_couldnt_be_saved_is_fetched_again() {
    for killed in [true, false] {
        let name = "a_timelychurch_song_whose_update_couldnt_be_saved_is_fetched_again";
        let Some(run) = Run::new(name) else { return };
        let church = SourceStandIn::serve(church_answer);
        let address = format!("http://127.0.0.1:{}/api/v1/worship", church.port);
        let church_at = [("SOFTPRESENTER_TIMELYCHURCH_URL", address.as_str())];
        let mut copy = run.start(&church_at);
        pair_with_the_church(&run, &copy);
        let file_of_it = || {
            std::fs::read_dir(run.data.join("Songs")).into_iter().flatten().flatten().map(|e| e.path()).find(|path| {
                path.extension().is_some_and(|kind| kind == "sppres")
                    && std::fs::read_to_string(path).is_ok_and(|song| song.contains("Quiet Harbour"))
            })
        };
        wait_for(&run, "the song was never written", &|| file_of_it().is_some());
        let file = file_of_it().expect("its file");
        let holds = |words: &str| std::fs::read_to_string(&file).is_ok_and(|song| song.contains(words));
        let saving = file.with_file_name(format!(".{}.saving", file.file_name().unwrap().to_string_lossy()));
        wait_for(&run, "a save is under way", &|| std::fs::create_dir(&saving).is_ok());
        church.change();
        copy.ok(&["timelychurch", "check"]);
        wait_for(&run, "the update never came", &|| song_says(&copy, "Quiet Harbour", "The newer line"));
        wait_for(&run, "its save never failed", &|| run.log().contains("[saving] could not write"));
        // A second check while it waits, which saves what is known of the church too.
        copy.ok(&["timelychurch", "check"]);
        std::thread::sleep(Duration::from_secs(2));
        if killed {
            copy.kill();
        } else {
            // (The reply to Quit can end with "Not saved: …", and is then refused.)
            copy.sp(&["menu", "Quit"]);
            copy.wait_for_quit(QUIT_WITHIN).assert_clean(&run);
        }
        std::fs::remove_dir(&saving).expect("the folder taken away");
        assert!(holds("The first line"), "killed {killed}: written after all");

        let copy = run.start(&church_at);
        copy.ok(&["timelychurch", "check"]);
        wait_for(&run, &format!("killed {killed}: the update is lost"), &|| holds("The newer line"));
        copy.quit().assert_clean(&run);
        let asked = church.asked_for("/songs/101");
        let copy = run.start(&church_at);
        copy.ok(&["timelychurch", "check"]);
        std::thread::sleep(Duration::from_secs(5));
        assert_eq!(church.asked_for("/songs/101"), asked, "killed {killed}: saved, and asked for again");
        copy.quit().assert_clean(&run);
    }
}

/// The song catalog's update waits the same way.
#[test]
fn a_catalog_update_waits_for_words_typed_in_edit_words() {
    let Some(run) = Run::new("a_catalog_update_waits_for_words_typed_in_edit_words") else { return };
    let source = SourceStandIn::serve(catalog_answer);
    let address = format!("http://127.0.0.1:{}", source.port);
    let copy =
        run.start(&[("SOFTPRESENTER_CATALOG_URL", address.as_str()), ("SOFTPRESENTER_WORDS_TYPED", WORDS_TYPED)]);
    import_own_song(&run, &copy);
    copy.ok(&["catalog", "download", "uk", "--wait"]);
    let listed = copy.ok(&["catalog", "list", "uk"]);
    let keys: Vec<&str> =
        listed.data["hits"].as_array().expect("songs").iter().filter_map(|hit| hit["key"].as_str()).collect();
    assert_eq!(keys.len(), 2, "{}", listed.text);
    for key in keys {
        copy.ok(&["catalog", "add", key]);
    }
    copy.ok(&["view", "words", "Quiet Harbour"]);
    copy.ok(&["view", "words", "Own Song"]);
    source.change();
    copy.ok(&["catalog", "check"]);
    wait_for(&run, "the update never came", &|| song_says(&copy, "Open Field", "The newer line"));
    assert!(song_says(&copy, "Quiet Harbour", "The first line"), "updated under the words left{}", run.context());
    copy.quit().assert_clean(&run);
    let copy = run.start(&[]);
    let words = copy.ok(&["song", "text", "Quiet Harbour"]).text;
    assert!(words.contains(TYPED) && words.contains("The first line"), "{words}{}", run.context());
    copy.quit().assert_clean(&run);
}

/// Edit Words left open on a song, nothing typed in it, never puts its words back over a slide
/// changed since in the Edit view: the change is there after a quit. By the window's own menu.
#[test]
fn edit_words_open_with_nothing_typed_never_undoes_a_slide_changed_since() {
    let Some(run) = Run::new("edit_words_open_with_nothing_typed_never_undoes_a_slide_changed_since") else { return };
    let copy = run.start(&[]);
    import_own_song(&run, &copy);
    copy.ok(&["select", "Own Song"]);
    copy.ok(&["menu", "ReflowView"]);
    std::thread::sleep(Duration::from_millis(700));
    copy.ok(&["menu", "EditView"]);
    wait_for(&run, "no Edit view", &|| copy.sp(&["redo"]).text.contains("Edit view"));
    copy.ok(&["menu", "SelectAll"]);
    copy.ok(&["menu", "UpperCase"]);
    wait_for(&run, "the slide never changed", &|| song_says(&copy, "Own Song", "WORDS OF ITS OWN"));
    copy.quit().assert_clean(&run);
    let copy = run.start(&[]);
    let words = copy.ok(&["song", "text", "Own Song"]).text;
    println!("{} app starts; after the restart: {words:?}", run.started.load(Ordering::SeqCst));
    assert!(words.contains("WORDS OF ITS OWN"), "{words}{}", run.context());
    copy.quit().assert_clean(&run);
}

/// `catalog check` finding nothing new looks at once at a song whose update waited, not some
/// minutes later.
#[test]
fn a_catalog_check_asked_for_brings_in_an_update_that_waited() {
    let Some(run) = Run::new("a_catalog_check_asked_for_brings_in_an_update_that_waited") else { return };
    let source = SourceStandIn::serve(catalog_answer);
    let address = format!("http://127.0.0.1:{}", source.port);
    let copy = run.start(&[("SOFTPRESENTER_CATALOG_URL", address.as_str())]);
    import_own_song(&run, &copy);
    copy.ok(&["catalog", "download", "uk", "--wait"]);
    let listed = copy.ok(&["catalog", "list", "uk"]);
    for hit in listed.data["hits"].as_array().expect("songs") {
        copy.ok(&["catalog", "add", hit["key"].as_str().expect("its key")]);
    }
    copy.ok(&["view", "words", "Quiet Harbour"]);
    source.change();
    copy.ok(&["catalog", "check"]);
    wait_for(&run, "the update never came", &|| song_says(&copy, "Open Field", "The newer line"));
    assert!(song_says(&copy, "Quiet Harbour", "The first line"), "updated under Edit Words{}", run.context());
    copy.ok(&["view", "words", "Own Song"]);
    copy.ok(&["catalog", "check"]);
    wait_for(&run, "what waited was not looked at", &|| song_says(&copy, "Quiet Harbour", "The newer line"));
    copy.quit().assert_clean(&run);
}

/// Words typed in Edit Words, still open at the quit, over a song changed since in the Edit view:
/// both are kept, the change in the song and the words in its copy. With only blank lines typed
/// there is nothing to keep beside it.
#[test]
fn words_open_for_a_song_changed_since_are_kept_in_a_copy() {
    for (typed, kept) in [(WORDS_TYPED, true), ("\n\n\n", false)] {
        let Some(run) = Run::new("words_open_for_a_song_changed_since_are_kept_in_a_copy") else { return };
        let copy = run.start(&[("SOFTPRESENTER_WORDS_TYPED", typed)]);
        import_own_song(&run, &copy);
        copy.ok(&["select", "Own Song"]);
        copy.ok(&["view", "words", "Own Song"]);
        copy.ok(&["menu", "EditView"]);
        wait_for(&run, "no Edit view", &|| copy.sp(&["redo"]).text.contains("Edit view"));
        copy.ok(&["menu", "SelectAll"]);
        copy.ok(&["menu", "UpperCase"]);
        wait_for(&run, "the slide never changed", &|| song_says(&copy, "Own Song", "WORDS OF ITS OWN"));
        copy.quit().assert_clean(&run);
        let copy = run.start(&[]);
        let song = copy.ok(&["song", "text", "Own Song"]).text;
        assert!(song.contains("WORDS OF ITS OWN") && !song.contains(TYPED), "{typed:?}: {song}{}", run.context());
        let beside = copy.ok(&["songs"]).text.contains("Own Song copy");
        assert_eq!(beside, kept, "{typed:?}{}", run.context());
        if kept {
            let words = copy.ok(&["song", "text", "Own Song copy"]).text;
            assert!(words.contains("Words of its own") && words.contains(TYPED), "{words}");
        }
        copy.quit().assert_clean(&run);
    }
}

/// Words left in Edit Words for a song whose words were changed since go in a copy beside it at
/// quit, and the song keeps its own: one copy, in the song's library, however often the app
/// quits after. (They were dropped.) Words that are the song's own by then make none.
#[test]
fn words_left_for_a_song_changed_since_are_kept_in_a_copy() {
    let Some(run) = Run::new("words_left_for_a_song_changed_since_are_kept_in_a_copy") else { return };
    let copy = run.start(&[("SOFTPRESENTER_WORDS_TYPED", WORDS_TYPED)]);
    import_own_song(&run, &copy);
    for title in ["Harbour", "Lantern"] {
        let song = run.file(&format!("{title}.txt"));
        std::fs::write(&song, song_text(&[("Verse 1", &format!("{title} one"))])).expect("a song");
        copy.ok(&["song", "import", &song.to_string_lossy()]);
    }
    copy.ok(&["library", "new", "Hymns"]);
    copy.ok(&["library", "add", "Harbour", "Lantern", "to", "Hymns"]);
    copy.ok(&["view", "words", "Harbour"]);
    copy.ok(&["view", "words", "Lantern"]);
    copy.ok(&["view", "words", "Own Song"]);
    copy.ok(&["slide", "text", "Harbour", "1", "Harbour changed"]);
    // Lantern gets the very words typed for it, another way.
    let same = run.file("same words.txt");
    std::fs::write(&same, song_text(&[("Verse 1", "Lantern one"), ("Verse 9", TYPED)])).expect("the words");
    copy.ok(&["song", "text", "Lantern", &same.to_string_lossy()]);
    copy.quit().assert_clean(&run);
    assert!(run.log().contains("are in the song Harbour copy"), "the log says where{}", run.context());
    // A second quit makes no other.
    for start in 1..=2 {
        let copy = run.start(&[]);
        let song = copy.ok(&["song", "text", "Harbour"]).text;
        assert!(song.contains("Harbour changed") && !song.contains(TYPED), "start {start}: {song}");
        let kept = copy.ok(&["song", "text", "Harbour copy"]).text;
        assert!(kept.contains("Harbour one") && kept.contains(TYPED), "start {start}: {kept}");
        let listed = copy.ok(&["library", "Hymns"]).text;
        assert_eq!(listed.matches("Harbour copy").count(), 1, "start {start}: {listed}");
        assert!(!copy.ok(&["songs"]).text.contains("Lantern copy"), "start {start}");
        copy.quit().assert_clean(&run);
    }
}

/// The copy of a song from TimelyChurch is the operator's own: nothing in it says it is the
/// church's.
#[test]
fn a_copy_of_words_left_for_a_timelychurch_song_is_not_the_churchs() {
    let Some(run) = Run::new("a_copy_of_words_left_for_a_timelychurch_song_is_not_the_churchs") else { return };
    let church = SourceStandIn::serve(church_answer);
    let address = format!("http://127.0.0.1:{}/api/v1/worship", church.port);
    let copy =
        run.start(&[("SOFTPRESENTER_TIMELYCHURCH_URL", address.as_str()), ("SOFTPRESENTER_WORDS_TYPED", WORDS_TYPED)]);
    import_own_song(&run, &copy);
    pair_with_the_church(&run, &copy);
    copy.ok(&["view", "words", "Quiet Harbour"]);
    copy.ok(&["view", "words", "Own Song"]);
    copy.ok(&["slide", "text", "Quiet Harbour", "1", "Changed here"]);
    copy.quit().assert_clean(&run);
    let songs: Vec<Value> = std::fs::read_dir(run.data.join("Songs"))
        .expect("the songs")
        .flatten()
        .filter_map(|entry| serde_json::from_slice(&std::fs::read(entry.path()).ok()?).ok())
        .filter(|song: &Value| song["title"].as_str().is_some_and(|title| title.starts_with("Quiet Harbour")))
        .collect();
    assert_eq!(songs.len(), 2, "the song and its copy{}", run.context());
    for song in songs {
        assert_eq!(song["catalog"].is_null(), song["title"] == "Quiet Harbour copy", "{}", song["title"]);
    }
}

/// `song reload SONG --now` straight after a change in the Edit view, before it is saved (a
/// second later): the change is saved first and stays. (It was thrown away.) Over a file changed
/// outside the app, `--now` takes the file's version, as it says.
#[test]
fn a_song_read_again_keeps_a_change_not_saved_yet() {
    let Some(run) = Run::new("a_song_read_again_keeps_a_change_not_saved_yet") else { return };
    let copy = run.start(&[LOOK_OFF]);
    import_own_song(&run, &copy);
    copy.ok(&["select", "Own Song"]);
    let objects = || copy.ok(&["slide", "Own Song", "1"]).data["objects"].as_array().map_or(0, Vec::len);
    let before = objects();
    copy.ok(&["menu", "EditView"]);
    wait_for(&run, "no Edit view", &|| copy.sp(&["redo"]).text.contains("Edit view"));
    copy.ok(&["menu", "SelectAll"]);
    copy.ok(&["menu", "Duplicate"]);
    wait_for(&run, "no change", &|| objects() > before);
    let changed = objects();
    copy.ok(&["song", "reload", "Own Song", "--now"]);
    assert_eq!(objects(), changed, "the change stays{}", run.context());
    // The file changed outside the app: its version, though the app has another.
    let file = std::fs::read_dir(run.data.join("Songs"))
        .expect("the songs")
        .flatten()
        .map(|entry| entry.path())
        .find(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains("Words of its own")))
        .expect("its file");
    let text = std::fs::read_to_string(&file).expect("its text").replace("Words of its own", "Written outside");
    std::fs::write(&file, text).expect("written outside");
    // And a change made in the app since, which can't go in the file now.
    copy.ok(&["menu", "SelectAll"]);
    copy.ok(&["menu", "Duplicate"]);
    wait_for(&run, "no second change", &|| objects() > changed);
    let said = copy.ok(&["song", "reload", "Own Song", "--now"]).text;
    assert!(song_says(&copy, "Own Song", "Written outside"), "{}", run.context());
    // The app's version is kept, and the reply says where.
    assert!(said.contains("in Not saved/"), "{said}");
    assert!(kept_not_saved(&run, "Words of its own"), "{}", run.context());
    assert_eq!(objects(), changed, "as the file has it");
    copy.quit().assert_clean(&run);
}

/// Whether a song kept in the library's "Not saved" folder holds these words.
fn kept_not_saved(run: &Run, words: &str) -> bool {
    let files = std::fs::read_dir(run.data.join("Not saved")).into_iter().flatten().flatten();
    files.map(|entry| entry.path()).any(|file| std::fs::read_to_string(file).is_ok_and(|text| text.contains(words)))
}

/// A change whose save failed is never dropped for a file changed outside meanwhile: neither when
/// the file can't be read and `--now` asks for it, nor when the song is only opened before the
/// next try. It is in Not saved after the quit.
#[cfg(unix)]
#[test]
fn a_change_whose_save_failed_is_kept_when_the_file_changes_outside() {
    use std::os::unix::fs::PermissionsExt;
    for broken in [true, false] {
        let Some(run) = Run::new("a_change_whose_save_failed_is_kept_when_the_file_changes_outside") else { return };
        let copy = run.start(&[LOOK_OFF]);
        import_own_song(&run, &copy);
        copy.ok(&["song", "reload", "Own Song", "--now"]);
        let folder = run.data.join("Songs");
        let file = std::fs::read_dir(&folder)
            .expect("the songs")
            .flatten()
            .map(|entry| entry.path())
            .find(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains("Words of its own")))
            .expect("its file");
        let text = std::fs::read_to_string(&file).expect("its text");
        let outside = if broken { "{".to_owned() } else { text.replace("Words of its own", "Written outside") };
        let may = |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).expect("its rights");
        may(0o555);
        copy.sp(&["slide", "text", "Own Song", "1", "Only in the app"]);
        std::fs::write(&file, outside).expect("written outside");
        let mut ask = vec!["song", "reload", "Own Song"];
        ask.extend(broken.then_some("--now"));
        let asked = copy.sp(&ask);
        let still = song_says(&copy, "Own Song", "Only in the app");
        may(0o755);
        assert!(!asked.ok && still, "broken {broken}: {}{}", asked.text, run.context());
        // (The reply to Quit can end with "Not saved: …", and is then refused.)
        copy.sp(&["menu", "Quit"]);
        copy.wait_for_quit(QUIT_WITHIN).assert_clean(&run);
        assert!(kept_not_saved(&run, "Only in the app"), "broken {broken}{}", run.context());
    }
}

/// A change that can be saved nowhere, not even in "Not saved": the quit is stopped once and the
/// notices say why. With room again, quitting saves it. Quit again without, the app goes.
fn a_quit_with_no_room_is_stopped_once(name: &'static str, full: impl Fn(&Run, bool)) {
    for room_again in [true, false] {
        let Some(run) = Run::new(name) else { return };
        let alpha = put_song(&run, "Alpha", "Alpha words");
        let copy = run.start(&[]);
        full(&run, true);
        copy.ok(&["slide", "text", "Alpha", "1", "Only in the app"]);
        copy.refused(&["menu", "Quit"], "SoftPresenter is still open");
        std::thread::sleep(Duration::from_secs(2));
        assert!(song_says(&copy, "Alpha", "Only in the app"), "{}", run.context());
        let notices = copy.ok(&["notices"]).text;
        assert!(notices.contains("your last changes can't be saved"), "{notices}");
        if room_again {
            full(&run, false);
        }
        copy.sp(&["menu", "Quit"]);
        let gone = copy.wait_for_quit(QUIT_WITHIN);
        full(&run, false);
        if !room_again {
            // Its running note couldn't be deleted either, in a folder closed to it.
            let _ = std::fs::remove_file(run.data.join("running"));
        }
        gone.assert_clean(&run);
        // (On a full disk a small save can still fit once the app's trial file is gone.)
        let text = std::fs::read_to_string(&alpha).expect("its file");
        assert!(sp_model::from_json(&text).is_ok(), "its file isn't whole: {text}");
        assert!(text.contains("Only in the app") || !room_again, "{}", run.context());
    }
}

#[cfg(unix)]
#[test]
fn a_quit_is_stopped_once_when_changes_can_be_saved_nowhere() {
    use std::os::unix::fs::PermissionsExt;
    a_quit_with_no_room_is_stopped_once("a_quit_is_stopped_once_when_changes_can_be_saved_nowhere", |run, full| {
        let mode = if full { 0o555 } else { 0o755 };
        for folder in [run.data.join("Songs"), run.data.clone()] {
            std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).expect("its rights");
        }
    });
}

/// The same on a disk really full: run with `SOFTPRESENTER_E2E_FOLDER` on a small disk image.
#[test]
#[ignore = "fills the disk its folder is on: only with SOFTPRESENTER_E2E_FOLDER on a small image"]
fn a_quit_is_stopped_once_on_a_full_disk() {
    assert!(std::env::var_os("SOFTPRESENTER_E2E_FOLDER").is_some(), "only on a small image: see the reason above");
    a_quit_with_no_room_is_stopped_once("a_quit_is_stopped_once_on_a_full_disk", |run, full| {
        let filler = run.data.join("filler");
        let _ = std::fs::remove_file(&filler);
        if full {
            let mut file = std::fs::File::create(&filler).expect("the filler");
            // Until it stays full: the system gives some room back a moment after the disk filled.
            let mut stayed_full = 0;
            while stayed_full < 10 {
                stayed_full += 1;
                for size in [1 << 20, 1 << 12, 1 << 8] {
                    while file.write_all(&vec![1; size]).and_then(|()| file.sync_all()).is_ok() {
                        stayed_full = 0;
                    }
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    });
}

/// Two songs with the same title, both changed in the app and in their files: a quit keeps the
/// app's version of each in "Not saved", neither over the other.
#[test]
fn two_songs_of_one_title_held_back_are_both_kept_at_quit() {
    let Some(run) = Run::new("two_songs_of_one_title_held_back_are_both_kept_at_quit") else { return };
    let songs = run.data.join("Songs");
    std::fs::create_dir_all(&songs).expect("the Songs folder");
    let titles = ["One", "Two"];
    let files = titles.map(|title| {
        let song = sp_model::parse_song_text(title, &format!("[Verse 1]\nWords of {title}"));
        let file = songs.join(format!("{}.sppres", song.id));
        std::fs::write(&file, sp_model::to_json(&song)).expect("the song's file");
        file
    });
    let copy = run.start(&[]);
    // Their saves can't be written yet, so the changes are only in the app.
    let saving = files
        .each_ref()
        .map(|file| file.with_file_name(format!(".{}.saving", file.file_name().unwrap().to_string_lossy())));
    for folder in &saving {
        std::fs::create_dir(folder).expect("a folder where the save is written");
    }
    for title in titles {
        copy.ok(&["slide", "text", title, "1", &format!("In the app, {title}")]);
        copy.ok(&["song", "rename", title, "to", "Twin"]);
    }
    for ((file, folder), title) in files.iter().zip(&saving).zip(titles) {
        change_outside(file, &format!("Words of {title}"));
        std::fs::remove_dir(folder).expect("the folder taken away");
    }
    wait_for(&run, "the two were never held back", &|| asked_about_files(&copy) == 2);
    // (The reply to Quit can end with "Not saved: …", and is then refused.)
    copy.sp(&["menu", "Quit"]);
    copy.wait_for_quit(QUIT_WITHIN).assert_clean(&run);
    for title in titles {
        assert!(kept_not_saved(&run, &format!("In the app, {title}")), "{title} is lost{}", run.context());
    }
}

/// With the save failing too, the song isn't read again: the change is only in the app.
#[cfg(unix)]
#[test]
fn a_song_whose_change_cannot_be_saved_is_not_read_again() {
    use std::os::unix::fs::PermissionsExt;
    let Some(run) = Run::new("a_song_whose_change_cannot_be_saved_is_not_read_again") else { return };
    let copy = run.start(&[]);
    import_own_song(&run, &copy);
    // The import is in its file before the folder is closed to new files.
    copy.ok(&["song", "reload", "Own Song", "--now"]);
    let folder = run.data.join("Songs");
    let may = |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).expect("its rights");
    may(0o555);
    copy.sp(&["slide", "text", "Own Song", "1", "Only in the app"]);
    let asked = copy.sp(&["song", "reload", "Own Song", "--now"]);
    let kept = song_says(&copy, "Own Song", "Only in the app");
    may(0o755);
    assert!(kept && asked.text.contains("couldn't be saved"), "{}{}", asked.text, run.context());
    copy.quit().assert_clean(&run);
}

// Songs and themes changed outside the app while it runs. (`song text` and `select` read a changed
// file themselves, so what came in by itself is seen by the titles in `songs`, which don't.)

/// The library's folders looked at often, so a test needn't wait long.
const LOOK_OFTEN: (&str, &str) = ("SOFTPRESENTER_LIBRARY_LOOK", "200");
const COMES_IN: Duration = Duration::from_secs(20);
/// A copy of a song's file waits 10 s first: it may be the song renamed.
const COPY_COMES_IN: Duration = Duration::from_secs(40);

/// Writes a song's file, for a copy running or yet to start, whole at once.
fn put_song(run: &Run, title: &str, words: &str) -> PathBuf {
    let songs = run.data.join("Songs");
    std::fs::create_dir_all(&songs).expect("the Songs folder");
    let file = songs.join(format!("{title}.sppres"));
    let song = sp_model::parse_song_text(title, &format!("[Verse 1]\n{words}"));
    std::fs::write(&file, sp_model::to_json(&song)).expect("the song's file");
    file
}

/// Gives a song in its file another title and more words, as a script would.
fn retitle(file: &Path, title: &str, words: &str) {
    let text = std::fs::read_to_string(file).expect("the song's file");
    let mut song = sp_model::from_json(&text).expect("a song").reflowed(&format!("[Verse 1]\n{words}"));
    song.title = title.to_owned();
    std::fs::write(file, sp_model::to_json(&song)).expect("changed outside");
}

fn has_song(copy: &Copy<'_>, title: &str) -> bool {
    titles(copy).iter().any(|have| have == title)
}

/// Waits for another song's file to come in: what was written before it has been looked at.
fn another_comes_in(run: &Run, copy: &Copy<'_>, title: &str) {
    put_song(run, title, "Words of another");
    wait_until(run, "another song's file", COMES_IN, || has_song(copy, title));
}

/// With the app as it is started: a song changed, added, renamed or deleted in the Songs folder.
#[test]
fn a_song_changed_added_or_deleted_outside_shows_by_itself() {
    let Some(run) = Run::new("a_song_changed_added_or_deleted_outside_shows_by_itself") else { return };
    let alpha = put_song(&run, "Alpha", "Alpha words");
    let beta = put_song(&run, "Beta", "Beta words");
    let gamma = put_song(&run, "Gamma", "Gamma words");
    let copy = run.start(&[]);
    copy.ok(&["playlist", "new", "Sunday"]);
    for title in ["Beta", "Gamma"] {
        copy.ok(&["playlist", "add", title, "to", "Sunday"]);
    }
    let began = Instant::now();
    retitle(&alpha, "Alpha changed", "New words");
    put_song(&run, "Delta", "Delta words");
    wait_until(&run, "the changed song", COMES_IN, || has_song(&copy, "Alpha changed") && has_song(&copy, "Delta"));
    println!("changed and added: shown after {:?}", began.elapsed());
    assert!(!has_song(&copy, "Alpha"), "changed, not added");
    assert!(song_says(&copy, "Alpha changed", "New words") && song_says(&copy, "Delta", "Delta words"));
    // Deleted: it stays in the library and its playlist, and Keep mine writes it again.
    std::fs::remove_file(&beta).expect("deleted outside");
    wait_until(&run, "the question", COMES_IN, || asked_about_files(&copy) == 1);
    let listed = || copy.ok(&["playlist", "Sunday"]).text;
    assert!(has_song(&copy, "Beta") && listed().contains("Beta"), "{}", listed());
    copy.ok(&["song", "keep", "Beta"]);
    wait_until(&run, "its file again", COMES_IN, || beta.is_file());
    assert_eq!(asked_about_files(&copy), 0);
    std::fs::remove_file(&beta).expect("deleted again");
    wait_until(&run, "the question again", COMES_IN, || asked_about_files(&copy) == 1);
    copy.ok(&["song", "keep", "Beta"]);
    wait_until(&run, "its file once more", COMES_IN, || beta.is_file());
    // Its file under another name: the same song, in its playlist.
    let renamed = gamma.with_file_name("Gamma, renamed.sppres");
    std::fs::rename(&gamma, &renamed).expect("renamed outside");
    another_comes_in(&run, &copy, "Epsilon");
    retitle(&renamed, "Gamma again", "More words");
    wait_until(&run, "the renamed song", COMES_IN, || has_song(&copy, "Gamma again"));
    assert!(!has_song(&copy, "Gamma") && listed().contains("Gamma again"), "{}", listed());
    assert_eq!(asked_about_files(&copy), 0, "{}", copy.ok(&["notices"]).text);
    copy.quit().assert_clean(&run);
}

/// A song's file renamed only in upper and lower case is the same song, in its playlist, with its id,
/// also after a start; and so when it is renamed back.
#[test]
fn a_song_file_respelled_is_the_same_song_in_its_playlist() {
    let Some(run) = Run::new("a_song_file_respelled_is_the_same_song_in_its_playlist") else { return };
    let mut file = put_song(&run, "Amazing grace", "How sweet the sound");
    let id = |file: &Path| sp_model::from_json(&std::fs::read_to_string(file).expect("its file")).expect("a song").id;
    let was = id(&file);
    let mut copy = run.start(&[LOOK_OFTEN]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "Amazing grace", "to", "Sunday"]);
    for (name, other) in [("Amazing Grace.sppres", "Beta"), ("Amazing grace.sppres", "Gamma")] {
        let new = file.with_file_name(name);
        std::fs::rename(&file, &new).expect("renamed outside");
        file = new;
        another_comes_in(&run, &copy, other);
        let songs = titles(&copy);
        assert_eq!(songs.iter().filter(|title| *title == "Amazing grace").count(), 1, "{name}: {songs:?}");
        assert_eq!(asked_about_files(&copy), 0, "{name}: {}", copy.ok(&["notices"]).text);
        assert_eq!(id(&file), was, "{name}: given another id");
        // Its file is followed under its new name.
        copy.ok(&["slide", "text", "Amazing grace", "1", &format!("Saved in {name}")]);
        wait_until(&run, "a save", COMES_IN, || {
            std::fs::read_to_string(&file).is_ok_and(|text| text.contains(&format!("Saved in {name}")))
        });
        copy.quit().assert_clean(&run);
        copy = run.start(&[LOOK_OFTEN]);
        copy.ok(&["playlist", "go", "1", "1", "in", "Sunday"]);
        copy.assert_live("Amazing grace", 1);
        copy.ok(&["clear", "all"]);
    }
    copy.quit().assert_clean(&run);
}

/// A copy of a song's file (as a sync tool makes one of a conflict) comes in as a song with an id of
/// its own, the same on each of two computers that find it.
#[test]
fn a_copy_of_a_song_file_gets_the_same_id_on_two_computers() {
    let name = "a_copy_of_a_song_file_gets_the_same_id_on_two_computers";
    let mut ids = Vec::new();
    let mut original: Option<Vec<u8>> = None;
    for _ in 0..2 {
        let Some(run) = Run::new(name) else { return };
        let file = put_song(&run, "River", "The river flows");
        let bytes = original.get_or_insert_with(|| std::fs::read(&file).expect("its file"));
        std::fs::write(&file, &bytes).expect("the same song on both");
        let copy = run.start(&[LOOK_OFTEN]);
        let conflicted = file.with_file_name("River (conflicted copy).sppres");
        std::fs::write(&conflicted, &bytes).expect("a copy");
        let id = |file: &Path| {
            let text = std::fs::read_to_string(file).ok()?;
            sp_model::from_json(&text).ok().map(|song| song.id)
        };
        let was = id(&file).expect("the song's id");
        wait_until(&run, "the copy's own id", COPY_COMES_IN, || id(&conflicted).is_some_and(|id| id != was));
        assert_eq!(id(&file), Some(was));
        ids.push(id(&conflicted));
        copy.quit().assert_clean(&run);
    }
    assert_eq!(ids[0], ids[1]);
}

/// A sync tool brings a renamed song's new file before it takes the old one away: it is the same song,
/// in its playlist, and nothing is written to its file.
#[test]
fn a_song_renamed_by_a_sync_that_adds_before_it_deletes_is_the_same_song() {
    let Some(run) = Run::new("a_song_renamed_by_a_sync_that_adds_before_it_deletes_is_the_same_song") else { return };
    let old = put_song(&run, "River", "The river flows");
    let bytes = std::fs::read(&old).expect("its file");
    let copy = run.start(&[LOOK_OFTEN]);
    copy.ok(&["playlist", "new", "Sunday"]);
    copy.ok(&["playlist", "add", "River", "to", "Sunday"]);
    let new = old.with_file_name("River, renamed.sppres");
    std::fs::write(&new, &bytes).expect("the new name");
    // It has been looked at, with the old one still there.
    another_comes_in(&run, &copy, "Beta");
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(std::fs::read(&new).expect("its file"), bytes, "taken for a copy too early");
    std::fs::remove_file(&old).expect("the old name");
    // Its file is followed under its new name, and the old one doesn't come back.
    let one = || titles(&copy).iter().filter(|title| *title == "River").count() == 1;
    another_comes_in(&run, &copy, "Gamma");
    std::thread::sleep(Duration::from_secs(1));
    assert!(one(), "{:?}{}", titles(&copy), run.context());
    assert_eq!(asked_about_files(&copy), 0, "{}", copy.ok(&["notices"]).text);
    copy.ok(&["slide", "text", "River", "1", "Changed here"]);
    let text = |file: &Path| std::fs::read_to_string(file).unwrap_or_default();
    wait_until(&run, "a save", COMES_IN, || text(&new).contains("Changed here"));
    let id = |text: &str| sp_model::from_json(text).expect("a song").id;
    assert_eq!(id(&text(&new)), id(std::str::from_utf8(&bytes).expect("text")), "given another id");
    // Past the wait for a copy, nothing more comes of it.
    std::thread::sleep(Duration::from_secs(11));
    assert!(one() && !old.exists(), "{:?}{}", titles(&copy), run.context());
    copy.ok(&["playlist", "go", "1", "1", "in", "Sunday"]);
    copy.assert_live("River", 1);
    copy.ok(&["clear", "all"]);
    copy.quit().assert_clean(&run);
}

/// The Songs folder away (a disk, a synced folder): everything stays, and nothing is asked, then or
/// when it is back. So too when a sync takes the files one by one.
#[test]
fn songs_stay_when_their_folder_goes_away() {
    let Some(run) = Run::new("songs_stay_when_their_folder_goes_away") else { return };
    let names = ["One", "Two", "Three", "Four", "Five", "Six"];
    let files = names.map(|title| put_song(&run, title, &format!("Words of {title}")));
    let copy = run.start(&[LOOK_OFTEN]);
    copy.ok(&["playlist", "new", "Sunday"]);
    for title in names {
        copy.ok(&["playlist", "add", title, "to", "Sunday"]);
    }
    let all_there = |when: &str| {
        let (have, listed) = (titles(&copy), copy.ok(&["playlist", "Sunday"]).text);
        for title in names {
            assert!(
                have.iter().any(|have| have == title) && listed.contains(title),
                "{title}, {when}: {have:?} {listed}"
            );
        }
        assert_eq!(asked_about_files(&copy), 0, "{when}: {}", copy.ok(&["notices"]).text);
    };
    let (songs, away) = (run.data.join("Songs"), run.data.join("Songs, away"));
    std::fs::rename(&songs, &away).expect("the folder away");
    std::thread::sleep(Duration::from_secs(2));
    all_there("away");
    std::fs::rename(&away, &songs).expect("the folder back");
    another_comes_in(&run, &copy, "Seven");
    all_there("back");
    let aside = run.file("aside");
    std::fs::create_dir_all(&aside).expect("a folder");
    let moved = |file: &PathBuf| aside.join(file.file_name().expect("a name"));
    for (n, file) in files.iter().enumerate() {
        std::fs::rename(file, moved(file)).expect("a file away");
        // The first two are asked about, as they are all that is gone yet.
        if n == 1 {
            wait_until(&run, "two questions", COMES_IN, || asked_about_files(&copy) == 2);
        }
    }
    wait_until(&run, "no questions", COMES_IN, || asked_about_files(&copy) == 0);
    another_comes_in(&run, &copy, "Eight");
    all_there("files away");
    for file in &files {
        std::fs::rename(moved(file), file).expect("a file back");
    }
    another_comes_in(&run, &copy, "Nine");
    all_there("files back");
    copy.quit().assert_clean(&run);
}

/// A file half written, or one that can't be read, leaves the app's version alone, in the app and in
/// what it saves; whole again, it comes in.
#[test]
fn a_song_file_half_written_waits_until_it_is_whole() {
    let Some(run) = Run::new("a_song_file_half_written_waits_until_it_is_whole") else { return };
    let alpha = put_song(&run, "Alpha", "Alpha words");
    let copy = run.start(&[LOOK_OFTEN]);
    retitle(&alpha, "Alpha changed", "Words of the whole file");
    let whole = std::fs::read(&alpha).expect("the whole file");
    std::fs::write(&alpha, &whole[..whole.len() / 2]).expect("half of it");
    let new = run.data.join("Songs").join("New.sppres");
    std::fs::write(&new, "{").expect("a new file begun");
    wait_for_log(&run, 0, "Alpha.sppres can't be read, and is left as it is", COMES_IN);
    wait_for_log(&run, 0, "New.sppres can't be read, and is left as it is", COMES_IN);
    assert!(has_song(&copy, "Alpha") && !has_song(&copy, "New"), "{:?}", titles(&copy));
    assert_eq!(std::fs::read(&alpha).expect("the file").len(), whole.len() / 2, "nothing written over it");
    std::fs::write(&alpha, &whole).expect("the rest");
    put_song(&run, "New", "New words");
    wait_until(&run, "both whole", COMES_IN, || has_song(&copy, "Alpha changed") && has_song(&copy, "New"));
    assert!(song_says(&copy, "Alpha changed", "Words of the whole file"));
    copy.quit().assert_clean(&run);
}

/// A song on screen, or open in the Edit view, isn't changed under the operator: Reload or Keep mine
/// is asked, by itself. Others come in meanwhile.
#[test]
fn a_song_in_use_is_asked_about_when_its_file_changes() {
    for editing in [false, true] {
        let Some(run) = Run::new("a_song_in_use_is_asked_about_when_its_file_changes") else { return };
        let alpha = put_song(&run, "Alpha", "Alpha words");
        let copy = run.start(&[LOOK_OFTEN]);
        if editing {
            copy.ok(&["select", "Alpha"]);
            copy.ok(&["menu", "EditView"]);
            wait_for(&run, "no Edit view", &|| copy.sp(&["redo"]).text.contains("Edit view"));
        } else {
            copy.ok(&["go", "Alpha"]);
        }
        retitle(&alpha, "Alpha changed", "New words");
        wait_until(&run, "the question", COMES_IN, || asked_about_files(&copy) == 1);
        another_comes_in(&run, &copy, "Beta");
        assert!(
            has_song(&copy, "Alpha") && !has_song(&copy, "Alpha changed"),
            "editing {editing}: {:?}",
            titles(&copy)
        );
        if !editing {
            copy.assert_live("Alpha", 1);
        }
        assert_eq!(asked_about_files(&copy), 1, "once");
        copy.ok(&["song", "reload", "Alpha", "--now"]);
        assert!(has_song(&copy, "Alpha changed") && asked_about_files(&copy) == 0, "editing {editing}");
        copy.quit().assert_clean(&run);
    }
}

/// A change in the app that couldn't be saved stays when the file changes outside: it is asked about.
#[cfg(unix)]
#[test]
fn a_song_with_changes_not_saved_is_asked_about_when_its_file_changes() {
    use std::os::unix::fs::PermissionsExt;
    let Some(run) = Run::new("a_song_with_changes_not_saved_is_asked_about_when_its_file_changes") else { return };
    let alpha = put_song(&run, "Alpha", "Alpha words");
    let beta = put_song(&run, "Beta", "Beta words");
    let copy = run.start(&[LOOK_OFTEN]);
    let folder = run.data.join("Songs");
    let may = |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode)).expect("its rights");
    may(0o555);
    copy.sp(&["slide", "text", "Alpha", "1", "Only in the app"]);
    retitle(&alpha, "Alpha changed", "New words");
    retitle(&beta, "Beta changed", "New words");
    wait_until(&run, "the other song", COMES_IN, || has_song(&copy, "Beta changed"));
    wait_until(&run, "the question", COMES_IN, || asked_about_files(&copy) == 1);
    may(0o755);
    assert!(has_song(&copy, "Alpha") && !has_song(&copy, "Alpha changed"), "{:?}", titles(&copy));
    assert!(song_says(&copy, "Alpha", "Only in the app"));
    assert!(std::fs::read_to_string(&alpha).expect("its file").contains("Alpha changed"), "not saved over");
    // (The reply to Quit can end with "Not saved: …", and is then refused.)
    copy.sp(&["menu", "Quit"]);
    copy.wait_for_quit(QUIT_WITHIN).assert_clean(&run);
    assert!(kept_not_saved(&run, "Only in the app"), "{}", run.context());
}

/// A change in the app that couldn't be saved (here a folder stands where the save is written) stays
/// when the song's file is given another name meanwhile: it is asked about, and Keep mine writes it
/// under the new name.
#[test]
fn a_change_not_saved_stays_when_its_songs_file_is_renamed() {
    let Some(run) = Run::new("a_change_not_saved_stays_when_its_songs_file_is_renamed") else { return };
    let alpha = put_song(&run, "Alpha", "Alpha words");
    let copy = run.start(&[LOOK_OFTEN]);
    std::fs::create_dir(alpha.with_file_name(".Alpha.sppres.saving")).expect("a folder in the way");
    copy.ok(&["slide", "text", "Alpha", "1", "Only in the app"]);
    // Failed three times, the next try is four seconds off: the new name is found before it.
    let failures = || run.log().matches("[saving] could not write").count();
    wait_until(&run, "three failed saves", COMES_IN, || failures() >= 3);
    let renamed = alpha.with_file_name("Alpha, renamed.sppres");
    std::fs::rename(&alpha, &renamed).expect("renamed outside");
    another_comes_in(&run, &copy, "Beta");
    wait_until(&run, "the question", COMES_IN, || asked_about_files(&copy) == 1);
    let holds = || std::fs::read_to_string(&renamed).is_ok_and(|song| song.contains("Only in the app"));
    assert!(song_says(&copy, "Alpha", "Only in the app") && !holds(), "{}", run.context());
    copy.ok(&["song", "keep", "Alpha"]);
    wait_until(&run, "the change in the renamed file", COMES_IN, holds);
    assert!(!alpha.exists() && asked_about_files(&copy) == 0, "{}", copy.ok(&["notices"]).text);
    copy.quit().assert_clean(&run);
}

/// The app's own saves, one after another while the folders are looked at, are never taken for a
/// change made outside; a change really made outside is.
#[test]
fn the_apps_own_saves_are_not_taken_for_changes_outside() {
    let Some(run) = Run::new("the_apps_own_saves_are_not_taken_for_changes_outside") else { return };
    let copy = run.start(&[("SOFTPRESENTER_LIBRARY_LOOK", "20")]);
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    copy.ok(&["theme", "duplicate", "Built-in", "as", "Evening"]);
    copy.ok(&["go", "River"]);
    for n in 0..40 {
        copy.ok(&["slide", "text", "River", "1", &format!("Saved {n} times")]);
        std::thread::sleep(Duration::from_millis(n * 3));
    }
    copy.ok(&["song", "new", "Lake", "--words", "The lake is still"]);
    copy.ok(&["song", "delete", "Lake", "--yes"]);
    std::thread::sleep(Duration::from_secs(1));
    assert!(!run.log().contains("[outside]"), "{}", run.context());
    assert_eq!(asked_about_files(&copy), 0);
    another_comes_in(&run, &copy, "Harbour");
    assert!(run.log().contains("[outside] added Harbour"), "{}", run.context());
    copy.quit().assert_clean(&run);
}

/// The song or theme file in `folder` that says `words`, once the app has written it.
fn written_with(run: &Run, folder: &str, words: &str) -> PathBuf {
    let folder = run.data.join(folder);
    let find = || {
        let files = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|entry| entry.path());
        let mut files = files.filter(|path| path.extension().is_some_and(|e| e == "sppres" || e == "sptheme"));
        files.find(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains(words)))
    };
    wait_until(run, words, COMES_IN, || find().is_some());
    find().expect("the file")
}

/// Puts words as long as `was` in its place, as another program would that writes the file so soon
/// after the app that a disk with coarse dates (FAT keeps them to 2 s) gives it the same one.
fn change_with_the_same_date(file: &Path, was: &str, now: &str) {
    assert_eq!(was.len(), now.len());
    let look = || {
        let meta = std::fs::metadata(file).expect("the file");
        (meta.modified().expect("its date"), meta.len())
    };
    let before = look();
    let text = std::fs::read_to_string(file).expect("the file");
    assert!(text.contains(was), "{text}");
    std::fs::write(file, text.replace(was, now)).expect("changed outside");
    println!("the disk gave it the same date by itself: {}", look() == before);
    if look() != before {
        let open = std::fs::File::options().write(true).open(file).expect("the file");
        open.set_modified(before.0).expect("the same date");
    }
    assert_eq!(look(), before, "as long as before, with the same date");
}

/// Another program writes a song and a theme just after the app did, as long as they were and with
/// the same date: both come in by themselves all the same.
#[test]
fn a_change_outside_with_the_same_date_and_length_shows_by_itself() {
    let Some(run) = Run::new("a_change_outside_with_the_same_date_and_length_shows_by_itself") else { return };
    let copy = run.start(&[LOOK_OFTEN]);
    // Straight after the app's save: a file seen to be the same later can't get its date again.
    let mut tries = 0..5;
    loop {
        let n = tries.next().expect("one of five in time");
        let (title, other) = (format!("River {n}"), format!("Shore {n}"));
        let began = Instant::now();
        copy.ok(&["song", "new", &title, "--words", "The river flows"]);
        change_with_the_same_date(&written_with(&run, "Songs", &title), &title, &other);
        if began.elapsed() < Duration::from_secs(2) {
            wait_until(&run, "the changed song", COMES_IN, || has_song(&copy, &other) && !has_song(&copy, &title));
            break;
        }
    }
    let has = |name: &str| copy.ok(&["themes"]).data.to_string().contains(&format!("\"{name}\""));
    let mut tries = 0..5;
    loop {
        let n = tries.next().expect("one of five in time");
        let (name, other) = (format!("Evening {n}"), format!("Morning {n}"));
        let began = Instant::now();
        copy.ok(&["theme", "duplicate", "Built-in", "as", &name]);
        change_with_the_same_date(&written_with(&run, "Themes", &name), &name, &other);
        if began.elapsed() < Duration::from_secs(2) {
            wait_until(&run, "the changed theme", COMES_IN, || has(&other) && !has(&name));
            break;
        }
    }
    assert_eq!(asked_about_files(&copy), 0, "{}", copy.ok(&["notices"]).text);
    copy.quit().assert_clean(&run);
}

/// Changed so in both places before the app looked at the file: the app's next save isn't written
/// over the change made outside. The song waits on Reload or Keep mine, with the file as it is.
#[test]
fn a_save_never_goes_over_a_change_outside_with_the_same_date_and_length() {
    let Some(run) = Run::new("a_save_never_goes_over_a_change_outside_with_the_same_date_and_length") else { return };
    let copy = run.start(&[LOOK_OFF]);
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    copy.ok(&["go", "River"]);
    copy.ok(&["slide", "text", "River", "1", "Written in the app"]);
    let file = written_with(&run, "Songs", "Written in the app");
    // The app's own saves after its own are no change made outside.
    for n in 0..3 {
        copy.ok(&["slide", "text", "River", "1", &format!("Saved {n} by the app")]);
        written_with(&run, "Songs", &format!("Saved {n} by the app"));
    }
    assert_eq!(asked_about_files(&copy), 0, "{}", copy.ok(&["notices"]).text);
    change_with_the_same_date(&file, "Saved 2 by the app", "Changed from there");
    copy.sp(&["slide", "text", "River", "1", "Written over it"]);
    let in_file = |words: &str| std::fs::read_to_string(&file).is_ok_and(|text| text.contains(words));
    wait_until(&run, "the question", COMES_IN, || asked_about_files(&copy) == 1 || in_file("Written over it"));
    assert!(in_file("Changed from there"), "saved over the change made outside{}", run.context());
    // It stays so until the question is answered: Keep mine writes the app's.
    std::thread::sleep(Duration::from_secs(1));
    assert!(in_file("Changed from there") && asked_about_files(&copy) == 1, "{}", run.context());
    copy.ok(&["song", "keep", "River"]);
    wait_until(&run, "the app's version", COMES_IN, || in_file("Written over it"));
    assert_eq!(asked_about_files(&copy), 0);
    // Reload reads such a change too, though nothing has told the app of it.
    change_with_the_same_date(&file, "Written over it", "Changed there 2");
    copy.ok(&["song", "reload", "River", "--now"]);
    assert!(song_says(&copy, "River", "Changed there 2"), "{}", run.context());
    copy.quit().assert_clean(&run);
}

/// Two changes in a row, each shown; and Undo after one doesn't put the song as it was before it,
/// in the app or its file.
#[test]
fn changes_outside_come_in_one_after_another_and_undo_leaves_them() {
    let Some(run) = Run::new("changes_outside_come_in_one_after_another_and_undo_leaves_them") else { return };
    let alpha = put_song(&run, "Alpha", "Alpha words");
    let copy = run.start(&[LOOK_OFTEN]);
    copy.ok(&["slide", "text", "Alpha", "1", "Changed in the app"]);
    let saved = || std::fs::read_to_string(&alpha).is_ok_and(|text| text.contains("Changed in the app"));
    wait_until(&run, "the app's change saved", COMES_IN, saved);
    for title in ["Alpha 1", "Alpha 2"] {
        retitle(&alpha, title, &format!("Words of {title}"));
        wait_until(&run, title, COMES_IN, || has_song(&copy, title));
    }
    // Two within one look: the last counts.
    retitle(&alpha, "Alpha 3", "Words of Alpha 3");
    retitle(&alpha, "Alpha 4", "Words of Alpha 4");
    wait_until(&run, "the last of two", COMES_IN, || has_song(&copy, "Alpha 4"));
    copy.sp(&["undo"]);
    another_comes_in(&run, &copy, "Beta");
    assert!(has_song(&copy, "Alpha 4") && song_says(&copy, "Alpha 4", "Words of Alpha 4"), "{}", run.context());
    copy.quit().assert_clean(&run);
    assert!(std::fs::read_to_string(&alpha).expect("its file").contains("Words of Alpha 4"));
}

/// A script that changes 500 songs: all of them come in, and the app answers meanwhile.
#[test]
fn a_script_that_changes_500_songs_brings_them_all_in() {
    let Some(run) = Run::new("a_script_that_changes_500_songs_brings_them_all_in") else { return };
    let files: Vec<PathBuf> = (0..500).map(|n| put_song(&run, &format!("Hymn {n:03}"), "As it was")).collect();
    let copy = run.start(&[LOOK_OFTEN]);
    copy.ok(&["go", "Hymn 007"]);
    let began = Instant::now();
    for (n, file) in files.iter().enumerate() {
        retitle(file, &format!("Changed {n:03}"), "By a script");
    }
    println!("500 files written in {:?}", began.elapsed());
    let mut slowest = Duration::ZERO;
    let mut done = || {
        let asked = Instant::now();
        let changed = titles(&copy).iter().filter(|title| title.starts_with("Changed")).count();
        slowest = slowest.max(asked.elapsed());
        changed == 499
    };
    wait_until(&run, "all but the one on screen", Duration::from_secs(60), &mut done);
    println!("all in after {:?}; the slowest answer meanwhile {slowest:?}", began.elapsed());
    copy.assert_live("Hymn 007", 1);
    assert_eq!(asked_about_files(&copy), 1, "the one on screen is asked about");
    copy.quit().assert_clean(&run);
}

/// A theme's file changed or added outside shows by itself; one drawing what is on screen is asked
/// about.
#[test]
fn a_theme_changed_or_added_outside_shows_by_itself() {
    let Some(run) = Run::new("a_theme_changed_or_added_outside_shows_by_itself") else { return };
    let copy = run.start(&[LOOK_OFTEN]);
    copy.ok(&["theme", "duplicate", "Built-in", "as", "Evening"]);
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    copy.ok(&["song", "theme", "River", "Evening"]);
    let folder = run.data.join("Themes");
    let find = || {
        let files = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|entry| entry.path());
        files.into_iter().find(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains("\"Evening\"")))
    };
    wait_until(&run, "the theme's file", COMES_IN, || find().is_some());
    let file = find().expect("the theme's file");
    let rename = |to: &str| {
        let mut theme = sp_model::Theme::from_json(&std::fs::read_to_string(&file).expect("it")).expect("a theme");
        theme.name = to.to_owned();
        std::fs::write(&file, theme.to_json()).expect("changed outside");
        theme
    };
    let has = |name: &str| copy.ok(&["themes"]).data.to_string().contains(&format!("\"{name}\""));
    let mut theme = rename("Morning");
    wait_until(&run, "the changed theme", COMES_IN, || has("Morning"));
    assert!(!has("Evening"));
    theme.id = sp_model::Uuid::new_v4();
    theme.name = "Night".to_owned();
    std::fs::write(folder.join(format!("{}.sptheme", theme.id)), theme.to_json()).expect("a theme added");
    wait_until(&run, "the added theme", COMES_IN, || has("Night"));
    copy.ok(&["go", "River"]);
    rename("Noon");
    wait_until(&run, "the question", COMES_IN, || copy.ok(&["notices"]).text.contains("changed outside SoftPresenter"));
    another_comes_in(&run, &copy, "Beta");
    assert!(has("Morning") && !has("Noon"), "{}", copy.ok(&["themes"]).text);
    copy.quit().assert_clean(&run);
}

/// A theme an audience screen has for its own is asked about while anything is on screen, whatever
/// theme the song on it has; with nothing on, its change comes in by itself.
#[test]
fn a_screens_own_theme_changed_outside_waits_while_anything_is_on_screen() {
    let Some(run) = Run::new("a_screens_own_theme_changed_outside_waits_while_anything_is_on_screen") else { return };
    let copy = run.start(&[LOOK_OFTEN]);
    copy.ok(&["theme", "duplicate", "Built-in", "as", "Evening"]);
    copy.ok(&["song", "new", "River", "--words", "The river flows"]);
    let folder = run.data.join("Themes");
    let find = || {
        let files = std::fs::read_dir(&folder).into_iter().flatten().flatten().map(|entry| entry.path());
        files.into_iter().find(|path| std::fs::read_to_string(path).is_ok_and(|text| text.contains("\"Evening\"")))
    };
    wait_until(&run, "the theme's file", COMES_IN, || find().is_some());
    let file = find().expect("the theme's file");
    let rename = |to: &str| {
        let mut theme = sp_model::Theme::from_json(&std::fs::read_to_string(&file).expect("it")).expect("a theme");
        theme.name = to.to_owned();
        std::fs::write(&file, theme.to_json()).expect("changed outside");
    };
    let has = |name: &str| copy.ok(&["themes"]).data.to_string().contains(&format!("\"{name}\""));
    copy.ok(&["screen", "set", "Screen 1", "theme=Evening"]);
    rename("Morning");
    wait_until(&run, "the change, with nothing on screen", COMES_IN, || has("Morning"));
    copy.ok(&["go", "River"]);
    rename("Noon");
    wait_until(&run, "the question", COMES_IN, || copy.ok(&["notices"]).text.contains("changed outside SoftPresenter"));
    another_comes_in(&run, &copy, "Beta");
    assert!(has("Morning") && !has("Noon"), "{}", copy.ok(&["themes"]).text);
    copy.quit().assert_clean(&run);
}

/// Done in Edit Words on a song changed since it was opened there (in its file, by `sp`, or in its
/// file while on screen, which waits on Reload or Keep mine): the change stays in the song, the words
/// typed go in a copy, and a notice says so. Unchanged, they go in the song.
#[test]
fn done_in_edit_words_keeps_a_change_made_elsewhere_and_the_words_typed() {
    for how in ["file", "sp", "on screen", "unchanged"] {
        let Some(run) = Run::new("done_in_edit_words_keeps_a_change_made_elsewhere_and_the_words_typed") else {
            return;
        };
        let alpha = put_song(&run, "Alpha", "Alpha words");
        let press = run.file("press Done");
        let press_done = press.to_string_lossy().into_owned();
        let copy = run.start(&[
            LOOK_OFTEN,
            ("SOFTPRESENTER_WORDS_TYPED", WORDS_TYPED),
            ("SOFTPRESENTER_WORDS_DONE_WHEN", &press_done),
        ]);
        if how == "on screen" {
            copy.ok(&["go", "Alpha"]);
        }
        copy.ok(&["view", "words", "Alpha"]);
        match how {
            "sp" => drop(copy.ok(&["slide", "text", "Alpha", "1", "Words from elsewhere"])),
            "unchanged" => {}
            _ => {
                change_outside(&alpha, "Alpha words");
                another_comes_in(&run, &copy, "Beta");
            }
        }
        std::fs::write(&press, "").expect("Done");
        wait_until(&run, "Done", COMES_IN, || {
            copy.status();
            !press.exists()
        });
        let notices = copy.ok(&["notices"]).text;
        if how == "unchanged" {
            assert!(song_says(&copy, "Alpha", TYPED) && !has_song(&copy, "Alpha copy"), "{}", run.context());
            assert!(!notices.contains("changed elsewhere"), "{notices}");
            copy.quit().assert_clean(&run);
            continue;
        }
        assert!(has_song(&copy, "Alpha copy"), "{how}: {:?}{}", titles(&copy), run.context());
        assert!(notices.contains("was changed elsewhere. The words you typed are in"), "{how}: {notices}");
        if how == "on screen" {
            copy.assert_live("Alpha", 1);
            assert_eq!(asked_about_files(&copy), 1, "{how}: its question stays: {notices}");
            copy.ok(&["song", "reload", "Alpha", "--now"]);
        }
        assert_words_in_a_copy(&run, &copy, "Alpha", "Words from elsewhere");
        copy.quit().assert_clean(&run);
        // Nothing of it is made again at the quit.
        let copy = run.start(&[]);
        assert_words_in_a_copy(&run, &copy, "Alpha", "Words from elsewhere");
        copy.quit().assert_clean(&run);
    }
}

/// With nothing typed, Done on a song changed since changes nothing: the song is as changed.
#[test]
fn done_in_edit_words_with_nothing_typed_leaves_a_change_made_elsewhere() {
    let name = "done_in_edit_words_with_nothing_typed_leaves_a_change_made_elsewhere";
    let Some(run) = Run::new(name) else { return };
    let alpha = put_song(&run, "Alpha", "Alpha words");
    let press = run.file("press Done");
    let press_done = press.to_string_lossy().into_owned();
    let copy = run.start(&[LOOK_OFTEN, ("SOFTPRESENTER_WORDS_DONE_WHEN", &press_done)]);
    copy.ok(&["view", "words", "Alpha"]);
    retitle(&alpha, "Alpha changed", "Words from elsewhere");
    wait_until(&run, "the change", COMES_IN, || has_song(&copy, "Alpha changed"));
    std::fs::write(&press, "").expect("Done");
    wait_until(&run, "Done", COMES_IN, || {
        copy.status();
        !press.exists()
    });
    assert!(song_says(&copy, "Alpha changed", "Words from elsewhere"));
    assert!(!titles(&copy).iter().any(|title| title.ends_with(" copy")), "{:?}", titles(&copy));
    assert!(!copy.ok(&["notices"]).text.contains("changed elsewhere"));
    copy.quit().assert_clean(&run);
    assert!(std::fs::read_to_string(&alpha).expect("its file").contains("Words from elsewhere"));
}
