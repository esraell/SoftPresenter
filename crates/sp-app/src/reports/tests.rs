//! Tests of the anonymous reports: that what the app makes has exactly the format's shape (the
//! fixtures the server's own test reads), that what the fixtures say must be refused is left
//! out by the app before it would ever be sent, that nothing is written or sent before the
//! person has been told, and that off stops at once. Sending goes to a server on this computer
//! (no network beyond 127.0.0.1).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;

use serde_json::{Value, json};

use super::format::{About, Collector, CrashRecord};
use super::stats::{Count, Taken};
use super::*;

const FIXTURES: &str = include_str!("../testdata/anonymous-report-fixtures.json");

/// The counters are the program's own, one set for every test: tests that count take turns,
/// with the counting on.
pub fn counting() -> std::sync::MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    let guard = TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    stats::switch_on();
    this_run::another_program();
    guard
}

fn fixtures() -> Value {
    serde_json::from_str(FIXTURES).expect("the fixtures are JSON")
}

pub fn folder(name: &str) -> PathBuf {
    let path = crate::test_folder::folder().join(format!(
        "sp-reports-{name}-{}-{}",
        std::process::id(),
        jiff::Timestamp::now().as_nanosecond()
    ));
    std::fs::create_dir_all(&path).unwrap();
    path
}

pub fn gunzip(body: &[u8]) -> Value {
    serde_json::from_reader(flate2::read::GzDecoder::new(body)).expect("a report is gzipped JSON")
}

fn scrubber() -> Scrubber {
    Scrubber::new(Some("/Users/janesmith"), Some("janesmith"))
}

/// A fixture's invalid report: the valid one it names, with the value at its path replaced or
/// removed.
fn spoiled(fixtures: &Value, case: &Value) -> Value {
    let mut report = fixtures["valid"][case["from"].as_str().unwrap()].clone();
    let path = case["path"].as_array().unwrap();
    let (last, parents) = path.split_last().unwrap();
    let mut at = &mut report;
    for step in parents {
        at = match step {
            Value::String(key) => &mut at[key.as_str()],
            step => &mut at[step.as_u64().unwrap() as usize],
        };
    }
    let remove = case["remove"].as_bool().unwrap_or(false);
    match last {
        Value::String(key) if remove => {
            at.as_object_mut().unwrap().remove(key);
        }
        Value::String(key) => at[key.as_str()] = case["value"].clone(),
        step => at[step.as_u64().unwrap() as usize] = case["value"].clone(),
    }
    report
}

// ---------------------------------------------------------------------------------------------
// The format

/// A report says the version the app says, a pre-release's too, and the commit the build was given.
/// (Built with SOFTPRESENTER_RELEASE_VERSION and SOFTPRESENTER_GIT_COMMIT set, it is those it says.)
#[test]
fn a_report_says_the_apps_own_version_and_the_commit_it_was_built_from() {
    let (hardware, gpu, facts) = (info::Hardware::default(), GpuFacts::default(), Facts::default());
    let mut report = serde_json::to_value(format::base("report", &about(&hardware, &gpu, &facts))).unwrap();
    assert_eq!(report["app"]["version"], crate::updates::VERSION);
    let given = option_env!("SOFTPRESENTER_GIT_COMMIT").filter(|commit| check::is_commit(commit));
    assert_eq!(report["app"]["commit"], given.unwrap_or("unknown"));
    for version in ["1.0.0", "1.0.1-dev.3", "0.9.0-dev.39"] {
        report["app"]["version"] = version.into();
        report["app"]["commit"] = "2c47f79791692a0f870fa21d52ab52dc232898a7".into();
        assert_eq!(check::report(&report), Ok(()), "{version}");
    }
}

/// The packaging scripts' commit: as given, git's, or the one an export carries; and a version to
/// share isn't built without one.
#[cfg(unix)]
#[test]
fn a_packages_commit_is_found_in_a_checkout_and_in_an_exported_folder() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let outer = folder("source-commit");
    let copy = outer.join("copy");
    std::fs::create_dir_all(copy.join("scripts")).unwrap();
    std::fs::create_dir_all(copy.join("packaging")).unwrap();
    std::fs::copy(repo.join("scripts/source-commit.sh"), copy.join("scripts/source-commit.sh")).unwrap();
    // As it is in the repository (in an export, git has filled it in).
    std::fs::write(copy.join("packaging/source-commit"), "$Format:%H$\n").unwrap();
    let say = |set: &[(&str, &str)]| {
        let mut run = std::process::Command::new("sh");
        run.arg(copy.join("scripts/source-commit.sh"));
        for name in ["SOFTPRESENTER_GIT_COMMIT", "SOFTPRESENTER_RELEASE_VERSION", "SOFTPRESENTER_DEV_VERSION"] {
            run.env_remove(name);
        }
        let out = run.envs(set.iter().copied()).output().unwrap();
        out.status.success().then(|| String::from_utf8(out.stdout).unwrap().trim().to_owned())
    };
    let git = |at: &Path, args: &[&str]| {
        let run = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@localhost", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(at)
            .output()
            .unwrap();
        assert!(run.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&run.stderr));
        String::from_utf8(run.stdout).unwrap().trim().to_owned()
    };
    let release = ("SOFTPRESENTER_RELEASE_VERSION", "1.0.1");
    // A copied folder, inside another repository, whose commit it isn't.
    git(&outer, &["init", "-q"]);
    git(&outer, &["commit", "-q", "--allow-empty", "-m", "outer"]);
    assert_eq!(say(&[]).as_deref(), Some("unknown"));
    assert_eq!(say(&[release]), None);
    assert_eq!(say(&[("SOFTPRESENTER_DEV_VERSION", "1.0.1-dev.3")]), None);
    // As given.
    assert_eq!(say(&[release, ("SOFTPRESENTER_GIT_COMMIT", "2c47f7979")]).as_deref(), Some("2c47f7979"));
    assert_eq!(say(&[("SOFTPRESENTER_GIT_COMMIT", "master")]), None);
    // A checkout, and what git exports from it.
    std::fs::copy(repo.join(".gitattributes"), copy.join(".gitattributes")).unwrap();
    git(&copy, &["init", "-q"]);
    git(&copy, &["add", "."]);
    git(&copy, &["commit", "-q", "-m", "inner"]);
    let head = git(&copy, &["rev-parse", "HEAD"]);
    assert_eq!(say(&[release]).as_deref(), Some(head.as_str()));
    // Changed since, by a file or a new one, it isn't that commit: no release says it is, and a
    // report of any other build says "unknown".
    let given = format!("{head}-dirty");
    let new = copy.join("new.txt");
    std::fs::write(&new, "new").unwrap();
    assert_eq!(say(&[release]), None);
    assert_eq!(say(&[]).as_deref(), Some(given.as_str()));
    assert!(!check::is_commit(&given));
    std::fs::remove_file(&new).unwrap();
    let attributes = std::fs::read(copy.join(".gitattributes")).unwrap();
    std::fs::write(copy.join(".gitattributes"), "").unwrap();
    assert_eq!(say(&[release]), None);
    std::fs::write(copy.join(".gitattributes"), attributes).unwrap();
    assert_eq!(say(&[release]).as_deref(), Some(head.as_str()));
    assert_eq!(say(&[release, ("SOFTPRESENTER_GIT_COMMIT", given.as_str())]), None);
    git(&copy, &["archive", "-o", "../export.tar", "HEAD"]);
    std::fs::remove_dir_all(copy.join(".git")).unwrap();
    let unpacked =
        std::process::Command::new("tar").args(["-xf", "../export.tar"]).current_dir(&copy).status().unwrap();
    assert!(unpacked.success());
    assert_eq!(say(&[release]).as_deref(), Some(head.as_str()));
    std::fs::remove_dir_all(&outer).unwrap();
}

#[test]
fn the_check_takes_the_valid_fixtures_and_refuses_every_invalid_one() {
    let fixtures = fixtures();
    for (name, report) in fixtures["valid"].as_object().unwrap() {
        assert_eq!(check::report(report), Ok(()), "{name} must be taken");
    }
    let cases = fixtures["invalid"].as_array().unwrap();
    assert!(cases.len() >= 50, "the fixtures hold the reports to refuse");
    for case in cases {
        let report = spoiled(&fixtures, case);
        let said = check::report(&report);
        assert!(said.is_err(), "{} must be refused", case["name"]);
        // What is wrong is said without repeating what was sent.
        if let Some(value) = case["value"].as_str().filter(|value| value.len() > 8) {
            assert!(!said.unwrap_err().contains(value), "{}", case["name"]);
        }
    }
}

/// Every key the app's report has, at any depth, as `minutes[].cpu.app`.
fn keys(value: &Value, path: &str, out: &mut std::collections::BTreeSet<String>) {
    match value {
        Value::Object(object) => {
            for (key, inner) in object {
                // The names of features are codes, not fields.
                let here = if path == "features" { "features.*".to_owned() } else { format!("{path}.{key}") };
                out.insert(here.trim_start_matches('.').to_owned());
                keys(inner, here.trim_start_matches('.'), out);
            }
        }
        Value::Array(items) => {
            for inner in items {
                keys(inner, &format!("{path}[]"), out);
            }
        }
        _ => {}
    }
}

fn hardware() -> info::Hardware {
    info::Hardware {
        os: "windows".to_owned(),
        // A name the format doesn't take as it is: the app cleans it.
        os_version: "Windows 11 Pro «Церковь» (build 26100)".to_owned(),
        arch: "x86_64".to_owned(),
        cpu_model: "Intel(R) Core(TM) i7-12700 CPU @ 2.10GHz ".repeat(4),
        cores: 20,
        ram_mb: 16_258,
    }
}

fn facts() -> Facts {
    Facts {
        view: "service",
        displays: vec![
            facts::DisplayFact { w: 1920, h: 1080, scale: 1.0, hz: Some(60.0), main: true },
            facts::DisplayFact { w: 3840, h: 2160, scale: 1.5, hz: Some(59.94), main: false },
        ],
        outputs: facts::OutputCounts { audience: 1, stage: 1, on: 2, display: 1, window: 0, ndi: 1, decklink: 0 },
        windows_on: facts::WindowsOn { full: 1, window: 0 },
        ndi: true,
        decklink: false,
        language: "ru",
        scene: vec!["video", "player_ffmpeg", "song"],
        video_size: Some((1920, 1080, 29.97)),
        video_file: Some(PathBuf::from("/Users/janesmith/Movies/Easter Service.mp4")),
    }
}

fn gpu() -> GpuFacts {
    GpuFacts {
        name: "Intel(R) UHD Graphics 770".to_owned(),
        backend: "Dx12".to_owned(),
        driver: "Intel Corporation 31.0.101.2125".to_owned(),
        device_type: "IntegratedGpu".to_owned(),
    }
}

/// A collector as full as the app can make it: more rows than the format takes, of every kind.
fn full_collector(minutes: usize) -> Collector {
    let mut collector = Collector::default();
    let clock = stats::Clock::new();
    for ms in [3, 4, 5, 70, 120] {
        clock.add(Duration::from_millis(ms));
    }
    let mut taken = Taken { pass: clock.take(), ..Taken::default() };
    for (at, count) in taken.counts.iter_mut().enumerate() {
        *count = 1000 + at as u64;
    }
    let _ = Count::Keys;
    let facts = facts();
    for minute in 0..minutes {
        for tick in 0..format::TICKS_PER_MINUTE {
            let sample = sample::Sample {
                app_cpu: 40.5 + minute as f32,
                kids_cpu: 100.25,
                system_cpu: 30.0,
                app_mb: 900.4,
                kids_mb: 200.0,
                free_mb: Some(4000.0 - tick as f32),
            };
            collector.tick(f64::from(tick) * 5.0, 1_795_600_000 + minute as i64 * 60, Some(sample), &taken, &facts);
        }
    }
    let events = (0..260)
        .map(|at| stats::Event {
            t: at as f64 * 1.37,
            kind: ["slow_pass", "freeze_window", "display_added", "notice", "problem"][at % 5],
            n: (at % 2 == 0).then_some(at as f64),
            ms: (at % 3 == 0).then_some(61.54),
            step: (at % 5 == 0).then_some((drawing::STEPS[at % drawing::STEPS.len()], 60.04)),
        })
        // A code the format would refuse never reaches a report.
        .chain([stats::Event { t: 1.0, kind: "Amazing Grace", n: None, ms: None, step: None }])
        .collect();
    collector.take_events(events);
    collector.take_features((0..130).map(|at| (format!("menu_tool_{at}"), at)).collect());
    collector.take_features(vec![("Amazing Grace".to_owned(), 1), ("view_bible".to_owned(), 7)]);
    collector.take_problems(
        (0..30).map(|at| format!("[video] the decoder stopped: error -{at} after a long wait for a picture")).collect(),
    );
    collector
}

fn about<'a>(hardware: &'a info::Hardware, gpu: &'a GpuFacts, facts: &'a Facts) -> About<'a> {
    About {
        install_id: "5f0c1e7a9b3d4c2e8a6f0b1d2c3e4f5a",
        session: "0a1b2c3d4e5f60718293a4b5c6d7e8f9",
        hardware,
        gpu: Some(gpu),
        facts: Some(facts),
        ffmpeg: true,
        uptime_s: 905,
        now_unix: 1_795_608_000,
    }
}

fn full_drawing() -> drawing::Drawing {
    drawing::Drawing {
        window_present: Some("fifo_relaxed"),
        screen_present: Some("fifo"),
        adapters: Some(drawing::Adapters { integrated: 1, discrete: 1, cpu: 1, ..drawing::Adapters::default() }),
    }
}

/// A drawing of the operator's window that took a second and spent most of it in one step.
fn stuck_in(step: &str) -> drawing::Steps {
    let ms = Duration::from_millis;
    let mut steps = drawing::Steps {
        set_up: ms(1),
        layout: ms(6),
        paint: crate::repaints::PaintTimes {
            tessellate: ms(2),
            upload: ms(3),
            acquire: ms(4),
            submit: ms(5),
            present: ms(1),
        },
    };
    let long = ms(900);
    match step {
        "set_up" => steps.set_up = long,
        "layout" => steps.layout = long,
        "tessellate" => steps.paint.tessellate = long,
        "upload" => steps.paint.upload = long,
        "acquire" => steps.paint.acquire = long,
        "submit" => steps.paint.submit = long,
        "present" => steps.paint.present = long,
        // The time no step covers.
        "other" => {}
        step => panic!("no such step: {step}"),
    }
    steps
}

#[test]
fn a_slow_drawing_of_the_window_says_the_step_it_spent_longest_in() {
    let _guard = counting();
    let took = Duration::from_millis(1000);
    for step in drawing::STEPS {
        let steps = stuck_in(step);
        let (code, spent) = steps.slowest(took);
        assert_eq!(code, step);
        // `other` is what the steps leave: 1000 less their 22.
        let expected = if step == "other" { 978 } else { 900 };
        assert_eq!(spent, Duration::from_millis(expected), "{step}");
    }
    // Through the counting, into a report the check takes. (One a second is noted, whichever
    // test drew last, so it is waited for.)
    let _ = stats::take_events();
    let began = Instant::now();
    let event = loop {
        stats::ui_frame(took, &stuck_in("acquire"));
        if let Some(event) = stats::take_events().into_iter().find(|event| event.kind == "slow_frame") {
            break event;
        }
        assert!(began.elapsed() < Duration::from_secs(5), "no slow frame was noted");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!((event.ms, event.step), (Some(1000.0), Some(("acquire", 900.0))));
    let mut collector = Collector::default();
    collector.take_events(vec![event]);
    let (hardware, gpu, facts) = (hardware(), gpu(), facts());
    let report = format::running(&about(&hardware, &gpu, &facts), &mut collector, true);
    let made = gunzip(&format::fit(report).expect("it passes the check"));
    assert_eq!(made["events"][0]["step"], json!("acquire"));
    assert_eq!(made["events"][0]["step_ms"], json!(900.0));
}

/// What the counting costs a drawing that isn't slow, reports on: printed (`--nocapture`), and
/// far under what a drawing takes even on a busy computer building without optimising.
#[test]
fn an_ordinary_drawing_costs_next_to_nothing_and_notes_nothing() {
    let _guard = counting();
    let _ = stats::take_events();
    const DRAWINGS: u32 = 100_000;
    let steps = stuck_in("other");
    let one = |on: bool| {
        if on {
            stats::switch_on();
        } else {
            stats::switch_off();
        }
        // The quickest of several goes: what else the computer does only ever adds.
        let quickest = (0..10).map(|_| {
            let began = Instant::now();
            for _ in 0..DRAWINGS {
                stats::ui_frame(std::hint::black_box(Duration::from_millis(4)), std::hint::black_box(&steps));
            }
            began.elapsed()
        });
        quickest.min().unwrap_or_default().as_nanos() as f64 / f64::from(DRAWINGS)
    };
    let (off, on) = (one(false), one(true));
    let slowest = {
        let began = Instant::now();
        for _ in 0..DRAWINGS {
            std::hint::black_box(std::hint::black_box(&steps).slowest(Duration::from_secs(1)));
        }
        began.elapsed().as_nanos() as f64 / f64::from(DRAWINGS)
    };
    println!("a drawing's counting: {on:.1} ns on, {off:.1} ns off; finding the slowest step {slowest:.1} ns");
    assert!(on < 500.0, "{on} ns a drawing");
    assert!(!stats::take_events().iter().any(|event| event.kind == "slow_frame"), "an ordinary drawing is no event");
}

#[test]
fn the_reasons_for_pictures_not_shown_are_counted_only_while_reports_are_on() {
    use drawing::NotShown;
    let _guard = counting();
    let _ = stats::take();
    let reasons = [NotShown::Late, NotShown::TimedOut, NotShown::Covered, NotShown::SetUp];
    let shown_not = |times: usize| {
        for (at, why) in reasons.into_iter().enumerate() {
            for _ in 0..(at + 1) * times {
                stats::bump(why.count());
            }
        }
    };
    shown_not(1);
    let taken = stats::take();
    let mut collector = Collector::default();
    collector.tick(5.0, 1_795_600_000, None, &taken, &facts());
    collector.close_minute(5.0, 1_795_600_000);
    let (hardware, gpu, facts) = (hardware(), gpu(), facts());
    let report = format::running(&about(&hardware, &gpu, &facts), &mut collector, true);
    let made: Value = serde_json::from_str(&format::json(&report)).unwrap();
    assert_eq!(
        made["minutes"][0]["screens"]["not_shown_by"],
        json!({ "late": 1, "timed_out": 2, "covered": 3, "set_up": 4 })
    );
    assert_eq!(made["minutes"][0]["windows_on"], json!({ "full": 1, "window": 0 }));
    // Off: none of it is counted, and a slow drawing is no event.
    stats::switch_off();
    shown_not(3);
    stats::ui_frame(Duration::from_secs(1), &stuck_in("acquire"));
    assert_eq!(stats::take().counts, [0; stats::COUNTS]);
    assert!(stats::take_events().is_empty());
}

#[test]
fn a_problem_reports_details_have_none_of_the_drawing_fields() {
    let (hardware, gpu, facts) = (hardware(), gpu(), facts());
    let made: Value =
        serde_json::from_str(&format::json(&format::base("report", &about(&hardware, &gpu, &facts)))).unwrap();
    assert!(made.get("drawing").is_none(), "{made:#}");
}

#[test]
fn what_the_app_makes_has_the_fixtures_shape_and_passes_the_check() {
    let _guard = counting();
    let fixtures = fixtures();
    let (hardware, gpu, facts) = (hardware(), gpu(), facts());
    let mut collector = full_collector(40);
    let mut report = format::running(&about(&hardware, &gpu, &facts), &mut collector, true);
    report.drawing = Some(full_drawing());
    let made: Value = serde_json::from_str(&format::json(&report)).unwrap();
    assert_eq!(check::report(&made), Ok(()), "{made:#}");
    // Every field the app sends is one the valid fixture has: the app adds nothing of its own.
    let (mut ours, mut theirs) = (Default::default(), Default::default());
    keys(&made, "", &mut ours);
    keys(&fixtures["valid"]["full"], "", &mut theirs);
    let extra: Vec<&String> = ours.difference(&theirs).collect();
    assert!(extra.is_empty(), "the app sends fields the format's fixture doesn't have: {extra:?}");
    // And every field the fixture has, the app can fill.
    let missing: Vec<&String> = theirs.difference(&ours).filter(|key| !key.ends_with(".id")).collect();
    assert!(missing.is_empty(), "the app never fills {missing:?}");
    // The lists are within the format's limits, and what went is counted.
    assert_eq!(made["minutes"].as_array().unwrap().len(), check::MINUTES);
    assert_eq!(made["events"].as_array().unwrap().len(), check::EVENTS);
    assert_eq!(made["features"].as_object().unwrap().len(), check::FEATURES);
    assert_eq!(made["problems"].as_array().unwrap().len(), check::PROBLEMS);
    assert_eq!(made["dropped"], json!({ "minutes": 10, "events": 60, "problems": 10 }));
    // Names the format doesn't take as they are were cleaned or left out, never sent as they were.
    assert_eq!(made["os"]["version"], json!("Windows 11 Pro (build 26100)"));
    assert_eq!(made["cpu"]["model"].as_str().unwrap().len(), 80);
    assert_eq!(made["gpu"]["backend"], json!("dx12"));
    assert_eq!(made["gpu"]["type"], json!("integrated"));
    assert_eq!(made["ram_gb"], json!(16));
    assert_eq!(made["minutes"][0]["scene"], json!(["video_1080p30", "player_ffmpeg", "song"]));
    let text = made.to_string();
    for never in ["Amazing", "Easter", "janesmith", "Movies", "Церковь"] {
        assert!(!text.contains(never), "{never} is in the report");
    }
    // Taken: the next report starts empty.
    let next = format::running(&about(&hardware, &gpu, &facts), &mut collector, true);
    assert!(next.minutes.is_empty() && next.events.is_empty() && next.problems.is_empty());
}

#[test]
fn a_report_is_made_to_fit_what_the_server_takes() {
    let _guard = counting();
    let (hardware, gpu, facts) = (hardware(), gpu(), facts());
    let mut collector = full_collector(40);
    let mut report = format::running(&about(&hardware, &gpu, &facts), &mut collector, false);
    report.drawing = Some(full_drawing());
    // Rows that don't compress: every number different.
    for (at, row) in report.minutes.iter_mut().enumerate() {
        let odd = at as f64 * 7.3;
        row.cpu.app = [odd, odd * 1.7];
        row.mem_mb.app = [900.0 + odd * 3.1, 1000.0 + odd * 5.9];
        row.ui.frames = 1000 + at as u64 * 977;
        row.screens.passes = 3600 + at as u64 * 613;
        row.screens.max = odd * 2.3;
    }
    for (at, event) in report.events.iter_mut().enumerate() {
        event.t = at as f64 * 13.77;
        event.ms = Some(at as f64 * 3.91);
        event.n = Some(at as f64 * 17.0);
    }
    let body = format::fit(report).expect("a full report can be made to fit");
    assert!(body.len() <= format::MAX_SENT, "{} bytes", body.len());
    let made = gunzip(&body);
    assert!(made.to_string().len() <= format::MAX_RAW);
    assert_eq!(check::report(&made), Ok(()));
    // A report that fails the check is never kept, whatever its size.
    let mut bad = format::running(&about(&hardware, &gpu, &facts), &mut collector, false);
    bad.problems = vec!["[media] could not open /Users/maria/Movies/intro.mp4".to_owned()];
    assert!(format::fit(bad).is_none());
}

// ---------------------------------------------------------------------------------------------
// What is left out

#[test]
fn what_the_fixtures_refuse_the_app_leaves_out_first() {
    let fixtures = fixtures();
    let scrubber = scrubber();
    let mut tried = 0;
    for case in fixtures["invalid"].as_array().unwrap() {
        let Some(value) = case["value"].as_str() else { continue };
        let path: Vec<String> =
            case["path"].as_array().unwrap().iter().map(|step| step.to_string().replace('"', "")).collect();
        let name = case["name"].as_str().unwrap();
        match path.join(".").as_str() {
            "problems.0" => {
                tried += 1;
                // As a line from an area whose problems are sent, so that only what the line
                // holds decides.
                let words = value.split_once("] ").map_or(value, |(_, words)| words);
                let kept = scrub::problem_line(&format!("[video] {words}"), &scrubber);
                if name.contains("too long") {
                    let kept = kept.expect("a long plain line is cut, not dropped");
                    assert_eq!(check::free_text(&kept, check::PROBLEM_LENGTH, false, true), Ok(()));
                } else {
                    assert_eq!(kept, None, "{name}");
                }
                // And from its own area (media, sync, remote…), whose problems are never sent.
                if value.starts_with('[') {
                    assert_eq!(scrub::problem_line(value, &scrubber), None, "{name}");
                }
            }
            "crash.message" => {
                tried += 1;
                assert_eq!(scrub::crash_message(value, &scrubber), None, "{name}");
            }
            "crash.location" => {
                tried += 1;
                // Cut down to the program's source, or left out: never sent as it was.
                if let Some(place) = scrub::location(value) {
                    assert!(check::is_location(&place) && !place.contains("Users") && !place.contains("opt"), "{name}");
                    assert_eq!(place, "crates/sp-app/src/deck.rs:412:17", "{name}");
                }
            }
            "crash.backtrace" => {
                tried += 1;
                let kept = scrub::backtrace(value).expect("the frames are kept");
                assert_eq!(kept, "0: main\n             at wgpu-27.0.1/src/lib.rs:1:1", "{name}");
            }
            "crash.thread" => {
                tried += 1;
                assert_eq!(scrub::thread(value), None, "{name}");
            }
            _ => {}
        }
    }
    assert!(tried >= 20, "the fixtures' free text was tried: {tried}");
}

#[test]
fn a_problem_line_goes_only_if_it_could_not_hold_a_name() {
    let scrubber = scrubber();
    let kept = |line: &str| scrub::problem_line(line, &scrubber);
    // About the computer and the drawing: sent as they are.
    for line in [
        "[video] the decoder stopped: error -1094995529",
        "[output] The output could not draw a frame, and keeps what it shows: the device was lost",
        "[gpu] Graphics error (3 more times in the last minute): out of memory",
        "[window] Could not draw the preview: the surface is outdated",
    ] {
        assert_eq!(kept(line).as_deref(), Some(line));
    }
    for line in [
        // Another area: its lines name songs, files and devices.
        "[catalog] Amazing Grace could not join the library: the disk is full",
        "[outside] Harbour Lights: changes not saved",
        "[remote] Could not switch Remote Control on: the port is taken",
        "[ndi] the sender stopped",
        // A quotation, a file's name, a path, the account's name, another script.
        "[ndi] NDI \"Sanctuary\" stood still: 2 s between two new pictures",
        "[video] could not open intro.mp4",
        "[video] could not open Movies/intro",
        "[video] could not open ~/Movies",
        "[video] janesmith has no room left",
        "[video] не найдено",
        "[video] the file 'Easter' is missing",
        "no area at all",
    ] {
        assert_eq!(kept(line), None, "{line}");
    }
    // An apostrophe inside a word is no quotation.
    assert!(kept("[video] the new file couldn't take over: it is shorter").is_some());
}

/// A file's name with a space before its ending (`Smith funeral .mp4`) was taken for words: the
/// ending was trimmed down to `mp4` before it was looked at, so the line went, with the name.
/// The log writes names so in a video's minute of pictures and when a new file takes over.
#[test]
fn a_file_whose_name_has_a_space_before_its_ending_is_still_a_file() {
    let scrubber = scrubber();
    let kept = |line: &str| scrub::problem_line(line, &scrubber);
    let minute = sp_video::PaceMinute {
        fps: 29.97,
        played: std::time::Duration::from_secs(60),
        expected: 1798,
        shown: 1795,
        dropped: 3,
        ..sp_video::PaceMinute::default()
    };
    for name in [
        "Smith funeral .mp4",
        "Smith funeral .MOV",
        "Smith funeral (.m4v)",
        "Smith funeral .webm",
        "Smith funeral ..mp4",
        "Smith funeral ...mov",
    ] {
        // As `say_video_pace` and the take-over lines write them.
        for line in [
            format!("[video] {}", minute.words(name)),
            format!("[video] {name} takes over at the end of the pass"),
            format!("[video] {name} took over at the end of the pass"),
        ] {
            assert_eq!(kept(&line), None, "{line}");
        }
    }
    // A number with a dot, or dots in a sentence, is still no file.
    assert!(kept("[video] at 29.97 fps, 0.5 s late").is_some());
    assert!(kept("[video] it stopped... and started again").is_some());
}

#[test]
fn a_crash_says_where_in_the_program_and_nothing_of_the_builder_or_the_person() {
    let _guard = counting();
    let record = CrashRecord {
        message: "byte index 5 is not a char boundary; it is inside 'я' of `Благодать`".to_owned(),
        location: "/Users/builder/dev/SoftPresenter/crates/sp-app/src/deck.rs:412:17".to_owned(),
        thread: "main".to_owned(),
        backtrace: "   0: std::backtrace::Backtrace::force_capture\n   \
                    1: sp_app::reports::on_panic\n             \
                    at /Users/builder/dev/SoftPresenter/crates/sp-app/src/reports.rs:210:24\n   \
                    2: core::panicking::panic_bounds_check\n             \
                    at /rustc/17067e9ac6d7e6f9c0d6ab1e0e5d5e8f3a2b1c0d/library/core/src/panicking.rs:274:5\n   \
                    3: wgpu::api::device::Device::poll\n             \
                    at C:\\Users\\Builder\\.cargo\\registry\\src\\index.crates.io-1949cf8c6b5b557f\\wgpu-27.0.1\\src\\api\\device.rs:88:9\n   \
                    4: песня::слайд\n             \
                    at /somewhere/else/entirely.rs:1:1\n   \
                    5: vello::render\n             \
                    at ~/dev/SoftPresenter/third_party/vello/src/render.rs:7:3"
            .to_owned(),
        uptime_s: 1320,
    };
    let (hardware, gpu, facts) = (hardware(), gpu(), facts());
    let report = format::crash(&about(&hardware, &gpu, &facts), &record, &scrubber());
    let made: Value = serde_json::from_str(&format::json(&report)).unwrap();
    assert_eq!(check::report(&made), Ok(()), "{made:#}");
    let crash = &made["crash"];
    // The message quoted a title: it is left out whole.
    assert!(crash.get("message").is_none());
    assert_eq!(crash["location"], json!("crates/sp-app/src/deck.rs:412:17"));
    assert_eq!(
        crash["backtrace"].as_str().unwrap(),
        "   0: std::backtrace::Backtrace::force_capture\n   \
         1: sp_app::reports::on_panic\n             \
         at crates/sp-app/src/reports.rs:210:24\n   \
         2: core::panicking::panic_bounds_check\n             \
         at /rustc/17067e9ac6d7e6f9c0d6ab1e0e5d5e8f3a2b1c0d/library/core/src/panicking.rs:274:5\n   \
         3: wgpu::api::device::Device::poll\n             \
         at wgpu-27.0.1/src/api/device.rs:88:9\n   \
         5: vello::render\n             \
         at third_party/vello/src/render.rs:7:3"
    );
    // Every field of a crash is one the fixture has.
    let fixtures = fixtures();
    let (mut ours, mut theirs) = (Default::default(), Default::default());
    keys(&made, "", &mut ours);
    keys(&fixtures["valid"]["crash"], "", &mut theirs);
    keys(&fixtures["valid"]["full"], "", &mut theirs);
    assert!(ours.is_subset(&theirs), "{:?}", ours.difference(&theirs).collect::<Vec<_>>());
    assert!(format::fit(report).is_some());
    // Rust's own messages go as they are; one that quotes anything else does not.
    let scrubber = scrubber();
    for message in [
        "called `Option::unwrap()` on a `None` value",
        "index out of bounds: the len is 3 but the index is 7",
        "attempt to subtract with overflow",
    ] {
        assert_eq!(scrub::crash_message(message, &scrubber).as_deref(), Some(message));
    }
    for message in ["no song called \"Grace\"", "could not read `Grace`", "bad file intro.mp4", ""] {
        assert_eq!(scrub::crash_message(message, &scrubber), None, "{message}");
    }
    assert_eq!(
        scrub::location("/rustc/17067e9ac6d7e6f9c0d6ab1e0e5d5e8f3a2b1c0d/library/core/src/panicking.rs:274:5")
            .as_deref(),
        Some("/rustc/17067e9ac6d7e6f9c0d6ab1e0e5d5e8f3a2b1c0d/library/core/src/panicking.rs:274:5")
    );
    assert_eq!(scrub::location("src/main.rs:1:1"), None);
    assert_eq!(scrub::hardware_name("  Apple M2 «Pro»\u{7}  "), Some("Apple M2 Pro".to_owned()));
    assert_eq!(scrub::hardware_name("«»"), None);
}

// ---------------------------------------------------------------------------------------------
// Whether, and where

#[test]
fn a_test_copy_never_sends_and_the_switch_reaches_only_this_computer() {
    let with = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| pairs.iter().find(|(have, _)| *have == name).map(|(_, value)| (*value).to_owned())
    };
    // A person's own copy: the project's server, over https.
    let real = environment(false, with(&[])).expect("a real copy sends");
    assert_eq!((real.url.as_str(), real.local), ("https://reports.softpresenter.com/v1/public/report", false));
    // Test copies: quiet, with a data folder of their own, or only saving a picture.
    assert_eq!(environment(false, with(&[("SOFTPRESENTER_QUIET", "1")])), None);
    assert_eq!(environment(false, with(&[("SOFTPRESENTER_DATA", "/tmp/x")])), None);
    assert_eq!(environment(true, with(&[])), None);
    // The testing switch: only with a data folder of its own, and only to this computer.
    let local = &[("SOFTPRESENTER_REPORTS_TEST_URL", "http://127.0.0.1:8791/"), ("SOFTPRESENTER_DATA", "/tmp/x")];
    let target = environment(false, with(local)).expect("the test switch sends to this computer");
    assert_eq!((target.url.as_str(), target.local), ("http://127.0.0.1:8791/v1/public/report", true));
    let quiet = &[
        ("SOFTPRESENTER_REPORTS_TEST_URL", "http://localhost:8791"),
        ("SOFTPRESENTER_DATA", "/tmp/x"),
        ("SOFTPRESENTER_QUIET", "1"),
    ];
    assert!(environment(false, with(quiet)).is_some_and(|target| target.local));
    for refused in [
        &[("SOFTPRESENTER_REPORTS_TEST_URL", "http://127.0.0.1:8791")][..],
        &[("SOFTPRESENTER_REPORTS_TEST_URL", "https://reports.example"), ("SOFTPRESENTER_DATA", "/tmp/x")],
        &[("SOFTPRESENTER_REPORTS_TEST_URL", "http://127.0.0.1.example:80"), ("SOFTPRESENTER_DATA", "/tmp/x")],
        &[("SOFTPRESENTER_REPORTS_TEST_URL", "http://reports.example"), ("SOFTPRESENTER_DATA", "/tmp/x")],
        // The host is what follows the @: elsewhere, not this computer.
        &[("SOFTPRESENTER_REPORTS_TEST_URL", "http://127.0.0.1:1@reports.example"), ("SOFTPRESENTER_DATA", "/tmp/x")],
        &[("SOFTPRESENTER_REPORTS_TEST_URL", "http://localhost@reports.example"), ("SOFTPRESENTER_DATA", "/tmp/x")],
        &[("SOFTPRESENTER_REPORTS_TEST_URL", "http://127.0.0.1:80/elsewhere"), ("SOFTPRESENTER_DATA", "/tmp/x")],
        &[("SOFTPRESENTER_REPORTS_TEST_URL", "http://127.0.0.1:"), ("SOFTPRESENTER_DATA", "/tmp/x")],
    ] {
        let pairs: Vec<(String, String)> = refused.iter().map(|(a, b)| ((*a).to_owned(), (*b).to_owned())).collect();
        let var = move |name: &str| pairs.iter().find(|(have, _)| have == name).map(|(_, value)| value.clone());
        // A switch that can't be honoured sends nowhere: never to the project's server instead.
        assert_eq!(environment(false, var), None, "{refused:?}");
    }
}

#[test]
fn no_choice_is_kept_until_one_is_made_and_nobody_has_been_told_yet() {
    let root = folder("saved");
    // No file: no choice made (reports start as they do where the computer is), not told, a
    // random id.
    let first = read_saved(&root);
    assert!(first.enabled.is_none() && !first.seen && check::is_hex32(&first.install_id));
    // The id is random each time until it is kept, and never made from the computer.
    assert_ne!(first.install_id, read_saved(&root).install_id);
    write_saved(&root, &Saved { enabled: Some(false), seen: true, install_id: first.install_id.clone() }).unwrap();
    assert_eq!(read_saved(&root), Saved { enabled: Some(false), seen: true, install_id: first.install_id });
    // A file that can't be read, or was half written, may have said Off: it is Off, wherever the
    // computer is, and nothing is announced.
    for broken in ["{ not json", "", "{\"enabled\": tr"] {
        std::fs::write(root.join("settings.json"), broken).unwrap();
        let read = read_saved(&root);
        assert!(read.enabled == Some(false) && read.seen && check::is_hex32(&read.install_id), "{broken:?}");
    }
    let _ = std::fs::remove_dir_all(root);
}

/// The settings file is 1.0.0's, byte for byte, both ways: a choice made there is read here, and one
/// made here is read by a person who goes back to 1.0.0.
#[test]
fn the_settings_file_is_the_one_1_0_0_reads_and_writes() {
    let root = folder("saved-1-0-0");
    let id = "0123456789abcdef0123456789abcdef";
    for (said, enabled) in [("true", Some(true)), ("false", Some(false)), ("null", None)] {
        // As 1.0.0 (2c47f7979) writes it.
        let file = format!("{{\n  \"enabled\": {said},\n  \"seen\": true,\n  \"install_id\": \"{id}\"\n}}");
        std::fs::write(root.join("settings.json"), &file).unwrap();
        let saved = Saved { enabled, seen: true, install_id: id.to_owned() };
        assert_eq!(read_saved(&root), saved);
        write_saved(&root, &saved).unwrap();
        assert_eq!(std::fs::read_to_string(root.join("settings.json")).unwrap(), file);
    }
    let _ = std::fs::remove_dir_all(root);
}

// ---------------------------------------------------------------------------------------------
// Sending

pub struct Received {
    headers: std::collections::HashMap<String, String>,
    pub body: Vec<u8>,
}

/// A server on this computer that answers each request with the next status in `replies`.
pub fn serve(replies: Vec<u16>) -> (String, Arc<Mutex<Vec<Received>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://127.0.0.1:{}{ROUTE}", listener.local_addr().unwrap().port());
    let got = Arc::new(Mutex::new(Vec::new()));
    let kept = got.clone();
    std::thread::spawn(move || {
        for status in replies {
            let Ok((stream, _)) = listener.accept() else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut headers = std::collections::HashMap::new();
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            loop {
                line.clear();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" || line.is_empty() {
                    break;
                }
                if let Some((name, value)) = line.trim_end().split_once(':') {
                    headers.insert(name.to_ascii_lowercase(), value.trim().to_owned());
                }
            }
            let length: usize = headers.get("content-length").and_then(|n| n.parse().ok()).unwrap_or(0);
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            kept.lock().unwrap().push(Received { headers, body });
            let mut stream = stream;
            let _ = write!(stream, "HTTP/1.1 {status} X\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}");
        }
    });
    (url, got)
}

pub(super) fn reporter(url: Option<&str>, root: &Path, enabled: bool, seen: bool) -> Reporter {
    let saved = Saved { enabled: Some(enabled), seen, install_id: random_hex() };
    let shared = Arc::new(Shared::new(
        State {
            enabled,
            chosen: Some(enabled),
            starts_on: Some(true),
            seen,
            install_id: saved.install_id.clone(),
            ..State::default()
        },
        url.map(|url| Target { url: url.to_owned(), local: true }),
        root.to_path_buf(),
    ));
    this_run::another_program();
    let mut reporter = Reporter::new(shared, saved);
    // The tests don't wait out the first minute.
    reporter.grace = Duration::ZERO;
    reporter.told_before = false;
    reporter.hardware = Some(hardware());
    reporter.ffmpeg = Some(false);
    reporter
}

fn waiting(root: &Path) -> usize {
    queue_files(&queue_folder(root)).len() + crash_files(root).len()
}

#[test]
fn nothing_is_counted_written_or_sent_before_the_person_has_been_told() {
    let _guard = counting();
    let root = folder("untold");
    let (url, got) = serve(vec![201; 4]);
    stats::switch_off();
    let mut reporter = reporter(Some(&url), &root, true, false);
    reporter.grace = NOT_BEFORE;
    for _ in 0..3 {
        reporter.round(false);
    }
    // Quitting before being told sends nothing either.
    reporter.round(true);
    assert!(!stats::is_on(), "nothing is counted before the person has been told");
    assert!(!ACTIVE.load(Ordering::Relaxed), "a crash writes nothing down before then");
    assert_eq!((got.lock().unwrap().len(), waiting(&root)), (0, 0));
    // Told (the setup's step passed, or the notice shown): the next round counts, and a report goes.
    lock(&reporter.shared).seen = true;
    reporter.round(false);
    assert!(stats::is_on() && ACTIVE.load(Ordering::Relaxed));
    // ...but not within the first minute after being told.
    assert_eq!(got.lock().unwrap().len(), 0, "nothing goes in the first minute");
    reporter.not_before = Instant::now();
    reporter.round(false);
    let received = got.lock().unwrap();
    assert_eq!(received.len(), 1);
    // Only the report: compressed JSON and the two headers saying so. No key, no install header.
    let headers = &received[0].headers;
    assert_eq!(headers.get("content-type").map(String::as_str), Some("application/json"));
    assert_eq!(headers.get("content-encoding").map(String::as_str), Some("gzip"));
    assert!(headers.keys().all(|name| !name.starts_with("x-sp") && name != "cookie" && name != "authorization"));
    let report = gunzip(&received[0].body);
    assert_eq!(check::report(&report), Ok(()), "{report:#}");
    assert_eq!(report["kind"], json!("report"));
    assert_eq!(report["install_id"], json!(reporter.install_id));
    assert_eq!(waiting(&root), 0, "what was sent no longer waits");
    drop(received);
    ACTIVE.store(false, Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn an_install_told_in_an_earlier_run_starts_counting_with_nothing_asked() {
    let _guard = counting();
    stats::switch_off();
    let root = folder("told");
    let reporter = reporter(None, &root, true, true);
    // Nowhere to send (a test copy), so nothing is counted however long it runs...
    let shared = reporter.shared.clone();
    let thread = std::thread::spawn(move || reporter.run());
    std::thread::sleep(Duration::from_millis(200));
    assert!(!stats::is_on());
    {
        let mut state = lock(&shared);
        state.quit = true;
        shared.wake.notify_all();
    }
    thread.join().unwrap();
    // ...and with somewhere to send, its thread takes its first round at once: it was told
    // before, so it counts from the start without the window asking for anything.
    let reporter = self::reporter(Some("http://127.0.0.1:9/v1/public/report"), &root, true, true);
    let shared = reporter.shared.clone();
    let thread = std::thread::spawn(move || reporter.run());
    let began = Instant::now();
    while !stats::is_on() && began.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(stats::is_on() && ACTIVE.load(Ordering::Relaxed), "the reporter never took its first round");
    {
        let mut state = lock(&shared);
        state.enabled = false;
        state.config_changed = true;
        state.quit = true;
        shared.wake.notify_all();
    }
    thread.join().unwrap();
    assert!(!stats::is_on() && waiting(&root) == 0);
    let _ = std::fs::remove_dir_all(root);
}

/// A reporter for someone who has made no choice, on a computer where reports start on or off,
/// run on its own thread until it has taken its first round; then asked to quit.
fn with_no_choice(starts_on: bool, seen: bool, root: &Path, then: impl FnOnce(&Arc<Shared>)) -> Saved {
    let shared = Arc::new(Shared::new(
        State { starts_on: Some(starts_on), seen, install_id: random_hex(), ..State::default() },
        Some(Target { url: "http://127.0.0.1:9/v1/public/report".to_owned(), local: true }),
        root.to_path_buf(),
    ));
    let saved = Saved { enabled: None, seen, install_id: lock(&shared).install_id.clone() };
    let reporter = Reporter::new(shared.clone(), saved);
    let thread = std::thread::spawn(move || reporter.run());
    std::thread::sleep(Duration::from_millis(150));
    then(&shared);
    std::thread::sleep(Duration::from_millis(150));
    {
        let mut state = lock(&shared);
        state.enabled = false;
        state.config_changed = true;
        state.quit = true;
        shared.wake.notify_all();
    }
    thread.join().unwrap();
    read_saved(root)
}

#[test]
fn where_reports_start_off_nothing_is_on_until_the_person_turns_it_on() {
    let _guard = counting();
    stats::switch_off();
    // The EU, the EEA and the UK: off, though the person has been "told" nothing (there is
    // nothing to tell), and no notice is owed.
    let root = folder("starts-off");
    with_no_choice(false, false, &root, |shared| {
        let state = lock(shared);
        assert!(!state.enabled && state.chosen.is_none());
        assert!(!(state.starts_on.is_some() && state.enabled && !state.seen), "no notice is owed");
        assert!(!stats::is_on() && !ACTIVE.load(Ordering::Relaxed));
    });
    assert_eq!(waiting(&root), 0);
    // Even one marked as told (an old file) stays off there with no choice made.
    with_no_choice(false, true, &root, |shared| {
        assert!(!lock(shared).enabled && !stats::is_on());
    });
    // Passing the setup's step with the switch left off keeps Off as the person's choice, so
    // taking the computer elsewhere later turns nothing on.
    let mut state = State { starts_on: Some(false), ..State::default() };
    assert!(state.confirm());
    assert_eq!((state.enabled, state.chosen, state.seen), (false, Some(false), true));
    // Everywhere else: on once the person has been told, and the notice is owed until then.
    let root = folder("starts-on");
    with_no_choice(true, false, &root, |shared| {
        let state = lock(shared);
        assert!(state.enabled && state.chosen.is_none());
        assert!(state.starts_on.is_some() && state.enabled && !state.seen, "the notice is owed");
        assert!(!stats::is_on(), "and nothing is counted before it is shown");
    });
    let mut state = State { starts_on: Some(true), enabled: true, ..State::default() };
    assert!(state.confirm());
    assert_eq!((state.enabled, state.chosen, state.seen), (true, Some(true), true));
    // Before the computer has said where it is, passing the step keeps nothing.
    assert!(!State::default().confirm());
    // A choice made always wins over how reports start: On chosen where they start off...
    let root = folder("chosen");
    write_saved(&root, &Saved { enabled: Some(true), seen: true, install_id: random_hex() }).unwrap();
    let saved = read_saved(&root);
    let shared = Arc::new(Shared::new(
        State {
            enabled: saved.enabled.unwrap_or(false),
            chosen: saved.enabled,
            starts_on: Some(false),
            seen: saved.seen,
            ..State::default()
        },
        Some(Target { url: "http://127.0.0.1:9/v1/public/report".to_owned(), local: true }),
        root.clone(),
    ));
    let mut reporter = Reporter::new(shared, saved);
    reporter.round(false);
    assert!(reporter.active && stats::is_on(), "On, chosen, is on wherever the computer is");
    // ...and the choice is what is kept, not how reports start.
    lock(&reporter.shared).enabled = false;
    reporter.round(false);
    assert_eq!(read_saved(&root).enabled, Some(true), "only a choice changes what is kept");
    ACTIVE.store(false, Ordering::Relaxed);
    for root in [root, folder("x")] {
        let _ = std::fs::remove_dir_all(root);
    }
}

#[test]
fn off_stops_at_once_and_deletes_what_waited() {
    let _guard = counting();
    let root = folder("off");
    // The server is away: reports wait on disk.
    let mut reporter = reporter(Some("http://127.0.0.1:9/v1/public/report"), &root, true, true);
    reporter.round(false);
    std::fs::write(root.join("crash-1.json"), serde_json::to_string(&CrashRecord::default()).unwrap()).unwrap();
    assert!(waiting(&root) >= 2, "a report and a crash wait");
    stats::event("problem");
    // Turned off: the queue, the crash and what was counted all go, and nothing is counted on.
    lock(&reporter.shared).enabled = false;
    reporter.round(false);
    assert_eq!(waiting(&root), 0);
    assert!(!stats::is_on() && !ACTIVE.load(Ordering::Relaxed));
    assert!(stats::take_events().is_empty());
    // And nothing goes at quit.
    let (url, got) = serve(vec![201; 2]);
    let mut reporter = self::reporter(Some(&url), &root, false, true);
    reporter.round(true);
    assert_eq!((got.lock().unwrap().len(), waiting(&root)), (0, 0));
    let _ = std::fs::remove_dir_all(root);
}

/// Off and On again before the reporter's next round: what waited is gone, what it still held is
/// neither kept nor sent, and counting goes on.
#[test]
fn off_and_on_within_one_round_deletes_what_waited_and_counts_on() {
    let _guard = counting();
    let root = folder("off-on");
    let mut reporter = reporter(Some("http://127.0.0.1:9/v1/public/report"), &root, true, true);
    reporter.round(false);
    assert!(waiting(&root) >= 1, "a report waits");
    let held = reporter.running_report(&Facts::default(), true);
    choose(&reporter.shared, false);
    assert!(!stats::is_on() && !ACTIVE.load(Ordering::Relaxed), "off at once");
    choose(&reporter.shared, true);
    keep(&reporter.shared);
    assert_eq!(waiting(&root), 0);
    reporter.enqueue(held);
    assert_eq!(waiting(&root), 0, "made before Off: not kept");
    reporter.round(false);
    assert!(stats::is_on() && ACTIVE.load(Ordering::Relaxed), "on again");
    assert_eq!(read_saved(&root).enabled, Some(true));
    ACTIVE.store(false, Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(root);
}

/// A new number while what waited under the old one can't be deleted yet: nothing is sent, at quit
/// either. Once it is gone reports go on, and count from the reset, not from the app's start.
#[test]
fn after_a_reset_nothing_old_is_sent_and_the_count_starts_again() {
    let _guard = counting();
    let root = folder("reset");
    let (url, got) = serve(vec![201; 3]);
    let mut reporter = reporter(Some(&url), &root, true, true);
    // It has run for a minute.
    reporter.began = Instant::now().checked_sub(Duration::from_secs(60)).expect("a computer on for a minute");
    std::thread::sleep(Duration::from_millis(30));
    let before = stats::reported_ms();
    assert!(before >= 30);
    reporter.round(false);
    let sent = |at: usize| gunzip(&got.lock().unwrap()[at].body);
    assert!(sent(0)["uptime_s"].as_u64().unwrap() >= 60);
    std::fs::create_dir_all(queue_folder(&root)).unwrap();
    std::fs::write(queue_folder(&root).join("1.json.gz"), "made under the old number").unwrap();
    // A crash's file that can't be deleted: a folder has its name.
    std::fs::create_dir_all(root.join("crash-9.json").join("held")).unwrap();
    // Nothing keeps the change here, so the reset waits as long as it ever does for a slow disk.
    let reset = Instant::now();
    reset_id(&reporter.shared);
    let counted = stats::reported_ms();
    assert!(u128::from(counted) <= reset.elapsed().as_millis() + 1, "events count from the reset: {counted}");
    reporter.last_report = None;
    // Not deleted yet, and then not wholly: nothing goes.
    reporter.round(false);
    keep(&reporter.shared);
    assert!(lock(&reporter.shared).clear);
    std::fs::create_dir_all(queue_folder(&root)).unwrap();
    std::fs::write(queue_folder(&root).join("1.json.gz"), "made under the old number").unwrap();
    reporter.round(true);
    assert_eq!(got.lock().unwrap().len(), 1, "nothing goes while something old is there");
    std::fs::remove_dir_all(root.join("crash-9.json")).unwrap();
    keep(&reporter.shared);
    assert!(!lock(&reporter.shared).clear && waiting(&root) == 0);
    reporter.round(true);
    assert_eq!(got.lock().unwrap().len(), 2);
    assert_eq!(sent(1)["install_id"], json!(reporter.install_id));
    assert_ne!(sent(0)["install_id"], sent(1)["install_id"]);
    assert_ne!(sent(0)["session"], sent(1)["session"]);
    assert!(sent(1)["uptime_s"].as_u64().unwrap() < 30, "not the app's start: {}", sent(1)["uptime_s"]);
    ACTIVE.store(false, Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(root);
}

/// What waited can't be deleted, and then the app ends: a new number isn't kept beside reports made
/// under the old one, and the person is told.
#[test]
fn a_new_number_is_kept_only_once_what_waited_is_deleted() {
    let _guard = counting();
    let root = folder("reset-then-end");
    let old = random_hex();
    write_saved(&root, &Saved { enabled: Some(true), seen: true, install_id: old.clone() }).unwrap();
    let (url, got) = serve(vec![201; 2]);
    let mut reporter = self::reporter(Some(&url), &root, true, true);
    // A folder with a crash's name: it can't be deleted as a file.
    std::fs::create_dir_all(root.join("crash-9.json").join("held")).unwrap();
    let _ = unsaved_since();
    reset_id(&reporter.shared);
    keep(&reporter.shared);
    {
        let state = lock(&reporter.shared);
        assert!(state.unsaved && state.undeleted && unsaved_since(), "said");
        assert_ne!(state.install_id, old);
    }
    reporter.round(true);
    assert_eq!(got.lock().unwrap().len(), 0, "nothing under either number until it is gone");
    // The app ends, and starts again: with the old number, never the new one beside old reports.
    let saved = read_saved(&root);
    assert_eq!((saved.install_id.as_str(), saved.enabled), (old.as_str(), Some(true)));
    let mut next = Reporter::new(
        Arc::new(Shared::new(
            State { enabled: true, chosen: saved.enabled, seen: true, install_id: old.clone(), ..State::default() },
            Some(Target { url: url.clone(), local: true }),
            root.clone(),
        )),
        saved,
    );
    next.hardware = Some(hardware());
    next.round(true);
    assert!(!got.lock().unwrap().is_empty());
    for sent in got.lock().unwrap().iter() {
        assert_eq!(gunzip(&sent.body)["install_id"], json!(old));
    }
    std::fs::remove_dir_all(root.join("crash-9.json")).unwrap();
    keep(&reporter.shared);
    assert_eq!(read_saved(&root).install_id, lock(&reporter.shared).install_id);
    assert!(!lock(&reporter.shared).unsaved && !lock(&reporter.shared).undeleted);
    ACTIVE.store(false, Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(root);
}

/// A start with reports off finds something old that can't be deleted, and the person turns reports
/// on: nothing is sent, and On isn't kept, until it is gone.
#[test]
fn turned_on_after_a_start_that_could_not_delete_nothing_old_is_sent() {
    let _guard = counting();
    let root = folder("off-then-on");
    write_saved(&root, &Saved { enabled: Some(false), seen: true, install_id: random_hex() }).unwrap();
    let (url, got) = serve(vec![201; 2]);
    let mut reporter = reporter(Some(&url), &root, false, true);
    std::fs::create_dir_all(root.join("crash-9.json").join("held")).unwrap();
    let left = || {
        std::fs::create_dir_all(queue_folder(&root)).unwrap();
        std::fs::write(queue_folder(&root).join("1.json.gz"), "made before Off").unwrap();
    };
    left();
    reporter.round(false);
    {
        let state = lock(&reporter.shared);
        assert!(state.clear && state.asked != state.kept, "the keeper is asked to try again");
    }
    choose(&reporter.shared, true);
    keep(&reporter.shared);
    left();
    reporter.round(false);
    reporter.round(true);
    assert_eq!(got.lock().unwrap().len(), 0);
    assert_eq!(read_saved(&root).enabled, Some(false), "the next start deletes first");
    std::fs::remove_dir_all(root.join("crash-9.json")).unwrap();
    keep(&reporter.shared);
    assert_eq!((read_saved(&root).enabled, waiting(&root)), (Some(true), 0));
    reporter.round(true);
    let received = got.lock().unwrap();
    assert_eq!(received.len(), 1);
    assert_eq!(gunzip(&received[0].body)["kind"], json!("report"));
    drop(received);
    let _ = unsaved_since();
    ACTIVE.store(false, Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(root);
}

/// No new file can be made: Off is written over the old one, as every version reads it. A file half
/// written over counts as off.
#[test]
fn off_is_written_over_the_old_settings_where_no_new_file_fits() {
    let root = folder("over");
    let (path, part) = (root.join("settings.json"), root.join("settings.json.part"));
    let on = Saved { enabled: Some(true), seen: true, install_id: random_hex() };
    let off = Saved { enabled: Some(false), ..on.clone() };
    // Over On, and over no choice made.
    for before in [on.clone(), Saved { enabled: None, ..on.clone() }] {
        let _ = std::fs::remove_dir(&part);
        write_saved(&root, &before).unwrap();
        let old = std::fs::read(&path).unwrap();
        std::fs::create_dir(&part).unwrap();
        write_saved(&root, &off).unwrap();
        let new = std::fs::read(&path).unwrap();
        assert_eq!(new.len(), old.len());
        assert_eq!(serde_json::from_slice::<Saved>(&new).unwrap(), off, "plain JSON, as 1.0.0 reads it");
        for at in 0..=new.len() {
            std::fs::write(&path, [&new[..at], &old[at..]].concat()).unwrap();
            let same = std::fs::read(&path).unwrap() == old;
            assert!(same || read_saved(&root).enabled == Some(false), "stopped after {at} bytes");
        }
    }
    // On isn't written that way: it says that it couldn't be kept.
    assert!(write_saved(&root, &on).is_err());
    let _ = std::fs::remove_dir_all(root);
}

/// The settings are held open by another program, as Windows lets it: where that one lets them be
/// written but not replaced, Off is written over them; where it lets nothing, Off is tried again and
/// kept once it lets go.
#[cfg(windows)]
#[test]
fn off_is_kept_while_another_program_holds_the_settings_open() {
    use std::os::windows::fs::OpenOptionsExt;
    let _guard = counting();
    let root = folder("held");
    let path = root.join("settings.json");
    // FILE_SHARE_READ | FILE_SHARE_WRITE, without FILE_SHARE_DELETE; then nothing shared.
    for (share, kept) in [(3, true), (0, false)] {
        let reporter = reporter(None, &root, true, true);
        write_saved(&root, &Saved { enabled: Some(true), seen: true, install_id: random_hex() }).unwrap();
        let held = std::fs::OpenOptions::new().read(true).share_mode(share).open(&path).unwrap();
        choose(&reporter.shared, false);
        keep(&reporter.shared);
        assert_eq!(!lock(&reporter.shared).unsaved, kept, "shared {share}");
        drop(held);
        if !kept {
            assert_eq!(serde_json::from_slice::<Saved>(&std::fs::read(&path).unwrap()).unwrap().enabled, Some(true));
            keep(&reporter.shared);
        }
        let saved: Saved = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(saved.enabled, Some(false), "shared {share}");
    }
    let _ = unsaved_since();
    let _ = std::fs::remove_dir_all(root);
}

/// A report whose sending was begun is given up when reports go off before it leaves.
#[test]
fn a_report_is_given_up_if_reports_go_off_before_it_leaves() {
    let (url, got) = serve(vec![201]);
    let target = Target { url, local: true };
    assert!(matches!(post(&target, &[7; 900], Duration::from_secs(5), &|| false), Outcome::Failed(_)));
    assert!(got.lock().unwrap().is_empty(), "nothing of it arrived whole");
}

/// Reports are turned off, and on, while another thread has the state in its hands nearly all the time
/// (the keeper and the reporter, which every choice wakes): the choice holds at once and is answered
/// with how reports stand, never with "try again".
#[test]
fn a_choice_is_answered_while_another_thread_holds_the_state() {
    let _guard = counting();
    let root = folder("held");
    let reporter = reporter(None, &root, true, true);
    let (shared, over) = (reporter.shared.clone(), Arc::new(AtomicBool::new(false)));
    // Several, each ready to take it the moment it is free: with one that waits its turn, the choice's
    // own thread nearly always gets it back first. They do it for the first two milliseconds of each
    // choice and then leave the state alone until the next one: a thread that waits for a lock takes a
    // moment to wake, longer at a low priority, and would otherwise find it taken again for minutes.
    let asked = Arc::new(Mutex::new(Instant::now()));
    let busy: Vec<_> = (0..3)
        .map(|_| {
            let (shared, over, asked) = (shared.clone(), over.clone(), asked.clone());
            let spin = |most: Duration| {
                let began = Instant::now();
                while began.elapsed() < most {
                    std::hint::spin_loop();
                }
            };
            std::thread::spawn(move || {
                while !over.load(Ordering::Relaxed) {
                    let since = asked.lock().unwrap().elapsed();
                    if since >= Duration::from_millis(2) {
                        std::thread::sleep(Duration::from_micros(200));
                    } else if let Ok(held) = shared.state.try_lock() {
                        spin(Duration::from_micros(50));
                        drop(held);
                        spin(Duration::from_micros(5));
                    }
                }
            })
        })
        .collect();
    for on in [false, true].into_iter().cycle().take(30) {
        *asked.lock().unwrap() = Instant::now();
        let standing = choose(&shared, on);
        assert_eq!((standing.enabled, standing.seen), (on, true));
    }
    over.store(true, Ordering::Relaxed);
    busy.into_iter().for_each(|busy| busy.join().unwrap());
    assert_eq!(lock(&shared).chosen, Some(true));
    // Asked only how they stand, a window is never held up.
    assert!(shared.standing().is_some());
    let held = lock(&shared);
    let asking = {
        let shared = shared.clone();
        std::thread::spawn(move || shared.standing())
    };
    assert_eq!(asking.join().unwrap(), None, "given up while the state is still held");
    drop(held);
    ACTIVE.store(false, Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(root);
}

/// The disk can't be written to: the choice is followed, said to be unsaved, and kept once it can.
#[test]
fn a_choice_that_cant_be_saved_is_tried_again_and_said() {
    let _guard = counting();
    let root = folder("unwritable");
    let place = root.join("in-the-way");
    std::fs::write(&place, "a file where the folder should be").unwrap();
    let reporter = reporter(None, &place, true, true);
    choose(&reporter.shared, false);
    keep(&reporter.shared);
    assert!(lock(&reporter.shared).unsaved && unsaved_since() && !unsaved_since(), "said once");
    keep(&reporter.shared);
    assert!(lock(&reporter.shared).unsaved && !unsaved_since(), "and not at every try");
    std::fs::remove_file(&place).unwrap();
    keep(&reporter.shared);
    let state = lock(&reporter.shared);
    assert!(!state.unsaved && state.asked == state.kept);
    assert_eq!(read_saved(&place).enabled, Some(false));
    drop(state);
    let _ = std::fs::remove_dir_all(root);
}

/// Whatever an earlier run left waiting goes when reports are off, or their setting can't be read.
#[test]
fn what_waited_is_deleted_at_a_start_with_reports_off_or_unreadable() {
    let _guard = counting();
    for left in [r#"{"enabled": false, "seen": true}"#, "{ half"] {
        let root = folder("left");
        std::fs::write(root.join("settings.json"), left).unwrap();
        std::fs::write(root.join("crash-1.json"), "{}").unwrap();
        std::fs::create_dir_all(queue_folder(&root)).unwrap();
        std::fs::write(queue_folder(&root).join("1.json.gz"), "x").unwrap();
        // A run that ended without quitting, and one that was being taken as that program ended.
        this_run::begin(&root, true);
        this_run::keep(&root, b"a report");
        std::fs::create_dir(root.join("this-run-taken-1")).unwrap();
        let saved = read_saved(&root);
        let mut reporter =
            self::reporter(Some("http://127.0.0.1:9/v1/public/report"), &root, saved.enabled.unwrap(), saved.seen);
        reporter.round(false);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 1, "only the settings: {left}");
        let _ = std::fs::remove_dir_all(root);
    }
}

#[test]
fn a_report_the_server_refuses_is_dropped_and_one_it_cant_take_now_waits() {
    let _guard = counting();
    let root = folder("refused");
    assert_eq!(outcome_of(201), Outcome::Sent);
    assert!(matches!(outcome_of(400), Outcome::Rejected(_)) && matches!(outcome_of(413), Outcome::Rejected(_)));
    for later in [408, 429, 500, 503] {
        assert!(matches!(outcome_of(later), Outcome::Failed(_)), "{later}");
    }
    // Refused: dropped, never tried again.
    let (url, got) = serve(vec![400, 201]);
    let mut reporter = reporter(Some(&url), &root, true, true);
    reporter.round(false);
    assert_eq!((got.lock().unwrap().len(), waiting(&root)), (1, 0));
    // Too many, or the store is full: it waits, and the next try is put off.
    // (A run after the last one quit.)
    this_run::clear(&root);
    let (url, got) = serve(vec![429, 201]);
    let mut reporter = self::reporter(Some(&url), &root, true, true);
    reporter.round(false);
    assert_eq!((got.lock().unwrap().len(), waiting(&root)), (1, 1));
    assert!(reporter.backoff.is_some());
    // A test copy (nowhere to send) keeps nothing and counts nothing.
    let mut quiet = self::reporter(None, &folder("quiet"), true, true);
    quiet.round(true);
    assert!(!quiet.active && waiting(&quiet.shared.folder) == 0);
    ACTIVE.store(false, Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_crash_is_written_down_only_while_reports_may_go_and_sent_cleaned() {
    let _guard = counting();
    let root = folder("crash");
    let (url, got) = serve(vec![201; 3]);
    let mut reporter = reporter(Some(&url), &root, true, true);
    reporter.round(false);
    let record = CrashRecord {
        message: "index out of bounds: the len is 3 but the index is 7".to_owned(),
        location: "/Users/janesmith/dev/app/crates/sp-app/src/deck.rs:412:17".to_owned(),
        thread: "main".to_owned(),
        backtrace:
            "   0: sp_app::deck::Deck::show\n             at /Users/janesmith/dev/app/crates/sp-app/src/deck.rs:412:17"
                .to_owned(),
        uptime_s: 12,
    };
    std::fs::write(root.join("crash-5.json"), serde_json::to_string(&record).unwrap()).unwrap();
    reporter.round(false);
    let received = got.lock().unwrap();
    let crash = received.iter().map(|sent| gunzip(&sent.body)).find(|report| report["kind"] == json!("crash"));
    let crash = crash.expect("the crash was sent");
    assert_eq!(check::report(&crash), Ok(()));
    assert_eq!(crash["crash"]["location"], json!("crates/sp-app/src/deck.rs:412:17"));
    assert!(!crash.to_string().contains("janesmith"));
    assert_eq!(waiting(&root), 0);
    drop(received);
    ACTIVE.store(false, Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn told_in_an_earlier_run_a_waiting_crash_and_the_quit_report_go_within_the_first_minute() {
    let _guard = counting();
    let record = serde_json::to_string(&CrashRecord {
        location: "crates/sp-app/src/deck.rs:1:1".to_owned(),
        ..CrashRecord::default()
    })
    .unwrap();
    // Told in this run: nothing goes in the first minute, not even a crash or at quit.
    let root = folder("first-minute");
    let (url, got) = serve(vec![201; 4]);
    let mut reporter = reporter(Some(&url), &root, true, true);
    reporter.grace = NOT_BEFORE;
    reporter.round(false);
    std::fs::write(root.join("crash-1.json"), &record).unwrap();
    reporter.round(false);
    reporter.round(true);
    assert_eq!(got.lock().unwrap().len(), 0);
    this_run::clear(&root);
    // Told in an earlier run: the crash that waited goes at once, and so does the quit report;
    // the report of how the app runs still waits for the minute.
    let mut reporter = self::reporter(Some(&url), &root, true, true);
    reporter.grace = NOT_BEFORE;
    reporter.told_before = true;
    reporter.round(false);
    let kinds = |got: &Arc<Mutex<Vec<Received>>>| -> Vec<String> {
        got.lock().unwrap().iter().map(|sent| gunzip(&sent.body)["kind"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(kinds(&got), ["crash"], "an app that stops in its first minute still says so");
    reporter.round(true);
    assert_eq!(kinds(&got), ["crash", "report"]);
    ACTIVE.store(false, Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn see_whats_sent_shows_the_next_report_without_taking_it() {
    let _guard = counting();
    let root = folder("preview");
    let mut reporter = reporter(None, &root, true, true);
    lock(&reporter.shared).preview_asked = true;
    reporter.round(false);
    let shown = lock(&reporter.shared).preview.clone().expect("the report was made");
    let report: Value = serde_json::from_str(&shown).unwrap();
    assert_eq!(check::report(&report), Ok(()), "{report:#}");
    assert_eq!(report["install_id"], json!(reporter.install_id));
    // A new id on request, kept, and the old one gone from what is shown.
    let before = reporter.install_id.clone();
    let session = reporter.session.clone();
    reset_id(&reporter.shared);
    keep(&reporter.shared);
    lock(&reporter.shared).preview_asked = true;
    reporter.round(false);
    assert_ne!(reporter.session, session, "nothing ties later reports to earlier ones");
    assert_ne!(reporter.install_id, before);
    assert_eq!(read_saved(&root).install_id, reporter.install_id);
    assert!(!lock(&reporter.shared).preview.clone().unwrap().contains(&before));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_queue_keeps_its_limit_and_drops_the_oldest() {
    let _guard = counting();
    let root = folder("queue");
    let queue = queue_folder(&root);
    std::fs::create_dir_all(&queue).unwrap();
    for at in 0..40 {
        std::fs::write(queue.join(format!("{at:016}-aaaaaa.json.gz")), vec![0u8; 10 * 1024]).unwrap();
    }
    trim_queue(&queue, QUEUE_LIMIT);
    let left = queue_files(&queue);
    assert_eq!(left.len(), 25);
    assert!(left[0].ends_with("0000000000000015-aaaaaa.json.gz"), "{:?}", left[0]);
    clear_waiting(&root);
    assert_eq!(waiting(&root), 0);
    let _ = std::fs::remove_dir_all(root);
}

/// Report a Problem asks the reporter for the graphics without waiting: a lock another thread
/// holds says "ask again", and one left poisoned by a panic is read all the same, never "ask
/// again" for ever.
#[test]
fn the_graphics_are_read_without_waiting_and_from_a_poisoned_lock_too() {
    let state = std::sync::Arc::new(Mutex::new(super::State {
        gpu: Some(super::GpuFacts { name: "Test GPU".to_owned(), ..super::GpuFacts::default() }),
        ..super::State::default()
    }));
    assert_eq!(super::gpu_in(&state).flatten().map(|gpu| gpu.name), Some("Test GPU".to_owned()));
    {
        let _held = state.lock().unwrap();
        assert_eq!(super::gpu_in(&state), None, "held elsewhere: ask again");
    }
    let poisoner = state.clone();
    let _ = std::thread::spawn(move || {
        let _held = poisoner.lock().unwrap();
        panic!("a thread that panics holding the lock (expected in this test)");
    })
    .join();
    assert!(state.is_poisoned());
    assert_eq!(super::gpu_in(&state).flatten().map(|gpu| gpu.name), Some("Test GPU".to_owned()));
}

// ---------------------------------------------------------------------------------------------
// A run that ends without quitting

/// The events of a report as it is sent, by their codes.
fn codes(body: &[u8]) -> Vec<String> {
    let report = gunzip(body);
    assert_eq!(check::report(&report), Ok(()), "{report:#}");
    let events = report["events"].as_array().cloned().unwrap_or_default();
    events.iter().map(|event| event["kind"].as_str().unwrap().to_owned()).collect()
}

/// The reports that wait in the queue, by their events' codes.
fn queued(root: &Path) -> Vec<Vec<String>> {
    queue_files(&queue_folder(root)).iter().map(|file| codes(&std::fs::read(file).unwrap())).collect()
}

/// A reporter told of reports in an earlier run, whose server is away, so that what it would send
/// waits to be looked at.
fn told_before(root: &Path) -> Reporter {
    let mut reporter = reporter(Some("http://127.0.0.1:9/v1/public/report"), root, true, true);
    reporter.grace = NOT_BEFORE;
    reporter.told_before = true;
    reporter
}

/// Lets the statics go as they were, for the next test.
fn done(root: &Path) {
    clear_waiting(root);
    ACTIVE.store(false, Ordering::Relaxed);
    FROZE.store(false, Ordering::Relaxed);
    OPENED.store(false, Ordering::Relaxed);
    PANICKED_AT.store(0, Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(root);
}

type Watched = (Option<Duration>, u32, Option<Duration>);
const WAITS: Watched = (None, 0, None);

fn busy_for(seconds: u64) -> Watched {
    (Some(Duration::from_secs(seconds)), 2, None)
}

fn both(window: Watched, screens: Watched) -> [Seen; 2] {
    [(stats::Who::Ui, window), (stats::Who::Screens, screens)]
}

#[test]
fn a_freeze_is_on_disk_at_once_and_said_at_the_next_start_with_how_the_run_ended() {
    let _guard = counting();
    let root = folder("frozen");
    stats::take_events();
    let mut reporter = told_before(&root);
    reporter.round(false);
    let mut watch = Watch::default();
    OPENED.store(true, Ordering::Relaxed);
    assert!(!watch.look(&root, both(busy_for(2), WAITS)), "two seconds are no freeze");
    let mark = this_run::folder(&root).join("frozen");
    assert!(!mark.exists());
    // The watchdog's own mark, before the reporter has done anything.
    assert!(watch.look(&root, both(busy_for(4), WAITS)) && mark.exists());
    assert!(!watch.look(&root, both(busy_for(5), WAITS)), "noted once");
    FROZE.store(true, Ordering::Relaxed);
    reporter.round(false);
    assert!(queued(&root).is_empty(), "nothing goes in the first minute");
    // Killed. The next start queues what that run gathered, with how it ended, and once only.
    told_before(&root).round(false);
    let reports = queued(&root);
    assert_eq!(reports.len(), 1, "{reports:?}");
    assert!(reports[0].contains(&"freeze_window".to_owned()), "{reports:?}");
    assert_eq!(reports[0].last().map(String::as_str), Some("ended_frozen"));
    // It says which run it is about: that run's number, not this one's.
    let body = std::fs::read(&queue_files(&queue_folder(&root))[0]).unwrap();
    assert_eq!(gunzip(&body)["session"], json!(reporter.session));
    done(&root);
}

#[test]
fn a_freeze_that_is_over_is_not_how_the_run_ended() {
    let _guard = counting();
    let root = folder("recovered");
    told_before(&root).round(false);
    let mut watch = Watch::default();
    OPENED.store(true, Ordering::Relaxed);
    watch.look(&root, both(busy_for(4), busy_for(4)));
    // The window goes on, the screens don't: still frozen. Then both do.
    watch.look(&root, both((None, 2, Some(Duration::from_secs(5))), busy_for(6)));
    assert!(this_run::folder(&root).join("frozen").exists());
    watch.look(&root, both(WAITS, (None, 2, Some(Duration::from_secs(7)))));
    assert_eq!(this_run::take(&root).unwrap().ended, Some("ended_unknown"));
    done(&root);
}

#[test]
fn how_a_run_ended_is_told_apart_and_told_once() {
    let _guard = counting();
    let root = folder("ended");
    use this_run::Mark::{Frozen, Panicked, Quit};
    for (marks, starting, ended) in [
        (&[][..], false, Some("ended_unknown")),
        (&[Frozen], false, Some("ended_frozen")),
        (&[], true, Some("ended_starting")),
        (&[Frozen], true, Some("ended_starting")),
        (&[Frozen, Panicked], true, Some("ended_panic")),
        // The app quit, but its last report had no time to go: no end is said.
        (&[Frozen, Quit], false, None),
    ] {
        this_run::begin(&root, starting);
        for mark in marks {
            this_run::mark(&root, *mark);
        }
        assert_eq!(this_run::take(&root), Some(this_run::Left { report: None, ended }), "{marks:?}");
        assert_eq!(this_run::take(&root), None, "told once");
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0, "nothing stays");
    }
    // A run that quits leaves nothing, or its last report where that wasn't queued.
    this_run::begin(&root, false);
    this_run::quit(&root, true);
    assert!(!this_run::folder(&root).exists());
    // Nor its report, where reports were turned off just before and it is still there.
    this_run::another_program();
    this_run::begin(&root, false);
    this_run::keep(&root, b"a report");
    this_run::quit(&root, false);
    assert!(!this_run::folder(&root).exists());
    this_run::another_program();
    this_run::begin(&root, false);
    this_run::keep(&root, b"a report");
    this_run::quit(&root, true);
    assert_eq!(this_run::take(&root), Some(this_run::Left { report: Some(b"a report".to_vec()), ended: None }));
    // A run that ended before it kept a report: one with only that, about no session.
    this_run::another_program();
    this_run::begin(&root, true);
    told_before(&root).round(false);
    assert_eq!(queued(&root), [["ended_starting"]]);
    let report = gunzip(&std::fs::read(&queue_files(&queue_folder(&root))[0]).unwrap());
    let fields: Vec<&String> = report.as_object().unwrap().keys().collect();
    assert_eq!(fields, ["app", "cpu", "events", "install_id", "kind", "os", "ram_gb", "sent_at", "v"]);
    done(&root);
}

#[test]
fn a_panic_the_app_lived_through_is_not_how_the_run_ended() {
    let _guard = counting();
    let root = folder("panicked");
    told_before(&root).round(false);
    OPENED.store(true, Ordering::Relaxed);
    let mut watch = Watch::default();
    this_run::mark_now(&root, this_run::Mark::Panicked);
    let mark = this_run::folder(&root).join("panicked");
    PANICKED_AT.store(stats::since_start_ms().max(1), Ordering::Relaxed);
    watch.look(&root, both(WAITS, WAITS));
    assert!(mark.exists(), "just now: it may be what ends the run");
    // A minute later (the counters are younger than that here, so the wait is not tried whole).
    if stats::since_start_ms() > 60_001 {
        PANICKED_AT.store(stats::since_start_ms() - 60_001, Ordering::Relaxed);
        watch.look(&root, both(WAITS, WAITS));
        assert!(!mark.exists());
    }
    done(&root);
}

#[test]
fn what_was_gathered_is_on_disk_within_a_minute_and_never_sent_twice() {
    let _guard = counting();
    let root = folder("gathered");
    let mut reporter = told_before(&root);
    reporter.round(false);
    let kept = this_run::folder(&root).join("report.json.gz");
    stats::event("test_gathered");
    reporter.round(false);
    assert!(!kept.exists(), "not at every round");
    reporter.active_since = Instant::now().checked_sub(KEEP_EVERY).unwrap();
    reporter.round(false);
    assert!(codes(&std::fs::read(&kept).unwrap()).contains(&"test_gathered".to_owned()));
    let written = reporter.last_kept;
    reporter.round(false);
    assert_eq!(reporter.last_kept, written, "at most once a minute");
    // The report itself goes to the queue: what is kept has it no more.
    reporter.not_before = Instant::now();
    reporter.round(false);
    assert!(queued(&root).concat().contains(&"test_gathered".to_owned()));
    assert!(!codes(&std::fs::read(&kept).unwrap()).contains(&"test_gathered".to_owned()));
    told_before(&root).round(false);
    let all = queued(&root).concat();
    assert_eq!(all.iter().filter(|kind| *kind == "test_gathered").count(), 1, "{all:?}");
    assert_eq!(all.iter().filter(|kind| kind.starts_with("ended_")).count(), 1, "{all:?}");
    done(&root);
}

#[test]
fn a_freeze_brings_the_next_report_forward_but_many_freezes_do_not_flood() {
    let _guard = counting();
    let root = folder("many");
    let (url, got) = serve(vec![201; 9]);
    let mut reporter = reporter(Some(&url), &root, true, true);
    reporter.round(false);
    let sent = || got.lock().unwrap().len();
    assert_eq!(sent(), 1, "the first report");
    let freeze = |reporter: &mut Reporter| {
        stats::event_surely("freeze_window", Some(2.0), None);
        FROZE.store(true, Ordering::Relaxed);
        reporter.round(false);
    };
    let written = reporter.last_kept;
    for _ in 0..20 {
        freeze(&mut reporter);
    }
    assert_eq!((sent(), waiting(&root)), (1, 0), "none goes within five minutes of the last");
    assert_eq!(reporter.last_kept, written, "nor is it written down again within fifteen seconds");
    // Fifteen seconds later it is written, and five minutes later one report has them all.
    reporter.last_kept = Instant::now().checked_sub(KEEP_FROZEN);
    reporter.round(false);
    let kept = std::fs::read(this_run::folder(&root).join("report.json.gz")).unwrap();
    assert_eq!(codes(&kept).iter().filter(|kind| *kind == "freeze_window").count(), 20);
    reporter.last_report = Instant::now().checked_sub(EARLY);
    reporter.round(false);
    assert_eq!(sent(), 2);
    reporter.last_report = Instant::now().checked_sub(EARLY);
    reporter.round(false);
    assert_eq!(sent(), 2, "with no new freeze the next waits its fifteen minutes");
    // With the server away, one waits, and freezes add no more to it.
    reporter.shared = told_before(&root).shared;
    for _ in 0..20 {
        reporter.last_report = Instant::now().checked_sub(EARLY);
        reporter.backoff = None;
        freeze(&mut reporter);
    }
    assert_eq!(waiting(&root), 1);
    done(&root);
}

#[test]
fn nothing_is_kept_of_a_run_while_reports_are_off_or_before_the_person_is_told() {
    let _guard = counting();
    let root = folder("unkept");
    let here = this_run::folder(&root);
    let freeze = |reporter: &mut Reporter| {
        Watch::default().look(&root, both(busy_for(9), WAITS));
        this_run::mark_now(&root, this_run::Mark::Panicked);
        FROZE.store(true, Ordering::Relaxed);
        reporter.active_since = Instant::now().checked_sub(KEEP_EVERY).unwrap();
        reporter.round(false);
    };
    for (enabled, seen) in [(false, true), (true, false)] {
        stats::switch_off();
        let mut reporter = reporter(Some("http://127.0.0.1:9/v1/public/report"), &root, enabled, seen);
        reporter.round(false);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0, "at the start: enabled {enabled}, told {seen}");
        freeze(&mut reporter);
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0, "enabled {enabled}, told {seen}");
    }
    // On: kept. Turned off: gone at the next round, and nothing is written after.
    let mut reporter = told_before(&root);
    reporter.round(false);
    freeze(&mut reporter);
    assert!(here.join("frozen").exists() && here.join("report.json.gz").exists());
    // A new number: the kept report had the old one.
    let old = reporter.install_id.clone();
    reset_id(&reporter.shared);
    reporter.round(false);
    assert!(!reporter.begun, "nothing is kept until the old is gone");
    keep(&reporter.shared);
    assert!(!here.exists());
    reporter.round(false);
    freeze(&mut reporter);
    let kept = gunzip(&std::fs::read(here.join("report.json.gz")).unwrap());
    assert_eq!(kept["install_id"], json!(reporter.install_id));
    assert_ne!(kept["install_id"], json!(old));
    assert!(here.join("frozen").exists(), "a freeze that goes on is marked on the new one too");
    lock(&reporter.shared).enabled = false;
    reporter.round(false);
    freeze(&mut reporter);
    assert!(!here.exists());
    // What a run left is deleted, not sent, by a start that finds reports off.
    this_run::begin(&root, true);
    self::reporter(Some("http://127.0.0.1:9/v1/public/report"), &root, false, true).round(false);
    assert!(!here.exists() && waiting(&root) == 0);
    done(&root);
}

#[test]
fn a_copy_that_may_not_be_alone_leaves_another_ones_run_alone() {
    let _guard = counting();
    let root = folder("beside");
    this_run::begin(&root, true);
    let mut second = Reporter { alone: false, ..told_before(&root) };
    second.round(false);
    second.active_since = Instant::now().checked_sub(KEEP_EVERY).unwrap();
    second.round(false);
    assert!(queued(&root).is_empty(), "no end is counted of a run that goes on");
    let here = this_run::folder(&root);
    assert!(here.join("starting").exists() && !here.join("report.json.gz").exists());
    done(&root);
}

#[test]
fn a_full_report_left_behind_makes_room_for_how_it_ended() {
    let _guard = counting();
    let (hardware, gpu, facts) = (hardware(), gpu(), facts());
    let report = format::running(&about(&hardware, &gpu, &facts), &mut full_collector(40), true);
    let body = format::left_behind(&format::fit(report).unwrap(), Some("ended_unknown")).expect("it passes the check");
    assert!(body.len() <= format::MAX_SENT);
    let made = gunzip(&body);
    let events = made["events"].as_array().unwrap();
    assert_eq!(events.last().unwrap(), &json!({ "t": 905, "kind": "ended_unknown" }));
    assert_eq!((events.len(), &made["dropped"]["events"]), (check::EVENTS, &json!(61)));
    // What isn't a report, or not one the server would take, is never queued.
    assert_eq!(format::left_behind(b"cut short", Some("ended_unknown")), None);
    let named = format::gzip(br#"{"v": 1, "kind": "report", "song": "Grace"}"#);
    assert_eq!(format::left_behind(&named, None), None);
}

#[test]
fn what_is_left_behind_is_looked_at_before_it_is_changed_and_never_read_whole_if_too_long() {
    let _guard = counting();
    let root = folder("odd");
    let (hardware, gpu, facts) = (hardware(), gpu(), facts());
    let report = format::running(&about(&hardware, &gpu, &facts), &mut full_collector(40), true);
    let mut odd = gunzip(&format::fit(report).unwrap());
    odd["dropped"] = json!([1]);
    assert_eq!(format::left_behind(&format::gzip(odd.to_string().as_bytes()), Some("ended_unknown")), None);
    // Longer than any that is sent: it isn't read, and how the run ended is said all the same.
    this_run::begin(&root, false);
    this_run::keep(&root, &vec![7; format::MAX_SENT + 1]);
    // One that was being taken when that program was killed goes too, and is not counted.
    std::fs::create_dir(root.join("this-run-taken-1")).unwrap();
    assert_eq!(this_run::take(&root), Some(this_run::Left { report: None, ended: Some("ended_unknown") }));
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    done(&root);
}

// ---------------------------------------------------------------------------------------------
// A computer that takes seconds to say what it is

/// A reporter told of reports in an earlier run, whose computer answers when the test says so.
fn asking(url: &str, root: &Path) -> (Reporter, std::sync::mpsc::Sender<info::Hardware>) {
    let mut reporter = reporter(Some(url), root, true, true);
    reporter.grace = NOT_BEFORE;
    reporter.told_before = true;
    reporter.hardware = None;
    let (answer, asking) = std::sync::mpsc::channel();
    reporter.asking = Some((asking, Instant::now()));
    (reporter, answer)
}

/// A run of a few seconds on a computer that hasn't answered as the app quits: its report, and a
/// crash's file, are on disk by then, and go at the next start with what the computer says there.
#[test]
fn a_run_shorter_than_the_computers_answer_is_sent_at_the_next_start() {
    let _guard = counting();
    let root = folder("short");
    let (url, got) = serve(vec![201; 4]);
    let (mut short, _unanswered) = asking(&url, &root);
    short.round(false);
    stats::event("test_short");
    std::fs::write(root.join("crash-1.json"), serde_json::to_string(&CrashRecord::default()).unwrap()).unwrap();
    let began = Instant::now();
    short.round(true);
    assert!(began.elapsed() < QUIT_BUDGET, "a quit is no longer for it");
    this_run::quit(&root, true);
    assert!(!this_run::folder(&root).exists(), "the queue has it");
    assert_eq!((got.lock().unwrap().len(), waiting(&root)), (0, 2));
    let bare = gunzip(&std::fs::read(&queue_files(&queue_folder(&root))[0]).unwrap());
    assert!(bare["os"].get("version").is_none() && bare["cpu"].get("model").is_none(), "{bare:#}");
    // The next start: at once, but for the answer.
    let (mut next, answer) = asking(&url, &root);
    next.round(false);
    assert_eq!(got.lock().unwrap().len(), 0);
    answer.send(hardware()).unwrap();
    next.round(false);
    let sent: Vec<Value> = got.lock().unwrap().iter().map(|sent| gunzip(&sent.body)).collect();
    assert_eq!((sent.len(), waiting(&root)), (2, 0));
    let version = scrub::hardware_name(&hardware().os_version).unwrap();
    for report in &sent {
        assert_eq!(check::report(report), Ok(()));
        assert_eq!((&report["os"]["version"], &report["ram_gb"]), (&json!(version), &json!(16)), "{report:#}");
        assert!(report["cpu"]["model"].as_str().unwrap().starts_with("Intel"));
    }
    let report = sent.iter().find(|report| report["kind"] == json!("report")).expect("the short run's report");
    assert_eq!(report["session"], json!(short.session), "it is about that run");
    assert!(report["events"].to_string().contains("test_short"));
    done(&root);
}

/// Every run is too short: each report goes at the start after its own, without those facts.
#[test]
fn runs_that_are_all_too_short_are_still_sent_each_at_the_next() {
    let _guard = counting();
    let root = folder("all-short");
    let (url, got) = serve(vec![201; 4]);
    let mut sessions = Vec::new();
    for run in 0..3 {
        let (mut short, _unanswered) = asking(&url, &root);
        short.round(false);
        short.round(true);
        this_run::quit(&root, true);
        sessions.push(json!(short.session));
        let sent: Vec<Value> = got.lock().unwrap().iter().map(|sent| gunzip(&sent.body)["session"].clone()).collect();
        assert_eq!(sent, sessions[..run], "all but its own");
        assert_eq!(waiting(&root), 1);
    }
    done(&root);
}

#[test]
fn only_a_report_that_lacks_the_computer_is_given_it() {
    let _guard = counting();
    let (whole, gpu, facts) = (hardware(), gpu(), facts());
    let report = |hardware: &info::Hardware| {
        format::fit(format::running(&about(hardware, &gpu, &facts), &mut Collector::default(), true)).unwrap()
    };
    assert_eq!(format::with_computer(&report(&whole), &whole), None, "it has it");
    let bare = info::Hardware { os_version: String::new(), cpu_model: String::new(), ram_mb: 0, ..whole.clone() };
    assert_eq!(format::with_computer(&report(&bare), &bare), None, "nothing to give");
    let filled = format::with_computer(&report(&bare), &whole).unwrap();
    let (mut filled, mut same) = (gunzip(&filled), gunzip(&report(&whole)));
    (filled["sent_at"], same["sent_at"]) = (json!(0), json!(0));
    assert_eq!(filled, same, "as if it had been known");
    assert_eq!(format::with_computer(b"cut short", &whole), None);
}

/// A new number (or On) just before the app quits: the reporter, which is slower, begins nothing after
/// the quit that the next start would take for a run that ended without quitting.
#[test]
fn nothing_is_begun_of_a_run_that_has_quit() {
    let _guard = counting();
    let root = folder("quit-first");
    let mut reporter = told_before(&root);
    reporter.round(false);
    reset_id(&reporter.shared);
    keep(&reporter.shared);
    assert!(!this_run::folder(&root).exists());
    this_run::quit(&root, true);
    reporter.round(false);
    assert!(reporter.begun && !this_run::folder(&root).exists());
    told_before(&root).round(false);
    assert!(queued(&root).is_empty(), "no end is said");
    done(&root);
}

/// Screens on are counted by where their windows are; those without one are in neither count.
#[test]
fn screens_on_are_counted_by_where_their_windows_are() {
    use crate::screens::Placed;
    let mut on = facts::WindowsOn::default();
    for window in [
        Some(Placed::Fullscreen(1)),
        Some(Placed::Window),
        Some(Placed::Fullscreen(0)),
        Some(Placed::Ndi("Stage".into())),
        Some(Placed::Nothing(String::new())),
        None,
    ] {
        on.count(window.as_ref());
    }
    assert_eq!(on, facts::WindowsOn { full: 2, window: 1 });
}

/// Turn off on the notice says that reports are off and no more: with a report sent already, or on
/// its way, that nothing was sent would be untrue.
#[test]
fn turning_reports_off_never_says_that_nothing_was_sent() {
    use crate::i18n::{Language, with_language};
    for language in Language::ALL {
        let said = with_language(language, super::ui::turned_off_words);
        assert_eq!(said.matches('.').count(), 1, "{language:?}: {said}");
        assert!(said.ends_with('.'), "{language:?}: {said}");
    }
    assert_eq!(with_language(Language::English, super::ui::turned_off_words), "Anonymous reports are off.");
}
