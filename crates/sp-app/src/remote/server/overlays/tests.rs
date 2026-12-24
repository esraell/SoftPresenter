//! The overlay pages' own listener, end to end on this computer's loopback address (real TCP,
//! real HTTP), with a stand-in for the app behind it; and what the pages are made of.

use std::sync::atomic::AtomicBool;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

use super::*;
use crate::control::Reply;
use crate::showstate::hub::Expect;

/// The app's part, played: it publishes when asked, and counts what it is asked.
#[derive(Default)]
struct Fake {
    refreshed: AtomicUsize,
    /// A command, or a slide to draw, was asked for: the listener must never.
    asked_more: AtomicBool,
}

struct FakeBackend(Arc<Fake>);

impl Backend for FakeBackend {
    fn command(
        &self,
        _caller: super::super::Caller,
        _args: Vec<String>,
        _expect: Option<Expect>,
        _if_rev: Option<serde_json::Value>,
        _ask: Option<String>,
        _dry_run: bool,
    ) -> oneshot::Receiver<Reply> {
        self.0.asked_more.store(true, Ordering::Release);
        oneshot::channel().1
    }

    fn thumb(
        &self,
        _slide: sp_model::Uuid,
        _version: Option<sp_model::Uuid>,
        _look: String,
    ) -> oneshot::Receiver<super::super::Thumbed> {
        self.0.asked_more.store(true, Ordering::Release);
        oneshot::channel().1
    }

    fn refresh(&self) -> oneshot::Receiver<()> {
        self.0.refreshed.fetch_add(1, Ordering::AcqRel);
        let (reply, answer) = oneshot::channel();
        let _ = reply.send(());
        answer
    }

    fn pages_changed(&self) {}

    fn screens_in_use(&self) -> oneshot::Receiver<bool> {
        self.0.asked_more.store(true, Ordering::Release);
        oneshot::channel().1
    }

    fn log(&self, _line: &str) {}

    fn media_uploaded(&self, _caller: super::super::Caller, _file: PathBuf, _placed: bool) -> oneshot::Receiver<Reply> {
        self.0.asked_more.store(true, Ordering::Release);
        oneshot::channel().1
    }
}

struct Test {
    local: Option<Local>,
    engine: Arc<Engine>,
    fake: Arc<Fake>,
    port: u16,
    folder: PathBuf,
    runtime: tokio::runtime::Runtime,
}

impl Drop for Test {
    fn drop(&mut self) {
        if let Some(thread) = self.local.take().and_then(Local::stop) {
            let _ = thread.join();
        }
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn start_test(name: &str) -> Test {
    let folder = crate::test_folder::folder().join(format!("sp-overlays-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder");
    let fake = Arc::new(Fake::default());
    let engine = Engine::new();
    let local = Local::start(
        0,
        engine.clone(),
        Box::new(FakeBackend(fake.clone())),
        Some(folder.clone()),
        Some(folder.join("own")),
    )
    .expect("listening");
    let port = local.local.port();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    Test { local: Some(local), engine, fake, port, folder, runtime }
}

struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(have, _)| have == name).map(|(_, value)| value.as_str())
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

impl Test {
    fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    /// One request, written as given, on a connection of its own; the answer, read to its end.
    fn raw(&self, request: &str) -> Answer {
        self.runtime.block_on(async {
            let mut stream = TcpStream::connect(("127.0.0.1", self.port)).await.expect("connected");
            stream.write_all(request.as_bytes()).await.expect("sent");
            let mut bytes = Vec::new();
            let _ = tokio::time::timeout(Duration::from_secs(10), stream.read_to_end(&mut bytes)).await;
            let split = bytes.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(bytes.len());
            let head = String::from_utf8_lossy(&bytes[..split]).into_owned();
            let mut lines = head.lines();
            let status =
                lines.next().and_then(|line| line.split_whitespace().nth(1)).and_then(|s| s.parse().ok()).unwrap_or(0);
            let headers = lines
                .filter_map(|line| line.split_once(':'))
                .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
                .collect();
            Answer { status, headers, body: bytes.get(split + 4..).unwrap_or_default().to_vec() }
        })
    }

    fn ask(&self, method: &str, path: &str, headers: &[(&str, &str)]) -> Answer {
        let mut request = format!("{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: 0\r\n");
        if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("host")) {
            request.push_str(&format!("Host: {}\r\n", self.host()));
        }
        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str("\r\n");
        self.raw(&request)
    }

    fn get(&self, path: &str) -> Answer {
        self.ask("GET", path, &[])
    }

    fn publish(&self, now: serde_json::Value, other: u64) {
        self.engine.publish([("now", now.to_string()), ("live", format!("{{\"n\":{other}}}"))]);
    }
}

/// The listener's stream, read as a page reads it.
struct Events {
    stream: TcpStream,
    got: String,
    at: usize,
}

impl Events {
    async fn open(test: &Test, path: &str) -> Events {
        let mut stream = TcpStream::connect(("127.0.0.1", test.port)).await.expect("connected");
        let request = format!("GET {path} HTTP/1.1\r\nHost: {}\r\n\r\n", test.host());
        stream.write_all(request.as_bytes()).await.expect("sent");
        Events { stream, got: String::new(), at: 0 }
    }

    async fn more(&mut self, within: Duration) -> bool {
        let mut buffer = [0u8; 16 * 1024];
        match tokio::time::timeout(within, self.stream.read(&mut buffer)).await {
            Ok(Ok(read)) if read > 0 => {
                self.got.push_str(&String::from_utf8_lossy(&buffer[..read]));
                true
            }
            _ => false,
        }
    }

    async fn head(&mut self) -> String {
        loop {
            if let Some(end) = self.got.find("\r\n\r\n") {
                self.at = end + 4;
                return self.got[..end].to_owned();
            }
            assert!(self.more(Duration::from_secs(5)).await, "no head: {}", self.got);
        }
    }

    /// The next event's type and JSON, if one comes `within`.
    async fn next(&mut self, within: Duration) -> Option<(String, serde_json::Value)> {
        loop {
            if let Some(start) = self.got[self.at..].find("event: ").map(|start| self.at + start)
                && let Some(end) = self.got[start..].find("\n\n")
            {
                let block = self.got[start..start + end].to_owned();
                self.at = start + end + 2;
                let kind = block.lines().find_map(|line| line.strip_prefix("event: ")).unwrap_or_default().to_owned();
                let data: String = block.lines().filter_map(|line| line.strip_prefix("data: ")).collect();
                return Some((kind, serde_json::from_str(&data).expect("JSON")));
            }
            if !self.more(within).await {
                return None;
            }
        }
    }
}

fn wait_until(what: &str, mut ok: impl FnMut() -> bool) {
    let started = Instant::now();
    while !ok() {
        assert!(started.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_listener_is_on_this_computer_only_and_answers_only_at_its_own_names() {
    let test = start_test("host");
    let local = test.local.as_ref().expect("running").local;
    assert_eq!(local.ip(), std::net::IpAddr::from(Ipv4Addr::LOCALHOST), "never any other address");
    let port = test.port;
    for host in [format!("127.0.0.1:{port}"), format!("localhost:{port}"), format!("LOCALHOST:{port}")] {
        assert_eq!(test.ask("GET", "/overlay/words", &[("Host", &host)]).status, 200, "{host}");
    }
    // A name pointed here from elsewhere (DNS rebinding), another port, no port, IPv6, none.
    for host in [
        "evil.example".to_owned(),
        format!("evil.example:{port}"),
        "127.0.0.1".to_owned(),
        "localhost".to_owned(),
        format!("127.0.0.1:{}", port.wrapping_add(1)),
        format!("127.0.0.1.evil.example:{port}"),
        format!("[::1]:{port}"),
        format!("192.168.1.20:{port}"),
        String::new(),
    ] {
        let answer = test.ask("GET", "/overlay/words", &[("Host", &host)]);
        assert_eq!(answer.status, 421, "{host:?}");
        assert!(!answer.text().contains("overlay.js"), "{host:?}");
    }
    // Two Hosts, none at all, or another place in the request's first line.
    let two = format!(
        "GET /overlay/words HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nHost: evil.example\r\nConnection: close\r\n\r\n"
    );
    assert_eq!(test.raw(&two).status, 421);
    assert_ne!(test.raw("GET /overlay/words HTTP/1.1\r\nConnection: close\r\n\r\n").status, 200);
    let first_line = format!(
        "GET http://evil.example/overlay/words HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    );
    assert_eq!(test.raw(&first_line).status, 421);
    // The stream is refused the same way.
    assert_eq!(test.ask("GET", "/overlay/events", &[("Host", "evil.example")]).status, 421);
}

#[test]
fn the_listener_serves_the_overlay_pages_and_refuses_everything_else() {
    let test = start_test("only-overlays");
    for (path, kind) in [
        ("/overlay", "text/html; charset=utf-8"),
        ("/overlay/", "text/html; charset=utf-8"),
        ("/overlay/words?pos=top", "text/html; charset=utf-8"),
        ("/overlay/timer/Sermon", "text/html; charset=utf-8"),
        ("/overlay/value/Building%20fund?style=bar&goal=50000", "text/html; charset=utf-8"),
        ("/overlay/all?show=words,song", "text/html; charset=utf-8"),
        ("/overlay/overlay.css", "text/css; charset=utf-8"),
        ("/overlay/overlay.js", "text/javascript; charset=utf-8"),
        ("/overlay/index.js", "text/javascript; charset=utf-8"),
        ("/overlay/fonts/SoftPresenterSans-Bold.woff2", "font/woff2"),
    ] {
        let answer = test.get(path);
        assert_eq!((answer.status, answer.header("content-type")), (200, Some(kind)), "{path}");
        // Readable by no other site, never in a frame, never sniffed.
        assert!(answer.headers.iter().all(|(name, _)| !name.starts_with("access-control-")), "{path}");
        assert_eq!(answer.header("cross-origin-resource-policy"), Some("same-origin"), "{path}");
        assert_eq!(answer.header("x-content-type-options"), Some("nosniff"), "{path}");
        assert_eq!(answer.header("x-frame-options"), Some("DENY"), "{path}");
        let policy = answer.header("content-security-policy").expect("a policy");
        assert!(policy.contains("default-src 'none'") && policy.contains("connect-src 'self';"), "{policy}");
        assert!(answer.header("set-cookie").is_none());
    }
    // The list gives the addresses at the name it was asked by.
    let list = test.get("/overlay/").text();
    assert!(list.contains(&format!("value=\"http://127.0.0.1:{}/overlay/words\"", test.port)), "{list}");
    // Nothing of Remote Control is here: no page, no sign-in, no pairing, no state, no command.
    for path in [
        "/",
        "/login",
        "/app.js",
        "/style.css",
        "/fonts/InterVariable.woff2",
        "/api/v1/now",
        "/api/v1/state",
        "/api/v1/events",
        "/api/v1/events?parts=now",
        "/api/ws",
        "/api/pair",
        "/api/overlay/pair",
        "/api/login",
        "/api/room",
        "/join",
        "/thumb/00000000-0000-0000-0000-000000000001/usual/x.jpg",
        "/overlay/pair",
        "/overlay/nope",
        "/overlay/../app.js",
        "/overlay/fonts/..%2F..%2Fapp.js",
        "/overlay/words/more",
        "/overlayx",
    ] {
        let answer = test.get(path);
        assert_eq!(answer.status, 404, "{path}");
        assert_eq!(answer.header("content-type"), Some("text/plain; charset=utf-8"), "{path}");
    }
    // Only read.
    for method in ["POST", "PUT", "DELETE", "PATCH", "OPTIONS"] {
        for path in ["/overlay/words", "/overlay/events", "/api/pair"] {
            let answer = test.ask(method, path, &[("Origin", &format!("http://{}", test.host()))]);
            assert_eq!((answer.status, answer.header("allow")), (405, Some("GET, HEAD")), "{method} {path}");
            assert!(answer.headers.iter().all(|(name, _)| !name.starts_with("access-control-")), "{method} {path}");
        }
    }
    assert_eq!(test.ask("HEAD", "/overlay/words", &[]).status, 200);
    // A page of another site in a browser on this computer: refused by what the browser says of it.
    let own = format!("http://{}", test.host());
    for headers in [
        vec![("Origin", "https://evil.example")],
        vec![("Origin", "null")],
        vec![("Origin", "https://127.0.0.1")],
        vec![("Sec-Fetch-Site", "cross-site")],
        vec![("Sec-Fetch-Site", "same-site")],
        vec![("Origin", own.as_str()), ("Sec-Fetch-Site", "cross-site")],
    ] {
        for path in ["/overlay/words", "/overlay/events", "/overlay/overlay.js", "/overlay/logo"] {
            assert_eq!(test.ask("GET", path, &headers).status, 403, "{path} {headers:?}");
        }
    }
    let same = [("Origin", own.as_str()), ("Sec-Fetch-Site", "same-origin")];
    assert_eq!(test.ask("GET", "/overlay/words", &same).status, 200);
    assert_eq!(test.ask("GET", "/overlay/words", &[("Sec-Fetch-Site", "none")]).status, 200);
    // A cookie or a token changes nothing: nobody is signed in here, and nothing more is given.
    let signed = [("Cookie", "__Host-sp_device=abc"), ("Authorization", "Bearer abc")];
    assert_eq!(test.ask("GET", "/api/v1/now", &signed).status, 404);
    assert!(!test.fake.asked_more.load(Ordering::Acquire), "the app was asked for nothing but to publish");
}

#[test]
fn the_listeners_stream_gives_what_the_pages_draw_and_nothing_more() {
    let test = start_test("stream");
    let now = |words: &str, stage: &str| {
        serde_json::json!({
            "song": "Amazing Grace", "song_id": "0c0c", "item_uid": "1d1d", "words": words, "lines": [words],
            "stage_message": stage, "stage_on": true, "audio": "walk-in.mp3", "audience_on": true,
            "timers": {"t1": {"name": "Sermon", "started_at": null, "counted_ms": 0, "total_ms": 60000}},
            "values": {"Building fund": "$32,480"}, "value_numbers": {"Building fund": 32480},
        })
    };
    test.publish(now("Through many dangers", "Wrap up"), 1);
    test.runtime.block_on(async {
        // Whatever the query asks, it is the `now` part alone, and never an event.
        let mut events = Events::open(&test, "/overlay/events?parts=live,playlist&events=*").await;
        let head = events.head().await.to_lowercase();
        assert!(head.starts_with("http/1.1 200"), "{head}");
        for line in
            ["content-type: text/event-stream", "cross-origin-resource-policy: same-origin", "cache-control: no-store"]
        {
            assert!(head.contains(line), "{head}");
        }
        assert!(!head.contains("access-control-") && !head.contains("set-cookie"), "{head}");
        let (kind, first) = events.next(Duration::from_secs(5)).await.expect("the first");
        assert_eq!(kind, "snapshot");
        assert_eq!(first["parts"].as_object().expect("parts").keys().collect::<Vec<_>>(), ["now"]);
        assert!(first["now"].as_u64().is_some(), "the computer's clock, for the timers: {first}");
        let said = first["parts"]["now"].as_object().expect("now");
        assert_eq!(said["words"], "Through many dangers");
        assert_eq!(said["values"]["Building fund"], "$32,480");
        assert_eq!(said["timers"]["t1"]["name"], "Sermon");
        // What the screens don't show stays here: the stage's message, the ids, the sound.
        for key in ["stage_message", "stage_on", "song_id", "item_uid", "audio"] {
            assert!(!said.contains_key(key), "{key} was sent");
        }
        assert!(first.get("you").is_none() && first.get("epoch").is_none(), "{first}");
        assert_eq!(test.local.as_ref().expect("running").streams(), 1);
        assert_eq!(test.engine.subscribers(), 1, "the app publishes while a page reads");
        assert!(test.engine.reads("now") && !test.engine.reads("bin"), "and only what the pages draw from");
        assert!(test.fake.refreshed.load(Ordering::Acquire) >= 1, "asked to publish as the page connected");
        // A change in what the pages draw comes; one in anything else doesn't.
        test.publish(now("I have already come", "Wrap up"), 2);
        let (kind, second) = events.next(Duration::from_secs(5)).await.expect("the change");
        assert_eq!(
            (kind.as_str(), second["parts"]["now"]["words"].as_str()),
            ("snapshot", Some("I have already come"))
        );
        test.publish(now("I have already come", "Two minutes"), 3);
        test.engine.emit("slide.changed", serde_json::json!({"n": 1}), &crate::showstate::Who::Clock);
        assert!(events.next(Duration::from_millis(600)).await.is_none(), "{}", &events.got[events.at..]);
        assert!(!events.got.contains("Two minutes") && !events.got.contains("slide.changed"));
        // Switched off, the stream ends and nothing reads on.
        drop(events);
    });
    wait_until("the page gone", || test.engine.subscribers() == 0);
    assert_eq!(test.local.as_ref().expect("running").streams(), 0);
    assert!(!test.fake.asked_more.load(Ordering::Acquire));
}

#[test]
fn switching_the_listener_off_ends_its_streams_and_lets_the_port_go() {
    let mut test = start_test("off");
    test.publish(serde_json::json!({"words": "A"}), 1);
    let port = test.port;
    let local = test.local.take();
    let ended = test.runtime.block_on(async {
        let mut events = Events::open(&test, "/overlay/events").await;
        events.head().await;
        assert!(events.next(Duration::from_secs(5)).await.is_some());
        if let Some(thread) = local.and_then(Local::stop) {
            let _ = thread.join();
        }
        // Nothing more comes, and the connection closes.
        events.next(Duration::from_secs(5)).await.is_none()
    });
    assert!(ended);
    assert_eq!(test.engine.subscribers(), 0);
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err(), "nothing listens");
}

#[test]
fn the_listener_holds_a_bounded_number_of_streams() {
    let test = start_test("many");
    test.publish(serde_json::json!({"words": "A"}), 1);
    test.runtime.block_on(async {
        let mut open = Vec::new();
        for _ in 0..MOST_LOCAL_STREAMS {
            let mut events = Events::open(&test, "/overlay/events").await;
            assert!(events.head().await.to_lowercase().starts_with("http/1.1 200"));
            open.push(events);
        }
        let mut one_more = Events::open(&test, "/overlay/events").await;
        assert!(one_more.head().await.to_lowercase().starts_with("http/1.1 503"));
    });
}

#[test]
fn a_port_below_1024_or_in_use_is_refused_in_words() {
    let test = start_test("port");
    let start = |port| Local::start(port, Engine::new(), Box::new(FakeBackend(Arc::default())), None, None);
    let low = start(80).err().expect("refused");
    assert!(low.contains("1024"), "{low}");
    let taken = start(test.port).err().expect("refused");
    assert!(taken.contains(&test.port.to_string()) && taken.contains("in use"), "{taken}");
}

#[test]
fn an_address_names_a_fixed_file_or_a_page_and_nothing_else() {
    assert_eq!(asked("/overlay"), Some(Asked::Index));
    assert_eq!(asked("/overlay/"), Some(Asked::Index));
    for page in PAGES {
        assert_eq!(asked(&format!("/overlay/{page}")), Some(Asked::Page), "{page}");
    }
    assert_eq!(asked("/overlay/timer/Sermon"), Some(Asked::Page));
    assert_eq!(asked("/overlay/value/Building%20fund"), Some(Asked::Page));
    assert_eq!(asked("/overlay/events"), Some(Asked::Events));
    assert_eq!(asked("/overlay/logo"), Some(Asked::Logo));
    assert!(matches!(asked("/overlay/overlay.js"), Some(Asked::File("text/javascript; charset=utf-8", _))));
    assert!(matches!(asked("/overlay/fonts/OFL.txt"), Some(Asked::File("text/plain; charset=utf-8", _))));
    let long = format!("/overlay/timer/{}", "a".repeat(LONGEST_NAME + 1));
    for path in [
        "/",
        "/overlayx",
        "/overlay/words/x",
        "/overlay/song/x",
        "/overlay/timer/",
        "/overlay/timer/a/b",
        "/overlay/fonts/",
        "/overlay/fonts/app.js",
        "/overlay/fonts/SoftPresenterSans-BoldItalic.woff2",
        "/overlay/../app.js",
        "/overlay//words",
        "/overlay/Words",
        long.as_str(),
    ] {
        assert_eq!(asked(path), None, "{path}");
    }
}

#[test]
fn the_pages_script_and_style_keep_to_the_pages_policy() {
    // No markup made from words, no script or style in the page itself, nothing from elsewhere.
    for script in [OVERLAY_JS, PAIR_JS, INDEX_JS] {
        for banned in [
            "innerHTML",
            "outerHTML",
            "insertAdjacentHTML",
            "document.write",
            "eval(",
            "new Function",
            "http://",
            "https://",
        ] {
            assert!(!script.contains(banned), "{banned}");
        }
    }
    assert!(!OVERLAY_CSS.contains("http://") && !OVERLAY_CSS.contains("https://") && !OVERLAY_CSS.contains("@import"));
    for language in Language::ALL {
        for page in
            [page_html(language), pair_html(language), index_html(language, "http://127.0.0.1:4317", None, Some(&[]))]
        {
            assert!(page.contains(&format!("<html lang=\"{}\"", language.code())), "{page}");
            assert!(!page.contains("<style") && !page.contains(" style=") && !page.contains("onclick"), "{page}");
            assert_eq!(page.matches("<script").count(), 1, "{page}");
            assert!(page.contains("<script src=\"/overlay/"), "{page}");
        }
    }
    // The overlay page is transparent by its own style sheet.
    assert!(OVERLAY_CSS.contains("background: transparent"));
}

/// A countdown that counts by itself on its day of the week counts within that day: its page never
/// goes on to the next day's, as it does for one somebody started. (Nothing here runs a script:
/// this holds the condition to the line that adds the day, and what it reads to what is sent.)
#[test]
fn a_timers_page_adds_no_day_to_a_countdown_that_counts_by_itself() {
    let adds: Vec<&str> = OVERLAY_JS.lines().filter(|line| line.contains("left += 86400000")).collect();
    assert_eq!(adds.len(), 1, "{adds:?}");
    assert!(adds[0].contains("&& !timer.by_itself)"), "{adds:?}");
    let kept = overlay_now(r#"{"timers":{"a":{"by_itself":true}}}"#).expect("kept");
    assert_eq!(kept, r#"{"timers":{"a":{"by_itself":true}}}"#);
}

#[test]
fn the_list_names_the_timers_and_values_there_are_with_their_names_made_safe() {
    let now = serde_json::json!({
        "timers": {"a": {"name": "Sermon & notes"}, "b": {"name": "<script>alert(1)</script>"}},
        "values": {"Building fund": "$1", "\"quoted\"": "x"},
    })
    .to_string();
    let list = index_html(Language::English, "http://127.0.0.1:4317", Some(&now), None);
    assert!(list.contains("value=\"http://127.0.0.1:4317/overlay/timer/Sermon%20%26%20notes\""), "{list}");
    assert!(list.contains("value=\"http://127.0.0.1:4317/overlay/value/Building%20fund\""), "{list}");
    assert!(list.contains("Timer: Sermon &amp; notes"), "{list}");
    assert!(!list.contains("<script>alert") && list.contains("%3Cscript%3Ealert%281%29%3C%2Fscript%3E"), "{list}");
    assert!(list.contains("/overlay/value/%22quoted%22") && !list.contains("value/\"quoted\""), "{list}");
    // With none set up, how one is named.
    let none = index_html(Language::English, "http://127.0.0.1:4317", None, None);
    assert!(none.contains("/overlay/timer/NAME") && none.contains("/overlay/value/NAME"));
}

#[test]
fn only_what_the_pages_draw_is_kept_of_the_now_part() {
    let kept =
        overlay_now(r#"{"words":"A","stage_message":"B","song_id":"C","values":{"x":"1"},"value_data":{"x":{"raised":1}},"new_key":1}"#).expect("kept");
    let kept: serde_json::Value = serde_json::from_str(&kept).expect("JSON");
    assert_eq!(kept, serde_json::json!({"words": "A", "values": {"x": "1"}, "value_data": {"x": {"raised": 1}}}));
    for broken in ["", "[]", "\"words\"", "{"] {
        assert_eq!(overlay_now(broken), None, "{broken}");
    }
}

#[test]
fn a_corner_mark_is_a_picture_by_its_first_bytes() {
    assert_eq!(picture_kind(b"\x89PNG\r\n\x1a\n0000"), Some("image/png"));
    assert_eq!(picture_kind(b"\xff\xd8\xff\xe0JFIF"), Some("image/jpeg"));
    assert_eq!(picture_kind(b"RIFF0000WEBPVP8 "), Some("image/webp"));
    for other in [&b"<svg xmlns='http://www.w3.org/2000/svg'>"[..], b"<html>", b"GIF89a", b"RIFF0000WAVE", b""] {
        assert_eq!(picture_kind(other), None);
    }
    let test = start_test("logo");
    assert_eq!(test.get("/overlay/logo").status, 404);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend_from_slice(&[7u8; 64]);
    std::fs::write(test.folder.join(LOGO_FILE), &png).expect("written");
    let answer = test.get("/overlay/logo");
    assert_eq!((answer.status, answer.header("content-type")), (200, Some("image/png")));
    assert_eq!(answer.body, png);
    std::fs::write(test.folder.join(LOGO_FILE), b"<html><script>alert(1)</script>").expect("written");
    assert_eq!(test.get("/overlay/logo").status, 404);
}

/// For looking at the pages: the listener at `SP_OVERLAY_PICTURES=PORT,SECONDS`, with
/// a service's state behind it, held open that long for a browser to draw them. Run by name
/// (`-- --ignored the_pages_held_open_for_pictures`); without the variable it does nothing.
#[test]
#[ignore = "holds the listener open for a browser; run by name with SP_OVERLAY_PICTURES"]
fn the_pages_held_open_for_pictures() {
    let Some(asked) = std::env::var("SP_OVERLAY_PICTURES").ok() else { return };
    let (port, seconds) = asked.split_once(',').expect("PORT,SECONDS");
    let (port, seconds): (u16, u64) = (port.parse().expect("a port"), seconds.parse().expect("seconds"));
    let engine = Engine::new();
    // A person's own pages too, from a folder named in SP_OVERLAY_CUSTOM.
    let custom = std::env::var_os("SP_OVERLAY_CUSTOM").map(PathBuf::from);
    let local =
        Local::start(port, engine.clone(), Box::new(FakeBackend(Arc::default())), None, custom).expect("listening");
    let started = crate::remote::server::now_ms();
    let now = serde_json::json!({
        "song": "Amazing Grace",
        "song_credits": "John Newton \u{b7} Public domain",
        "words": "Amazing grace, how sweet the sound\nThat saved a wretch like me",
        "lines": ["Amazing grace, how sweet the sound", "That saved a wretch like me"],
        "group": "Verse 1", "next_kind": "slide", "next_group": "Verse 2",
        "next_words": "I once was lost, but now am found / Was blind, but now I see",
        "message": "Parents", "message_text": "Parents of child 214, please come to the nursery",
        "audience_on": true,
        "timers": {
            "t1": {"name": "Sermon", "started_at": started - 1_112_000, "counted_ms": 0, "total_ms": 1_800_000,
                   "kind": {"type": "countdown", "seconds": 1800}, "overrun": false},
            "t2": {"name": "Service", "started_at": started - 754_000, "counted_ms": 0, "total_ms": null,
                   "kind": {"type": "elapsed", "start": 0, "end": null}, "overrun": false},
        },
        "values": {"Building fund": "$32,480", "Prayer": "For the Okafor family, as Daniel recovers from surgery"},
        "value_numbers": {"Building fund": 32480},
    });
    engine.publish([("now", now.to_string())]);
    std::thread::sleep(Duration::from_secs(seconds));
    drop(local);
}

/// A person's own pages in the test's folder: `fund` with a style sheet in a folder of its own.
fn own_pages(test: &Test) -> PathBuf {
    let own = test.folder.join("own");
    std::fs::create_dir_all(own.join("fund/css")).expect("folders");
    std::fs::write(own.join("fund/index.html"), "<!doctype html><title>Fund</title><script>1</script>")
        .expect("written");
    std::fs::write(own.join("fund/css/site.css"), "body { color: red }").expect("written");
    std::fs::write(own.join("fund/data.json"), "{\"goal\": 50000}").expect("written");
    own
}

#[test]
fn an_address_of_a_persons_own_page_is_read_word_by_word() {
    let custom = |words: &[&str]| Some(Asked::Custom(words.iter().map(|word| (*word).to_owned()).collect()));
    assert_eq!(asked("/overlay/custom/fund/"), custom(&["fund", "index.html"]));
    assert_eq!(asked("/overlay/custom/fund/index.html"), custom(&["fund", "index.html"]));
    assert_eq!(asked("/overlay/custom/fund/css/site.css"), custom(&["fund", "css", "site.css"]));
    assert_eq!(asked("/overlay/custom/fund/img/"), custom(&["fund", "img", "index.html"]));
    assert_eq!(asked("/overlay/custom/fund"), Some(Asked::CustomSlash("fund".to_owned())));
    assert_eq!(asked("/overlay/now"), Some(Asked::Now));
    let deep = format!("/overlay/custom/{}", ["a"; MOST_CUSTOM_DEPTH + 1].join("/"));
    let long = format!("/overlay/custom/{}/", "a".repeat(LONGEST_CUSTOM_WORD + 1));
    for path in [
        "/overlay/custom",
        "/overlay/custom/",
        "/overlay/custom//",
        "/overlay/custom/fund//",
        "/overlay/custom/fund//index.html",
        "/overlay/custom/..",
        "/overlay/custom/../",
        "/overlay/custom/fund/..",
        "/overlay/custom/fund/../index.html",
        "/overlay/custom/fund/../../remote/devices.json",
        "/overlay/custom/fund/%2e%2e/x.html",
        "/overlay/custom/fund/..%2Fx.html",
        "/overlay/custom/fund/a%20b.html",
        "/overlay/custom/fund/.env",
        "/overlay/custom/.hidden/index.html",
        "/overlay/custom/fund/a\\b.html",
        "/overlay/custom/fund/c:x.html",
        "/overlay/custom/fund/a b.html",
        "/overlay/custom/fund/\u{444}.html",
        deep.as_str(),
        long.as_str(),
    ] {
        assert_eq!(asked(path), None, "{path}");
    }
    // What a file is sent as, by a short list; anything else isn't served.
    assert_eq!(custom_kind("index.HTML"), Some("text/html; charset=utf-8"));
    assert_eq!(custom_kind("a.b.svg"), Some("image/svg+xml"));
    for other in ["index", "run.sh", "a.exe", "a.php", "keys.pem", "a.html.bak", "a.wasm", "a.map"] {
        assert_eq!(custom_kind(other), None, "{other}");
    }
}

#[test]
fn a_persons_own_pages_are_served_from_their_folder_and_nothing_outside_it() {
    let test = start_test("own");
    let own = own_pages(&test);
    let page = test.get("/overlay/custom/fund/");
    assert_eq!((page.status, page.header("content-type")), (200, Some("text/html; charset=utf-8")));
    assert!(page.text().contains("<title>Fund</title>"));
    assert_eq!(test.get("/overlay/custom/fund/index.html").body, page.body);
    // Its own script and style may be in the page; it loads from, and connects to, here alone.
    let policy = page.header("content-security-policy").expect("a policy");
    assert!(policy.contains("script-src 'self' 'unsafe-inline'") && policy.contains("connect-src 'self';"), "{policy}");
    assert!(policy.contains("default-src 'self'") && policy.contains("frame-ancestors 'none'"), "{policy}");
    assert!(!policy.contains("http:") && !policy.contains("https:") && !policy.contains('*'), "{policy}");
    assert_eq!(page.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(page.header("cross-origin-resource-policy"), Some("same-origin"));
    assert!(page.headers.iter().all(|(name, _)| !name.starts_with("access-control-")));
    // The built-in pages keep their own, stricter one.
    assert!(
        test.get("/overlay/words").header("content-security-policy").expect("a policy").contains("default-src 'none'")
    );
    let style = test.get("/overlay/custom/fund/css/site.css");
    assert_eq!((style.status, style.header("content-type")), (200, Some("text/css; charset=utf-8")));
    assert_eq!(test.get("/overlay/custom/fund/data.json").header("content-type"), Some("application/json"));
    // Without its `/`, sent on to it: the address is made from the checked name alone.
    let on = test.get("/overlay/custom/fund");
    assert_eq!((on.status, on.header("location")), (308, Some("/overlay/custom/fund/")));
    // The same checks as every page of the listener's.
    assert_eq!(test.ask("GET", "/overlay/custom/fund/", &[("Host", "evil.example")]).status, 421);
    assert_eq!(test.ask("POST", "/overlay/custom/fund/", &[]).status, 405);
    assert_eq!(test.ask("GET", "/overlay/custom/fund/", &[("Origin", "https://evil.example")]).status, 403);
    assert_eq!(test.ask("GET", "/overlay/custom/fund/data.json", &[("Sec-Fetch-Site", "cross-site")]).status, 403);
    // Outside the folder, by any spelling: nothing. (A secret beside it, and one above.)
    std::fs::write(test.folder.join("secret.html"), "<p>secret</p>").expect("written");
    std::fs::write(own.join("secret.html"), "<p>loose</p>").expect("written");
    std::fs::write(own.join("fund/notes.md"), "notes").expect("written");
    std::fs::write(own.join("fund/.env.html"), "hidden").expect("written");
    std::fs::create_dir_all(own.join("empty")).expect("a folder");
    for path in [
        "/overlay/custom/fund/../secret.html",
        "/overlay/custom/fund/../../secret.html",
        "/overlay/custom/../secret.html",
        "/overlay/custom/fund/%2e%2e/secret.html",
        "/overlay/custom/fund/%2e%2e%2f%2e%2e%2fsecret.html",
        "/overlay/custom/fund/..%5c..%5csecret.html",
        "/overlay/custom/secret.html/",
        "/overlay/custom/fund/notes.md",
        "/overlay/custom/fund/.env.html",
        "/overlay/custom/fund/css/",
        "/overlay/custom/fund/css",
        "/overlay/custom/fund/missing.html",
        "/overlay/custom/empty/",
        "/overlay/custom/nobody/",
        "/overlay/custom/",
    ] {
        let answer = test.get(path);
        // (`css` without a file is a name like any other: no such file.)
        assert!(matches!(answer.status, 404 | 308), "{path}: {}", answer.status);
        assert!(!answer.text().contains("secret") && !answer.text().contains("notes"), "{path}");
        if answer.status == 308 {
            let on = answer.header("location").expect("where").to_owned();
            assert_eq!(test.get(&on).status, 404, "{path} -> {on}");
        }
    }
    // A link out of the folder leads nowhere; one that stays inside is followed.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(test.folder.join("secret.html"), own.join("fund/out.html")).expect("a link");
        symlink(&test.folder, own.join("fund/up")).expect("a link");
        symlink(&test.folder, own.join("away")).expect("a link");
        symlink(own.join("fund/index.html"), own.join("fund/same.html")).expect("a link");
        for path in
            ["/overlay/custom/fund/out.html", "/overlay/custom/fund/up/secret.html", "/overlay/custom/away/secret.html"]
        {
            let answer = test.get(path);
            assert_eq!(answer.status, 404, "{path}");
            assert!(!answer.text().contains("secret"), "{path}");
        }
        assert_eq!(test.get("/overlay/custom/fund/same.html").body, page.body);
        assert!(!custom_names(&own).contains(&"away".to_owned()));
    }
    // A file larger than is served isn't.
    let large = std::fs::File::create(own.join("fund/large.png")).expect("a file");
    large.set_len(MOST_CUSTOM_BYTES + 1).expect("its length");
    assert_eq!(test.get("/overlay/custom/fund/large.png").status, 404);
    // The list names the pages there are, each with its address; never a folder that isn't one.
    std::fs::create_dir_all(own.join("has space")).expect("a folder");
    std::fs::write(own.join("has space/index.html"), "x").expect("written");
    assert_eq!(custom_names(&own), ["fund"]);
    let list = test.get("/overlay/").text();
    assert!(list.contains(&format!("value=\"http://127.0.0.1:{}/overlay/custom/fund/\"", test.port)), "{list}");
    assert!(list.contains("Your own") && !list.contains("has space") && !list.contains("empty"), "{list}");
    assert!(!test.fake.asked_more.load(Ordering::Acquire));
}

#[test]
fn the_listener_says_what_the_pages_draw_from_once_as_json() {
    let test = start_test("now");
    assert_eq!(test.get("/overlay/now").status, 503, "nothing is known yet");
    test.publish(
        serde_json::json!({"words": "A", "stage_message": "B", "values": {"Fund": "$1"}, "value_data": {"Fund": {"raised": 1, "goal": 9}}}),
        1,
    );
    let answer = test.get("/overlay/now");
    assert_eq!((answer.status, answer.header("content-type")), (200, Some("application/json")));
    assert_eq!(answer.header("cache-control"), Some("no-store"));
    assert!(answer.headers.iter().all(|(name, _)| !name.starts_with("access-control-")));
    let said: serde_json::Value = serde_json::from_slice(&answer.body).expect("JSON");
    assert_eq!(said["parts"].as_object().expect("parts").keys().collect::<Vec<_>>(), ["now"]);
    assert_eq!(
        said["parts"]["now"],
        serde_json::json!({"words": "A", "values": {"Fund": "$1"}, "value_data": {"Fund": {"raised": 1, "goal": 9}}})
    );
    assert!(said["now"].as_u64().is_some());
    assert_eq!(test.ask("GET", "/overlay/now", &[("Host", "evil.example")]).status, 421);
    assert_eq!(test.ask("GET", "/overlay/now", &[("Origin", "https://evil.example")]).status, 403);
}

/// A page that asks as another reader has only just come has the app publish first; once the app has
/// published for that reader, what there is is kept up, and nobody asks it again.
#[test]
fn a_page_that_polls_has_the_app_asked_until_it_publishes_for_a_reader() {
    let test = start_test("polls");
    test.publish(serde_json::json!({"words": "A"}), 1);
    let _output = test.engine.listen(&["now"], &[]);
    assert_eq!(test.get("/overlay/now").status, 200);
    let asked = test.fake.refreshed.load(Ordering::Acquire);
    assert_eq!(asked, 1, "a reader is there, and nothing is published for it yet");
    test.engine.went_through(&[]);
    std::thread::sleep(Duration::from_millis(250));
    assert_eq!(test.get("/overlay/now").status, 200);
    assert_eq!(test.fake.refreshed.load(Ordering::Acquire), asked);
}

#[test]
fn the_example_page_reads_the_listeners_stream_and_nothing_elsewhere() {
    assert!(EXAMPLE_HTML.contains("new EventSource(\"/overlay/events\")"));
    assert!(EXAMPLE_HTML.contains("textContent") && !EXAMPLE_HTML.contains("innerHTML"));
    assert!(!EXAMPLE_HTML.contains("http://") && !EXAMPLE_HTML.contains("https://"));
    assert!(EXAMPLE_HTML.lines().count() <= 40, "short enough to read in one look");
}
