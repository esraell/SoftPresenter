//! The sources against servers on 127.0.0.1 made here (no internet): fetch with ETag, redirects,
//! addresses outside that lead to this computer, sizes, backoff on a clock that never sleeps, SSE opened again with `Last-Event-ID`, a
//! WebSocket opened again and subscribed, `wss` refusing a certificate nobody vouches for, files,
//! and the engine and its commands.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde_json::{Value, json};

use super::config::{Header, Kind, Rule, SourceConfig};
use super::net;
use super::run::{Clock, Ctx, Gate, Limits};
use super::{Phase, SourceState, Trouble, ValueSink};
use crate::pictures::remote::LocalCheck;

const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Debug)]
enum Seen {
    Values(Vec<(String, Value)>),
    State(String, SourceState),
    /// What it set at these paths still holds.
    Good(Vec<String>),
}

/// A sink that hands on everything it is given.
struct Recorder {
    to: Mutex<Sender<Seen>>,
}

impl ValueSink for Recorder {
    fn set_many(&self, _source: &str, batch: Vec<(String, Value)>) {
        let _ = self.to.lock().expect("the recorder").send(Seen::Values(batch));
    }
    fn source_state(&self, source: &str, state: SourceState) {
        let _ = self.to.lock().expect("the recorder").send(Seen::State(source.to_owned(), state));
    }
    fn still_good(&self, _source: &str, paths: &super::Paths, _at: SystemTime) {
        let _ = self.to.lock().expect("the recorder").send(Seen::Good(paths.to_vec()));
    }
}

fn recorder() -> (Arc<Recorder>, Receiver<Seen>) {
    let (to, from) = mpsc::channel();
    (Arc::new(Recorder { to: Mutex::new(to) }), from)
}

/// Everything seen so far (for a source run on the test's own thread, once it has returned).
fn all(seen: &Receiver<Seen>) -> (Vec<Vec<(String, Value)>>, Vec<SourceState>) {
    let (mut values, mut states) = (Vec::new(), Vec::new());
    for seen in seen.try_iter() {
        match seen {
            Seen::Values(batch) => values.push(batch),
            Seen::State(_, state) => states.push(state),
            Seen::Good(_) => {}
        }
    }
    (values, states)
}

/// The paths each word that values still hold named, in order (as [`all`]).
fn held(seen: &Receiver<Seen>) -> Vec<Vec<String>> {
    seen.try_iter().filter_map(|seen| if let Seen::Good(paths) = seen { Some(paths) } else { None }).collect()
}

/// The next values, waiting for them.
fn next_values(seen: &Receiver<Seen>) -> Vec<(String, Value)> {
    let until = Instant::now() + PATIENCE;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        match seen.recv_timeout(left).expect("values in time") {
            Seen::Values(batch) => return batch,
            Seen::State(..) | Seen::Good(_) => {}
        }
    }
}

/// The next state of `source` that `wanted` says yes to, waiting for it.
fn next_state(seen: &Receiver<Seen>, source: &str, wanted: impl Fn(&SourceState) -> bool) -> SourceState {
    let until = Instant::now() + PATIENCE;
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if let Seen::State(name, state) = seen.recv_timeout(left).expect("a state in time")
            && name == source
            && wanted(&state)
        {
            return state;
        }
    }
}

/// A clock that never sleeps: it notes each wait, and stops the source at the `stop_after`th.
struct TestClock {
    waits: Mutex<Vec<Duration>>,
    stop_after: usize,
}

impl TestClock {
    fn stopping_after(stop_after: usize) -> Arc<TestClock> {
        Arc::new(TestClock { waits: Mutex::new(Vec::new()), stop_after })
    }

    fn waits(&self) -> Vec<Duration> {
        self.waits.lock().expect("the waits").clone()
    }
}

impl Clock for TestClock {
    /// With the waits it didn't sleep.
    fn now(&self) -> Instant {
        Instant::now() + self.waits().iter().sum::<Duration>()
    }
    fn wall(&self) -> SystemTime {
        SystemTime::now()
    }
    fn wait(&self, time: Duration, gate: &Gate) -> bool {
        let mut waits = self.waits.lock().expect("the waits");
        waits.push(time);
        if waits.len() >= self.stop_after {
            gate.stop();
        }
        gate.running()
    }
}

/// Runs `config` on this thread until `clock` stops it.
fn run_here(config: SourceConfig, clock: Arc<TestClock>, limits: Limits) -> Receiver<Seen> {
    let (sink, seen) = recorder();
    let ctx = Ctx::new(config, sink, Arc::new(Gate::default()), clock, limits);
    match ctx.config.kind {
        Kind::Fetch => super::fetch::run(ctx),
        Kind::Sse => super::sse::run(ctx),
        Kind::Websocket => super::ws::run(ctx),
        Kind::File => super::file::run(ctx),
    }
    seen
}

/// An HTTP server on 127.0.0.1 that answers each connection in turn with the next of
/// `answers`, then closes it; each request's head comes out of the receiver, lower case.
fn serve(answers: Vec<Vec<u8>>) -> (u16, Receiver<String>) {
    serve_slowly(answers, Duration::ZERO)
}

/// [`serve`], waiting `delay` after each request before answering it.
fn serve_slowly(answers: Vec<Vec<u8>>, delay: Duration) -> (u16, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("its address").port();
    let (heads, from) = mpsc::channel();
    std::thread::spawn(move || {
        for answer in answers {
            let Ok((mut stream, _)) = listener.accept() else { return };
            let _ = stream.set_read_timeout(Some(PATIENCE));
            let mut head = Vec::new();
            let mut byte = [0_u8];
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|read| read == 1) {
                head.push(byte[0]);
            }
            let _ = heads.send(String::from_utf8_lossy(&head).to_lowercase());
            std::thread::sleep(delay);
            let _ = stream.write_all(&answer);
            let _ = stream.flush();
        }
    });
    (port, from)
}

fn http(status: &str, headers: &[(&str, &str)], body: &[u8]) -> Vec<u8> {
    let mut answer = format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n", body.len());
    for (name, value) in headers {
        answer.push_str(&format!("{name}: {value}\r\n"));
    }
    answer.push_str("\r\n");
    let mut answer = answer.into_bytes();
    answer.extend_from_slice(body);
    answer
}

/// An answer whose body runs until the connection closes.
fn until_closed(head: &str, body: &[u8]) -> Vec<u8> {
    let mut answer = format!("HTTP/1.1 200 OK\r\n{head}Connection: close\r\n\r\n").into_bytes();
    answer.extend_from_slice(body);
    answer
}

fn rule(from: &str, to: &str) -> Rule {
    Rule { from: from.to_owned(), to: to.to_owned(), event: None }
}

fn temp_folder(name: &str) -> std::path::PathBuf {
    let folder = crate::test_folder::folder().join(format!("sp-sources-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder");
    folder
}

#[test]
fn a_fetch_sends_back_its_etag_and_an_unchanged_document_sets_nothing() {
    let (port, heads) = serve(vec![
        http(
            "200 OK",
            &[("ETag", "\"v1\""), ("Content-Type", "application/json")],
            br#"{"data":{"total":1520,"goal":5000}}"#,
        ),
        http("304 Not Modified", &[("ETag", "\"v1\"")], b""),
    ]);
    let mut config = SourceConfig::new("fund", Kind::Fetch, &format!("http://127.0.0.1:{port}/total"));
    config.headers.push(Header::parse("Authorization: Bearer test-token", false).expect("a header"));
    config.map = vec![rule("data.total", "fundraiser.raised"), rule("/data/goal", "fundraiser.goal")];
    let clock = TestClock::stopping_after(2);
    let seen = run_here(config, clock.clone(), Limits::USUAL);
    let first = heads.recv_timeout(PATIENCE).expect("a first request");
    let second = heads.recv_timeout(PATIENCE).expect("a second request");
    assert!(first.contains("authorization: bearer test-token") && !first.contains("if-none-match"), "{first}");
    assert!(second.contains("if-none-match: \"v1\""), "{second}");
    let (values, states) = all(&seen);
    assert_eq!(
        values,
        [vec![("fundraiser.raised".to_owned(), json!(1520)), ("fundraiser.goal".to_owned(), json!(5000))]]
    );
    assert_eq!(states.last().map(|state| state.phase), Some(Phase::Live));
    assert_eq!(clock.waits(), [Duration::from_secs(5); 2], "the interval between fetches");
}

/// A source that answers, with nothing new to say, keeps its values from going stale: the same
/// document again and "not modified" both say so. One that fails doesn't.
#[test]
fn the_same_answer_again_says_that_the_values_still_hold() {
    let total = || http("200 OK", &[("ETag", "\"v1\"")], br#"{"total": 1520}"#);
    let run = |answers: Vec<Vec<u8>>| {
        let (port, _heads) = serve(answers.clone());
        let mut config = SourceConfig::new("fund", Kind::Fetch, &format!("http://127.0.0.1:{port}/"));
        config.map = vec![rule("total", "fund.raised")];
        held(&run_here(config, TestClock::stopping_after(answers.len()), Limits::USUAL))
    };
    let raised = || vec!["fund.raised".to_owned()];
    assert_eq!(run(vec![total(), total(), total()]), [raised(), raised(), raised()]);
    assert_eq!(run(vec![total(), http("304 Not Modified", &[], b"")]), [raised(), raised()]);
    let failing = http("500 Internal Server Error", &[], b"oops");
    assert_eq!(run(vec![total(), failing.clone(), failing]), [raised()], "nothing is said for a failure");
    // The part it no longer has is no longer said to hold.
    let renamed = http("200 OK", &[], br#"{"sum": 1520}"#);
    assert_eq!(run(vec![total(), renamed]), [raised()]);
}

/// A field its document no longer has is said, while the rest goes on: its value stays as it
/// was, and "not modified" doesn't take the trouble back. A document that has it again does.
#[test]
fn a_field_no_longer_sent_is_said_and_the_rest_goes_on() {
    let both = |raised: u32| {
        http("200 OK", &[("ETag", "\"v1\"")], format!(r#"{{"raised": {raised}, "goal": 5000}}"#).as_bytes())
    };
    let renamed = http("200 OK", &[("ETag", "\"v2\"")], br#"{"total": 30, "goal": 6000}"#);
    let answers = vec![both(10), renamed, http("304 Not Modified", &[], b""), both(40)];
    let (port, _heads) = serve(answers);
    let mut config = SourceConfig::new("fund", Kind::Fetch, &format!("http://127.0.0.1:{port}/"));
    config.map = vec![rule("raised", "fund.raised"), rule("goal", "fund.goal")];
    let (values, states) = all(&run_here(config, TestClock::stopping_after(4), Limits::USUAL));
    let raised = |n: u32| ("fund.raised".to_owned(), json!(n));
    let goal = |n: u32| ("fund.goal".to_owned(), json!(n));
    assert_eq!(values, [vec![raised(10), goal(5000)], vec![goal(6000)], vec![raised(40), goal(5000)]]);
    let said: Vec<_> = states.iter().map(|state| (state.phase, state.error)).collect();
    assert_eq!(
        said,
        [(Phase::Connecting, None), (Phase::Live, None), (Phase::Live, Some(Trouble::Missing(1))), (Phase::Live, None)]
    );
    assert_eq!(Trouble::Missing(1).code(), "fields_missing");
}

/// A file nobody writes to still holds.
#[test]
fn an_unchanged_file_says_that_its_values_still_hold() {
    let folder = temp_folder("file-holds");
    let path = folder.join("score.json");
    std::fs::write(&path, br#"{"home": 1}"#).expect("written");
    let mut config = SourceConfig::new("score", Kind::File, path.to_str().expect("a path"));
    config.map = vec![rule("home", "score.home")];
    let limits = Limits { poll: Duration::from_secs(1), ..Limits::USUAL };
    let said = held(&run_here(config, TestClock::stopping_after(3), limits));
    assert_eq!(said, vec![vec!["score.home".to_owned()]; 3]);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_source_that_cant_be_reached_backs_off_from_one_second_to_a_minute() {
    let port = TcpListener::bind("127.0.0.1:0").and_then(|listener| listener.local_addr()).expect("a port").port();
    let config = SourceConfig::new("gone", Kind::Fetch, &format!("http://127.0.0.1:{port}/"));
    let clock = TestClock::stopping_after(8);
    let seen = run_here(config, clock.clone(), Limits::USUAL);
    let seconds: Vec<u64> = clock.waits().iter().map(Duration::as_secs).collect();
    assert_eq!(seconds, [1, 2, 4, 8, 16, 32, 60, 60]);
    let (values, states) = all(&seen);
    assert!(values.is_empty());
    let last = states.last().expect("a state");
    assert_eq!(
        (last.phase, last.error),
        (Phase::Backoff { retry_in: Duration::from_secs(60) }, Some(Trouble::Unreached))
    );
    assert!(last.failures >= 1);
}

#[test]
fn a_source_that_fails_keeps_its_last_good_values_and_says_why() {
    let (port, _heads) = serve(vec![http("200 OK", &[], b"1520"), http("500 Internal Server Error", &[], b"oops")]);
    let mut config = SourceConfig::new("total", Kind::Fetch, &format!("http://127.0.0.1:{port}/"));
    config.format = super::Format::Text;
    let clock = TestClock::stopping_after(2);
    let seen = run_here(config, clock.clone(), Limits::USUAL);
    let (values, states) = all(&seen);
    assert_eq!(values, [vec![("total".to_owned(), json!(1520))]], "set once, and never taken away");
    let last = states.last().expect("a state");
    assert_eq!(last.error, Some(Trouble::Status(500)));
    assert_eq!(clock.waits(), [Duration::from_secs(5), Duration::from_secs(1)]);
}

#[test]
fn a_document_over_one_megabyte_is_refused_with_or_without_its_length() {
    let most = Limits::USUAL.document;
    let exact = vec![b'a'; most];
    let over = vec![b'a'; most + 1];
    let (port, _heads) = serve(vec![http("200 OK", &[], &exact), http("200 OK", &[], &over), until_closed("", &over)]);
    let mut config = SourceConfig::new("big", Kind::Fetch, &format!("http://127.0.0.1:{port}/"));
    config.format = super::Format::Text;
    let tried = super::fetch::once(&config, Limits::USUAL).expect("exactly the limit is read");
    assert_eq!(tried.batch[0].1.as_str().map(str::len), Some(most));
    assert_eq!(super::fetch::once(&config, Limits::USUAL).err(), Some(Trouble::TooLarge), "by its length");
    assert_eq!(super::fetch::once(&config, Limits::USUAL).err(), Some(Trouble::TooLarge), "as it is read");
}

#[test]
fn a_redirect_elsewhere_never_carries_the_sources_own_headers() {
    let (other, other_heads) = serve(vec![http("200 OK", &[], br#"{"total": 7}"#)]);
    let location = format!("http://127.0.0.1:{other}/moved");
    let (port, heads) = serve(vec![http("302 Found", &[("Location", &location)], b"")]);
    let mut config = SourceConfig::new("sheet", Kind::Fetch, &format!("http://127.0.0.1:{port}/start"));
    config.headers.push(Header::parse("X-Room-Key: room-SECRET", false).expect("a header"));
    let tried = super::fetch::once(&config, Limits::USUAL).expect("followed");
    assert_eq!(tried.batch, [("sheet".to_owned(), json!({"total": 7}))]);
    assert!(heads.recv_timeout(PATIENCE).expect("the first").contains("room-secret"));
    let moved = other_heads.recv_timeout(PATIENCE).expect("the second");
    assert!(moved.starts_with("get /moved") && !moved.contains("room-secret"), "{moved}");
}

/// A source given an address outside is refused before it connects when that name resolves to
/// this computer: a fetch, an SSE stream and a WebSocket alike. Here no host counts as local by
/// how it is written, so `127.0.0.1` stands for a public name whose DNS points at this computer.
#[test]
fn an_address_outside_never_reaches_this_computer_whatever_its_name_resolves_to() {
    let limits = Limits { local: LocalCheck { host: |_| false, address: net::LOCAL.address }, ..Limits::USUAL };
    let (port, heads) = serve(vec![http("200 OK", &[], br#"{"total": 7}"#); 2]);
    let (ws_port, subscribed) = ws_serve(vec!["{}".to_owned()]);
    let address = |kind: Kind, scheme: &str, port: u16| {
        let mut config = SourceConfig::new("near", kind, &format!("{scheme}://127.0.0.1:{port}/"));
        config.subscribe = Some("hello".to_owned());
        config
    };
    assert_eq!(super::fetch::once(&address(Kind::Fetch, "http", port), limits).err(), Some(Trouble::Local));
    assert_eq!(super::sse::once(&address(Kind::Sse, "http", port), limits).err(), Some(Trouble::Local));
    assert_eq!(super::ws::once(&address(Kind::Websocket, "ws", ws_port), limits).err(), Some(Trouble::Local));
    let quiet = Duration::from_millis(300);
    assert!(heads.recv_timeout(quiet).is_err() && subscribed.recv_timeout(quiet).is_err(), "connected");
    // Written as this computer, the same addresses are reached.
    let tried = super::fetch::once(&address(Kind::Fetch, "http", port), Limits::USUAL).expect("reached");
    assert_eq!(tried.batch, [("near".to_owned(), json!({"total": 7}))]);
}

/// Each redirect of a source outside is checked by what its host resolves to, as the first
/// request is: one that leads to this computer is refused before it connects. Here only IPv6
/// addresses count as local and no host does by how it is written, so the servers on
/// `127.0.0.1` stand for websites outside and `[::1]` for this computer.
#[test]
fn a_redirect_from_outside_never_reaches_this_computer_by_what_its_name_resolves_to() {
    let limits =
        Limits { local: LocalCheck { host: |_| false, address: |address| address.is_ipv6() }, ..Limits::USUAL };
    let (other, other_heads) = serve(vec![http("200 OK", &[], br#"{"total": 7}"#)]);
    let elsewhere = format!("http://127.0.0.1:{other}/moved");
    let near = "http://[::1]:9/moved".to_owned();
    let (port, heads) = serve(vec![
        http("302 Found", &[("Location", &elsewhere)], b""),
        http("302 Found", &[("Location", &near)], b""),
        http("302 Found", &[("Location", &near)], b""),
    ]);
    let source = |kind: Kind| SourceConfig::new("far", kind, &format!("http://127.0.0.1:{port}/start"));
    let tried = super::fetch::once(&source(Kind::Fetch), limits).expect("followed outside");
    assert_eq!(tried.batch, [("far".to_owned(), json!({"total": 7}))]);
    assert!(other_heads.recv_timeout(PATIENCE).expect("the second").starts_with("get /moved"));
    assert_eq!(super::fetch::once(&source(Kind::Fetch), limits).err(), Some(Trouble::Redirect));
    assert_eq!(super::sse::once(&source(Kind::Sse), limits).err(), Some(Trouble::Redirect));
    assert!((0..3).all(|_| heads.recv_timeout(PATIENCE).is_ok()), "each asked the source outside");
}

#[test]
fn a_fetch_and_its_redirects_together_end_by_one_timeout() {
    // Each answer takes 0.6 s, well inside a 1.5 s timeout, but four of them don't fit in it.
    let moved = http("302 Found", &[("Location", "/next")], b"");
    let answers = vec![moved.clone(), moved.clone(), moved, http("200 OK", &[], b"7")];
    let (port, _heads) = serve_slowly(answers, Duration::from_millis(600));
    let config = SourceConfig::new("slow", Kind::Fetch, &format!("http://127.0.0.1:{port}/start"));
    let limits = Limits { timeout: Duration::from_millis(1500), ..Limits::USUAL };
    let started = Instant::now();
    assert_eq!(super::fetch::once(&config, limits).err(), Some(Trouble::TimedOut));
    assert!(started.elapsed() < Duration::from_millis(2300), "{:?}", started.elapsed());
}

#[test]
fn an_sse_stream_is_opened_again_with_the_last_event_id() {
    let head = "Content-Type: text/event-stream\r\n";
    let (port, heads) = serve(vec![
        until_closed(head, b": hello\n\nid: 7\ndata: {\"raised\": 5}\n\n"),
        until_closed(head, b"id: 8\nevent: total\ndata: {\"raised\": 6}\n\n"),
    ]);
    let config = SourceConfig::new("fund", Kind::Sse, &format!("http://127.0.0.1:{port}/stream"));
    let clock = TestClock::stopping_after(2);
    let seen = run_here(config, clock.clone(), Limits::USUAL);
    let first = heads.recv_timeout(PATIENCE).expect("a first connection");
    let second = heads.recv_timeout(PATIENCE).expect("a second connection");
    assert!(first.contains("accept: text/event-stream") && !first.contains("last-event-id"), "{first}");
    assert!(second.contains("last-event-id: 7"), "{second}");
    let (values, states) = all(&seen);
    assert_eq!(
        values,
        [vec![("fund".to_owned(), json!({"raised": 5}))], vec![("fund.total".to_owned(), json!({"raised": 6}))]],
        "the event's name places a whole document"
    );
    assert!(states.iter().any(|state| state.error == Some(Trouble::Closed)));
    assert_eq!(clock.waits(), [Duration::from_secs(1); 2], "a stream that brought events starts its backoff afresh");
}

/// A clock that moves only when it is asked or waited on: a quarter of a second each time it is
/// asked, so a quiet stream's look takes half a second of it at most.
struct SteppedClock {
    start: (Instant, SystemTime),
    steps: AtomicU32,
}

impl SteppedClock {
    const STEP: Duration = Duration::from_millis(250);

    fn new() -> Arc<SteppedClock> {
        Arc::new(SteppedClock { start: (Instant::now(), SystemTime::now()), steps: AtomicU32::new(0) })
    }

    fn passed(&self) -> Duration {
        SteppedClock::STEP * self.steps.load(Ordering::SeqCst)
    }
}

impl Clock for SteppedClock {
    fn now(&self) -> Instant {
        self.steps.fetch_add(1, Ordering::SeqCst);
        self.start.0 + self.passed()
    }
    fn wall(&self) -> SystemTime {
        self.start.1 + self.passed()
    }
    fn wait(&self, time: Duration, gate: &Gate) -> bool {
        self.steps.fetch_add(u32::try_from(time.as_millis() / 250).unwrap_or(u32::MAX), Ordering::SeqCst);
        gate.running()
    }
}

/// Notes when values were set, or said to hold still, and each trouble.
struct Fresh {
    to: Mutex<Sender<Result<SystemTime, Trouble>>>,
    clock: Arc<SteppedClock>,
}

impl Fresh {
    fn say(&self, said: Result<SystemTime, Trouble>) {
        let _ = self.to.lock().expect("the notes").send(said);
    }
}

impl ValueSink for Fresh {
    fn set_many(&self, _source: &str, _batch: Vec<(String, Value)>) {
        self.say(Ok(self.clock.wall()));
    }
    fn source_state(&self, _source: &str, state: SourceState) {
        if let Some(trouble) = state.error {
            self.say(Err(trouble));
        }
    }
    fn still_good(&self, _source: &str, _paths: &super::Paths, at: SystemTime) {
        self.say(Ok(at));
    }
}

/// Runs a stream whose server sends `{"raised": 1520}`, on a [`SteppedClock`].
fn run_stepped(mut config: SourceConfig) -> (Arc<Gate>, Receiver<Result<SystemTime, Trouble>>) {
    config.map = vec![rule("raised", "fund.raised")];
    let clock = SteppedClock::new();
    let (to, said) = mpsc::channel();
    let sink = Arc::new(Fresh { to: Mutex::new(to), clock: clock.clone() });
    // A ping has a second of the test's own time to be answered in: 25 of the clock's.
    let limits = Limits { poll: Duration::from_millis(20), ..Limits::USUAL };
    (super::run::spawn(config, sink, clock, limits).expect("started"), said)
}

/// One value, and then nothing new for forty of the clock's seconds: it is never five seconds
/// old, so one hidden once that old never leaves the screens.
fn never_stale_in_forty_seconds(config: SourceConfig) {
    let (gate, said) = run_stepped(config);
    let next = || said.recv_timeout(PATIENCE).expect("set, or said to hold, in time").expect("no trouble");
    let set = next();
    let mut last = set;
    while last.duration_since(set).unwrap_or_default() < Duration::from_secs(40) {
        let at = next();
        let age = at.duration_since(last).unwrap_or_default();
        assert!(age < Duration::from_secs(5), "{age:?} old, {:?} after it was set", at.duration_since(set));
        last = at;
    }
    gate.stop();
}

/// One value on the first connection, and every other one closed as soon as it opens: nothing
/// says any more that the value holds.
fn not_renewed_by_opening(config: SourceConfig) {
    let (gate, said) = run_stepped(config);
    let next = || said.recv_timeout(PATIENCE).expect("something said in time");
    assert!(next().is_ok(), "the value set");
    while next().is_ok() {}
    // Each try says its trouble twice at most: waiting, and connecting again.
    for _ in 0..12 {
        let said = next();
        assert!(said.is_err(), "said to hold, and nothing was heard");
    }
    gate.stop();
}

/// A WebSocket server that hands each connection, its handshake done, to `serve` with its number
/// (from 0).
fn websocket(serve: impl Fn(usize, &mut tungstenite::WebSocket<std::net::TcpStream>) + Send + 'static) -> SourceConfig {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("its address").port();
    std::thread::spawn(move || {
        for (n, stream) in listener.incoming().flatten().enumerate() {
            let _ = stream.set_read_timeout(Some(PATIENCE));
            if let Ok(mut socket) = tungstenite::accept(stream) {
                serve(n, &mut socket);
            }
        }
    });
    SourceConfig::new("fund", Kind::Websocket, &format!("ws://127.0.0.1:{port}/"))
}

/// The same for an SSE stream, its request read.
fn event_stream(serve: impl Fn(usize, &mut std::net::TcpStream) + Send + 'static) -> SourceConfig {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("its address").port();
    std::thread::spawn(move || {
        for (n, mut stream) in listener.incoming().flatten().enumerate() {
            let _ = stream.set_read_timeout(Some(PATIENCE));
            let mut head = Vec::new();
            let mut byte = [0_u8];
            while !head.ends_with(b"\r\n\r\n") && stream.read(&mut byte).is_ok_and(|read| read == 1) {
                head.push(byte[0]);
            }
            serve(n, &mut stream);
        }
    });
    SourceConfig::new("fund", Kind::Sse, &format!("http://127.0.0.1:{port}/stream"))
}

const STREAM: &str = "Content-Type: text/event-stream\r\n";
const RAISED: &str = r#"{"raised": 1520}"#;

#[test]
fn a_websockets_value_never_goes_stale_while_it_only_answers_pings() {
    never_stale_in_forty_seconds(websocket(|_, socket| {
        let _ = socket.send(tungstenite::Message::text(RAISED));
        // Each read answers the ping that came.
        while socket.read().is_ok() {}
    }));
}

#[test]
fn an_sse_streams_value_never_goes_stale_while_nothing_new_comes() {
    never_stale_in_forty_seconds(event_stream(|_, stream| {
        let _ = stream.write_all(&until_closed(STREAM, format!("data: {RAISED}\n\n").as_bytes()));
        // Held open, saying nothing, until the source lets go of it.
        let mut byte = [0_u8];
        while stream.read(&mut byte).is_ok_and(|read| read == 1) {}
    }));
}

#[test]
fn a_websocket_that_opens_and_closes_doesnt_keep_its_value_fresh() {
    not_renewed_by_opening(websocket(|n, socket| {
        if n == 0 {
            let _ = socket.send(tungstenite::Message::text(RAISED));
        }
    }));
}

#[test]
fn an_sse_stream_that_opens_and_closes_doesnt_keep_its_value_fresh() {
    not_renewed_by_opening(event_stream(|n, stream| {
        let body = if n == 0 { format!("data: {RAISED}\n\n") } else { String::new() };
        let _ = stream.write_all(&until_closed(STREAM, body.as_bytes()));
    }));
}

#[test]
fn an_sse_event_over_256_kilobytes_is_refused() {
    let mut body = b"data: ".to_vec();
    body.extend(std::iter::repeat_n(b'x', Limits::USUAL.message + 10));
    body.extend_from_slice(b"\n\n");
    let (port, _heads) = serve(vec![until_closed("Content-Type: text/event-stream\r\n", &body)]);
    let config = SourceConfig::new("big", Kind::Sse, &format!("http://127.0.0.1:{port}/"));
    assert_eq!(super::sse::once(&config, Limits::USUAL).err(), Some(Trouble::TooLarge));
}

/// A WebSocket server on 127.0.0.1 taking one connection for each of `messages`: it hands on
/// the first message it is sent (the subscription), sends its message, and closes.
fn ws_serve(messages: Vec<String>) -> (u16, Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("its address").port();
    let (subscribed, from) = mpsc::channel();
    std::thread::spawn(move || {
        for message in messages {
            let Ok((stream, _)) = listener.accept() else { return };
            let _ = stream.set_read_timeout(Some(PATIENCE));
            let Ok(mut socket) = tungstenite::accept(stream) else { return };
            if let Ok(tungstenite::Message::Text(text)) = socket.read() {
                let _ = subscribed.send(text.as_str().to_owned());
            }
            let _ = socket.send(tungstenite::Message::text(message));
            let _ = socket.close(None);
            while socket.read().is_ok() {}
        }
    });
    (port, from)
}

#[test]
fn a_websocket_is_opened_again_and_subscribes_each_time() {
    let (port, subscribed) = ws_serve(vec![r#"{"need": "Healing"}"#.to_owned(), r#"{"need": "Rest"}"#.to_owned()]);
    let mut config = SourceConfig::new("prayer", Kind::Websocket, &format!("ws://127.0.0.1:{port}/live"));
    config.subscribe = Some(r#"{"subscribe": "needs"}"#.to_owned());
    config.map = vec![rule("need", "prayer.current")];
    let clock = TestClock::stopping_after(2);
    let seen = run_here(config, clock.clone(), Limits::USUAL);
    for _ in 0..2 {
        assert_eq!(subscribed.recv_timeout(PATIENCE).expect("subscribed"), r#"{"subscribe": "needs"}"#);
    }
    let (values, _) = all(&seen);
    assert_eq!(
        values,
        [vec![("prayer.current".to_owned(), json!("Healing"))], vec![("prayer.current".to_owned(), json!("Rest"))]]
    );
    assert_eq!(clock.waits(), [Duration::from_secs(1); 2]);
}

#[test]
fn a_websocket_message_over_256_kilobytes_is_refused() {
    let (port, _subscribed) = ws_serve(vec!["x".repeat(Limits::USUAL.message + 1)]);
    let mut config = SourceConfig::new("big", Kind::Websocket, &format!("ws://127.0.0.1:{port}/"));
    config.format = super::Format::Text;
    config.subscribe = Some("hi".to_owned());
    assert_eq!(super::ws::once(&config, Limits::USUAL).err(), Some(Trouble::TooLarge));
}

#[test]
fn wss_refuses_a_certificate_nobody_vouches_for() {
    use tokio_rustls::rustls;
    let folder = temp_folder("wss");
    let names = crate::remote::cert::Names { names: vec!["localhost".to_owned()], until: 0 };
    let cert = crate::remote::cert::make(&folder, &names, true).expect("a certificate");
    let _ = std::fs::remove_dir_all(&folder);
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
        .with_safe_default_protocol_versions()
        .expect("protocols")
        .with_no_client_auth()
        .with_single_cert(cert.chain.clone(), cert.key.clone_key())
        .expect("the pair");
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("its address").port();
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().expect("a caller");
        let _ = stream.set_read_timeout(Some(PATIENCE));
        let mut connection = rustls::ServerConnection::new(Arc::new(config)).expect("a connection");
        while connection.is_handshaking() {
            if connection.complete_io(&mut stream).is_err() {
                break;
            }
        }
    });
    let source = SourceConfig::new("secure", Kind::Websocket, &format!("wss://localhost:{port}/"));
    assert_eq!(super::ws::once(&source, Limits::USUAL).err(), Some(Trouble::Tls));
    let _ = server.join();
}

#[test]
fn a_file_is_read_again_when_it_changes() {
    let folder = temp_folder("file");
    let path = folder.join("score.json");
    std::fs::write(&path, br#"{"home": 1}"#).expect("written");
    let mut config = SourceConfig::new("score", Kind::File, path.to_str().expect("a path"));
    config.map = vec![rule("home", "score.home")];
    let (sink, seen) = recorder();
    let limits = Limits { poll: Duration::from_millis(20), ..Limits::USUAL };
    let gate = super::run::spawn(config, sink, Arc::new(super::run::RealClock), limits).expect("started");
    assert_eq!(next_values(&seen), [("score.home".to_owned(), json!(1))]);
    std::fs::write(&path, br#"{"home": 12}"#).expect("written again");
    assert_eq!(next_values(&seen), [("score.home".to_owned(), json!(12))]);
    std::fs::remove_file(&path).expect("removed");
    let state = next_state(&seen, "score", |state| state.error.is_some());
    assert_eq!(state.error, Some(Trouble::NoFile));
    gate.stop();
    let _ = std::fs::remove_dir_all(&folder);
}

/// A file source reads only a plain file, judged by the one handle it reads from: a link put in
/// the file's place is never followed to what it names, and a pipe (which would be waited on for
/// a writer for ever) or a folder is refused at once. A link given as the path was chosen, and
/// is followed.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn a_file_source_reads_a_plain_file_never_a_link_put_in_its_place_or_a_pipe() {
    let folder = temp_folder("plain-only");
    let secret = folder.join("secret.json");
    std::fs::write(&secret, br#"{"home": "s3cret"}"#).expect("written");
    let path = folder.join("score.json");
    let given = |path: &std::path::Path| {
        let mut config = SourceConfig::new("score", Kind::File, path.to_str().expect("a path"));
        config.note_link();
        config
    };
    // On a thread of its own, so a read that waits for ever fails the test instead.
    let tried = |config: SourceConfig| {
        let (to, from) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = to.send(super::file::once(&config, Limits::USUAL).map(|tried| tried.batch));
        });
        from.recv_timeout(Duration::from_secs(5)).expect("an answer, without waiting")
    };
    std::fs::write(&path, br#"{"home": 1}"#).expect("written");
    let plain = given(&path);
    assert!(!plain.follow_link);
    assert_eq!(tried(plain.clone()), Ok(vec![("score".to_owned(), json!({"home": 1}))]));
    std::fs::remove_file(&path).expect("removed");
    std::os::unix::fs::symlink(&secret, &path).expect("a link");
    assert_eq!(tried(plain.clone()), Err(Trouble::NoFile), "a link put in its place");
    std::fs::remove_file(&path).expect("removed");
    assert!(std::process::Command::new("mkfifo").arg(&path).status().expect("mkfifo").success());
    assert_eq!(tried(plain.clone()), Err(Trouble::NoFile), "a pipe");
    std::fs::remove_file(&path).expect("removed");
    std::fs::create_dir(&path).expect("a folder");
    assert_eq!(tried(plain), Err(Trouble::NoFile), "a folder");
    std::fs::remove_dir(&path).expect("removed");
    std::os::unix::fs::symlink(&secret, &path).expect("a link");
    let chosen = given(&path);
    assert!(chosen.follow_link);
    assert_eq!(tried(chosen), Ok(vec![("score".to_owned(), json!({"home": "s3cret"}))]), "a link chosen");
    let _ = std::fs::remove_dir_all(&folder);
}

/// `source add` and `source edit` note whether a file source's path is a link as it is given;
/// an edit that leaves the path as it was keeps what was noted.
#[cfg(unix)]
#[test]
fn a_link_given_as_a_file_sources_path_is_noted_as_chosen() {
    let folder = temp_folder("link-noted");
    let data = folder.join("data.json");
    std::fs::write(&data, b"{}").expect("written");
    let link = folder.join("current.json");
    std::os::unix::fs::symlink(&data, &link).expect("a link");
    let (sink, _seen) = recorder();
    let sources = super::Sources::start(folder.clone(), sink);
    let run = |words: &[&str]| {
        let reply = super::command(&sources, &words.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>());
        assert!(reply.ok, "{}", reply.text);
    };
    let follows = |name: &str| sources.config(name).expect("the source").follow_link;
    run(&["add", "linked", "file", link.to_str().expect("a path"), "--paused"]);
    run(&["add", "plain", "file", data.to_str().expect("a path"), "--paused"]);
    assert!(follows("linked") && !follows("plain"));
    run(&["edit", "linked", "--into", "other"]);
    assert!(follows("linked"), "kept");
    run(&["edit", "linked", "--url", data.to_str().expect("a path")]);
    assert!(!follows("linked"), "looked at again");
    // A link put in a plain source's place later isn't chosen by an edit that leaves its path
    // as it was, in either form.
    std::fs::remove_file(&data).expect("removed");
    std::fs::write(folder.join("other.json"), b"{}").expect("written");
    std::os::unix::fs::symlink(folder.join("other.json"), &data).expect("a link");
    run(&["edit", "plain", "--into", "elsewhere"]);
    let same = json!({"name": "plain", "kind": "file", "url": data.to_str().expect("a path"), "into": "again"});
    run(&["edit", "plain", "--json", &same.to_string()]);
    assert!(!follows("plain"), "chosen by an edit that kept its path");
    sources.wait_saved();
    drop(sources);
    let _ = std::fs::remove_dir_all(&folder);
}

/// The library synced to another computer: its sources are there, paused, until one is resumed
/// there; and what is switched there changes nothing at the first.
#[test]
fn a_source_runs_only_at_a_computer_it_was_switched_on_at() {
    let folder = temp_folder("per-computer");
    let data = folder.join("live.json");
    std::fs::write(&data, br#"{"raised": 5}"#).expect("written");
    let at = |computer: Option<&str>| {
        let (sink, seen) = recorder();
        (super::Sources::start_at(folder.clone(), sink, computer.map(str::to_owned)), seen)
    };
    let phase = |sources: &super::Sources| sources.list()[0].1.phase;
    let run = |sources: &super::Sources, line: &[&str]| {
        let reply = super::command(sources, &line.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>());
        assert!(reply.ok, "{line:?}: {}", reply.text);
        sources.wait_saved();
    };
    {
        let (church, seen) = at(Some("church"));
        run(&church, &["add", "Fund", "file", data.to_str().expect("a path"), "--into", "fundraiser"]);
        next_values(&seen);
    }
    for told in [true, false] {
        let (office, _seen) = at(Some("office"));
        assert_eq!(phase(&office), Phase::Paused, "never switched on there");
        assert_eq!((office.take_elsewhere(), office.take_elsewhere()), (told, false), "said once");
        office.wait_saved();
    }
    let (office, seen) = at(Some("office"));
    run(&office, &["edit", "fund", "--into", "raised"]);
    assert_eq!(phase(&office), Phase::Paused, "a change made there doesn't switch it on");
    run(&office, &["resume", "fund"]);
    assert_eq!(next_values(&seen)[0].0, "raised");
    run(&office, &["pause", "fund"]);
    drop(office);
    let shared = std::fs::read_to_string(super::config::path_in(&folder)).expect("saved");
    assert!(!shared.contains("paused"), "not for every computer: {shared}");
    let (church, seen) = at(Some("church"));
    assert!(!church.take_elsewhere());
    assert_eq!(next_values(&seen)[0].0, "raised", "still on at the first, with the change");
    drop(church);
    // A computer that can't be told from others: on until it quits.
    {
        let (unknown, seen) = at(None);
        assert_eq!(phase(&unknown), Phase::Paused);
        run(&unknown, &["resume", "fund"]);
        next_values(&seen);
    }
    assert_eq!(phase(&at(None).0), Phase::Paused);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_engine_adds_pauses_lists_and_removes_sources_and_keeps_them() {
    let folder = temp_folder("engine");
    let data = folder.join("live.json");
    std::fs::write(&data, br#"{"raised": 5}"#).expect("written");
    let (sink, seen) = recorder();
    let words = |text: &[&str]| text.iter().map(|word| (*word).to_owned()).collect::<Vec<_>>();
    {
        let sources = super::Sources::start(folder.clone(), sink.clone());
        let reply = super::command(
            &sources,
            &words(&["add", "fund", "file", data.to_str().expect("a path"), "--into", "fundraiser"]),
        );
        assert!(reply.ok, "{}", reply.text);
        assert_eq!(next_values(&seen), [("fundraiser".to_owned(), json!({"raised": 5}))]);
        let reply = super::command(
            &sources,
            &words(&[
                "add",
                "remote",
                "fetch",
                "https://example.org/x?token=tok-SECRET",
                "--secret-header",
                "X-Thing: hdr-SECRET",
                "--paused",
            ]),
        );
        assert!(reply.ok, "{}", reply.text);
        let taken = super::command(&sources, &words(&["add", "FUND", "file", data.to_str().expect("a path")]));
        assert!(!taken.ok, "names are one of a kind");
        assert_eq!(taken.code.as_deref(), Some("failed"));
        let listed = super::command(&sources, &words(&["list"]));
        let shown = format!("{} {}", listed.text, listed.data);
        assert!(listed.ok && shown.contains("fund") && shown.contains("remote"), "{shown}");
        assert!(!shown.contains("SECRET"), "{shown}");
        assert_eq!(listed.data["sources"][1]["state"]["phase"], "paused");
        // `test` says what a source gives and changes nothing.
        let tested = super::command(&sources, &words(&["test", "fund"]));
        assert!(tested.ok && tested.text.contains("fundraiser = {\"raised\":5}"), "{}", tested.text);
        let reply = super::command(&sources, &words(&["pause", "fund"]));
        assert!(reply.ok, "{}", reply.text);
        next_state(&seen, "fund", |state| state.phase == Phase::Paused);
        let reply = super::command(&sources, &words(&["edit", "fund", "--into", "fund2"]));
        assert!(reply.ok, "{}", reply.text);
        assert_eq!(sources.config("fund").and_then(|config| config.into).as_deref(), Some("fund2"));
        let bad = super::command(&sources, &words(&["edit", "fund", "--every", "0"]));
        assert!(!bad.ok);
        assert_eq!(bad.code.as_deref(), Some("usage"), "{}", bad.text);
        assert!(super::command(&sources, &words(&["remove", "remote"])).ok);
        // A refusal carries its code: a source that isn't there is `not_found`, naming what was
        // looked for; words written wrong are `usage`.
        for line in
            [&["remove", "remote"][..], &["pause", "remote"], &["edit", "remote", "--paused"], &["test", "remote"]]
        {
            let gone = super::command(&sources, &words(line));
            assert!(!gone.ok, "{line:?}");
            assert_eq!((gone.code.as_deref(), &gone.data["param"]), (Some("not_found"), &json!("source")), "{line:?}");
        }
        for line in [
            &["frobnicate"][..],
            &["remove"],
            &["add", "x", "carrier-pigeon", "y"],
            &["add", "x", "fetch", "https://example.org", "--bogus"],
        ] {
            assert_eq!(super::command(&sources, &words(line)).code.as_deref(), Some("usage"), "{line:?}");
        }
        sources.wait_saved();
    }
    // Started again from what was saved: one source, paused, with its change.
    let sources = super::Sources::start(folder.clone(), sink);
    let kept = sources.list();
    assert_eq!(kept.len(), 1);
    assert_eq!(
        (kept[0].0["name"].as_str(), kept[0].0["into"].as_str(), kept[0].1.phase),
        (Some("fund"), Some("fund2"), Phase::Paused)
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(super::config::path_in(&folder)).expect("saved").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    drop(sources);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn there_are_at_most_32_sources() {
    let folder = temp_folder("most");
    let (sink, _seen) = recorder();
    let sources = super::Sources::start(folder.clone(), sink);
    for n in 0..super::config::MOST_SOURCES {
        let mut config = SourceConfig::new(&format!("s{n}"), Kind::Fetch, "https://example.org/");
        config.paused = true;
        sources.add(config).expect("room for it");
    }
    let mut one_more = SourceConfig::new("s99", Kind::Fetch, "https://example.org/");
    one_more.paused = true;
    assert!(sources.add(one_more).is_err());
    sources.wait_saved();
    drop(sources);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_test_in_the_background_answers_on_its_own_thread() {
    let folder = temp_folder("background");
    let (sink, _seen) = recorder();
    let sources = super::Sources::start(folder.clone(), sink);
    let (to, from) = mpsc::channel();
    let port = TcpListener::bind("127.0.0.1:0").and_then(|listener| listener.local_addr()).expect("a port").port();
    let address = format!("http://127.0.0.1:{port}/");
    super::test_in_background(&sources, &["x".to_owned(), "fetch".to_owned(), address], move |reply| {
        let _ = to.send(reply);
    });
    let reply = from.recv_timeout(PATIENCE).expect("an answer");
    assert!(!reply.ok && reply.data["error"] == "unreached", "{reply:?}");
    let _ = std::fs::remove_dir_all(&folder);
}

/// A source in the settings file that couldn't be added is left out when the sources start, the
/// file is kept beside itself, and the sources that run are saved in its place.
#[test]
fn a_source_left_out_of_the_file_is_kept_aside_and_the_rest_saved() {
    let folder = temp_folder("left-out");
    let path = super::config::path_in(&folder);
    std::fs::write(
        &path,
        br#"{"sources": [
            {"name": "good", "kind": "fetch", "url": "https://example.org/", "paused": true},
            {"name": "half", "kind": "file", "url": "relative/score.json"}
        ]}"#,
    )
    .expect("written");
    let (sink, _seen) = recorder();
    let sources = super::Sources::start(folder.clone(), sink);
    assert_eq!(sources.list().len(), 1);
    sources.wait_saved();
    let saved = std::fs::read_to_string(&path).expect("saved");
    assert!(saved.contains("\"good\"") && !saved.contains("half"), "{saved}");
    let kept = std::fs::read_to_string(folder.join("sources (could not be read).json")).expect("kept");
    assert!(kept.contains("\"half\""), "{kept}");
    drop(sources);
    let _ = std::fs::remove_dir_all(&folder);
}
