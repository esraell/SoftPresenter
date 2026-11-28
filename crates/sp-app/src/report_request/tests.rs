//! The window's tests: its states, what it sends and where, and that it fits its size in every
//! language. Every word typed here is made up.

use std::io::Read;
use std::sync::Arc;

use super::*;

/// The stand-ins for sending. Whether one was called shows in `waiting` (a send's thread is
/// started only with it) and then in the phase.
fn taken(_: &Target, _: &[u8]) -> Result<(), Why> {
    Ok(())
}
fn offline(_: &Target, _: &[u8]) -> Result<(), Why> {
    Err(Why::Offline)
}
fn refused(_: &Target, _: &[u8]) -> Result<(), Why> {
    Err(Why::NotTaken)
}

/// What the recording stand-in was given, for the one test that reads it.
static RECORDED: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
fn recording(_: &Target, gzip: &[u8]) -> Result<(), Why> {
    RECORDED.lock().unwrap().push(gzip.to_vec());
    Ok(())
}

fn gunzip(gzip: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(gzip).read_to_end(&mut out).unwrap();
    out
}

/// A made-up attachment, as if gathered.
fn gathered() -> Arc<Gathering> {
    let gathering = Arc::new(Gathering::default());
    gathering.put(Attachment::made(attachment::demo_details(), attachment::demo_log()));
    gathering
}

/// A window that would send to `post`, never to the network, with a made-up gathering.
fn ready(post: Post) -> ReportRequest {
    ReportRequest {
        target: Some(Some(Target { url: "http://127.0.0.1:9/v1/request".to_owned(), local: true })),
        post,
        ..ReportRequest::default()
    }
}

/// Opens it as Settings does, and hands it the made-up gathering as the event loop would hand
/// it what it knows.
fn opened(ask: &mut ReportRequest, kind: Option<Kind>) {
    ask.open(kind);
    assert!(ask.wants_seen());
    ask.seen_wanted = false;
    ask.gathering = Some(gathered());
}

/// Waits for the send's thread to answer (it answers at once: the stand-ins don't wait).
fn settle(ask: &mut ReportRequest) {
    for _ in 0..400 {
        ask.poll();
        if ask.waiting.is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("the send never answered");
}

fn key(key: Key) -> egui::Event {
    egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }
}

/// The words the window draws, after `events`; the first frame only measures it, so it is drawn
/// twice and the events go to the second.
fn drawn(ask: &mut ReportRequest, events: Vec<egui::Event>) -> Vec<String> {
    let ctx = egui::Context::default();
    let input = |events: Vec<egui::Event>| egui::RawInput {
        screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 700.0))),
        events,
        ..Default::default()
    };
    let mut first = ctx.run_ui(input(Vec::new()), |ui| window(ui.ctx(), ask, Place::Settings));
    first.textures_delta.clear();
    let mut output = ctx.run_ui(input(events), |ui| window(ui.ctx(), ask, Place::Settings));
    output.textures_delta.clear();
    let mut words = Vec::new();
    for clipped in &output.shapes {
        collect(&clipped.shape, &mut words);
    }
    words
}

fn collect(shape: &egui::Shape, into: &mut Vec<String>) {
    match shape {
        egui::Shape::Text(text) => into.push(text.galley.text().to_owned()),
        egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, into)),
        _ => {}
    }
}

fn has(words: &[String], wanted: &str) -> bool {
    words.iter().any(|said| said.contains(wanted))
}

fn english<R>(body: impl FnOnce() -> R) -> R {
    crate::i18n::with_language(crate::i18n::Language::English, body)
}

#[test]
fn the_form_has_its_kinds_fields_tick_and_keys() {
    english(|| {
        let mut ask = ready(taken);
        opened(&mut ask, None);
        let words = drawn(&mut ask, Vec::new());
        for wanted in [
            "Report a Problem or Ask for Something",
            "Something Isn\u{2019}t Working",
            "An Idea",
            "Connect an App or Device",
            "What isn\u{2019}t working, in a few words",
            "What happens, and what should happen instead?",
            "For example: the video froze on the second song",
            "What were you doing just before?",
            "Optional",
            "Include this computer\u{2019}s details and its recent log",
            "See What\u{2019}s Sent",
            "They tell us which system you mean. No name, no email.",
            "Open an Issue on GitHub \u{2197}",
            "Cancel",
            "Send",
        ] {
            assert!(has(&words, wanted), "{wanted}: {words:?}");
        }
    });
}

#[test]
fn opened_again_while_shown_it_keeps_the_gathering_see_whats_sent_showed() {
    let mut ask = ready(taken);
    opened(&mut ask, None);
    let shown = ask.gathering.clone();
    ask.toggle_seeing();
    // The Integrations card, or About's row, while the window is up: the same gathering.
    ask.open(Some(Kind::Integration));
    assert!(!ask.wants_seen(), "no new gathering");
    assert!(Arc::ptr_eq(shown.as_ref().unwrap(), ask.gathering.as_ref().unwrap()));
    assert_eq!(ask.kind, Kind::Integration);
    // Shut and opened again: a new one.
    ask.close();
    ask.open(None);
    assert!(ask.wants_seen() && ask.gathering.is_none());
}

#[test]
fn it_opens_at_the_kind_it_is_asked_for_and_keeps_what_is_typed() {
    let mut ask = ready(taken);
    // From Settings, with nothing typed: Something Isn't Working.
    ask.kind = Kind::Idea;
    ask.open(None);
    assert_eq!(ask.kind, Kind::Problem);
    ask.close();
    // From the Integrations card: Connect an App or Device, whatever was typed.
    ask.open(Some(Kind::Integration));
    assert_eq!(ask.kind, Kind::Integration);
    ask.name = "Our planner".to_owned();
    ask.close();
    // From Settings again: the words typed under a kind keep it.
    ask.open(None);
    assert_eq!(ask.kind, Kind::Integration);
    assert_eq!(ask.name, "Our planner");
}

#[test]
fn choosing_a_kind_changes_the_questions_and_nothing_typed() {
    english(|| {
        let mut ask = ready(taken);
        opened(&mut ask, None);
        ask.name = "Countdown".to_owned();
        ask.what = "Start it by itself".to_owned();
        ask.how = "Before the service".to_owned();
        for (kind, first, second, third) in [
            (Kind::Idea, "The idea, in a few words", "What should SoftPresenter do?", "How would your church use it?"),
            (
                Kind::Integration,
                "App, service or device",
                "What should it do in SoftPresenter?",
                "How does your church use it?",
            ),
            (
                Kind::Problem,
                "What isn\u{2019}t working, in a few words",
                "What happens, and what should happen instead?",
                "What were you doing just before?",
            ),
        ] {
            ask.choose(kind);
            let words = drawn(&mut ask, Vec::new());
            for wanted in [first, second, third] {
                assert!(has(&words, wanted), "{kind:?} {wanted}: {words:?}");
            }
            assert_eq!(
                (ask.name.as_str(), ask.what.as_str(), ask.how.as_str()),
                ("Countdown", "Start it by itself", "Before the service")
            );
        }
        // While sending, the kinds take nothing.
        ask.phase = Phase::Sending;
        ask.choose(Kind::Idea);
        assert_eq!(ask.kind, Kind::Problem);
    });
}

#[test]
fn send_needs_the_first_two_fields_and_sends_nothing_without_them() {
    english(|| {
        for kind in Kind::ALL {
            let mut ask = ready(taken);
            opened(&mut ask, Some(kind));
            for (name, what) in
                [("", ""), ("Planner", ""), ("", "Bring the plan in"), ("   ", "\n\t "), ("\u{202e}", "x")]
            {
                ask.name = name.to_owned();
                ask.what = what.to_owned();
                ask.send(|| {});
                assert_eq!(ask.phase, Phase::Form, "{name:?} {what:?}");
                assert!(ask.waiting.is_none(), "nothing was sent");
                assert_eq!(ask.refusal.as_ref().map(|cue| cue.text.as_str()), Some(kind.refused()));
            }
            ask.name = "Planner".to_owned();
            ask.what = "Bring the plan in".to_owned();
            ask.send(|| {});
            assert!(ask.refusal.is_none());
            assert_eq!(ask.phase, Phase::Sending);
            settle(&mut ask);
            assert_eq!(ask.phase, Phase::Sent);
        }
        assert_eq!(Kind::Integration.refused(), "Say which app or device, and what it should do");
        assert_eq!(Kind::Problem.refused(), "Say what it is in a few words, and a little more below");
    });
}

#[test]
fn a_refused_send_is_said_under_send_in_the_window() {
    english(|| {
        let mut ask = ready(taken);
        opened(&mut ask, None);
        ask.refusal = Some(crate::notices::Cue::new(Kind::Problem.refused()));
        let words = drawn(&mut ask, Vec::new());
        assert!(has(&words, "Say what it is in a few words, and a little more below"), "{words:?}");
    });
}

#[test]
fn what_is_typed_stays_after_cancel_the_cross_esc_and_a_failure() {
    english(|| {
        let mut ask = ready(offline);
        opened(&mut ask, Some(Kind::Idea));
        ask.name = "Countdown".to_owned();
        ask.what = "Start it by itself".to_owned();
        ask.how = "Every Sunday".to_owned();
        ask.set_include(false);
        drawn(&mut ask, vec![key(Key::Escape)]);
        assert!(!ask.shown);
        ask.open(None);
        assert_eq!(
            (ask.kind, ask.name.as_str(), ask.what.as_str(), ask.how.as_str(), ask.include),
            (Kind::Idea, "Countdown", "Start it by itself", "Every Sunday", false)
        );
        ask.close();
        opened(&mut ask, None);
        ask.send(|| {});
        settle(&mut ask);
        assert_eq!(ask.phase, Phase::Failed(Why::Offline));
        let words = drawn(&mut ask, Vec::new());
        assert!(has(&words, "there is no internet connection. What you typed is kept."), "{words:?}");
        assert!(has(&words, "Try Again") && has(&words, "Cancel") && has(&words, "Open an Issue on GitHub"));
        ask.close();
        ask.open(None);
        assert_eq!(ask.phase, Phase::Failed(Why::Offline));
        assert_eq!((ask.kind, ask.what.as_str()), (Kind::Idea, "Start it by itself"));
        ask.post = taken;
        ask.send(|| {});
        settle(&mut ask);
        assert_eq!(ask.phase, Phase::Sent);
    });
}

#[test]
fn once_sent_it_says_so_for_its_kind_and_opens_empty_and_ticked() {
    english(|| {
        for (kind, about, next) in [
            (
                Kind::Problem,
                "When it\u{2019}s fixed, What\u{2019}s new will say so.",
                "Problems that stop a service come first.",
            ),
            (Kind::Idea, "If it\u{2019}s built, What\u{2019}s new will say so.", "Requests are weighed together"),
            (
                Kind::Integration,
                "If it\u{2019}s built, What\u{2019}s new will say so.",
                "Requests are weighed together",
            ),
        ] {
            let mut ask = ready(taken);
            opened(&mut ask, Some(kind));
            ask.name = "Planner".to_owned();
            ask.what = "Bring the plan in".to_owned();
            ask.set_include(false);
            ask.send(|| {});
            settle(&mut ask);
            let words = drawn(&mut ask, Vec::new());
            for wanted in ["Sent. Thank you.", "We read every one.", about, "What happens next", next, "Done"] {
                assert!(has(&words, wanted), "{kind:?} {wanted}: {words:?}");
            }
            assert!(!has(&words, "Send") && !has(&words, "Include"), "no form once sent: {words:?}");
            ask.close();
            ask.open(Some(kind));
            assert_eq!(ask.phase, Phase::Form);
            assert!(ask.name.is_empty() && ask.what.is_empty() && ask.how.is_empty());
            assert!(ask.include, "ticked again");
            ask.send(|| {});
            assert_eq!(ask.phase, Phase::Form, "sending again needs new words");
        }
    });
}

#[test]
fn while_sending_all_is_greyed_there_are_no_keys_and_it_cant_go_twice() {
    english(|| {
        let (tx, rx) = mpsc::channel();
        let mut ask = ready(taken);
        opened(&mut ask, None);
        ask.name = "Planner".to_owned();
        ask.what = "Bring the plan in".to_owned();
        ask.phase = Phase::Sending;
        ask.waiting = Some(rx);
        let words = drawn(&mut ask, Vec::new());
        assert!(has(&words, "Sending\u{2026}"), "{words:?}");
        for gone in ["Send", "Cancel", "Open an Issue on GitHub \u{2197}", "Try Again"] {
            assert!(!words.iter().any(|said| said == gone), "{gone}: {words:?}");
        }
        ask.send(|| {});
        assert_eq!(ask.phase, Phase::Sending, "a second send while one is on its way");
        // Shut while sending, and opened again: the gathering being sent is kept, and the answer
        // that comes is waiting.
        drawn(&mut ask, vec![key(Key::Escape)]);
        assert!(!ask.shown);
        let kept = ask.gathering.clone();
        ask.open(None);
        assert!(!ask.wants_seen());
        assert!(Arc::ptr_eq(kept.as_ref().unwrap(), ask.gathering.as_ref().unwrap()));
        tx.send(Ok(())).unwrap();
        ask.poll();
        assert_eq!(ask.phase, Phase::Sent);
    });
}

#[test]
fn while_the_answer_or_the_details_are_awaited_the_window_looks_again_soon() {
    let delay = |ask: &mut ReportRequest| {
        let ctx = egui::Context::default();
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| window(ui.ctx(), ask, Place::Settings));
        output.textures_delta.clear();
        output.viewport_output.get(&egui::ViewportId::ROOT).map(|viewport| viewport.repaint_delay)
    };
    let (_tx, rx) = mpsc::channel();
    let mut ask = ready(taken);
    opened(&mut ask, None);
    ask.phase = Phase::Sending;
    ask.waiting = Some(rx);
    assert!(delay(&mut ask).is_some_and(|delay| delay <= Duration::from_millis(200)));
    // Just opened, before the event loop has handed it anything.
    let mut fresh = ready(taken);
    fresh.open(None);
    assert!(delay(&mut fresh).is_some_and(|delay| delay <= Duration::from_millis(200)));
}

#[test]
fn a_server_that_refuses_is_said_in_plain_words() {
    english(|| {
        let mut ask = ready(refused);
        opened(&mut ask, None);
        ask.name = "Planner".to_owned();
        ask.what = "Bring the plan in".to_owned();
        ask.send(|| {});
        settle(&mut ask);
        assert_eq!(ask.phase, Phase::Failed(Why::NotTaken));
        assert!(has(&drawn(&mut ask, Vec::new()), "the server didn\u{2019}t take it. What you typed is kept."));
        ask.phase = Phase::Failed(Why::TooMany);
        assert!(has(&drawn(&mut ask, Vec::new()), "Try again in a minute."));
        ask.phase = Phase::Failed(Why::NoAnswer);
        assert!(has(&drawn(&mut ask, Vec::new()), "the server didn\u{2019}t answer. What you typed is kept."));
    });
}

#[test]
fn what_the_servers_answer_means() {
    for taken in [200, 201, 204] {
        assert_eq!(answer_of(taken), Ok(()), "{taken}");
    }
    assert_eq!(answer_of(429), Err(Why::TooMany));
    for refused in [301, 400, 404, 405, 413, 500, 503] {
        assert_eq!(answer_of(refused), Err(Why::NotTaken), "{refused}");
    }
}

#[test]
fn a_test_copy_sends_nothing_and_never_says_sent() {
    english(|| {
        let mut ask = ReportRequest { target: Some(None), post: taken, ..ReportRequest::default() };
        opened(&mut ask, None);
        ask.name = "Planner".to_owned();
        ask.what = "Bring the plan in".to_owned();
        ask.send(|| {});
        assert_eq!(ask.phase, Phase::Failed(Why::TestCopy));
        assert!(ask.waiting.is_none(), "nothing was sent");
        let words = drawn(&mut ask, Vec::new());
        assert!(has(&words, "a test copy sends nothing"), "{words:?}");
        assert!(!has(&words, "Sent. Thank you."));
        assert_eq!(ask.name, "Planner", "the words are kept");
    });
}

#[test]
fn where_requests_go() {
    let vars = |pairs: &'static [(&'static str, &'static str)]| {
        move |name: &str| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_owned())
    };
    assert_eq!(
        target(false, vars(&[])),
        Some(Target { url: "https://reports.softpresenter.com/v1/request".to_owned(), local: false })
    );
    assert_eq!(target(false, vars(&[("SOFTPRESENTER_QUIET", "1")])), None);
    assert_eq!(target(false, vars(&[("SOFTPRESENTER_DATA", "/tmp/x")])), None);
    assert_eq!(target(true, vars(&[])), None);
    assert_eq!(
        target(
            false,
            vars(&[("SOFTPRESENTER_REQUEST_TEST_URL", "http://127.0.0.1:8797/"), ("SOFTPRESENTER_DATA", "/tmp/x")])
        ),
        Some(Target { url: "http://127.0.0.1:8797/v1/request".to_owned(), local: true })
    );
    assert_eq!(target(false, vars(&[("SOFTPRESENTER_REQUEST_TEST_URL", "http://127.0.0.1:8797")])), None);
    for elsewhere in [
        "https://reports.softpresenter.com",
        "http://example.org",
        "http://127.0.0.1.example.org:1",
        "http://127.0.0.1:1@example.org",
        "http://localhost@example.org",
        "http://127.0.0.1:80/elsewhere",
        "http://127.0.0.1:",
        "http://127.0.0.1:123456",
    ] {
        let pairs: &'static [(&'static str, &'static str)] =
            Box::leak(Box::new([("SOFTPRESENTER_REQUEST_TEST_URL", elsewhere), ("SOFTPRESENTER_DATA", "/tmp/x")]));
        assert_eq!(target(false, vars(pairs)), None, "{elsewhere}");
    }
}

#[test]
fn the_body_holds_what_was_typed_the_version_and_system_and_the_attachment_only_when_ticked() {
    english(|| {
        let attachment = Attachment::made(attachment::demo_details(), attachment::demo_log());
        let keys = |json: &[u8]| {
            let value: serde_json::Value = serde_json::from_slice(json).unwrap();
            let mut keys: Vec<String> = value.as_object().unwrap().keys().cloned().collect();
            keys.sort_unstable();
            (value, keys)
        };
        let (bare, bare_keys) = keys(&body(Kind::Idea, "Countdown", "Start it", "", None));
        assert_eq!(bare_keys, ["how", "kind", "name", "system", "version", "what"]);
        assert_eq!(bare["kind"], "idea");
        let version = bare["version"].as_str().unwrap();
        let system = bare["system"].as_str().unwrap();
        assert!(note_words(false).contains(&format!("SoftPresenter {version} and {system}.")), "{}", note_words(false));
        assert!(crate::reports::check::is_version(version));
        let (full, full_keys) = keys(&body(Kind::Problem, "Froze", "It froze", "Just before", Some(&attachment)));
        assert_eq!(full_keys, ["details", "how", "kind", "log", "name", "system", "version", "what"]);
        assert_eq!(full["details"], serde_json::to_value(&attachment.details).unwrap());
        assert_eq!(full["log"], serde_json::to_value(&attachment.log).unwrap());
        // No log lines: the details alone. An empty attachment: neither.
        let details_only = Attachment { log: Vec::new(), ..attachment.clone() };
        assert_eq!(keys(&body(Kind::Problem, "a", "b", "", Some(&details_only))).1.len(), 7);
        assert_eq!(keys(&body(Kind::Problem, "a", "b", "", Some(&Attachment::default()))).1.len(), 6);
        let text = String::from_utf8(body(Kind::Problem, "a", "b", "", Some(&attachment))).unwrap();
        for never in ["install_id", "session", "\"id\""] {
            assert!(!text.contains(never), "{never}: {text}");
        }
    });
}

#[test]
fn send_sends_exactly_the_gathering_see_whats_sent_shows() {
    english(|| {
        let mut ask = ready(recording);
        opened(&mut ask, None);
        ask.name = "The video froze".to_owned();
        ask.what = "On the second song".to_owned();
        ask.toggle_seeing();
        assert!(ask.seeing);
        let shown = ask.sent_text().expect("gathered");
        let words = drawn(&mut ask, Vec::new());
        assert!(has(&words, "This is all that goes with what you typed."), "{words:?}");
        assert!(has(&words, "+1902.5s [video] stopped"), "{words:?}");
        assert!(has(&words, "Back to the Form"), "{words:?}");
        let expected = ask.sent_json();
        ask.send(|| {});
        settle(&mut ask);
        assert_eq!(ask.phase, Phase::Sent);
        // Another test records too: this one's is the one with its words.
        let sent = RECORDED.lock().unwrap().iter().map(|gzip| gunzip(gzip)).find(|json| {
            serde_json::from_slice::<serde_json::Value>(json).is_ok_and(|value| value["name"] == "The video froze")
        });
        assert_eq!(sent.as_deref(), Some(expected.as_slice()));
        let value: serde_json::Value = serde_json::from_slice(&expected).unwrap();
        for line in value["log"].as_array().unwrap() {
            assert!(shown.contains(line.as_str().unwrap()), "{line} is sent but was not shown");
        }
        assert!(shown.contains(value["details"]["gpu"]["name"].as_str().unwrap()));
    });
}

#[test]
fn unticked_nothing_goes_with_the_words_and_see_whats_sent_is_greyed() {
    english(|| {
        let mut ask = ready(taken);
        opened(&mut ask, None);
        ask.name = "Froze".to_owned();
        ask.what = "It froze".to_owned();
        ask.toggle_seeing();
        ask.set_include(false);
        assert!(!ask.seeing, "unticking puts it away");
        ask.toggle_seeing();
        assert!(!ask.seeing, "and it can't be opened unticked");
        let value: serde_json::Value = serde_json::from_slice(&ask.sent_json()).unwrap();
        assert!(value.get("details").is_none() && value.get("log").is_none(), "{value}");
        let words = drawn(&mut ask, Vec::new());
        let line = format!(
            "Only what you typed is sent, with SoftPresenter {} and {}.",
            crate::updates::VERSION,
            system_name()
        );
        assert!(has(&words, &line), "{line}: {words:?}");
    });
}

#[test]
fn a_send_before_the_details_are_gathered_waits_for_them() {
    let mut ask = ready(recording);
    ask.open(None);
    let gathering = Arc::new(Gathering::default());
    ask.seen_wanted = false;
    ask.gathering = Some(gathering.clone());
    ask.name = "Waits".to_owned();
    ask.what = "For the details".to_owned();
    ask.send(|| {});
    assert_eq!(ask.phase, Phase::Sending);
    std::thread::sleep(Duration::from_millis(50));
    ask.poll();
    assert_eq!(ask.phase, Phase::Sending, "still waiting for the details");
    gathering.put(Attachment::made(attachment::demo_details(), attachment::demo_log()));
    settle(&mut ask);
    assert_eq!(ask.phase, Phase::Sent);
    let sent = RECORDED
        .lock()
        .unwrap()
        .iter()
        .rev()
        .map(|gzip| gunzip(gzip))
        .find(|json| serde_json::from_slice::<serde_json::Value>(json).is_ok_and(|value| value["name"] == "Waits"));
    let value: serde_json::Value = serde_json::from_slice(&sent.expect("sent")).unwrap();
    assert!(value.get("details").is_some(), "{value}");
}

#[test]
fn the_words_are_cleaned_as_the_server_wants_them() {
    assert_eq!(cleaned("  Planner\u{202e} \u{1b}[2J ", true, NAME_MOST), "Planner [2J");
    assert_eq!(cleaned("a\r\nb\rc\td\u{0}e\u{85}f", false, TEXT_MOST), "a\nb\nc\tdef");
    assert_eq!(cleaned("one\ntwo", true, NAME_MOST), "onetwo");
    assert_eq!(cleaned(&"w".repeat(5000), false, TEXT_MOST).chars().count(), TEXT_MOST);
    assert_eq!(cleaned(&format!("  {}", "\u{1f64f}".repeat(200)), true, NAME_MOST).chars().count(), NAME_MOST);
    const { assert!(NAME_MOST <= 100 && TEXT_MOST <= 2000) };
}

#[test]
fn the_most_that_can_be_typed_and_gathered_stays_within_the_servers_limits() {
    // The fullest log the attachment takes, of lines the cleaning can't shorten.
    let log: Vec<String> = (0..attachment::LOG_LINES)
        .map(|n| {
            let words: String = (0..60).map(|w| format!("w{}x{} ", n % 97, w % 89)).collect();
            let words: String = words.chars().take(300 - "[video] ".len()).collect();
            format!("+{n}.0s [video] {}", words.trim_end())
        })
        .collect();
    let attachment = Attachment::made(attachment::demo_details(), log);
    assert_eq!(attachment.log.len(), attachment::LOG_LINES);
    let name = cleaned(&"\u{1f64f}".repeat(NAME_MOST * 3), true, NAME_MOST);
    let what = cleaned(&"\u{1f64f}\"\n".repeat(TEXT_MOST * 3), false, TEXT_MOST);
    let how = cleaned(&"\u{1f64f}\\".repeat(TEXT_MOST * 3), false, TEXT_MOST);
    let json = body(Kind::Problem, &name, &what, &how, Some(&attachment));
    assert!(json.len() <= MOST_RAW, "{} bytes", json.len());
    let gzip = compressed(&json).expect("within the limits");
    assert!(gzip.len() <= MOST_SENT, "{} bytes", gzip.len());
}

#[test]
fn the_github_key_opens_the_form_for_the_kind_with_nothing_typed_in_it() {
    assert!(Kind::Problem.issue_url().ends_with("issues/new?template=bug.yml"));
    assert!(Kind::Idea.issue_url().ends_with("issues/new?template=idea.yml"));
    for kind in [Kind::Problem, Kind::Integration] {
        let mut ask = ready(taken);
        opened(&mut ask, Some(kind));
        ask.name = "Secret planner".to_owned();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 700.0));
        ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
            window(ui.ctx(), &mut ask, Place::Settings);
        })
        .drop_without_applying_deltas();
        let sheet = Rect::from_center_size(screen.center(), SIZE);
        let at = pos2(sheet.min.x + SIDE + 20.0, sheet.max.y - SIDE - KEY / 2.0);
        let click = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::PointerMoved(at)],
                ..Default::default()
            },
            |ui| window(ui.ctx(), &mut ask, Place::Settings),
        )
        .drop_without_applying_deltas();
        let mut output = ctx.run_ui(
            egui::RawInput { screen_rect: Some(screen), events: vec![click(true), click(false)], ..Default::default() },
            |ui| window(ui.ctx(), &mut ask, Place::Settings),
        );
        output.textures_delta.clear();
        let opened_url = output.platform_output.commands.iter().find_map(|command| match command {
            egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        });
        assert_eq!(opened_url.as_deref(), Some(kind.issue_url()));
        assert!(ask.shown, "the window stays");
        assert_eq!(ask.name, "Secret planner", "and the words stay");
    }
}

#[test]
fn it_fits_its_size_in_every_language_kind_and_state() {
    // The interface is drawn with each system's own font (`studio::load_fonts`), and `styled`
    // loads this system's, so each system's run checks its own. Every language, kind and state is
    // looked at before the test fails, so one run lists them all.
    let ctx = crate::studio::tests::styled();
    let mut problems = Vec::new();
    for language in crate::i18n::Language::ALL {
        crate::i18n::with_language(language, || {
            ctx.run_ui(egui::RawInput::default(), |ui| {
                let body = Rect::from_min_size(pos2(SIDE, HEAD), vec2(SIZE.x - 2.0 * SIDE, BODY));
                let lines = kinds_lines(ui, body.width());
                if lines > 2 {
                    problems.push(format!("{language:?}: a kind's name takes {lines} lines"));
                }
                for kind in Kind::ALL {
                    for include in [true, false] {
                        let plan = plan_form(ui, body, kind, include);
                        if plan.say.max.y > body.max.y + 0.5 {
                            problems.push(format!(
                                "{language:?} {kind:?} {include}: the form overflows its body by {}",
                                plan.say.max.y - body.max.y
                            ));
                        }
                        if plan.what.height() < 44.0 || plan.how.height() < 28.0 {
                            problems.push(format!(
                                "{language:?} {kind:?}: boxes too small ({}, {})",
                                plan.what.height(),
                                plan.how.height()
                            ));
                        }
                        // The tick's words take two lines at the most beside See What's Sent.
                        let rows = tick_words(ui, body.width()).rows.len();
                        if rows > 2 {
                            problems.push(format!("{language:?}: the tick's words take {rows} lines"));
                        }
                    }
                    // Each failure fits the two lines kept for it.
                    let plan = plan_form(ui, body, kind, true);
                    for why in [Why::Offline, Why::NoAnswer, Why::NotTaken, Why::TooMany, Why::TestCopy] {
                        let (words, _) = say_words(Phase::Failed(why)).unwrap();
                        let line =
                            ui.painter().layout(words.to_owned(), FontId::proportional(13.0), TEXT, body.width());
                        if line.size().y > plan.say.height() {
                            problems.push(format!("{language:?}: {why:?} takes more than two lines"));
                        }
                    }
                }
                // The keys of the foot fit its width in every state.
                for phase in [Phase::Form, Phase::Failed(Why::Offline), Phase::Sent] {
                    let (left, right) = foot_keys(phase);
                    let wide: f32 = left.iter().chain(&right).map(|key| key_width(ui, key.words) + 8.0).sum();
                    if wide > body.width() {
                        problems.push(format!("{language:?}: the keys of {phase:?} are {wide} wide"));
                    }
                }
            })
            .drop_without_applying_deltas();
        });
    }
    assert!(problems.is_empty(), "{problems:#?}");
    assert_eq!(HEAD + BODY + 14.0 + KEY + SIDE, SIZE.y);
}

#[test]
fn a_real_post_sends_one_gzip_json_body_and_reads_the_answer() {
    use std::io::Write;
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::<u8>::new()));
    let kept = seen.clone();
    let server = std::thread::spawn(move || {
        for answer in [
            "HTTP/1.1 204 No Content\r\n\r\n",
            "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n",
            "HTTP/1.1 429 Too Many Requests\r\nRetry-After: 60\r\nContent-Length: 0\r\n\r\n",
        ] {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            let mut request = Vec::new();
            let mut chunk = [0u8; 4096];
            while let Ok(n) = stream.read(&mut chunk) {
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&chunk[..n]);
                let Some(end) = request.windows(4).position(|window| window == b"\r\n\r\n") else { continue };
                let head = String::from_utf8_lossy(&request[..end]).to_ascii_lowercase();
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length:").map(|v| v.trim().to_owned()))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(0);
                if request.len() >= end + 4 + length {
                    break;
                }
            }
            let mut kept = kept.lock().unwrap();
            if kept.is_empty() {
                kept.extend_from_slice(&request);
            }
            stream.write_all(answer.as_bytes()).unwrap();
        }
    });
    let local = Target { url: format!("http://127.0.0.1:{port}/v1/request"), local: true };
    let json = english(|| body(Kind::Idea, "Countdown", "Start it", "", None));
    let gzip = compressed(&json).unwrap();
    assert_eq!(post(&local, &gzip), Ok(()));
    assert_eq!(post(&local, &gzip), Err(Why::NotTaken));
    assert_eq!(post(&local, &gzip), Err(Why::TooMany));
    server.join().unwrap();
    let request = seen.lock().unwrap().clone();
    let end = request.windows(4).position(|window| window == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&request[..end]).to_string();
    assert!(head.starts_with("POST /v1/request HTTP/1.1\r\n"), "{head}");
    let lower = head.to_ascii_lowercase();
    assert!(lower.contains("content-type: application/json\r\n"), "{head}");
    assert!(lower.contains("content-encoding: gzip"), "{head}");
    assert!(!lower.contains("cookie") && !lower.contains("x-sp-"), "{head}");
    assert_eq!(gunzip(&request[end + 4..]), json);
    // Nothing listens there: no network.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let gone =
        Target { url: format!("http://127.0.0.1:{}/v1/request", closed.local_addr().unwrap().port()), local: true };
    drop(closed);
    assert_eq!(post(&gone, &gzip), Err(Why::Offline));
    // Anything but a test copy's local server is asked over HTTPS only.
    let listening = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listening.set_nonblocking(true).unwrap();
    let plain =
        Target { url: format!("http://127.0.0.1:{}/v1/request", listening.local_addr().unwrap().port()), local: false };
    assert!(post(&plain, &gzip).is_err());
    assert!(listening.accept().is_err(), "it connected over plain http");
}

#[test]
fn the_demo_draws_every_state_with_made_up_words() {
    english(|| {
        for (state, wanted) in [
            ("", "Something Isn\u{2019}t Working"),
            ("idea", "The idea, in a few words"),
            ("integration", "App, service or device"),
            ("see", "+1902.5s [video] stopped"),
            ("bare", "Only what you typed is sent"),
            ("sending", "Sending\u{2026}"),
            ("sent", "Sent. Thank you."),
            ("failed", "there is no internet connection"),
            ("refused", "Say what it is in a few words"),
        ] {
            let mut ask = ReportRequest::default();
            ask.demo(state);
            let words = drawn(&mut ask, Vec::new());
            assert!(has(&words, wanted), "{state}: {wanted}: {words:?}");
        }
    });
}

/// A window drawn frame after frame in one context, as Settings draws it, with clicks on what it
/// shows by its words.
struct Pointer {
    ctx: egui::Context,
    screen: Rect,
}

impl Pointer {
    fn new() -> Pointer {
        Pointer {
            ctx: crate::studio::tests::styled(),
            screen: Rect::from_min_size(pos2(0.0, 0.0), vec2(1100.0, 700.0)),
        }
    }

    fn frame(&self, ask: &mut ReportRequest, events: Vec<egui::Event>) -> egui::FullOutput {
        let raw = egui::RawInput { screen_rect: Some(self.screen), events, ..Default::default() };
        let mut output = self.ctx.run_ui(raw, |ui| window(ui.ctx(), ask, Place::Settings));
        output.textures_delta.clear();
        output
    }

    /// Moves the pointer onto the words, then presses and lets go there. False when no such words
    /// are drawn.
    fn click(&self, ask: &mut ReportRequest, words: &str) -> bool {
        self.frame(ask, Vec::new());
        let Some(at) = crate::studio::tests::place_of(&self.frame(ask, Vec::new()), words) else { return false };
        self.frame(ask, vec![egui::Event::PointerMoved(at)]);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        self.frame(ask, vec![press(true), press(false)]);
        true
    }
}

#[test]
fn clicks_on_a_kind_the_tick_see_whats_sent_and_send_do_what_they_say() {
    english(|| {
        let pointer = Pointer::new();
        let mut ask = ready(recording);
        opened(&mut ask, None);
        ask.name = "Clicked through".to_owned();
        ask.what = "Every control, with the pointer".to_owned();
        assert!(pointer.click(&mut ask, "An Idea"));
        assert_eq!(ask.kind, Kind::Idea);
        assert!(pointer.click(&mut ask, "Connect an App or Device"));
        assert_eq!(ask.kind, Kind::Integration);
        assert!(pointer.click(&mut ask, "Something Isn\u{2019}t Working"));
        assert_eq!(ask.kind, Kind::Problem);
        let tick = "Include this computer\u{2019}s details and its recent log";
        assert!(pointer.click(&mut ask, tick));
        assert!(!ask.include, "a click on its words unticks it");
        assert!(pointer.click(&mut ask, "See What\u{2019}s Sent"));
        assert!(!ask.seeing, "greyed while unticked");
        assert!(pointer.click(&mut ask, tick));
        assert!(ask.include, "and ticks it again");
        assert!(pointer.click(&mut ask, "See What\u{2019}s Sent"));
        assert!(ask.seeing);
        assert!(pointer.click(&mut ask, "Back to the Form"));
        assert!(!ask.seeing);
        assert_eq!(ask.name, "Clicked through", "nothing typed was lost");
        assert!(pointer.click(&mut ask, "Send"));
        settle(&mut ask);
        assert_eq!(ask.phase, Phase::Sent);
        let sent = RECORDED.lock().unwrap().iter().map(|gzip| gunzip(gzip)).find(|json| {
            serde_json::from_slice::<serde_json::Value>(json).is_ok_and(|value| value["name"] == "Clicked through")
        });
        let value: serde_json::Value = serde_json::from_slice(&sent.expect("sent")).unwrap();
        assert_eq!(value["kind"], "problem");
        assert!(value.get("details").is_some() && value.get("log").is_some(), "{value}");
        assert!(pointer.click(&mut ask, "Done"));
        assert!(!ask.shown);
    });
}

/// The whole way, as a person's copy goes: the window opened, what the window knows handed over,
/// the gathering on its own thread from a log folder of its own and this computer's own facts,
/// the controls clicked, and Send to a reports Worker on this computer. Run by hand, with the
/// Worker started (`node test/smoke.mjs --keep` in the reports Worker's folder):
/// `SOFTPRESENTER_REQUEST_LIVE=http://127.0.0.1:8797 cargo test -p sp-app live_ -- --ignored --nocapture`
#[test]
#[ignore = "needs a reports Worker on this computer (wrangler dev)"]
fn live_the_window_gathers_is_clicked_through_and_sends_to_a_local_worker() {
    let address =
        std::env::var("SOFTPRESENTER_REQUEST_LIVE").expect("SOFTPRESENTER_REQUEST_LIVE=http://127.0.0.1:<port>");
    assert!(crate::reports::is_local_test_address(&address), "a server on this computer only: {address}");
    let dir = std::env::temp_dir().join(format!("sp-report-request-live-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let line =
        |seconds: &str, area: &str, words: &str| format!("2026-11-28 21:04:11.512 +{seconds}s [{area}] {words}\n");
    let log = [
        line("1.0", "start", "SoftPresenter 0.9.0 on macos aarch64"),
        line(
            "2.5",
            "output",
            "A Dissolve fade of 0.5 s drew 30 pictures (63 a second), from textures of the two slides",
        ),
        line("3.0", "slides", "slide 2 of Morning light we sing your name"),
        line(
            "4.0",
            "video",
            "Smith funeral .mp4 at 29.97 fps, in the 60 s it played: 1798 pictures expected, 1798 shown",
        ),
        line("5.0", "output", "The screens' thread was held 87.0 ms from 21:04:11.512."),
        line("6.0", "video", "stopped"),
    ]
    .concat();
    std::fs::write(dir.join("SoftPresenter.log"), log).unwrap();
    english(|| {
        let mut ask = ReportRequest {
            target: Some(Some(Target { url: format!("{address}/v1/request"), local: true })),
            log_folder: Some(Some(dir.clone())),
            ..ReportRequest::default()
        };
        ask.open(None);
        assert!(ask.wants_seen());
        ask.give_seen(Seen {
            facts: crate::reports::facts::Facts { language: "en", ..Default::default() },
            gpu: None,
            uptime_s: 42,
        });
        let mut text = None;
        for _ in 0..600 {
            text = ask.sent_text();
            if text.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let text = text.expect("gathered within 30 s");
        println!("--- See What's Sent ---\n{text}\n---");
        assert!(text.contains("+2.5s [output] A Dissolve fade") && text.contains("+6.0s [video] stopped"), "{text}");
        for never in ["Morning light", "Smith funeral", "21:04:11", "[start]"] {
            assert!(!text.contains(never), "{never}: {text}");
        }
        let pointer = Pointer::new();
        ask.name = "Live run".to_owned();
        ask.what = "The window, gathered and clicked through, sent to a local Worker".to_owned();
        assert!(pointer.click(&mut ask, "An Idea"));
        assert!(pointer.click(&mut ask, "Something Isn\u{2019}t Working"));
        assert!(pointer.click(&mut ask, "See What\u{2019}s Sent"));
        assert!(pointer.click(&mut ask, "Back to the Form"));
        let json = ask.sent_json();
        println!("--- JSON ---\n{}\n---", String::from_utf8_lossy(&json));
        assert!(pointer.click(&mut ask, "Send"));
        settle_for(&mut ask, Duration::from_secs(30));
        assert_eq!(ask.phase, Phase::Sent, "the Worker took it");
    });
    let _ = std::fs::remove_dir_all(&dir);
}

/// As `settle`, waiting at most `most` (a real server takes longer than the stand-ins).
fn settle_for(ask: &mut ReportRequest, most: Duration) {
    let began = std::time::Instant::now();
    while ask.waiting.is_some() && began.elapsed() < most {
        ask.poll();
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// What the stand-in companion was given, for the one test that reads it.
static COMPANION_SENT: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn companion_words() -> Option<String> {
    Some("Also sent: the test's own report.".to_owned())
}
fn companion_send(typed: &str) {
    COMPANION_SENT.lock().unwrap().push(typed.to_owned());
}
static TEST_COMPANION: Companion = Companion { words: companion_words, send: companion_send };

#[test]
fn a_companion_goes_with_a_problem_once_while_ticked_and_see_whats_sent_says_so_first() {
    english(|| {
        let sent_with =
            |name: &str| COMPANION_SENT.lock().unwrap().iter().filter(|typed| typed.starts_with(name)).count();
        let mut ask = ReportRequest { companion: Some(&TEST_COMPANION), ..ready(offline) };
        opened(&mut ask, None);
        let text = ask.sent_text().unwrap();
        assert!(text.starts_with("Also sent: the test's own report.\n\n"), "said first: {text}");
        // The line over it says the anonymous reports' cleaning is of what comes after it.
        ask.toggle_seeing();
        let words = drawn(&mut ask, Vec::new());
        assert!(has(&words, "The first part says what else goes;"), "{words:?}");
        assert!(!has(&words, "It is cleaned as the anonymous reports are"), "{words:?}");
        ask.toggle_seeing();
        ask.choose(Kind::Idea);
        assert!(!ask.sent_text().unwrap().contains("Also sent"), "only for something that isn't working");
        ask.choose(Kind::Problem);
        // Sent once, with the words typed, on the send's thread; not again with Try Again.
        ask.name = "Companion one".to_owned();
        ask.what = "It froze".to_owned();
        ask.how = "Just before".to_owned();
        ask.send(|| {});
        settle(&mut ask);
        assert_eq!(ask.phase, Phase::Failed(Why::Offline));
        assert!(COMPANION_SENT.lock().unwrap().contains(&"Companion one\n\nIt froze\n\nJust before".to_owned()));
        ask.send(|| {});
        settle(&mut ask);
        assert_eq!(sent_with("Companion one"), 1, "Try Again doesn't send it again");
        ask.post = taken;
        ask.send(|| {});
        settle(&mut ask);
        assert_eq!(ask.phase, Phase::Sent);
        assert_eq!(sent_with("Companion one"), 1);
        // New words, sent again; unticked or another kind, never.
        for (name, kind, include, goes) in [
            ("Companion two", Kind::Problem, true, 1),
            ("Companion three", Kind::Problem, false, 0),
            ("Companion four", Kind::Idea, true, 0),
            ("Companion five", Kind::Integration, true, 0),
        ] {
            ask.close();
            opened(&mut ask, Some(kind));
            ask.set_include(include);
            ask.name = name.to_owned();
            ask.what = "Words".to_owned();
            ask.send(|| {});
            settle(&mut ask);
            assert_eq!(ask.phase, Phase::Sent, "{name}");
            assert_eq!(sent_with(name), goes, "{name}");
        }
    });
    // A build that sets none: nothing more is said or sent.
    let mut ask = ready(taken);
    opened(&mut ask, None);
    assert!(ask.companion.is_none(), "no test sets the companion of the whole program");
    assert!(!english(|| ask.sent_text().unwrap()).contains("Also sent"));
}

#[test]
fn it_is_drawn_only_over_the_window_it_was_opened_over() {
    english(|| {
        let title = "Report a Problem or Ask for Something";
        let words_over = |ask: &mut ReportRequest, place: Place| {
            // The first frame only measures it.
            let ctx = egui::Context::default();
            ctx.run_ui(egui::RawInput::default(), |ui| window(ui.ctx(), ask, place)).drop_without_applying_deltas();
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| window(ui.ctx(), ask, place));
            output.textures_delta.clear();
            let mut words = Vec::new();
            output.shapes.iter().for_each(|clipped| collect(&clipped.shape, &mut words));
            has(&words, title)
        };
        let mut ask = ready(taken);
        ask.open_in(Place::Home, Some(Kind::Problem));
        assert_eq!(ask.kind, Kind::Problem);
        assert!(words_over(&mut ask, Place::Home));
        assert!(!words_over(&mut ask, Place::Settings), "not over Settings too");
        // Asked for from Settings while it is up: it comes over Settings (the window it was over
        // may have been closed), with what is typed.
        ask.name = "Kept".to_owned();
        ask.open(Some(Kind::Integration));
        assert!(words_over(&mut ask, Place::Settings) && !words_over(&mut ask, Place::Home));
        assert_eq!(ask.name, "Kept");
        // And back over the operator's window, as the notices list's key asks.
        ask.open_in(Place::Home, Some(Kind::Problem));
        assert!(words_over(&mut ask, Place::Home) && !words_over(&mut ask, Place::Settings));
        // While a request is on its way it stays where it was sent from.
        let (_tx, rx) = mpsc::channel();
        ask.phase = Phase::Sending;
        ask.waiting = Some(rx);
        ask.open(None);
        assert!(words_over(&mut ask, Place::Home) && !words_over(&mut ask, Place::Settings));
    });
}

#[test]
fn the_live_send_demo_sends_once_the_gathering_is_in_and_only_then() {
    english(|| {
        let mut ask = ReportRequest::default();
        ask.demo("live-send");
        assert!(ask.shown && ask.wants_seen() && !ask.seeing);
        ask.target = Some(Some(Target { url: "http://127.0.0.1:9/v1/request".to_owned(), local: true }));
        ask.post = recording;
        drawn(&mut ask, Vec::new());
        assert_eq!(ask.phase, Phase::Form, "nothing goes before the gathering is in");
        ask.seen_wanted = false;
        ask.gathering = Some(gathered());
        drawn(&mut ask, Vec::new());
        settle(&mut ask);
        assert_eq!(ask.phase, Phase::Sent);
        let sent = RECORDED.lock().unwrap().iter().map(|gzip| gunzip(gzip)).find(|json| {
            serde_json::from_slice::<serde_json::Value>(json).is_ok_and(|value| value["name"] == "A live run")
        });
        let value: serde_json::Value = serde_json::from_slice(&sent.expect("sent")).unwrap();
        assert_eq!(value["kind"], "problem");
        assert!(value.get("details").is_some(), "{value}");
    });
}

/// A stand-in companion that says nothing goes now, as one whose reports are switched off.
static QUIET_COMPANION_SENT: Mutex<Vec<String>> = Mutex::new(Vec::new());
fn quiet_words() -> Option<String> {
    None
}
fn quiet_send(typed: &str) {
    QUIET_COMPANION_SENT.lock().unwrap().push(typed.to_owned());
}
static QUIET_COMPANION: Companion = Companion { words: quiet_words, send: quiet_send };

#[test]
fn a_companion_that_says_nothing_goes_now_is_neither_said_nor_sent() {
    english(|| {
        let mut ask = ReportRequest { companion: Some(&QUIET_COMPANION), ..ready(taken) };
        opened(&mut ask, None);
        let text = ask.sent_text().unwrap();
        assert!(text.starts_with("SoftPresenter "), "nothing said first: {text}");
        ask.toggle_seeing();
        assert!(has(&drawn(&mut ask, Vec::new()), "It is cleaned as the anonymous reports are"));
        ask.toggle_seeing();
        ask.name = "Quiet companion".to_owned();
        ask.what = "It froze".to_owned();
        ask.send(|| {});
        settle(&mut ask);
        assert_eq!(ask.phase, Phase::Sent);
        assert!(QUIET_COMPANION_SENT.lock().unwrap().is_empty(), "nothing more was sent");
    });
}

#[test]
fn after_a_failed_send_other_words_or_another_kind_send_the_companion_again() {
    english(|| {
        let sent_with =
            |name: &str| COMPANION_SENT.lock().unwrap().iter().filter(|typed| typed.starts_with(name)).count();
        let mut ask = ReportRequest { companion: Some(&TEST_COMPANION), ..ready(offline) };
        opened(&mut ask, None);
        ask.name = "Changed words".to_owned();
        ask.what = "First".to_owned();
        ask.send(|| {});
        settle(&mut ask);
        assert_eq!((ask.phase, sent_with("Changed words\n\nFirst")), (Phase::Failed(Why::Offline), 1));
        // Try Again with the same words: not again.
        ask.send(|| {});
        settle(&mut ask);
        assert_eq!(sent_with("Changed words\n\nFirst"), 1);
        // Other words: again, with them.
        ask.what = "Second".to_owned();
        ask.send(|| {});
        settle(&mut ask);
        assert_eq!(sent_with("Changed words\n\nSecond"), 1);
        // Another kind and back: the companion goes with a problem only, so an idea sends none,
        // and the problem again, after the idea, sends it again.
        ask.choose(Kind::Idea);
        ask.send(|| {});
        settle(&mut ask);
        assert_eq!(sent_with("Changed words\n\nSecond"), 1, "none with an idea");
        ask.choose(Kind::Problem);
        ask.send(|| {});
        settle(&mut ask);
        assert_eq!(sent_with("Changed words\n\nSecond"), 1, "the same kind and words as the last it went with");
        ask.what = "Third".to_owned();
        ask.send(|| {});
        settle(&mut ask);
        assert_eq!(sent_with("Changed words\n\nThird"), 1);
    });
}
