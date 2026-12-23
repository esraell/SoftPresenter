//! Tests of the watcher's own parts. The whole of it, with the app, is tried in `tests/e2e.rs`.

use serde_json::{Value, json};

use super::super::tests::{folder, gunzip, serve};
use super::super::{crash_files, queue_files, queue_folder, random_hex, write_saved};
use super::*;

const APP: u32 = 4321;

fn saved(enabled: Option<bool>, seen: bool) -> Saved {
    Saved { enabled, seen, install_id: random_hex() }
}

/// A crash as the panic hook writes one, with a name and a folder in its message.
fn crashed(root: &Path, message: &str) {
    let record = CrashRecord {
        message: message.to_owned(),
        location: "/Users/janesmith/dev/sp/crates/sp-app/src/deck.rs:412:17".to_owned(),
        thread: "main".to_owned(),
        backtrace:
            "   0: sp_app::deck::Deck::show\n             at /Users/janesmith/dev/sp/crates/sp-app/src/deck.rs:412:17"
                .to_owned(),
        uptime_s: 60,
    };
    std::fs::write(root.join("crash-1.json"), serde_json::to_string(&record).unwrap()).unwrap();
}

/// What a run of the program `program` had kept: a whole report, with everything a report may hold.
fn kept(root: &Path, program: u32, saved: &Saved) -> Value {
    let fixtures: Value = serde_json::from_str(include_str!("../../testdata/anonymous-report-fixtures.json")).unwrap();
    let mut report = fixtures["valid"]["full"].clone();
    report["install_id"] = json!(saved.install_id);
    let folder = this_run::folder(root);
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("pid"), program.to_string()).unwrap();
    std::fs::write(folder.join("report.json.gz"), format::gzip(report.to_string().as_bytes())).unwrap();
    report
}

fn local(url: String) -> Target {
    Target { url, local: true }
}

#[test]
fn the_link_ends_the_watcher_on_a_word_and_a_close_without_one_is_an_end() {
    assert_eq!([&b"q"[..], b"x", b"  q"].map(listen), [Said::Nothing; 3]);
    assert_eq!([&b""[..], b"abc"].map(listen), [Said::Ended; 2]);
}

#[test]
fn the_watcher_takes_only_a_number() {
    let args = |words: &[&str]| words.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>();
    assert_eq!(asked(&args(&["412"])), Some(412));
    for wrong in [&[][..], &[""], &["-1"], &["+1"], &["412", "/tmp"], &["http://127.0.0.1"], &["99999999999"]] {
        assert_eq!(asked(&args(wrong)), None, "{wrong:?}");
    }
}

/// A crash's report holds the crash and what the run's kept report says of the computer, and nothing
/// else of that report: no minute, event, count, line of the log or number of the run.
#[test]
fn a_crash_is_sent_with_the_computer_and_nothing_else_of_the_run() {
    let root = folder("watcher-send");
    let saved = saved(Some(true), true);
    write_saved(&root, &saved).unwrap();
    let whole = kept(&root, APP, &saved);
    crashed(&root, "could not open \"Amazing Grace.mp4\" in /Users/janesmith/Songs");
    let (url, got) = serve(vec![201; 2]);
    after_the_end(APP, &local(url), &root, || None);
    let got = got.lock().unwrap();
    assert_eq!(got.len(), 1);
    let report = gunzip(&got[0].body);
    assert_eq!(super::super::check::report(&report), Ok(()), "{report:#}");
    let mut fields: Vec<&str> = report.as_object().unwrap().keys().map(String::as_str).collect();
    fields.sort_unstable();
    let expected = [
        "app",
        "cpu",
        "crash",
        "displays",
        "gpu",
        "install_id",
        "integrations",
        "kind",
        "language",
        "os",
        "outputs",
        "ram_gb",
        "sent_at",
        "v",
    ];
    assert_eq!(fields, expected);
    for same in ["os", "cpu", "ram_gb", "gpu", "displays", "outputs", "integrations", "language", "install_id"] {
        assert_eq!(report[same], whole[same], "{same}");
    }
    let crash = json!({
        "location": "crates/sp-app/src/deck.rs:412:17",
        "thread": "main",
        "backtrace": "   0: sp_app::deck::Deck::show\n             at crates/sp-app/src/deck.rs:412:17",
        "uptime_s": 60,
    });
    assert_eq!(report["crash"], crash, "the message could hold a name, so it isn't there");
    // The record is gone, nothing waits, and what is kept of the run is left for the next start.
    assert!(crash_files(&root).is_empty() && queue_files(&queue_folder(&root)).is_empty());
    assert!(this_run::kept_by(&root, APP).is_some());
    let _ = std::fs::remove_dir_all(root);
}

/// The report kept by another run, or under another number, says nothing of this one.
#[test]
fn only_the_same_runs_report_says_what_the_computer_is() {
    let root = folder("watcher-other");
    let mine = saved(Some(true), true);
    let about = |app| Computer::of(app, &root, &mine).crash(&CrashRecord::default()).expect("a report");
    kept(&root, APP, &mine);
    assert!(gunzip(&about(APP)).get("gpu").is_some());
    assert!(gunzip(&about(APP + 1)).get("gpu").is_none(), "another run's");
    kept(&root, APP, &saved(Some(true), true));
    assert!(gunzip(&about(APP)).get("gpu").is_none(), "another number's");
    let _ = std::fs::remove_dir_all(root);
}

/// Off, never told, no choice where reports start off, and settings that can't be read: nothing goes,
/// and the record is left for the next start to delete.
#[test]
fn nothing_goes_unless_the_person_was_told_and_reports_are_on() {
    assert!(may_send(&saved(Some(true), true), || false) && may_send(&saved(None, true), || true));
    assert!(!may_send(&saved(None, true), || false), "no choice made, where reports start off");
    let root = folder("watcher-off");
    let (url, got) = serve(vec![201; 4]);
    let target = local(url);
    crashed(&root, "");
    after_the_end(APP, &target, &root, || None);
    for no in [saved(Some(false), true), saved(Some(true), false)] {
        write_saved(&root, &no).unwrap();
        after_the_end(APP, &target, &root, || None);
    }
    std::fs::write(root.join("settings.json"), "{ not json").unwrap();
    after_the_end(APP, &target, &root, || None);
    assert_eq!((got.lock().unwrap().len(), crash_files(&root).len()), (0, 1));
    let _ = std::fs::remove_dir_all(root);
}

/// Without the network a crash waits in the queue; not when reports were turned off, or the number
/// reset, by an app started again meanwhile. A record another has taken is not sent.
#[test]
fn a_crash_that_cannot_go_waits_and_one_taken_or_turned_off_is_not_sent() {
    let root = folder("watcher-offline");
    let mine = saved(Some(true), true);
    write_saved(&root, &mine).unwrap();
    crashed(&root, "");
    let nobody = local("http://127.0.0.1:1/v1/public/report".to_owned());
    after_the_end(APP, &nobody, &root, || None);
    let waits = queue_files(&queue_folder(&root));
    assert_eq!((waits.len(), crash_files(&root).len()), (1, 0));
    let body = std::fs::read(&waits[0]).unwrap();
    assert_eq!(gunzip(&body)["kind"], "crash");
    std::fs::remove_file(&waits[0]).unwrap();
    let (url, got) = serve(vec![201]);
    let target = local(url);
    for changed in [Saved { enabled: Some(false), ..mine.clone() }, saved(Some(true), true)] {
        write_saved(&root, &changed).unwrap();
        send(&target, &root, &mine, &body, SEND_WITHIN);
    }
    // (A connection may have been made; no report left on it.)
    assert!(got.lock().unwrap().iter().all(|received| received.body.is_empty()));
    assert!(queue_files(&queue_folder(&root)).is_empty());
    assert!(!claim(&root.join("crash-1.json")), "it was taken");
    let _ = std::fs::remove_dir_all(root);
}

/// A record that can't be taken (here its folder can't be changed) isn't put in the queue, by the
/// reporter either: another may be sending it, and at each round it would go again.
#[cfg(unix)]
#[test]
fn a_record_that_cannot_be_taken_is_not_sent_by_the_reporter() {
    use std::os::unix::fs::PermissionsExt;
    let _guard = super::super::tests::counting();
    let root = folder("watcher-claim");
    std::fs::create_dir_all(queue_folder(&root)).unwrap();
    crashed(&root, "");
    let mut reporter = super::super::tests::reporter(None, &root, true, true);
    let allow = |mode| std::fs::set_permissions(&root, std::fs::Permissions::from_mode(mode)).unwrap();
    allow(0o500);
    reporter.queue_crashes(&crash_files(&root), &crate::reports::Facts::default());
    allow(0o700);
    assert_eq!((crash_files(&root).len(), queue_files(&queue_folder(&root)).len()), (1, 0));
    reporter.queue_crashes(&crash_files(&root), &crate::reports::Facts::default());
    assert_eq!((crash_files(&root).len(), queue_files(&queue_folder(&root)).len()), (0, 1));
    let _ = std::fs::remove_dir_all(root);
}

/// The app quits while the watcher's start is held up: the quit goes on within a moment, and the watcher
/// is told of it once it is there, by the thread that started it. None is started after that.
#[cfg(unix)]
#[test]
fn a_quit_never_waits_for_a_watcher_whose_start_is_held_up() {
    use std::sync::{Arc, mpsc::channel};
    // `cat` in the watcher's place gives back what it was told.
    let started = || {
        let mut command = std::process::Command::new("cat");
        command.stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped());
        let mut child = command.spawn().unwrap();
        let (stdin, told) = (child.stdin.take(), child.stdout.take().unwrap());
        (Link { child, stdin }, told)
    };
    let keeper = Arc::new(Keeper::new());
    let ((starting, is_starting), (let_go, held)) = (channel(), channel::<()>());
    let reporter = std::thread::spawn({
        let keeper = keeper.clone();
        move || {
            let mut told = None;
            keeper.keep(|| {
                starting.send(()).unwrap();
                held.recv().unwrap();
                let (link, out) = started();
                told = Some(out);
                Some(link)
            });
            // Closed as the end of the app closes it.
            drop(keeper.link().take());
            let mut said = String::new();
            told.unwrap().read_to_string(&mut said).unwrap();
            said
        }
    });
    is_starting.recv().unwrap();
    let (gone, is_gone) = channel();
    std::thread::spawn({
        let keeper = keeper.clone();
        move || {
            keeper.quit();
            let _ = gone.send(());
        }
    });
    let quit = is_gone.recv_timeout(Duration::from_secs(5));
    let_go.send(()).unwrap();
    assert!(quit.is_ok(), "the quit waited for the watcher's start");
    // Without the word its pipe would have closed on nothing, which is a crash.
    assert_eq!(reporter.join().unwrap(), "q");
    keeper.keep(|| panic!("started though the app is quitting"));
}

/// A crash no panic noted is sent as the system wrote it, or waits in the queue; where a panic's record
/// waits, the system isn't asked.
#[test]
fn a_crash_the_system_wrote_down_is_sent_where_no_panic_was_noted() {
    let root = folder("watcher-native");
    let mine = saved(Some(true), true);
    write_saved(&root, &mine).unwrap();
    let native = || Some(CrashRecord { message: "Ended by exception c0000005".to_owned(), ..Default::default() });
    let (url, got) = serve(vec![201; 2]);
    let target = local(url);
    after_the_end(APP, &target, &root, native);
    let report = gunzip(&got.lock().unwrap()[0].body);
    assert_eq!(super::super::check::report(&report), Ok(()));
    assert_eq!(report["crash"], json!({ "message": "Ended by exception c0000005", "uptime_s": 0 }));
    after_the_end(APP, &local("http://127.0.0.1:1/v1/public/report".to_owned()), &root, native);
    assert_eq!(queue_files(&queue_folder(&root)).len(), 1);
    crashed(&root, "");
    after_the_end(APP, &target, &root, || panic!("the panic's record is there"));
    assert_eq!(got.lock().unwrap().len(), 2);
    write_saved(&root, &saved(Some(false), true)).unwrap();
    after_the_end(APP, &target, &root, || panic!("not asked where reports are off"));
    let _ = std::fs::remove_dir_all(root);
}

/// A Mac's crash goes through the log's cleaner and the format's check with its exception and steps
/// whole.
#[test]
fn a_macs_crash_is_sent_with_its_exception_and_steps() {
    let native = native::Native {
        what: "EXC_BAD_ACCESS (SIGSEGV)".to_owned(),
        thread: Some("output".to_owned()),
        steps: ["libsystem_kernel.dylib", "libc++.1.dylib", "softpresenter", "other"]
            .map(|m| (m.to_owned(), 40_248))
            .into(),
    };
    let root = folder("watcher-native-mac");
    write_saved(&root, &saved(Some(true), true)).unwrap();
    let (url, got) = serve(vec![201]);
    after_the_end(APP, &local(url), &root, || Some(native.record(77)));
    let report = gunzip(&got.lock().unwrap()[0].body);
    assert_eq!(super::super::check::report(&report), Ok(()));
    let steps = "   0: libsystem_kernel.dylib + 0x9d38\n   1: libc++.1.dylib + 0x9d38\n   2: softpresenter + 0x9d38\n   \
        3: other + 0x9d38";
    assert_eq!(
        report["crash"],
        json!({"message": "Ended by EXC_BAD_ACCESS (SIGSEGV)", "thread": "output", "backtrace": steps, "uptime_s": 77})
    );
    let _ = std::fs::remove_dir_all(root);
}
