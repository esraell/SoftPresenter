//! The server end to end, on this computer's loopback address only: a real TLS connection, real
//! HTTP and a real WebSocket, with a stand-in for the app behind it.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize};

use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpSocket, TcpStream};
use tokio_rustls::client::TlsStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};

use super::*;

const PASSWORD: &str = "right password";

/// The app's part, played: commands are answered at once, every slide is a small grey picture (unless `how` says otherwise).
#[derive(Default)]
struct Fake {
    commands: Mutex<Vec<Vec<String>>>,
    expects: Mutex<Vec<Expect>>,
    /// Each command's `if_rev`, as passed on.
    if_revs: Mutex<Vec<Option<serde_json::Value>>>,
    /// Each command's `dry_run`, as passed on.
    dry_runs: Mutex<Vec<bool>>,
    refreshed: AtomicUsize,
    /// Whether the app is busy when asked to publish: the answers, held.
    hold_refresh: AtomicBool,
    held_refresh: Mutex<Vec<oneshot::Sender<()>>>,
    drawn: AtomicUsize,
    versions_asked: Mutex<Vec<Option<Uuid>>>,
    shared: std::sync::OnceLock<std::sync::Weak<Shared>>,
    /// What comes of drawing a slide.
    how: Mutex<HashMap<Uuid, How>>,
    /// The graphics finish nothing.
    graphics_stuck: AtomicBool,
    asked_for_pictures: AtomicUsize,
    window_thread: Mutex<()>,
    /// Something is on the audience screens.
    screens_in_use: AtomicBool,
    /// Whether the screens are asked about with no answer yet: the answers, held.
    hold_screens: AtomicBool,
    held_screens: Mutex<Vec<oneshot::Sender<bool>>>,
    /// What the server wrote in the app's log.
    logged: Mutex<Vec<String>>,
    /// The version each command's page had ([`Caller::seen`]).
    seen: Mutex<Vec<Option<u64>>>,
    /// How long the app takes to answer a command.
    answers_after: Mutex<Duration>,
    /// The files pages sent, as the server handed them over: where, and whether put there for it.
    uploaded: Mutex<Vec<(PathBuf, bool)>>,
    /// The answers to files whose names begin with "Slow", kept: the app still reads them.
    reading: Mutex<Vec<oneshot::Sender<Reply>>>,
}

#[derive(Clone, Default)]
enum How {
    #[default]
    Drawn,
    NotCome(sp_render::PaintError),
    Reading,
}

struct FakeBackend(Arc<Fake>);

/// What the stand-in app answers a command with.
fn answer_for(args: &[String]) -> Reply {
    Reply::with(format!("Did {}.", args.join(" ")), serde_json::json!({"args": args, "mark": "\u{2713} \"quoted\""}))
}

impl Backend for FakeBackend {
    fn command(
        &self,
        caller: Caller,
        args: Vec<String>,
        expect: Option<Expect>,
        if_rev: Option<serde_json::Value>,
        _ask: Option<String>,
        dry_run: bool,
    ) -> oneshot::Receiver<Reply> {
        let (reply, answer) = oneshot::channel();
        let (said, after) = (answer_for(&args), *self.0.answers_after.lock().unwrap());
        if after.is_zero() {
            let _ = reply.send(said);
        } else {
            std::thread::spawn(move || {
                std::thread::sleep(after);
                let _ = reply.send(said);
            });
        }
        self.0.if_revs.lock().unwrap().push(if_rev);
        self.0.dry_runs.lock().unwrap().push(dry_run);
        if let Ok(mut commands) = self.0.commands.lock() {
            commands.push(args);
        }
        self.0.seen.lock().unwrap().push(caller.seen);
        if let Some(expect) = expect {
            self.0.expects.lock().unwrap().push(expect);
        }
        answer
    }

    /// The app's part, as `App::tick_page_pictures` plays it.
    fn pictures_asked(&self) {
        let _one_thread = self.0.window_thread.lock().unwrap();
        // The app's look for every slide here.
        const NOW: &str = "00ff00ff00ff00ff";
        let Some(shared) = self.0.shared.get().and_then(std::sync::Weak::upgrade) else { return };
        let pictures = &shared.pictures;
        while let Some(key) = pictures.unchecked(Instant::now()) {
            self.0.versions_asked.lock().unwrap().push(key.1);
            // Each has two clicks.
            let click = key.2.map(|click| format!("{:04x}", click.min(2))).unwrap_or_default();
            pictures.look_is(key, (!key.0.is_nil()).then(|| format!("{NOW}{click}")), Instant::now());
        }
        while let Some((key, look)) = pictures.next(Instant::now()) {
            let how = self.0.how.lock().unwrap().get(&key.0).cloned().unwrap_or_default();
            match how {
                How::NotCome(why) => pictures.not_come(key, &why, Instant::now()),
                How::Reading => pictures.reading(key, std::collections::HashSet::from(["never.png".to_owned()])),
                How::Drawn => {
                    self.0.drawn.fetch_add(1, Ordering::AcqRel);
                    let fake = self.0.clone();
                    let read = move || {
                        while fake.graphics_stuck.load(Ordering::Acquire) {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                        Some(Rgba { width: 16, height: 9, pixels: vec![128; 16 * 9 * 4] })
                    };
                    shared.read_back(key, look, Box::new(read));
                }
            }
        }
        self.0.asked_for_pictures.fetch_add(1, Ordering::AcqRel);
    }

    fn refresh(&self) -> oneshot::Receiver<()> {
        self.0.refreshed.fetch_add(1, Ordering::AcqRel);
        let (reply, answer) = oneshot::channel();
        if self.0.hold_refresh.load(Ordering::Acquire) {
            if let Ok(mut held) = self.0.held_refresh.lock() {
                held.push(reply);
            }
        } else {
            let _ = reply.send(());
        }
        answer
    }

    fn pages_changed(&self) {}

    fn screens_in_use(&self) -> oneshot::Receiver<bool> {
        let (reply, answer) = oneshot::channel();
        if self.0.hold_screens.load(Ordering::Acquire) {
            if let Ok(mut held) = self.0.held_screens.lock() {
                held.push(reply);
            }
        } else {
            let _ = reply.send(self.0.screens_in_use.load(Ordering::Acquire));
        }
        answer
    }

    fn log(&self, line: &str) {
        if let Ok(mut logged) = self.0.logged.lock() {
            logged.push(line.to_owned());
        }
    }

    fn media_uploaded(&self, _caller: Caller, file: PathBuf, placed: bool) -> oneshot::Receiver<Reply> {
        let (reply, answer) = oneshot::channel();
        let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        if name.starts_with("Slow") {
            self.0.reading.lock().expect("kept").push(reply);
        } else {
            let _ =
                reply.send(Reply::with(format!("Added {name} to the media bin."), serde_json::json!({"name": name})));
        }
        if let Ok(mut uploaded) = self.0.uploaded.lock() {
            uploaded.push((file, placed));
        }
        answer
    }
}

struct Test {
    running: Option<Running>,
    shared: Arc<Shared>,
    cert: crate::remote::cert::Cert,
    port: u16,
    folder: PathBuf,
    fake: Arc<Fake>,
    runtime: tokio::runtime::Runtime,
}

impl Drop for Test {
    fn drop(&mut self) {
        if let Some(thread) = self.running.take().and_then(Running::stop) {
            let _ = thread.join();
        }
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

fn start_test(name: &str) -> Test {
    start_test_with(name, true)
}

/// A server with a password set or not (Remote Control asks for one before it switches on, but
/// the server itself never needs it to let a phone join the room).
fn start_test_with(name: &str, password: bool) -> Test {
    let folder = crate::test_folder::folder().join(format!("sp-remote-server-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let mut store = auth::Store::open(&folder);
    if password {
        store.set_password(auth::hash_password(PASSWORD).expect("hashed")).expect("kept");
    }
    let cert = crate::remote::cert::make(&folder, &crate::remote::cert::Names::now(None), false).expect("certificate");
    let fake = Arc::new(Fake::default());
    let engine = crate::showstate::Engine::new();
    let shared = Shared::new(Arc::new(Mutex::new(store)), Box::new(FakeBackend(fake.clone())), engine);
    let _ = fake.shared.set(Arc::downgrade(&shared));
    let config = Config { bind: IpAddr::from([127, 0, 0, 1]), port: 0, cert: cert.clone() };
    let running = start(config, shared.clone()).expect("listening");
    let port = running.local.port();
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    Test { running: Some(running), shared, cert, port, folder, fake, runtime }
}

impl Test {
    fn host(&self) -> String {
        format!("127.0.0.1:{}", self.port)
    }

    fn origin(&self) -> String {
        format!("https://{}", self.host())
    }

    async fn tls(&self) -> std::io::Result<TlsStream<TcpStream>> {
        self.tls_to("localhost").await
    }

    /// A TLS connection that takes the certificate only if it names `name`, as a browser or a
    /// program checking the name would.
    async fn tls_to(&self, name: &str) -> std::io::Result<TlsStream<TcpStream>> {
        let mut roots = rustls::RootCertStore::empty();
        roots.add(self.cert.chain[0].clone()).map_err(std::io::Error::other)?;
        let mut config =
            rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
                .with_safe_default_protocol_versions()
                .map_err(std::io::Error::other)?
                .with_root_certificates(roots)
                .with_no_client_auth();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        let connector = tokio_rustls::TlsConnector::from(Arc::new(config));
        // Taking little at a time, so that what a page doesn't read stays with the server.
        let tcp = TcpSocket::new_v4()?;
        tcp.set_recv_buffer_size(64 * 1024)?;
        let tcp = tcp.connect(SocketAddr::from(([127, 0, 0, 1], self.port))).await?;
        let name = rustls::pki_types::ServerName::try_from(name).map_err(std::io::Error::other)?.to_owned();
        connector.connect(name, tcp).await
    }

    /// One HTTP request on a connection of its own; the answer, read to its end.
    async fn http(&self, method: &str, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Answer {
        let mut stream = self.tls().await.expect("connected");
        let mut request =
            format!("{method} {path} HTTP/1.1\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
        if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("host")) {
            request.push_str(&format!("Host: {}\r\n", self.host()));
        }
        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str("\r\n");
        stream.write_all(request.as_bytes()).await.expect("sent");
        stream.write_all(body).await.expect("sent");
        stream.flush().await.expect("sent");
        let mut bytes = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(10), stream.read_to_end(&mut bytes)).await;
        Answer::parse(&bytes)
    }

    fn get(&self, path: &str, token: Option<&str>) -> Answer {
        let cookie = token.map(|token| format!("{COOKIE}={token}"));
        let mut headers = Vec::new();
        if let Some(cookie) = &cookie {
            headers.push(("Cookie", cookie.as_str()));
        }
        self.runtime.block_on(self.http("GET", path, &headers, b""))
    }

    fn sign_in(&self, password: &str) -> Answer {
        let origin = self.origin();
        let body = serde_json::json!({"password": password}).to_string();
        self.runtime.block_on(self.http(
            "POST",
            "/api/login",
            &[
                ("Origin", origin.as_str()),
                ("Content-Type", "application/json"),
                ("User-Agent", "Mozilla/5.0 (iPad) Safari/604.1"),
            ],
            body.as_bytes(),
        ))
    }

    fn token(&self) -> String {
        let answer = self.sign_in(PASSWORD);
        assert_eq!(answer.status, 200, "{}", answer.text());
        let cookie = answer.header("set-cookie").expect("a cookie").to_owned();
        for part in ["Secure", "HttpOnly", "SameSite=Strict", "Path=/"] {
            assert!(cookie.contains(part), "{cookie} lacks {part}");
        }
        cookie.strip_prefix(&format!("{COOKIE}=")).and_then(|rest| rest.split(';').next()).expect("token").to_owned()
    }

    async fn socket(
        &self,
        token: &str,
        origin: Option<&str>,
    ) -> Result<WebSocketStream<TlsStream<TcpStream>>, tungstenite::Error> {
        let stream = self.tls().await.map_err(tungstenite::Error::Io)?;
        let mut request = format!("wss://{}/api/ws", self.host()).into_client_request()?;
        if let Some(origin) = origin {
            request.headers_mut().insert("Origin", origin.parse().expect("header"));
        }
        request.headers_mut().insert("Cookie", format!("{COOKIE}={token}").parse().expect("header"));
        tokio_tungstenite::client_async(request, stream).await.map(|(socket, _)| socket)
    }

    /// A program's connection: its token as `Authorization: Bearer`, and no `Origin`.
    async fn bearer_socket(
        &self,
        authorization: &str,
    ) -> Result<WebSocketStream<TlsStream<TcpStream>>, tungstenite::Error> {
        let stream = self.tls().await.map_err(tungstenite::Error::Io)?;
        let mut request = format!("wss://{}/api/ws", self.host()).into_client_request()?;
        request.headers_mut().insert("Authorization", authorization.parse().expect("header"));
        tokio_tungstenite::client_async(request, stream).await.map(|(socket, _)| socket)
    }
}

struct Answer {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Answer {
    fn parse(bytes: &[u8]) -> Answer {
        let split = bytes.windows(4).position(|w| w == b"\r\n\r\n").unwrap_or(bytes.len());
        let head = String::from_utf8_lossy(&bytes[..split]).into_owned();
        let body = bytes.get(split + 4..).unwrap_or_default().to_vec();
        let mut lines = head.lines();
        let status =
            lines.next().and_then(|line| line.split_whitespace().nth(1)).and_then(|s| s.parse().ok()).unwrap_or(0);
        let headers = lines
            .filter_map(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_owned()))
            .collect();
        Answer { status, headers, body }
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(have, _)| have == name).map(|(_, value)| value.as_str())
    }

    fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// A built-in file as the server sends it in a language.
fn sent(path: &str, body: &'static str, language: Language) -> String {
    String::from_utf8(in_language(path, body.as_bytes(), language).0.to_vec()).expect("text")
}

/// A program that offers the post-quantum key exchange first, as rustls and current browsers do,
/// meets the server with it (X25519 and ML-KEM-768 together), over TLS 1.3.
#[test]
fn a_connection_offering_the_post_quantum_key_exchange_is_made_with_it() {
    let test = start_test("post-quantum");
    let stream = test.runtime.block_on(test.tls()).expect("connected");
    let (_, connection) = stream.get_ref();
    assert_eq!(connection.protocol_version(), Some(rustls::ProtocolVersion::TLSv1_3));
    let group = connection.negotiated_key_exchange_group().map(|group| group.name());
    assert_eq!(group, Some(rustls::NamedGroup::X25519MLKEM768));
}

/// The page works out for itself which item Next, Previous and Enter are aimed at. It once opened a
/// playlist's first song whatever was on screen, so Next could put the wrong song on the screens;
/// one fix for it (9602758ea) was then lost the same day when the page was packed again from a
/// design source without it (ee8c5c881). This is a check of the page's text only, since
/// there is no JavaScript engine to run it in here: it says that the lines are there, not that they
/// work. What the page does is checked by `remote-page/sample/remotetest.js` (`checks.py --all`).
#[test]
fn the_pages_open_item_follows_what_is_on_screen() {
    let page = |has: &str, does: &str| {
        assert!(
            APP_JS.contains(has),
            "page/app.js no longer has `{has}`, by which {does}. Without it Next on a phone can put the wrong song on \
             the screens. If the page was packed again, remote-page/src/remote.js lacks this: put it back \
             there (remoteOpen), then run remote-page/bundle.py."
        );
    };
    page("function remoteOpen(why) {", "one function decides the open item");
    page("if (live && !REMOTE.lined) state.openItem = live.id;", "the open item follows the one on screen");
    page("  remoteOpen(all ? 'connected' : '');\n", "it follows with every change the app sends, and on connecting");
    page("state.openItem = key; remoteOpen('opened');\n    return remoteSend(['go',", "a slide tapped opens its item");
    page(
        "const aim = REMOTE.away ? null : aimOf(state.openItem)",
        "Next and Previous are aimed at the open item, and at nothing while a song from outside the playlist is up",
    );
    page(
        "if (REMOTE.left !== remoteItemUp()) REMOTE.lined = false;",
        "an item opened before the connection was lost isn't started again after it",
    );
    page(
        "remoteOpen(switched ? 'switched' : '');",
        "another playlist put in front opens its first song, so Next doesn't go on in the old one's",
    );
    // Nothing else may choose the first song when the open item isn't in the playlist.
    let first_song = "f.items.find(i => i.kind === 'song') || f.items[0]";
    assert!(!APP_JS.contains(first_song), "page/app.js opens the playlist's first song again (`{first_song}`)");
}

#[test]
fn the_page_and_the_sign_in_page_say_the_apps_language_before_anything_else_comes() {
    // The marks the language is written beside are in the files bundled (a new bundle that
    // dropped one would leave the page without its language).
    assert!(APP_JS.contains(REMOTE_MARK), "app.js sets window.SP_REMOTE");
    assert!(LOGIN_JS.contains("\"use strict\";"), "login.js says \"use strict\";");
    for page in [INDEX_HTML, LOGIN_HTML] {
        assert!(page.contains("<html lang=\"en\""), "the page says its language in <html lang>");
    }
    let test = start_test("language");
    let english_tag = test.get("/login", None).header("etag").expect("a tag").to_owned();
    test.shared.set_language(Language::Spanish);
    // Before signing in: the sign-in page and its script.
    let login = test.get("/login", None);
    assert!(login.text().starts_with("<!doctype html>\n<html lang=\"es\">"), "{}", login.text());
    assert_ne!(login.header("etag"), Some(english_tag.as_str()), "a page cached in English is sent again");
    let again = test.runtime.block_on(test.http("GET", "/login", &[("If-None-Match", english_tag.as_str())], b""));
    assert_eq!(again.status, 200);
    let script = test.get("/login.js", None).text();
    assert!(script.contains("\"use strict\";\nwindow.SP_LANGUAGE = \"es\";\n"), "{script}");
    // Set once, by the server (the script itself only reads it).
    assert_eq!(script.matches("window.SP_LANGUAGE = ").count(), 1);
    // Signed in: the page and its script, the language right after window.SP_REMOTE.
    let token = test.token();
    let page = test.get("/", Some(&token)).text();
    assert!(page.contains("<html lang=\"es\" data-look=\"dark\">"), "{page}");
    let script = test.get("/app.js", Some(&token)).text();
    assert!(script.contains("window.SP_REMOTE = true;\nwindow.SP_LANGUAGE = \"es\";\n"));
    assert_eq!(script.len(), APP_JS.len() + "\nwindow.SP_LANGUAGE = \"es\";".len(), "nothing else changes");
    // And back in English, at once.
    test.shared.set_language(Language::English);
    assert!(test.get("/app.js", Some(&token)).text().contains("window.SP_LANGUAGE = \"en\";"));
    assert_eq!(test.get("/login", None).text(), LOGIN_HTML);
}

/// The page shows a reply's warnings where it shows a refusal: a change made but not saved over a
/// song file changed outside SoftPresenter is ok now, with the warning `not_saved`, and its words
/// must still reach the person. Pinned by its words, as nothing here runs the page's script.
#[test]
fn the_page_shows_a_replys_warnings_where_it_shows_a_refusal() {
    assert!(APP_JS.contains("r.warnings.map(w => w && w.text)"), "the page reads a reply's warnings");
    assert!(APP_JS.contains("const says = how ? '' : remoteSays(r); if (says) refuse(says);"), "and shows them");
}

#[test]
fn sign_in_answers_refusals_and_errors_come_in_the_apps_language() {
    let test = start_test("spanish");
    test.shared.set_language(Language::Spanish);
    for _ in 0..3 {
        let answer = test.sign_in("wrong password");
        assert_eq!(answer.status, 401);
        let said: serde_json::Value = serde_json::from_slice(&answer.body).expect("JSON");
        assert_eq!(said["text"], "Esa contraseña no es correcta.");
    }
    let slowed = test.sign_in("wrong password");
    assert_eq!(slowed.status, 429);
    let said: serde_json::Value = serde_json::from_slice(&slowed.body).expect("JSON");
    assert_eq!(said["text"], "Demasiadas contraseñas incorrectas. Inténtalo de nuevo dentro de 1 s.");
    assert_eq!(said["wait"], 1);
    std::thread::sleep(Duration::from_millis(1100));
    let token = test.token();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        next_json(&mut page).await;
        // A refusal by the policy, and the server's own errors.
        let closed = serde_json::json!({"type": "command", "id": 1, "args": ["menu", "Quit"]});
        page.send(tungstenite::Message::text(closed.to_string())).await.expect("sent");
        let refused = next_json(&mut page).await;
        assert_eq!(refused["reply"]["ok"], false);
        assert_eq!(
            refused["reply"]["text"],
            "Elegir en la barra de menús se hace en el ordenador, no desde la página remota."
        );
        page.send(tungstenite::Message::text("not JSON")).await.expect("sent");
        assert_eq!(
            next_json(&mut page).await,
            serde_json::json!({"type": "error", "code": "bad_request", "text": "Eso no es JSON."})
        );
        page.send(tungstenite::Message::text(r#"{"type":"command","id":2,"args":[1]}"#)).await.expect("sent");
        assert_eq!(next_json(&mut page).await["reply"]["text"], "Los args de un comando son una lista de palabras.");
        // In English again as soon as the app is.
        test.shared.set_language(Language::English);
        page.send(tungstenite::Message::text(r#"{"type":"nonsense"}"#)).await.expect("sent");
        assert_eq!(next_json(&mut page).await["text"], "Unknown message: send hello, command or preview.");
    });
}

/// The next text message from a page's socket, as JSON (heartbeats and pictures passed over).
async fn next_json(socket: &mut WebSocketStream<TlsStream<TcpStream>>) -> serde_json::Value {
    serde_json::from_str(&next_text(socket).await).expect("JSON")
}

async fn next_text(socket: &mut WebSocketStream<TlsStream<TcpStream>>) -> String {
    loop {
        let message = tokio::time::timeout(Duration::from_secs(5), socket.next()).await.expect("in time");
        match message.expect("open").expect("a message") {
            tungstenite::Message::Text(text) if !text.contains("\"type\":\"beat\"") => return text.to_string(),
            tungstenite::Message::Close(frame) => panic!("closed: {frame:?}"),
            _ => {}
        }
    }
}

/// How a page's socket was closed: its close code, or `None` if it wasn't.
async fn closed_with(socket: &mut WebSocketStream<TlsStream<TcpStream>>) -> Option<u16> {
    loop {
        match tokio::time::timeout(Duration::from_secs(5), socket.next()).await.ok()? {
            Some(Ok(tungstenite::Message::Close(frame))) => return frame.map(|f| u16::from(f.code)),
            Some(Ok(_)) => {}
            Some(Err(_)) | None => return Some(0),
        }
    }
}

#[test]
fn the_sign_in_page_is_public_and_everything_else_needs_a_device() {
    let test = start_test("public");
    assert_eq!(test.get("/login", None).status, 200);
    assert_eq!(test.get("/login.js", None).status, 200);
    assert_eq!(test.get("/style.css", None).status, 200);
    let root = test.get("/", None);
    assert_eq!(root.status, 303);
    assert_eq!(root.header("location"), Some("/login"));
    assert_eq!(test.get("/app.js", None).status, 401);
    assert_eq!(test.get("/thumb/7f6a1c2e-0000-4000-8000-000000000001/usual/00ff00ff00ff00ff.jpg", None).status, 401);
    assert_eq!(test.get("/", Some("a-token-nobody-was-given")).status, 303);
    // Every answer says what the page may load, and that it may not be framed or sniffed.
    let page = test.get("/login", None);
    let policy = page.header("content-security-policy").expect("a policy");
    assert!(policy.contains("script-src 'self'") && policy.contains("frame-ancestors 'none'"), "{policy}");
    assert!(!policy.contains("unsafe-inline"));
    assert_eq!(page.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(page.header("x-frame-options"), Some("DENY"));
    // The pages themselves never put words in as HTML.
    for script in [LOGIN_JS, APP_JS] {
        assert!(
            !script.contains("innerHTML") && !script.contains("outerHTML") && !script.contains("insertAdjacentHTML")
        );
        assert!(!script.contains("eval("));
    }
    for page in [LOGIN_HTML, INDEX_HTML] {
        assert!(!page.contains("<script>"), "no inline script");
        let handler = page.match_indices(" on").any(|(at, _)| {
            let rest = &page[at + 3..];
            let name: String = rest.chars().take_while(char::is_ascii_lowercase).collect();
            !name.is_empty() && rest[name.len()..].starts_with('=')
        });
        assert!(!handler, "no inline event handlers");
    }
}

/// A browser keeps the SameSite=Strict cookie back when a link on another site is followed, so a
/// remembered phone looks like a new one: `/` is opened anew from this server's own page.
#[test]
fn a_link_on_another_site_opens_the_page_for_a_remembered_phone() {
    let test = start_test("known-by-link");
    let token = test.token();
    let cookie = format!("{COOKIE}={token}");
    let ask = |path: &str, headers: &[(&str, &str)]| test.runtime.block_on(test.http("GET", path, headers, b""));
    // The link, followed: no cookie comes with it. The answer opens `/` again, and nothing else.
    let followed = ask("/", &[("Sec-Fetch-Site", "cross-site")]);
    assert_eq!((followed.status, followed.header("location")), (200, None));
    assert!(followed.text().contains(r#"http-equiv="refresh" content="0;url=/""#), "{}", followed.text());
    assert!(followed.header("set-cookie").is_none());
    assert_eq!(followed.header("cache-control"), Some("no-store"));
    assert_eq!(followed.header("x-frame-options"), Some("DENY"));
    // Asked again from that page: a remembered phone is in, anyone else gets the sign-in page.
    let again = ask("/", &[("Sec-Fetch-Site", "same-origin"), ("Cookie", &cookie)]);
    assert_eq!((again.status, again.text().as_str()), (200, INDEX_HTML));
    for site in ["same-origin", "same-site", "none"] {
        let unknown = ask("/", &[("Sec-Fetch-Site", site)]);
        assert_eq!((unknown.status, unknown.header("location")), (303, Some("/login")), "{site}");
    }
    // Only the page's own address does that: what needs a device stays refused.
    for path in ["/app.js", "/api/v1/now", "/thumb/7f6a1c2e-0000-4000-8000-000000000001/usual/00ff00ff00ff00ff.jpg"] {
        assert_eq!(ask(path, &[("Sec-Fetch-Site", "cross-site")]).status, 401, "{path}");
    }
    // The cookie is as strict as before (`token` looks at it), and with it another site's page
    // still can't open the WebSocket or read the state.
    test.runtime.block_on(async {
        assert!(test.socket(&token, Some("https://evil.example")).await.is_err());
    });
    assert_eq!(ask("/api/v1/now", &[("Sec-Fetch-Site", "cross-site"), ("Cookie", &cookie)]).status, 403);
}

#[test]
fn the_page_and_its_files_are_served_with_their_types_to_the_right_people() {
    let test = start_test("files");
    // Signed out: the page goes to sign-in, its script and fonts are refused, the sign-in
    // page, its script and the style sheet are open.
    let page = test.get("/", None);
    assert_eq!((page.status, page.header("location")), (303, Some("/login")));
    for path in ["/app.js", "/fonts/SoftPresenterSans-Regular.woff2", "/fonts/OFL.txt"] {
        assert_eq!(test.get(path, None).status, 401, "{path} signed out");
    }
    for (path, kind, body) in [
        ("/login", "text/html; charset=utf-8", LOGIN_HTML),
        ("/login.js", "text/javascript; charset=utf-8", LOGIN_JS),
        ("/style.css", "text/css; charset=utf-8", STYLE_CSS),
    ] {
        let open = test.get(path, None);
        assert_eq!((open.status, open.header("content-type")), (200, Some(kind)), "{path}");
        assert_eq!(open.text(), sent(path, body, Language::English), "{path}");
        assert!(open.header("etag").is_some() && open.header("cache-control") == Some("no-cache"), "{path}");
    }
    let token = test.token();
    let cookie = format!("{COOKIE}={token}");
    let page = test.get("/", Some(&token));
    assert_eq!((page.status, page.header("content-type")), (200, Some("text/html; charset=utf-8")));
    assert_eq!(page.text(), INDEX_HTML);
    // Nothing points at the old trial address.
    for (name, text) in [("index", INDEX_HTML), ("app", APP_JS), ("style", STYLE_CSS), ("login", LOGIN_HTML)] {
        assert!(!text.contains("/next/") && !text.contains("\"next/"), "{name} still names /next/");
    }
    // The same policy and headers on every answer, fonts allowed from here only.
    let policy = page.header("content-security-policy").expect("a policy");
    assert!(policy.contains("script-src 'self'") && policy.contains("trusted-types 'none'"), "{policy}");
    assert!(policy.contains("font-src 'self'") && policy.contains("frame-ancestors 'none'"), "{policy}");
    assert_eq!(page.header("x-frame-options"), Some("DENY"));
    let script = test.get("/app.js", Some(&token));
    assert_eq!((script.status, script.header("content-type")), (200, Some("text/javascript; charset=utf-8")));
    assert_eq!(script.text(), sent("/app.js", APP_JS, Language::English));
    // The slide face and its licence: signed-in only, and fetched once (asked again with its
    // tag, a file is not sent again).
    for name in ["Regular", "Bold", "Italic", "BoldItalic"] {
        let path = format!("/fonts/SoftPresenterSans-{name}.woff2");
        let font = test.get(&path, Some(&token));
        assert_eq!((font.status, font.header("content-type")), (200, Some("font/woff2")), "{path}");
        assert!(font.body.starts_with(b"wOF2"), "{path} is a woff2 file");
        assert!(font.header("cache-control") == Some("no-cache"), "{path}");
        let tag = font.header("etag").expect("a tag").to_owned();
        let again =
            test.runtime.block_on(test.http("GET", &path, &[("Cookie", &cookie), ("If-None-Match", &tag)], b""));
        assert_eq!((again.status, again.body.len()), (304, 0), "{path} asked again");
    }
    let licence = test.get("/fonts/OFL.txt", Some(&token));
    assert_eq!((licence.status, licence.header("content-type")), (200, Some("text/plain; charset=utf-8")));
    assert!(licence.text().to_lowercase().contains("open font license"));
    // The interface's faces and their licences are open, like the style sheet, so the sign-in
    // page is set in them too.
    for name in [
        "InterVariable",
        "JetBrainsMono-Regular",
        "JetBrainsMono-Medium",
        "JetBrainsMono-Bold",
        "JetBrainsMono-ExtraBold",
    ] {
        let path = format!("/fonts/{name}.woff2");
        let font = test.get(&path, None);
        assert_eq!((font.status, font.header("content-type")), (200, Some("font/woff2")), "{path}");
        assert!(font.body.starts_with(b"wOF2"), "{path} is a woff2 file");
    }
    for path in ["/fonts/Inter-LICENSE.txt", "/fonts/JetBrainsMono-OFL.txt"] {
        let licence = test.get(path, None);
        assert_eq!(
            (licence.status, licence.header("content-type")),
            (200, Some("text/plain; charset=utf-8")),
            "{path}"
        );
        assert!(licence.text().to_lowercase().contains("open font license"), "{path}");
    }
    // Every font the style sheet names is served.
    for (at, _) in STYLE_CSS.match_indices("url('fonts/") {
        let name = &STYLE_CSS[at + "url('fonts/".len()..];
        let path = format!("/fonts/{}", &name[..name.find('\'').expect("a closed url")]);
        assert_eq!(test.get(&path, Some(&token)).status, 200, "{path}, named in style.css");
    }
    // Only these names; nothing is found by a path.
    for path in
        ["/fonts/other.woff2", "/fonts/..%2fapp.js", "/fonts/%2e%2e/app.js", "/fonts/a/b", "/fonts", "/index.html"]
    {
        let answer = test.get(path, Some(&token));
        assert!(matches!(answer.status, 400 | 404), "{path}: {}", answer.status);
    }
    // Only a read: a page is not posted to.
    let posted = test.runtime.block_on(test.http("POST", "/app.js", &[("Cookie", &cookie)], b"{}"));
    assert_eq!(posted.status, 405);
    // Host is checked here as everywhere.
    let wrong = test.runtime.block_on(test.http("GET", "/", &[("Host", "evil.example"), ("Cookie", &cookie)], b""));
    assert_eq!(wrong.status, 421);
}

#[test]
fn the_old_trial_address_sends_a_bookmark_to_the_same_file_at_the_root() {
    let test = start_test("moved");
    let token = test.token();
    let cookie = format!("{COOKIE}={token}");
    for (from, to) in [
        ("/next/", "/"),
        ("/next/app.js", "/app.js"),
        ("/next/style.css", "/style.css"),
        ("/next/fonts/SoftPresenterSans-Bold.woff2", "/fonts/SoftPresenterSans-Bold.woff2"),
        ("/next/fonts/OFL.txt", "/fonts/OFL.txt"),
        ("/next/fonts/InterVariable.woff2", "/fonts/InterVariable.woff2"),
    ] {
        // Signed in or not, the same answer; the new address does the signing-in check.
        for cookies in [None, Some(cookie.as_str())] {
            let headers: Vec<(&str, &str)> = cookies.map(|c| ("Cookie", c)).into_iter().collect();
            let answer = test.runtime.block_on(test.http("GET", from, &headers, b""));
            assert_eq!((answer.status, answer.header("location")), (307, Some(to)), "{from}");
            assert!(answer.header("content-security-policy").is_some());
        }
    }
    // A redirect is never made from the request's own text.
    for path in ["/next/other.js", "/next//evil.example", "/next/%2f%2fevil.example", "/next/fonts/%2e%2e", "/next"] {
        let answer = test.get(path, Some(&token));
        assert!(matches!(answer.status, 400 | 404) && answer.header("location").is_none(), "{path}: {}", answer.status);
    }
    // Host is checked here too.
    let wrong = test.runtime.block_on(test.http("GET", "/next/", &[("Host", "evil.example")], b""));
    assert_eq!(wrong.status, 421);
}

#[test]
fn a_wrong_password_is_refused_and_slowed_and_the_right_one_remembers_the_device() {
    let test = start_test("passwords");
    for _ in 0..3 {
        let answer = test.sign_in("wrong password");
        assert_eq!(answer.status, 401, "{}", answer.text());
        assert!(answer.header("set-cookie").is_none());
    }
    // The fourth wrong one in a row must wait, and says how long.
    let slowed = test.sign_in("wrong password");
    assert_eq!(slowed.status, 429);
    assert_eq!(slowed.header("retry-after"), Some("1"));
    // While it waits, even the right password isn't looked at.
    assert_eq!(test.sign_in(PASSWORD).status, 429);
    std::thread::sleep(Duration::from_millis(1100));
    let token = test.token();
    assert_eq!(test.get("/", Some(&token)).status, 200);
    assert_eq!(test.get("/app.js", Some(&token)).status, 200);
    let devices = test.shared.store.lock().unwrap().saved.devices.clone();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].name, "Safari on an iPad");
    assert_ne!(devices[0].token, token, "only the token's hash is kept");
}

/// A page disconnected while something of its own is still on its way hears why all the same: it
/// would connect again by itself otherwise.
#[test]
fn a_page_disconnected_while_it_is_sending_still_hears_why() {
    let test = start_test("close-heard");
    let token = test.token();
    let id = test.shared.store.lock().unwrap().device_of(&token).expect("remembered").id.clone();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        assert_eq!(next_json(&mut page).await["type"], "snapshot");
        test.shared.sign_out(&id);
        // The page hasn't read the close yet, and what it sends reaches the app after it.
        for _ in 0..3 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            let _ = page.send(tungstenite::Message::Pong(Default::default())).await;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(closed_with(&mut page).await, Some(close::SIGNED_OUT));
    });
}

/// A page disconnected while its network was silent never hears it, and connects again by itself
/// once the network is back. It is told then, and only it: not another page of the same device, nor
/// the page itself once somebody has loaded it again or pressed Connect Again.
#[test]
fn a_page_disconnected_in_a_silence_is_told_when_it_connects_again_by_itself() {
    let test = start_test("told-later");
    let token = test.token();
    test.runtime.block_on(async {
        let hello = async |page: Option<&str>| {
            let mut socket = test.socket(&token, Some(&test.origin())).await.expect("connected");
            let mut hello = serde_json::json!({"type": "hello"});
            if let Some(page) = page {
                hello["page"] = page.into();
            }
            socket.send(tungstenite::Message::text(hello.to_string())).await.expect("sent");
            socket
        };
        let mut silent = hello(Some("one")).await;
        assert_eq!(next_json(&mut silent).await["type"], "snapshot");
        test.shared.disconnect(test.shared.pages()[0].id);
        // Nothing of it reaches the page, which connects again before the app has given up on the
        // old connection, or after.
        for wait in [Duration::from_millis(100), CLOSE_WITHIN + Duration::from_millis(500)] {
            tokio::time::sleep(wait).await;
            let again = hello(Some("one")).await;
            tokio::time::sleep(Duration::from_millis(200)).await;
            assert!(test.shared.pages().is_empty(), "it is not let in");
            // Not read either: it still doesn't know.
            drop(again);
        }
        for (page, whose) in [(Some("two"), "another page, or the same loaded again"), (None, "one that doesn't say")] {
            let mut other = hello(page).await;
            assert_eq!(next_json(&mut other).await["type"], "snapshot", "{whose}");
        }
        let mut again = hello(Some("one")).await;
        assert_eq!(closed_with(&mut again).await, Some(close::DISCONNECTED));
        // Its answer to that goes out as it reads on; it has been told now.
        let _ = again.next().await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(test.shared.disconnected.lock().unwrap().is_empty(), "forgotten once told");
        assert_eq!(next_json(&mut hello(Some("one")).await).await["type"], "snapshot");
    });
}

/// A page that asks whether its connection lives is answered with the number it asked with, before
/// its hello and after, and while a command it sent waits for the app.
#[test]
fn a_page_asking_for_a_beat_is_answered_without_the_app() {
    let test = start_test("beat");
    let token = test.token();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        for (ask, id) in [
            (r#"{"type":"beat","id":7}"#, serde_json::json!(7)),
            (r#"{"type":"beat"}"#, serde_json::Value::Null),
            (r#"{"type":"beat","id":"long"}"#, serde_json::Value::Null),
        ] {
            page.send(tungstenite::Message::text(ask)).await.expect("sent");
            // next_json passes beats over, and here the beat is the answer.
            let beat = tokio::time::timeout(Duration::from_secs(5), page.next()).await.expect("in time");
            let beat = beat.expect("open").expect("a message").into_text().expect("text");
            let beat: serde_json::Value = serde_json::from_str(&beat).expect("JSON");
            assert_eq!((&beat["type"], &beat["id"]), (&"beat".into(), &id), "{ask}");
            assert!(beat["now"].as_u64().is_some_and(|now| now > 0));
        }
        assert!(test.fake.commands.lock().unwrap().is_empty(), "the app is asked nothing");
    });
}

/// A page that connects again by itself takes its old connection's place at once, however often a
/// phone is locked and unlocked with nothing heard of its old connections. Another tab of the device,
/// a page that gives no name, and another device giving the same name all stay.
#[test]
fn a_page_that_connects_again_takes_its_old_connections_place() {
    let test = start_test("again");
    let (token, other_token) = (test.token(), test.token());
    let device = |token: &str| test.shared.store.lock().unwrap().device_of(token).expect("remembered").id.clone();
    assert_ne!(device(&token), device(&other_token));
    test.runtime.block_on(async {
        let hello = async |token: &str, page: Option<&str>| {
            let mut socket = test.socket(token, Some(&test.origin())).await.expect("connected");
            let mut hello = serde_json::json!({"type": "hello"});
            if let Some(page) = page {
                hello["page"] = page.into();
            }
            socket.send(tungstenite::Message::text(hello.to_string())).await.expect("sent");
            assert_eq!(next_json(&mut socket).await["type"], "snapshot");
            socket
        };
        let (mut tab, mut unnamed) = (hello(&token, Some("two")).await, hello(&token, None).await);
        let mut other = hello(&other_token, Some("one")).await;
        // More of them than a device may have pages. None is read, as a locked phone reads none.
        let mut old = Vec::new();
        for _ in 0..=MOST_PAGES_A_DEVICE {
            old.push(hello(&token, Some("one")).await);
            assert_eq!(test.shared.pages().len(), 4, "listed once");
            assert_eq!(test.shared.pages.lock().unwrap().len(), 4, "its old place is free at once");
        }
        let mut live = old.pop().expect("the last");
        for page in &mut old {
            assert_eq!(closed_with(page).await, Some(close::REPLACED));
        }
        for page in [&mut live, &mut tab, &mut unnamed, &mut other] {
            let status = serde_json::json!({"type": "command", "id": 1, "args": ["status"]});
            page.send(tungstenite::Message::text(status.to_string())).await.expect("sent");
            assert_eq!(next_json(page).await["reply"]["ok"], true);
        }
        // No name is none, not one that pages share.
        let mut nameless = hello(&other_token, Some("")).await;
        let _second = hello(&other_token, Some("")).await;
        assert!(tokio::time::timeout(Duration::from_millis(300), closed_with(&mut nameless)).await.is_err());
        // Disconnected at the computer, the page is gone, and its tab stays.
        let whose = device(&token);
        let row = |name: &str| {
            let pages = test.shared.pages.lock().unwrap();
            let of = |c: &&Connected| c.page.device == whose && c.called.as_deref() == Some(name);
            pages.iter().find(of).map(|c| c.page.id)
        };
        test.shared.disconnect(row("one").expect("listed"));
        assert_eq!(closed_with(&mut live).await, Some(close::DISCONNECTED));
        assert!(row("two").is_some());
    });
}

/// The same for a page whose network took nothing while it was disconnected: the app was still
/// writing to it, and gave that up.
#[test]
fn a_page_disconnected_while_a_write_to_it_is_stuck_still_hears_why() {
    let test = start_test("close-stuck");
    let token = test.token();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        assert_eq!(next_json(&mut page).await["type"], "snapshot");
        // More than the network holds, and the page reads none of it.
        let stuck = Instant::now();
        test.shared.engine.publish([("library", format!("\"{}\"", "x".repeat(3 * 1024 * 1024)))]);
        tokio::time::sleep(Duration::from_millis(300)).await;
        test.shared.engine.publish([("live", r#"{"slide":"after"}"#.to_owned())]);
        tokio::time::sleep(Duration::from_millis(300)).await;
        let id = test.shared.pages()[0].id;
        test.shared.disconnect(id);
        // It reads again just after the app has given up writing.
        tokio::time::sleep_until((stuck + WRITE_WITHIN + Duration::from_millis(300)).into()).await;
        let code = loop {
            match tokio::time::timeout(Duration::from_secs(5), page.next()).await.expect("in time") {
                Some(Ok(tungstenite::Message::Close(frame))) => break frame.map(|frame| u16::from(frame.code)),
                Some(Ok(tungstenite::Message::Text(text))) => {
                    assert!(!text.contains("after"), "the write before it was never stuck: this shows nothing");
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => break None,
            }
        };
        assert_eq!(code, Some(close::DISCONNECTED));
    });
}

#[test]
fn a_forgotten_device_or_a_new_password_is_refused_at_once_even_on_an_open_page() {
    let test = start_test("revoked");
    let token = test.token();
    let other = test.token();
    let id = test.shared.store.lock().unwrap().device_of(&token).expect("remembered").id.clone();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        assert_eq!(next_json(&mut page).await["type"], "snapshot");
        // Forgotten in Settings: its open page closes, signed out, and its token is refused.
        test.shared.store.lock().unwrap().forget(&id).expect("saved");
        test.shared.sign_out(&id);
        assert_eq!(closed_with(&mut page).await, Some(close::SIGNED_OUT));
    });
    assert_eq!(test.get("/", Some(&token)).status, 303);
    assert!(test.runtime.block_on(test.socket(&token, Some(&test.origin()))).is_err());
    // The other device is still let in, until a new password forgets every device.
    assert_eq!(test.get("/", Some(&other)).status, 200);
    test.runtime.block_on(async {
        let mut page = test.socket(&other, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        next_json(&mut page).await;
        test.shared.store.lock().unwrap().set_password(auth::hash_password("a new password").unwrap()).unwrap();
        test.shared.sign_out_all();
        assert_eq!(closed_with(&mut page).await, Some(close::SIGNED_OUT));
    });
    assert_eq!(test.get("/", Some(&other)).status, 303);
    assert_eq!(test.sign_in(PASSWORD).status, 401, "the old password is gone too");
}

#[test]
fn host_and_origin_are_checked() {
    let test = start_test("host");
    let token = test.token();
    // Another name pointed at this computer (DNS rebinding) is refused, signed in or not.
    let cookie = format!("{COOKIE}={token}");
    let rebound = test.runtime.block_on(test.http("GET", "/", &[("Host", "evil.example"), ("Cookie", &cookie)], b""));
    assert_eq!(rebound.status, 421);
    let other_port = test.runtime.block_on(test.http("GET", "/", &[("Host", "127.0.0.1:1"), ("Cookie", &cookie)], b""));
    assert_eq!(other_port.status, 421);
    let named = format!("localhost:{}", test.port);
    assert_eq!(test.runtime.block_on(test.http("GET", "/", &[("Host", &named), ("Cookie", &cookie)], b"")).status, 200);
    // A sign-in from another site's page, or with no Origin at all, is refused.
    let body = br#"{"password":"right password"}"#;
    for origin in [Some("https://evil.example"), Some("http://127.0.0.1"), None] {
        let mut headers = vec![("Content-Type", "application/json")];
        if let Some(origin) = origin {
            headers.push(("Origin", origin));
        }
        let answer = test.runtime.block_on(test.http("POST", "/api/login", &headers, body));
        assert_eq!(answer.status, 403, "{origin:?}");
    }
    // A form post (no JSON) is refused even from the right page.
    let origin = test.origin();
    let form = test.runtime.block_on(test.http(
        "POST",
        "/api/login",
        &[("Origin", &origin), ("Content-Type", "application/x-www-form-urlencoded")],
        b"password=right+password",
    ));
    assert_eq!(form.status, 415);
    // The WebSocket needs this server's Origin.
    test.runtime.block_on(async {
        assert!(test.socket(&token, None).await.is_err());
        assert!(test.socket(&token, Some("https://evil.example")).await.is_err());
        assert!(test.socket(&token, Some(&test.origin())).await.is_ok());
    });
}

#[test]
fn no_file_is_served_by_a_path_from_a_request() {
    let test = start_test("paths");
    let token = test.token();
    for path in [
        "/../../etc/passwd",
        "/%2e%2e/%2e%2e/etc/passwd",
        "/static/../Cargo.toml",
        "/login/../../etc/hosts",
        "/thumb/../../etc/passwd",
        "/thumb/not-a-uuid/usual/00ff.jpg",
        "/thumb/7f6a1c2e-0000-4000-8000-000000000001/usual/..%2f..%2fetc.jpg",
        "/thumb/7f6a1c2e-0000-4000-8000-000000000001/usual/00ff.png",
        "/app.js/../../secret",
        "/settings.json",
        "/cert.der",
        "/key.der",
    ] {
        let answer = test.get(path, Some(&token));
        assert!(matches!(answer.status, 400 | 404), "{path}: {}", answer.status);
        assert!(!answer.text().contains("root:") && !answer.text().contains("argon2"), "{path}");
    }
}

#[test]
fn a_slide_picture_is_drawn_once_and_kept_with_its_look() {
    let test = start_test("pictures");
    let token = test.token();
    let path = "/thumb/7f6a1c2e-0000-4000-8000-000000000001/usual/00ff00ff00ff00ff.jpg";
    let first = test.get(path, Some(&token));
    assert_eq!(first.status, 200);
    assert_eq!(first.header("content-type"), Some("image/jpeg"));
    assert_eq!(&first.body[..2], &[0xFF, 0xD8], "a JPEG");
    assert_eq!(first.header("etag"), Some("\"00ff00ff00ff00ff\""));
    assert!(first.header("cache-control").is_some_and(|c| c.contains("immutable")));
    let again = test.get(path, Some(&token));
    assert_eq!(again.body, first.body);
    assert_eq!(test.fake.drawn.load(Ordering::Acquire), 1, "drawn once, then kept");
    // An address with an old or made-up look draws nothing: it is sent on to the current one.
    for made_up in ["0000000000000001", "ffffffffffffffffffffffffffffffff", "a"] {
        let stale = test.get(&format!("/thumb/7f6a1c2e-0000-4000-8000-000000000001/usual/{made_up}.jpg"), Some(&token));
        assert_eq!(stale.status, 307, "{made_up}");
        assert_eq!(
            stale.header("location"),
            Some("/thumb/7f6a1c2e-0000-4000-8000-000000000001/usual/00ff00ff00ff00ff.jpg")
        );
        assert_eq!(stale.header("cache-control"), Some("no-store"));
    }
    assert_eq!(test.fake.drawn.load(Ordering::Acquire), 1, "nothing drawn for a look that isn't current");
    // No such slide.
    assert_eq!(test.get("/thumb/00000000-0000-0000-0000-000000000000/usual/00ff.jpg", Some(&token)).status, 404);
}

/// A slide at a click is a picture of its own, apart from the whole slide's; a click it doesn't have is sent on.
#[test]
fn a_page_gets_the_picture_at_the_click_it_asks_for() {
    let test = start_test("clicks");
    let token = test.token();
    let at = |click: &str| picture_of(1).replace(".jpg", &format!("{click}.jpg"));
    for (drawn, click) in (1..).zip(["0002", "0001", ""]) {
        let answer = test.get(&at(click), Some(&token));
        assert_eq!((answer.status, test.fake.drawn.load(Ordering::Acquire)), (200, drawn), "{click}");
        assert_eq!(answer.header("etag"), Some(format!("\"00ff00ff00ff00ff{click}\"").as_str()));
    }
    let made_up = test.get(&at("ffff"), Some(&token));
    assert_eq!((made_up.status, made_up.header("location")), (307, Some(at("0002").as_str())));
    assert_eq!(test.fake.drawn.load(Ordering::Acquire), 3, "nothing drawn for it");
}

fn picture_of(slide: u128) -> String {
    format!("/thumb/{}/usual/00ff00ff00ff00ff.jpg", Uuid::from_u128(slide))
}

/// Five phones that open the same song ask for the same picture: it is drawn once for all, however long the
/// graphics take, and nobody who signs in meanwhile waits for them.
#[test]
fn pages_that_ask_for_the_same_picture_are_answered_by_one_drawing() {
    let test = start_test("one-drawing");
    let cookie = format!("{COOKIE}={}", test.token());
    test.fake.graphics_stuck.store(true, Ordering::Release);
    let (path, headers) = (picture_of(1), [("Cookie", cookie.as_str())]);
    let asked = futures_util::future::join_all((0..5).map(|_| test.http("GET", &path, &headers, b"")));
    let signs_in = async {
        while test.fake.asked_for_pictures.load(Ordering::Acquire) < 5 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        let headers = [("Origin", test.origin()), ("Content-Type", "application/json".to_owned())];
        let headers = headers.each_ref().map(|(name, value)| (*name, value.as_str()));
        let body = format!(r#"{{"password":"{PASSWORD}"}}"#);
        let signed = test.http("POST", "/api/login", &headers, body.as_bytes()).await;
        test.fake.graphics_stuck.store(false, Ordering::Release);
        signed.status
    };
    let (answers, signed) = test.runtime.block_on(async { tokio::join!(asked, signs_in) });
    assert_eq!(signed, 200);
    assert!(answers.iter().all(|answer| answer.status == 200 && answer.body.starts_with(&[0xFF, 0xD8])));
    assert_eq!(test.fake.drawn.load(Ordering::Acquire), 1);
}

/// What there was no time for comes when asked for again, what failed is asked for in a minute, and one with
/// too much on it no more. Files that never come hold up nobody else's picture.
#[test]
fn a_page_is_told_whether_and_when_to_ask_for_a_picture_again() {
    let test = start_test("ask-again");
    let token = test.token();
    let how = |slide, how| test.fake.how.lock().unwrap().insert(Uuid::from_u128(slide), how);
    let told = |slide| {
        let answer = test.get(&picture_of(slide), Some(&token));
        (answer.status, answer.header("retry-after").map(str::to_owned))
    };
    how(1, How::NotCome(sp_render::PaintError::TooHeavy));
    how(2, How::NotCome(sp_render::PaintError::Failed("a buffer".to_owned())));
    how(3, How::NotCome(sp_render::PaintError::NotNow("slow".to_owned())));
    for _ in 0..2 {
        assert_eq!(told(1), (422, None));
        assert_eq!(told(2), (503, Some("60".to_owned())));
    }
    (4..=5).for_each(|slide| drop(how(slide, How::Reading)));
    let cookie = format!("{COOKIE}={token}");
    let headers = [("Cookie", cookie.as_str())];
    let began = Instant::now();
    let paths = [3, 4, 5].map(picture_of);
    let (late, another) = test.runtime.block_on(async {
        let late = futures_util::future::join_all(paths.iter().map(|path| test.http("GET", path, &headers, b"")));
        let another = async {
            tokio::time::sleep(Duration::from_millis(200)).await;
            let answer = test.http("GET", &picture_of(6), &headers, b"").await;
            (answer.status, began.elapsed())
        };
        tokio::join!(late, another)
    });
    assert!(another.0 == 200 && another.1 < pictures::ANSWER_WITHIN, "{another:?}");
    assert!(late.iter().all(|answer| answer.status == 503 && answer.header("retry-after") == Some("2")));
    assert!(began.elapsed() >= pictures::ANSWER_WITHIN && began.elapsed() < pictures::PICTURE_WITHIN);
    how(3, How::Drawn);
    assert_eq!(told(3), (200, None), "it comes when asked for again");
}

#[test]
fn a_page_gets_a_snapshot_then_the_changes_and_catches_up_after_reconnecting() {
    let test = start_test("state");
    let token = test.token();
    let publish = |parts: &[(&str, &str)]| {
        test.shared.engine.publish(parts.iter().map(|(name, json)| (*name, (*json).to_owned())))
    };
    publish(&[("live", r#"{"slide":1}"#), ("timers", "[]"), ("playlist", r#"{"name":"Sunday"}"#)]);
    let (epoch, had) = test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        let snapshot = next_json(&mut page).await;
        assert_eq!(snapshot["type"], "snapshot");
        assert_eq!(snapshot["parts"]["live"]["slide"], 1);
        assert_eq!(snapshot["parts"]["playlist"]["name"], "Sunday");
        assert_eq!(snapshot["you"]["role"], "control");
        assert_eq!(snapshot["you"]["device"], "Safari on an iPad");
        assert!(snapshot["now"].as_u64().is_some_and(|now| now > 1_700_000_000_000));
        let version = snapshot["version"].as_u64().expect("a version");
        // A change sends only the part that changed, with the next version.
        publish(&[("live", r#"{"slide":2}"#), ("timers", "[]"), ("playlist", r#"{"name":"Sunday"}"#)]);
        let change = next_json(&mut page).await;
        assert_eq!(change["type"], "change");
        assert_eq!(change["version"].as_u64(), Some(version + 1));
        assert_eq!(change["parts"].as_object().map(|parts| parts.len()), Some(1));
        assert_eq!(change["parts"]["live"]["slide"], 2);
        // Publishing the same again sends nothing.
        publish(&[("live", r#"{"slide":2}"#), ("timers", "[]"), ("playlist", r#"{"name":"Sunday"}"#)]);
        assert!(tokio::time::timeout(Duration::from_millis(300), next_text(&mut page)).await.is_err());
        (snapshot["epoch"].as_str().unwrap().to_owned(), version + 1)
    });
    // While the page is away, two parts change; coming back it is sent just those.
    publish(&[("live", r#"{"slide":3}"#), ("timers", "[1]"), ("playlist", r#"{"name":"Sunday"}"#)]);
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let hello = serde_json::json!({"type": "hello", "resume": {"epoch": epoch, "version": had}});
        page.send(tungstenite::Message::text(hello.to_string())).await.expect("sent");
        let caught_up = next_json(&mut page).await;
        assert_eq!(caught_up["type"], "change");
        let parts = caught_up["parts"].as_object().expect("parts");
        assert_eq!(parts.keys().collect::<Vec<_>>(), ["live", "timers"]);
        // From another start (or too far ahead): a snapshot.
        let mut stale = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let hello = serde_json::json!({"type": "hello", "resume": {"epoch": "another", "version": 1}});
        stale.send(tungstenite::Message::text(hello.to_string())).await.expect("sent");
        assert_eq!(next_json(&mut stale).await["type"], "snapshot");
    });
    assert!(test.fake.refreshed.load(Ordering::Acquire) >= 3, "the app is asked for a fresh state at each hello");
}

/// The app is told which state a page had when it pressed something: what it has received, not
/// what was sent to it.
#[test]
fn a_command_says_which_state_its_page_had() {
    let test = start_test("seen");
    let token = test.token();
    let publish =
        |slide: u32| test.shared.engine.publish([("live", format!(r#"{{"slide":{slide}}}"#))]).expect("a new version");
    let next = |id: u32| {
        tungstenite::Message::text(serde_json::json!({"type": "command", "id": id, "args": ["next"]}).to_string())
    };
    // Reads until nothing more comes, answering the pings as any browser does.
    async fn read_all(page: &mut WebSocketStream<TlsStream<TcpStream>>) {
        while tokio::time::timeout(Duration::from_millis(300), page.next()).await.is_ok() {}
    }
    let first = publish(1);
    let (epoch, last) = test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        let epoch = next_json(&mut page).await["epoch"].as_str().expect("an epoch").to_owned();
        read_all(&mut page).await;
        // A change it hasn't read when it presses.
        let second = publish(2);
        tokio::time::sleep(Duration::from_millis(200)).await;
        page.send(next(1)).await.expect("sent");
        read_all(&mut page).await;
        page.send(next(2)).await.expect("sent");
        read_all(&mut page).await;
        assert_eq!(*test.fake.seen.lock().unwrap(), [Some(first), Some(second)]);
        (epoch, second)
    });
    // It comes back saying what it had, and presses before it reads what it missed.
    publish(3);
    test.fake.seen.lock().unwrap().clear();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let hello = serde_json::json!({"type": "hello", "resume": {"epoch": epoch, "version": last}});
        page.send(tungstenite::Message::text(hello.to_string())).await.expect("sent");
        page.send(next(1)).await.expect("sent");
        read_all(&mut page).await;
        // One that comes with nothing, and presses at once: what it has isn't known.
        let mut new = test.socket(&token, Some(&test.origin())).await.expect("connected");
        new.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        new.send(next(1)).await.expect("sent");
        read_all(&mut new).await;
        assert_eq!(*test.fake.seen.lock().unwrap(), [Some(last), None]);
    });
}

/// A phone whose Wi-Fi went silent delivers what was pressed meanwhile once it is back. Told when
/// each was pressed, the server lets none of it reach the app that is older than [`LATE_AFTER`].
#[test]
fn a_command_pressed_too_long_ago_never_reaches_the_app() {
    let test = start_test("late");
    let token = test.token();
    let command = |id: u32, args: &[&str], sent: serde_json::Value| {
        serde_json::json!({"type": "command", "id": id, "args": args, "sent": sent}).to_string()
    };
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let limit = u64::try_from(LATE_AFTER.as_millis()).expect("ms");
        // Next, Clear and Next, held up on their way for ten seconds.
        for (id, word) in [(1, "next"), (2, "clear"), (3, "next")] {
            let at = now_ms();
            page.send(tungstenite::Message::text(command(id, &[word], (at - 10_000).into()))).await.expect("sent");
            let reply = next_json(&mut page).await;
            assert_eq!((&reply["type"], &reply["id"]), (&"reply".into(), &id.into()));
            assert_eq!(
                (&reply["reply"]["ok"], &reply["reply"]["data"]["late"]),
                (&false.into(), &true.into()),
                "{reply}"
            );
            assert_eq!(reply["reply"]["text"], "That came too late, so nothing changed.");
            assert!((at..=now_ms()).contains(&reply["now"].as_u64().expect("the clock now")), "{reply}");
        }
        assert_eq!(*test.fake.commands.lock().unwrap(), Vec::<Vec<String>>::new());
        // In time, though the network is slow; from ahead of this clock; and not said, or said in
        // a way that isn't a time, as programs that know nothing of it send.
        for (id, sent) in [
            (4, now_ms().into()),
            (5, (now_ms() - limit / 2).into()),
            (6, (now_ms() + 3_600_000).into()),
            (7, serde_json::Value::Null),
            (8, "yesterday".into()),
            (9, (-5).into()),
            (10, 12.5.into()),
            (11, u64::MAX.into()),
        ] {
            page.send(tungstenite::Message::text(command(id, &["next"], sent))).await.expect("sent");
            let reply = next_json(&mut page).await;
            assert_eq!((&reply["id"], &reply["reply"]["ok"]), (&id.into(), &true.into()), "{reply}");
        }
        assert_eq!(test.fake.commands.lock().unwrap().len(), 8);
        // A time that is right lets nothing by that is refused without it.
        page.send(tungstenite::Message::text(command(12, &["remote", "off"], now_ms().into()))).await.expect("sent");
        let closed = next_json(&mut page).await;
        assert_eq!(
            (&closed["reply"]["ok"], &closed["reply"]["data"]["late"]),
            (&false.into(), &serde_json::Value::Null)
        );
        // One too old that is refused anyway is told why it is, not that it came late.
        page.send(tungstenite::Message::text(command(13, &["remote", "off"], 1.into()))).await.expect("sent");
        assert_eq!(next_json(&mut page).await["reply"]["text"], closed["reply"]["text"]);
        assert_eq!(test.fake.commands.lock().unwrap().len(), 8);
    });
}

/// The age is taken as a command is read, not once the app has got to it: a press in time that
/// waits in a busy app for longer than the limit is carried out, and answered.
#[test]
fn a_press_in_time_is_not_too_late_because_the_app_is_busy() {
    let test = start_test("busy");
    let token = test.token();
    *test.fake.answers_after.lock().unwrap() = LATE_AFTER + Duration::from_secs(1);
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let next = serde_json::json!({"type": "command", "id": 1, "args": ["next"], "sent": now_ms()});
        page.send(tungstenite::Message::text(next.to_string())).await.expect("sent");
        let began = Instant::now();
        let reply = next_json(&mut page).await;
        assert!(began.elapsed() > LATE_AFTER, "it waited: {reply}");
        assert_eq!(reply["reply"]["ok"], true, "{reply}");
    });
    assert_eq!(test.fake.commands.lock().unwrap().len(), 1);
}

/// Nor because the server itself had to wait: the devices' list is held while it is written, and a
/// failing disk can take seconds over that.
#[test]
fn a_press_in_time_is_not_too_late_because_the_devices_are_being_written() {
    let test = start_test("slow-disk");
    let token = test.token();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let (held, holds) = std::sync::mpsc::channel();
        let shared = test.shared.clone();
        let writing = std::thread::spawn(move || {
            let _store = shared.store.lock().unwrap();
            held.send(()).expect("told");
            std::thread::sleep(LATE_AFTER + Duration::from_millis(700));
        });
        holds.recv().expect("held");
        let next = serde_json::json!({"type": "command", "id": 1, "args": ["next"], "sent": now_ms()});
        page.send(tungstenite::Message::text(next.to_string())).await.expect("sent");
        let began = Instant::now();
        let reply = next_json(&mut page).await;
        assert!(began.elapsed() > LATE_AFTER, "it waited: {reply}");
        assert_eq!(reply["reply"]["ok"], true, "{reply}");
        writing.join().expect("written");
    });
}

/// With as many commands waiting for a busy app as a page may have, one more is refused, but not a
/// Clear: taking something off the screens is never held back by what waits before it.
#[test]
fn a_clear_is_taken_whatever_else_of_the_page_waits() {
    let test = start_test("clear-taken");
    let token = test.token();
    *test.fake.answers_after.lock().unwrap() = Duration::from_secs(1);
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let sent: [&[&str]; 8] = [
            &["next"],
            &["next"],
            &["next"],
            &["next"],
            &["next"],
            &["clear", "all"],
            &["message", "hide"],
            &["stage", "message", "clear"],
        ];
        for (id, args) in sent.iter().enumerate() {
            let command = serde_json::json!({"type": "command", "id": id, "args": args, "sent": now_ms()});
            page.send(tungstenite::Message::text(command.to_string())).await.expect("sent");
        }
        let mut refused = Vec::new();
        for _ in sent {
            let reply = next_json(&mut page).await;
            if reply["reply"]["ok"] != true {
                refused.push(reply["id"].as_u64().expect("its id"));
            }
        }
        assert_eq!(refused, [4], "only the fifth Next");
    });
}

/// Hide the Words takes something off the screens as a Clear does, in words or by its id; showing
/// them again doesn't.
#[test]
fn hide_the_words_counts_as_a_clear_and_show_again_does_not() {
    for (command, clears) in [
        (serde_json::json!({"type": "command", "args": ["words", "hide"]}), true),
        (serde_json::json!({"type": "command", "cmd": "words.hide"}), true),
        (serde_json::json!({"type": "command", "args": ["words", "show"]}), false),
        (serde_json::json!({"type": "command", "cmd": "words.show"}), false),
    ] {
        assert_eq!(is_clear(&command), clears, "{command}");
    }
}

/// Nor is a Clear refused for how much was sent before it, by its page or by all of them
/// together, in words or by its id; Next is, straight after. Clears have a limit of their own.
#[test]
fn a_clear_is_taken_whatever_was_sent_before_it() {
    let test = start_test("clear-limits");
    let token = test.token();
    test.runtime.block_on(async {
        let clears = [
            serde_json::json!({"args": ["clear", "all"]}),
            serde_json::json!({"args": ["prop", "hide"]}),
            serde_json::json!({"cmd": "message.hide"}),
            serde_json::json!({"cmd": "stage.message-clear"}),
        ];
        let next = serde_json::json!({"args": ["next"]});
        for (which, shared) in [("the page's own limit", false), ("every page's together", true)] {
            let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
            if shared {
                *test.shared.commands.lock().unwrap() = Bucket::new(0.0, 0.0);
            } else {
                for _ in 0..60 {
                    page.send(tungstenite::Message::text(r#"{"type":"preview","on":false}"#)).await.expect("sent");
                }
            }
            // (Of two Nexts the first may still get the last place.)
            for (id, command) in [&next, &next].into_iter().chain(&clears).enumerate() {
                let mut command = command.clone();
                command["type"] = "command".into();
                command["id"] = id.into();
                page.send(tungstenite::Message::text(command.to_string())).await.expect("sent");
                let reply = next_json(&mut page).await;
                assert_eq!(reply["id"], id);
                if id > 0 {
                    assert_eq!(reply["reply"]["ok"], id > 1, "{which}: {reply}");
                }
            }
            // Without end they aren't let in either.
            let mut refused = 0;
            for id in 0..200 {
                let command = serde_json::json!({"type": "command", "id": id, "args": ["clear"]});
                page.send(tungstenite::Message::text(command.to_string())).await.expect("sent");
                refused += u32::from(next_json(&mut page).await["reply"]["ok"] == false);
            }
            assert!(refused > 0, "{which}");
        }
    });
}

/// The computer's clock set forward by an hour makes a page's next press look an hour old. The
/// refusal says what the clock says now, so the press after it is right.
#[test]
fn a_clock_set_forward_costs_a_page_one_press() {
    let test = start_test("clock");
    let token = test.token();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let next = |id: u32, sent: u64| {
            let command = serde_json::json!({"type": "command", "id": id, "args": ["next"], "sent": sent});
            tungstenite::Message::text(command.to_string())
        };
        // What the page knows of the clock, from before it was set.
        page.send(next(1, now_ms() - 3_600_000)).await.expect("sent");
        let late = next_json(&mut page).await;
        assert_eq!(late["reply"]["data"]["late"], true, "{late}");
        page.send(next(2, late["now"].as_u64().expect("the clock now"))).await.expect("sent");
        assert_eq!(next_json(&mut page).await["reply"]["ok"], true);
    });
}

#[test]
fn a_page_that_has_answered_is_behind_when_it_stops_and_one_that_never_did_is_not_guessed_at() {
    let mut seen = Seen { version: Some(3), ..Seen::default() };
    assert!(seen.ping(Some(4)).is_none(), "nothing on screen changed");
    seen.ask = true;
    assert!(seen.ping(None).is_none(), "it has been sent nothing");
    assert!(seen.ping(Some(4)).is_some());
    seen.ask = true;
    assert!(seen.ping(Some(5)).is_none(), "one at a time");
    assert_eq!(seen.now(), Some(3));
    seen.pong(&9_u64.to_be_bytes());
    assert_eq!(seen.now(), Some(3), "not an answer to an empty ping");
    // Only what it said on coming back is known of it, and it never answers.
    seen.waiting = Instant::now().checked_sub(SEEN_WITHIN);
    assert_eq!(seen.now(), None);
    seen.pong(b"");
    assert_eq!(seen.now(), Some(4), "not 5: that went out after the ping");
    assert!(seen.waiting.is_some(), "5 is still to be asked about");
    seen.pong(b"");
    assert_eq!(seen.now(), Some(4), "nothing was asked");
    assert!(seen.ping(Some(5)).is_some());
    // It has answered, and has been silent for as long as a page may be: it is behind.
    seen.waiting = Instant::now().checked_sub(SILENT_FOR);
    assert_eq!(seen.now(), Some(4));
    seen.pong(b"");
    assert_eq!((seen.now(), seen.waiting), (Some(5), None));
}

/// Older Chrome writes a ping's bytes over the end of the message before it ([`Seen`]).
#[test]
fn the_pings_a_page_is_sent_are_empty_and_the_last_change_is_asked_about() {
    let test = start_test("pings");
    let token = test.token();
    let publish =
        |slide: u32| test.shared.engine.publish([("live", format!(r#"{{"slide":{slide}}}"#))]).expect("a new version");
    publish(1);
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        // Several changes before any answer, then the answers.
        let mut last = 0;
        for slide in 2..6 {
            last = publish(slide);
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        let mut pings = 0;
        while let Ok(Some(message)) = tokio::time::timeout(Duration::from_millis(400), page.next()).await {
            if let tungstenite::Message::Ping(bytes) = message.expect("a message") {
                assert!(bytes.is_empty(), "a ping with {bytes:?} in it");
                pings += 1;
            }
        }
        assert_eq!(pings, 2, "one while the changes went out, and one after them");
        let next = r#"{"type":"command","id":1,"args":["next"]}"#;
        page.send(tungstenite::Message::text(next)).await.expect("sent");
        while tokio::time::timeout(Duration::from_millis(300), page.next()).await.is_ok() {}
        assert_eq!(*test.fake.seen.lock().unwrap(), [Some(last)]);
    });
}

#[test]
fn a_page_asks_for_parts_and_events_and_catches_up_on_the_events_it_missed() {
    let test = start_test("events");
    let token = test.token();
    let engine = test.shared.engine.clone();
    let publish = |parts: &[(&str, &str)]| engine.publish(parts.iter().map(|(name, json)| (*name, (*json).to_owned())));
    let say = |event: &str, n: u64| engine.emit(event, serde_json::json!({"n": n}), &crate::showstate::Who::Clock);
    publish(&[("live", r#"{"slide":1}"#), ("timers", "[]"), ("now", r#"{"slide":1}"#)]);
    say("slide.changed", 0);
    let (epoch, version, seq) = test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        // A page that asks for nothing is sent every part and no events (as the app's own page).
        page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        let snapshot = next_json(&mut page).await;
        assert_eq!(snapshot["api"], 1);
        assert_eq!(snapshot["seq"], 1, "the last event before it");
        assert_eq!(snapshot["parts"].as_object().map(|parts| parts.len()), Some(3));
        say("slide.changed", 1);
        assert!(
            tokio::time::timeout(Duration::from_millis(300), next_text(&mut page)).await.is_err(),
            "no events unasked"
        );
        // It asks for one part and the slide events: a snapshot of that part, then the events.
        let subscribe = serde_json::json!({"type": "subscribe", "parts": ["now"], "events": ["slide.*"]});
        assert!(engine.reads("bin"), "it named no parts: it reads them all");
        page.send(tungstenite::Message::text(subscribe.to_string())).await.expect("sent");
        let snapshot = next_json(&mut page).await;
        assert_eq!(snapshot["type"], "snapshot");
        assert_eq!(snapshot["parts"].as_object().unwrap().keys().collect::<Vec<_>>(), ["now"]);
        assert_eq!(snapshot["seq"], 2);
        assert!(engine.reads("now") && !engine.reads("bin"), "the bin is made for nobody now");
        say("timer.zero", 2);
        say("slide.changed", 3);
        let event = next_json(&mut page).await;
        assert_eq!(
            (event["type"].as_str(), event["event"].as_str(), event["seq"].as_u64()),
            (Some("event"), Some("slide.changed"), Some(4))
        );
        assert_eq!(event["by"]["kind"], "clock");
        assert_eq!(event["data"]["n"], 3);
        // A part it didn't ask for changes: nothing is sent; one it asked for: only that one.
        publish(&[("live", r#"{"slide":2}"#), ("timers", "[]"), ("now", r#"{"slide":1}"#)]);
        assert!(tokio::time::timeout(Duration::from_millis(300), next_text(&mut page)).await.is_err());
        publish(&[("live", r#"{"slide":2}"#), ("timers", "[]"), ("now", r#"{"slide":2}"#)]);
        let change = next_json(&mut page).await;
        assert_eq!(change["parts"].as_object().unwrap().keys().collect::<Vec<_>>(), ["now"]);
        // Asking for what can't be read is refused, and what it asked for before stays.
        let bad = serde_json::json!({"type": "subscribe", "events": ["Slide changed"]});
        page.send(tungstenite::Message::text(bad.to_string())).await.expect("sent");
        assert_eq!(next_json(&mut page).await["type"], "error");
        // A part nothing read meanwhile may be from long ago: the app publishes it anew first, until
        // it has published it for a reader.
        let refreshed = test.fake.refreshed.load(Ordering::Acquire);
        for (parts, asked) in [(["now", "timers"], 0), (["now", "bin"], 1), (["now", "bin"], 1)] {
            let subscribe = serde_json::json!({"type": "subscribe", "parts": parts, "events": ["slide.*"]});
            page.send(tungstenite::Message::text(subscribe.to_string())).await.expect("sent");
            assert_eq!(next_json(&mut page).await["type"], "snapshot");
            assert_eq!(test.fake.refreshed.load(Ordering::Acquire), refreshed + asked, "{parts:?}");
            engine.went_through(&crate::remote::state::SLOW_PARTS);
        }
        (snapshot["epoch"].as_str().unwrap().to_owned(), change["version"].as_u64().unwrap(), 4)
    });
    // Away, it misses two slide events and a timer's; back, saying its seq, it is sent the parts
    // that changed and the events it asked for, in order.
    publish(&[("live", r#"{"slide":3}"#), ("timers", "[]"), ("now", r#"{"slide":3}"#)]);
    say("slide.changed", 5);
    say("timer.zero", 6);
    say("item.changed", 7);
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let hello = serde_json::json!({"type": "hello", "parts": ["now"], "events": ["slide.*", "item.changed"],
            "resume": {"epoch": epoch, "version": version, "seq": seq}});
        page.send(tungstenite::Message::text(hello.to_string())).await.expect("sent");
        let change = next_json(&mut page).await;
        assert_eq!(change["type"], "change");
        assert_eq!(change["parts"].as_object().unwrap().keys().collect::<Vec<_>>(), ["now"]);
        let missed: Vec<(String, u64)> = [next_json(&mut page).await, next_json(&mut page).await]
            .iter()
            .map(|event| (event["event"].as_str().unwrap().to_owned(), event["seq"].as_u64().unwrap()))
            .collect();
        assert_eq!(missed, [("slide.changed".to_owned(), 5), ("item.changed".to_owned(), 7)]);
    });
    // Coming back after more events than are kept: a snapshot, from the seq it has to go on from.
    for n in 0..=crate::showstate::KEPT_EVENTS as u64 {
        say("value.changed", n);
    }
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let hello = serde_json::json!({"type": "hello", "events": ["*"],
            "resume": {"epoch": epoch, "version": version, "seq": 7}});
        page.send(tungstenite::Message::text(hello.to_string())).await.expect("sent");
        let snapshot = next_json(&mut page).await;
        assert_eq!(snapshot["type"], "snapshot");
        assert_eq!(snapshot["seq"].as_u64(), Some(8 + crate::showstate::KEPT_EVENTS as u64));
    });
}

#[test]
fn commands_come_back_as_the_same_reply_sp_gets_and_closed_ones_never_reach_the_app() {
    let test = start_test("commands");
    let token = test.token();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        next_json(&mut page).await;
        let command = serde_json::json!({"type": "command", "id": 7, "args": ["next", "--aim", "2"]});
        page.send(tungstenite::Message::text(command.to_string())).await.expect("sent");
        let text = next_text(&mut page).await;
        // Byte for byte what the control socket writes for the same reply.
        let args: Vec<String> = ["next", "--aim", "2"].iter().map(|s| (*s).to_owned()).collect();
        let sp = serde_json::to_string(&answer_for(&args)).expect("written");
        assert_eq!(text, format!("{{\"type\":\"reply\",\"id\":7,\"reply\":{sp}}}"));
        // A closed command is refused in words, and the app never hears of it.
        let closed = serde_json::json!({"type": "command", "id": "q", "args": ["menu", "Quit"]});
        page.send(tungstenite::Message::text(closed.to_string())).await.expect("sent");
        let refused = next_json(&mut page).await;
        assert_eq!(refused["id"], "q");
        assert_eq!(refused["reply"]["ok"], false);
        assert!(refused["reply"]["text"].as_str().is_some_and(|t| t.contains("computer")), "{refused}");
        for args in [r#"["song","import","/etc/hosts"]"#, r#"["remote","off"]"#, r#"["status","--wait","5"]"#] {
            let closed = format!(r#"{{"type":"command","id":1,"args":{args}}}"#);
            page.send(tungstenite::Message::text(closed)).await.expect("sent");
            assert_eq!(next_json(&mut page).await["reply"]["ok"], false, "{args}");
        }
        // A command without an id, or with args that aren't words, is told so.
        page.send(tungstenite::Message::text(r#"{"type":"command","args":["next"]}"#)).await.expect("sent");
        assert_eq!(next_json(&mut page).await["type"], "error");
        page.send(tungstenite::Message::text(r#"{"type":"command","id":2,"args":[1,2]}"#)).await.expect("sent");
        assert_eq!(next_json(&mut page).await["reply"]["ok"], false);
    });
    let commands = test.fake.commands.lock().unwrap().clone();
    assert_eq!(commands, vec![vec!["next".to_owned(), "--aim".to_owned(), "2".to_owned()]]);
}

#[test]
fn expects_are_limited_per_page() {
    let mut page = ExpectLimit::default();
    let mut other_page = ExpectLimit::default();
    let now = Instant::now();
    for _ in 0..10 {
        assert!(page.take(now));
    }
    let almost = now + Duration::from_millis(999);
    assert!(!page.take(almost));
    assert!(other_page.take(almost));
    let next_second = now + Duration::from_secs(1);
    assert!(page.take(next_second));
}

#[test]
fn a_malformed_expect_is_refused_before_the_app() {
    use serde_json::json;

    let test = start_test("command-expect");
    let token = test.token();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let send = |id, expect| json!({"type": "command", "id": id, "args": ["next"], "expect": expect});
        for (id, expect) in [
            (1, json!(41)),
            (2, json!({"version": "41", "parts": ["playlist"]})),
            (3, json!({"version": 41, "parts": vec!["playlist"; 17]})),
            (4, json!({"version": 41, "parts": ["é".repeat(17)]})),
            (5, json!(null)),
            (6, json!({"version": 41, "parts": [1]})),
        ] {
            page.send(tungstenite::Message::text(send(id, expect).to_string())).await.expect("sent");
            let reply = next_json(&mut page).await;
            assert_eq!(reply["type"], "reply");
            assert_eq!(reply["id"], id);
            assert_eq!(reply["reply"]["ok"], false);
            assert_eq!(
                reply["reply"]["text"],
                "A command's expect needs a version and a list of up to 16 part names, each at most 32 bytes."
            );
        }
        assert!(test.fake.commands.lock().unwrap().is_empty());

        let expect = json!({"version": 41, "epoch": "this-start", "parts": ["playlist", "live"]});
        page.send(tungstenite::Message::text(send(7, expect).to_string())).await.expect("sent");
        let reply = next_json(&mut page).await;
        assert_eq!(reply["id"], 7);
        assert_eq!(reply["reply"]["ok"], true);
    });

    let (code, _) = test.shared.open_pairing(Role::Buttons).expect("opened");
    let paired = test.pair(&code, "Buttons");
    assert_eq!(paired.status, 200);
    let paired = said(&paired);
    let token = paired["token"].as_str().expect("a token");
    test.runtime.block_on(async {
        let mut buttons = test.socket(token, Some(&test.origin())).await.expect("connected");
        let command = json!({
            "type": "command", "id": 8, "args": ["next"], "expect": {"version": 41, "parts": ["playlist"]}
        });
        buttons.send(tungstenite::Message::text(command.to_string())).await.expect("sent");
        let refused = next_json(&mut buttons).await;
        assert_eq!(refused["id"], 8);
        assert_eq!(refused["reply"]["ok"], false);
        assert_eq!(refused["reply"]["text"], "A device paired to run the show can't use expect.");
    });
    assert_eq!(*test.fake.commands.lock().unwrap(), [vec!["next".to_owned()]]);
    assert_eq!(
        *test.fake.expects.lock().unwrap(),
        [Expect {
            version: 41,
            epoch: Some("this-start".to_owned()),
            parts: vec!["playlist".to_owned(), "live".to_owned()]
        }]
    );
}

/// A command's `if_rev` of the wrong shape is refused by the server (`bad_request`), and the app
/// never sees it; one of the right shape is passed on as sent, for the app to compare.
#[test]
fn an_if_rev_of_the_wrong_shape_is_refused_before_the_app() {
    use serde_json::json;

    let test = start_test("command-if-rev");
    let token = test.token();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let send = |id, if_rev| json!({"type": "command", "id": id, "args": ["next"], "if_rev": if_rev});
        for (id, if_rev) in [(1, json!(["song:a"])), (2, json!({"song:a": 7})), (3, json!({"song:a": ""}))] {
            page.send(tungstenite::Message::text(send(id, if_rev).to_string())).await.expect("sent");
            let reply = next_json(&mut page).await;
            assert_eq!(reply["id"], id);
            assert_eq!(reply["reply"]["ok"], false, "{reply}");
            assert_eq!(reply["reply"]["code"], "bad_request", "{reply}");
        }
        assert!(test.fake.commands.lock().unwrap().is_empty());
        let good = json!({"song:0e9a": "0123456789abcdef"});
        page.send(tungstenite::Message::text(send(4, good.clone()).to_string())).await.expect("sent");
        let reply = next_json(&mut page).await;
        assert_eq!((reply["id"].clone(), reply["reply"]["ok"].clone()), (json!(4), json!(true)), "{reply}");
        assert_eq!(*test.fake.if_revs.lock().unwrap(), [Some(good)]);
    });
}

/// A page's command in the structured form reaches the app as the row's words, as typed words
/// do; one of the wrong shape is refused by the server, naming the param, and the app never sees
/// it; a secret is never a page's, and never said back; a dry run is passed on as one.
#[test]
fn a_structured_command_reaches_the_app_as_its_rows_words() {
    use serde_json::json;

    let test = start_test("command-structured");
    let token = test.token();
    test.runtime.block_on(async {
        // The snapshot says the server takes them, so a page may send them.
        let mut reader = test.socket(&token, Some(&test.origin())).await.expect("connected");
        reader.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        let snapshot = next_json(&mut reader).await;
        assert_eq!(snapshot["type"], "snapshot");
        assert_eq!(snapshot["takes"], json!(["cmd", "dry_run"]), "{snapshot}");
        drop(reader);
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let messages = [
            (1, json!({"cmd": "playlist.go", "params": {"item": 2, "in": "Sunday"}}), None, None),
            (2, json!({"cmd": "next", "dry_run": true}), None, None),
            (3, json!({"cmd": "go", "params": {}}), Some("usage"), Some("song")),
            (4, json!({"cmd": "go", "params": {"song": "x", "colour": "red"}}), Some("usage"), Some("colour")),
            (5, json!({"cmd": "no.such"}), Some("unknown_command"), Some("cmd")),
            (6, json!({"cmd": "next", "args": ["next"]}), Some("bad_request"), None),
            (7, json!({"args": ["next"], "params": {}}), Some("bad_request"), None),
            (8, json!({"cmd": "next", "dry_run": "yes"}), Some("bad_request"), None),
            (
                9,
                json!({"cmd": "remote.password", "params": {"password": "hunter2"}}),
                Some("refused_here"),
                Some("password"),
            ),
        ];
        for (id, mut message, code, param) in messages {
            message["type"] = json!("command");
            message["id"] = json!(id);
            page.send(tungstenite::Message::text(message.to_string())).await.expect("sent");
            let reply = next_json(&mut page).await;
            assert_eq!(reply["id"], id, "{reply}");
            assert_eq!(reply["reply"]["ok"], code.is_none(), "{reply}");
            assert_eq!(reply["reply"]["code"].as_str(), code, "{reply}");
            if code.is_some() {
                assert_eq!(reply["reply"]["data"]["param"].as_str(), param, "{reply}");
            }
            assert!(!reply.to_string().contains("hunter2"), "{reply}");
        }
    });
    assert_eq!(
        *test.fake.commands.lock().unwrap(),
        [
            vec!["playlist".to_owned(), "go".to_owned(), "2".to_owned(), "in".to_owned(), "Sunday".to_owned()],
            vec!["next".to_owned()]
        ]
    );
    assert_eq!(*test.fake.dry_runs.lock().unwrap(), [false, true]);
}

#[test]
fn a_disconnected_page_stops_counting_before_its_socket_closes() {
    let test = start_test("disconnect");
    let token = test.token();
    let device = test.shared.store.lock().unwrap().device_of(&token).expect("remembered").id.clone();
    let caller = Caller {
        client: 1,
        device,
        name: "Page".to_owned(),
        ip: IpAddr::from([127, 0, 0, 1]),
        role: Role::Control,
        via: policy::Via::Password,
        seen: None,
    };
    let kick = Arc::new(Kick::default());
    // Hold the registration here so the socket's asynchronous cleanup cannot win the race.
    let registered = register(&test.shared, &caller, kick.clone()).expect("registered");
    assert_eq!(test.shared.page_count(), 1);
    assert_eq!(test.shared.pages()[0].id, caller.client);
    test.shared.disconnect(caller.client);
    assert_eq!(kick.code.load(Ordering::Acquire), close::DISCONNECTED);
    assert_eq!(test.shared.page_count(), 0);
    assert!(test.shared.pages().is_empty());
    assert!(test.shared.remembered(&caller.device));
    drop(registered);
    assert_eq!(test.shared.page_count(), 0);
}

#[test]
fn switching_off_closes_every_page_and_stops_listening() {
    let mut test = start_test("off");
    let token = test.token();
    let port = test.port;
    let running = test.running.take().expect("running");
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        next_json(&mut page).await;
        let thread = running.stop().expect("its thread");
        assert_eq!(closed_with(&mut page).await, Some(close::SWITCHED_OFF));
        tokio::task::spawn_blocking(move || thread.join()).await.expect("joined").expect("ended");
    });
    // Nothing listens on the port any more.
    assert!(
        std::net::TcpStream::connect_timeout(&SocketAddr::from(([127, 0, 0, 1], port)), Duration::from_secs(1))
            .is_err()
    );
}

#[test]
fn signing_in_without_a_password_set_returns_conflict() {
    let test = start_test("no-password");
    test.shared.store.lock().unwrap().saved.password = None;
    let answer = test.sign_in(PASSWORD);
    assert_eq!(answer.status, 409, "{}", answer.text());
    let reply = said(&answer);
    assert_eq!(reply["ok"], false);
    assert_eq!(reply["text"], "No password is set: set one in Settings › Phone remote.");
    // A room box has no Settings window.
    assert_eq!(no_password(true), "No password is set: set one at the box with sp remote password.");
}

#[test]
fn credential_body_read_errors_are_bad_requests_unless_too_long() {
    let test = start_test("credential-body");
    let local = SocketAddr::from(([127, 0, 0, 1], test.port));
    test.runtime.block_on(async {
        for path in ["/api/login", "/api/pair", "/api/join"] {
            let broken = Body::from_stream(futures_util::stream::iter([
                Ok(Bytes::from_static(b"{")),
                Err(std::io::Error::other("body read failed")),
            ]));
            for (body, status) in [
                (broken, StatusCode::BAD_REQUEST),
                (Body::from(vec![b' '; MOST_LOGIN_BYTES]), StatusCode::BAD_REQUEST),
                (Body::from(vec![b' '; MOST_LOGIN_BYTES + 1]), StatusCode::PAYLOAD_TOO_LARGE),
            ] {
                let request = axum::http::Request::builder()
                    .method(Method::POST)
                    .uri(path)
                    .header(header::HOST, test.host())
                    .header(header::ORIGIN, test.origin())
                    .header(header::CONTENT_TYPE, "application/json")
                    .extension(Conn { local, peer: local })
                    .body(body)
                    .expect("request");
                let answer = tower::ServiceExt::oneshot(router(test.shared.clone()), request).await.expect("response");
                assert_eq!(answer.status(), status, "{path}");
            }
        }
    });
}

/// A sign-in, a pairing or a sign-out is answered once its body has come, even one refused
/// whatever is in it: answered before, the connection was cut off with the body unread, and the
/// answer could be lost.
#[test]
fn a_request_refused_whatever_its_body_says_is_answered_after_the_body() {
    let test = start_test("refused-after-body");
    let now = Instant::now();
    for _ in 0..10 {
        test.shared.guard.lock().unwrap().wrong(IpAddr::from([127, 0, 0, 1]), now);
    }
    let body = r#"{"password":"x"}"#;
    test.runtime.block_on(async {
        for (path, status) in [("/api/login", 429), ("/api/pair", 429), ("/api/logout", 401)] {
            let mut stream = test.tls().await.expect("connected");
            let head = format!(
                "POST {path} HTTP/1.1\r\nHost: {}\r\nOrigin: {}\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n",
                test.host(),
                test.origin(),
                body.len()
            );
            stream.write_all(head.as_bytes()).await.expect("sent");
            stream.flush().await.expect("sent");
            let mut bytes = vec![0; 1];
            let early = tokio::time::timeout(Duration::from_millis(500), stream.read_exact(&mut bytes)).await;
            assert!(early.is_err(), "{path} was answered before its body came");
            stream.write_all(body.as_bytes()).await.expect("sent");
            stream.flush().await.expect("sent");
            bytes.clear();
            let _ = tokio::time::timeout(Duration::from_secs(10), stream.read_to_end(&mut bytes)).await;
            assert_eq!(Answer::parse(&bytes).status, status, "{path}");
        }
    });
}

#[test]
fn commands_work_before_hello() {
    let test = start_test("before-hello");
    let token = test.token();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let command = r#"{"type":"command","id":1,"args":["status"]}"#;
        page.send(tungstenite::Message::text(command)).await.expect("sent");
        let reply = next_json(&mut page).await;
        assert_eq!(reply["type"], "reply");
        assert_eq!(reply["id"], 1);
        assert_eq!(reply["reply"]["ok"], true);
        assert_eq!(*test.fake.commands.lock().unwrap(), [vec!["status".to_owned()]]);
        assert_eq!(test.fake.refreshed.load(Ordering::Acquire), 0);
    });
}

#[test]
fn limits_hold() {
    let test = start_test("limits");
    let token = test.token();
    // A sign-in longer than a few kilobytes isn't read.
    let origin = test.origin();
    let long = format!(r#"{{"password":"{}"}}"#, "x".repeat(MOST_LOGIN_BYTES * 2));
    let answer = test.runtime.block_on(test.http(
        "POST",
        "/api/login",
        &[("Origin", &origin), ("Content-Type", "application/json")],
        long.as_bytes(),
    ));
    assert_eq!(answer.status, 413);
    test.runtime.block_on(async {
        // A message past the limit closes the page.
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let big = format!(r#"{{"type":"command","id":1,"args":["{}"]}}"#, "x".repeat(MOST_MESSAGE_BYTES + 10));
        let _ = page.send(tungstenite::Message::text(big)).await;
        assert!(closed_with(&mut page).await.is_some());
        drop(page);
        tokio::time::sleep(Duration::from_millis(300)).await;
        // One device has at most a few pages open at once.
        let mut pages = Vec::new();
        for _ in 0..MOST_PAGES_A_DEVICE {
            let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
            page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
            next_json(&mut page).await;
            pages.push(page);
        }
        let Err(tungstenite::Error::Http(answer)) = test.socket(&token, Some(&test.origin())).await else {
            panic!("expected an HTTP refusal for the extra page");
        };
        assert_eq!(answer.status().as_u16(), 503);
        assert_eq!(answer.headers().get("retry-after").and_then(|h| h.to_str().ok()), Some("5"));
        // Commands past twenty a second (forty at once) are refused, not queued without end.
        let page = &mut pages[0];
        let mut refused = 0;
        for id in 0..60 {
            let command = serde_json::json!({"type": "command", "id": id, "args": ["status"]});
            page.send(tungstenite::Message::text(command.to_string())).await.expect("sent");
        }
        for _ in 0..60 {
            let reply = next_json(page).await;
            if reply["reply"]["ok"] == false {
                refused += 1;
            }
        }
        assert!(refused >= 10, "{refused} refused");
    });
    // A connection that never finishes its TLS handshake is let go.
    let mut idle = std::net::TcpStream::connect(("127.0.0.1", test.port)).expect("connected");
    idle.set_read_timeout(Some(HANDSHAKE_WITHIN + Duration::from_secs(5))).unwrap();
    let mut byte = [0u8; 1];
    let read = std::io::Read::read(&mut idle, &mut byte);
    assert!(matches!(read, Ok(0) | Err(_)), "closed by the server");
}

/// The next binary message from a page's socket (text passed over).
async fn next_binary(socket: &mut WebSocketStream<TlsStream<TcpStream>>) -> Vec<u8> {
    loop {
        let message = tokio::time::timeout(Duration::from_secs(5), socket.next()).await.expect("in time");
        match message.expect("open").expect("a message") {
            tungstenite::Message::Binary(bytes) => return bytes.to_vec(),
            tungstenite::Message::Close(frame) => panic!("closed: {frame:?}"),
            _ => {}
        }
    }
}

#[test]
fn the_live_preview_reaches_every_page_watching_and_is_never_read_for_nobody() {
    let test = start_test("preview");
    let token = test.token();
    let reads = Arc::new(AtomicUsize::new(0));
    let counted = reads.clone();
    test.shared.set_preview_read(Some(Arc::new(move || {
        counted.fetch_add(1, Ordering::AcqRel);
        Some(Rgba { width: 16, height: 9, pixels: vec![200; 16 * 9 * 4] })
    })));
    // With nobody watching, a new picture is never read back.
    test.shared.preview_drawn(1);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(reads.load(Ordering::Acquire), 0);
    test.runtime.block_on(async {
        let mut first = test.socket(&token, Some(&test.origin())).await.expect("connected");
        first.send(tungstenite::Message::text(r#"{"type":"hello","preview":true}"#)).await.expect("sent");
        let frame = next_binary(&mut first).await;
        assert_eq!(frame[0], 1, "tagged as the live preview");
        assert_eq!(&frame[1..3], &[0xFF, 0xD8], "a JPEG");
        // A second page on the same still picture gets it too, at once, without another read.
        let mut second = test.socket(&token, Some(&test.origin())).await.expect("connected");
        second.send(tungstenite::Message::text(r#"{"type":"hello","preview":true}"#)).await.expect("sent");
        assert_eq!(next_binary(&mut second).await, frame);
        assert_eq!(reads.load(Ordering::Acquire), 1);
        // A new picture drawn reaches both, read once.
        tokio::time::sleep(PREVIEW_EVERY).await;
        test.shared.preview_drawn(2);
        assert_eq!(next_binary(&mut first).await[0], 1);
        assert_eq!(next_binary(&mut second).await[0], 1);
        assert_eq!(reads.load(Ordering::Acquire), 2);
    });
}

/// One picture is on its way to a page at a time: the next goes when the page has answered the
/// ping behind the last, it is the newest there is, and a reply doesn't wait for either.
#[test]
fn the_next_live_preview_waits_until_the_page_has_the_last() {
    let test = start_test("preview-one");
    let token = test.token();
    let shade = Arc::new(AtomicUsize::new(10));
    let read = shade.clone();
    test.shared.set_preview_read(Some(Arc::new(move || {
        let shade = read.load(Ordering::Acquire) as u8;
        Some(Rgba { width: 16, height: 9, pixels: vec![shade; 16 * 9 * 4] })
    })));
    let picture = |shade: u8| {
        let jpeg = jpeg(&Rgba { width: 16, height: 9, pixels: vec![shade; 16 * 9 * 4] }, 72).expect("a JPEG");
        [&[1], jpeg.as_slice()].concat()
    };
    test.runtime.block_on(async {
        // (This socket answers a ping when it is read the next time.)
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello","preview":true}"#)).await.expect("sent");
        assert_eq!(next_binary(&mut page).await, picture(10));
        // Not read any further, so its ping isn't answered yet. Three more are drawn meanwhile.
        for next in [60, 120, 200] {
            shade.store(next, Ordering::Release);
            test.shared.preview_drawn(next as u64);
            tokio::time::sleep(PREVIEW_EVERY * 2).await;
        }
        // Read again, the page answers, and is sent the last of the three, not all.
        assert_eq!(next_binary(&mut page).await, picture(200));
    });
}

/// With pictures and changes going out together every ping is still empty (older Chrome would write
/// its bytes over the picture, [`Seen`]), and what the page has is known to the last change.
#[test]
fn the_pings_behind_pictures_are_empty_and_the_last_change_is_asked_about() {
    let test = start_test("preview-pings");
    let token = test.token();
    test.shared.set_preview_read(Some(Arc::new(|| Some(Rgba { width: 16, height: 9, pixels: vec![200; 16 * 9 * 4] }))));
    let publish =
        |slide: u32| test.shared.engine.publish([("live", format!(r#"{{"slide":{slide}}}"#))]).expect("a new version");
    // Reads until nothing comes for so many milliseconds, answering each ping as it reads on.
    async fn read(page: &mut WebSocketStream<TlsStream<TcpStream>>, quiet: u64, pictures: &mut u32) {
        while let Ok(Some(message)) = tokio::time::timeout(Duration::from_millis(quiet), page.next()).await {
            match message.expect("a message") {
                tungstenite::Message::Ping(bytes) => assert!(bytes.is_empty(), "a ping with {bytes:?} in it"),
                tungstenite::Message::Binary(_) => *pictures += 1,
                _ => {}
            }
        }
    }
    publish(1);
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello","preview":true}"#)).await.expect("sent");
        let (mut last, mut pictures) = (0, 0);
        for round in 1..5 {
            // Not read, so not answered, while two pictures and two changes are made.
            for step in 0..2 {
                test.shared.preview_drawn(round * 10 + step);
                last = publish(round as u32 * 10 + step as u32);
                tokio::time::sleep(PREVIEW_EVERY).await;
            }
            read(&mut page, 5, &mut pictures).await;
        }
        read(&mut page, 400, &mut pictures).await;
        assert!(pictures > 1, "{pictures} pictures");
        page.send(tungstenite::Message::text(r#"{"type":"command","id":1,"args":["next"]}"#)).await.expect("sent");
        while tokio::time::timeout(Duration::from_millis(300), page.next()).await.is_ok() {}
        assert_eq!(*test.fake.seen.lock().unwrap(), [Some(last)]);
    });
}

/// Pictures and changes share one ping at a time, so a browser that answers only the newest of
/// several, as it may, has none to pass over. The next picture may go once it is answered, whichever it went out
/// behind; and all the same after a while to a page that never answers.
#[test]
fn a_picture_waits_for_the_one_ping_on_its_way() {
    // Behind a picture, then a change goes out: no second ping, and the answer is for the version
    // before it.
    let mut seen = Seen::default();
    assert!(seen.picture_sent(Some(4)).is_some());
    seen.ask = true;
    assert!(seen.ping(Some(5)).is_none(), "one at a time");
    seen.pong(&4_u64.to_be_bytes());
    assert!(seen.picture_waits.is_some(), "not an answer to an empty ping");
    seen.pong(b"");
    assert_eq!((seen.now(), seen.picture_waits), (Some(4), None));
    // Behind a change: a picture waits for its answer too, and then may go.
    assert!(seen.ping(Some(5)).is_some());
    assert!(seen.picture_waits.is_some());
    seen.pong(b"");
    assert_eq!((seen.now(), seen.picture_waits), (Some(5), None));
    // Never answered: given up on, the next goes without another ping, and the one after waits again.
    assert!(seen.picture_sent(Some(5)).is_some());
    seen.picture_waits = None;
    assert!(seen.picture_sent(Some(6)).is_none());
    assert!(seen.picture_waits.is_some());
    // Answered at last: that says no more than what went out before that ping.
    seen.pong(b"");
    assert_eq!(seen.now(), Some(5));
    assert!(seen.ping(Some(6)).is_some());
}

/// The page's text files are sent packed to a browser that takes gzip, and to no other; the fonts
/// and every other answer never are.
#[test]
fn the_pages_text_files_are_packed_for_a_browser_that_takes_it() {
    let test = start_test("packed");
    let token = test.token();
    let cookie = format!("{COOKIE}={token}");
    let get = |path: &str, more: &[(&str, &str)]| {
        let headers = [&[("Cookie", cookie.as_str())], more].concat();
        test.runtime.block_on(test.http("GET", path, &headers, b""))
    };
    for path in ["/", "/app.js", "/style.css", "/login", "/login.js", "/fonts/OFL.txt"] {
        let plain = get(path, &[]);
        let gzip = get(path, &[("Accept-Encoding", "gzip, deflate, br")]);
        assert_eq!((plain.status, gzip.status), (200, 200), "{path}");
        assert_eq!((plain.header("content-encoding"), gzip.header("content-encoding")), (None, Some("gzip")), "{path}");
        assert_eq!((plain.header("vary"), gzip.header("vary")), (Some("Accept-Encoding"), Some("Accept-Encoding")));
        assert_eq!(plain.header("content-type"), gzip.header("content-type"), "{path}");
        assert!(gzip.body.len() < plain.body.len(), "{path}: {} packed, {} not", gzip.body.len(), plain.body.len());
        let mut open = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(gzip.body.as_slice()), &mut open).expect("gzip");
        assert!(open == plain.body, "{path}: the same words");
        // Each has its own tag, and asked again with it neither is sent again.
        let (one, two) = (plain.header("etag").expect("a tag"), gzip.header("etag").expect("a tag"));
        assert_ne!(one, two, "{path}");
        assert_eq!(get(path, &[("If-None-Match", one)]).status, 304, "{path}");
        let again = get(path, &[("Accept-Encoding", "gzip"), ("If-None-Match", two)]);
        assert_eq!((again.status, again.body.len(), again.header("content-encoding")), (304, 0, None), "{path}");
        assert_eq!(get(path, &[("Accept-Encoding", "gzip;q=0, br")]).header("content-encoding"), None, "{path}");
    }
    for path in ["/fonts/InterVariable.woff2", "/nothing-here"] {
        assert_eq!(get(path, &[("Accept-Encoding", "gzip")]).header("content-encoding"), None, "{path}");
    }
}

/// A read of the live preview that gives nothing (a graphics chip, or a processor drawing in
/// its place, that took too long to hand the picture back) is tried again for the pages
/// watching, with no other picture drawn: the picture on the screens may stand for minutes, and
/// the page showed the one before it until the next. Nothing is read again once it has been
/// sent, or once nobody watches.
#[test]
fn a_live_preview_that_could_not_be_read_is_read_again_for_the_pages_watching() {
    let test = start_test("preview-again");
    let token = test.token();
    let reads = Arc::new(AtomicUsize::new(0));
    let fails = Arc::new(AtomicUsize::new(2));
    let (counted, failing) = (reads.clone(), fails.clone());
    test.shared.set_preview_read(Some(Arc::new(move || {
        counted.fetch_add(1, Ordering::AcqRel);
        // The next `fails` reads give nothing.
        let failed = failing.try_update(Ordering::AcqRel, Ordering::Acquire, |left| left.checked_sub(1)).is_ok();
        (!failed).then(|| Rgba { width: 16, height: 9, pixels: vec![200; 16 * 9 * 4] })
    })));
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello","preview":true}"#)).await.expect("sent");
        // Two reads give nothing, the third the picture: the page is sent it, with nothing drawn
        // meanwhile.
        let frame = next_binary(&mut page).await;
        assert_eq!(&frame[..3], &[1, 0xFF, 0xD8], "the live preview, a JPEG");
        assert_eq!(reads.load(Ordering::Acquire), 3);
        // Sent, it is not read again.
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert_eq!(reads.load(Ordering::Acquire), 3);
        // Another picture, which can't be read however often it is tried: it is tried again
        // while the page watches, and no longer once the page has gone.
        fails.store(usize::MAX, Ordering::Release);
        test.shared.preview_drawn(2);
        tokio::time::sleep(Duration::from_millis(1500)).await;
        let tried = reads.load(Ordering::Acquire);
        assert!((5..=12).contains(&tried), "{tried} reads: tried again, each time after a longer wait");
        drop(page);
        tokio::time::sleep(Duration::from_millis(2500)).await;
        let after = reads.load(Ordering::Acquire);
        tokio::time::sleep(Duration::from_millis(2500)).await;
        assert_eq!(reads.load(Ordering::Acquire), after, "read for nobody");
    });
}

#[test]
fn a_device_forgotten_while_its_page_connects_or_waits_is_closed_and_sent_nothing() {
    let test = start_test("forgotten");
    let token = test.token();
    let id = test.shared.store.lock().unwrap().device_of(&token).expect("remembered").id.clone();
    // Registering checks the store after the page is listed: a device gone by then isn't let in.
    let caller = Caller {
        client: 999,
        device: "no-such-device".to_owned(),
        name: "x".to_owned(),
        ip: IpAddr::from([127, 0, 0, 1]),
        role: Role::Control,
        via: policy::Via::Paired,
        seen: None,
    };
    assert!(register(&test.shared, &caller, Arc::new(Kick::default())).is_none());
    assert_eq!(test.shared.page_count(), 0, "and not left listed");
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello","preview":true}"#)).await.expect("sent");
        assert_eq!(next_json(&mut page).await["type"], "snapshot");
        // Forgotten without its pages being told (as if the sign-out had missed this one): the
        // next change isn't sent; the page is closed, signed out.
        test.shared.store.lock().unwrap().forget(&id).expect("saved");
        test.shared.engine.publish([("live", "{\"slide\":9}".to_owned())]);
        assert_eq!(closed_with(&mut page).await, Some(close::SIGNED_OUT));
    });
}

#[test]
fn a_device_forgotten_without_being_told_is_sent_no_events_on_its_socket_or_stream() {
    let test = start_test("forgotten-events");
    let (code, _) = test.shared.open_pairing(Role::Read).expect("opened");
    let token = test.paired_token(&code, "Overlay");
    let id = test.shared.store.lock().unwrap().device_of(&token).expect("remembered").id.clone();
    let bearer = format!("Bearer {token}");
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello","events":["*"]}"#)).await.expect("sent");
        assert_eq!(next_json(&mut page).await["type"], "snapshot");
        let mut events = Events::open(&test, "/api/v1/events?events=*", &[("Authorization", &bearer)]).await;
        assert_eq!(events.next().await.expect("a snapshot").0, "snapshot");
        // Forgotten without its pages being told: the next event isn't sent, and both end.
        test.shared.store.lock().unwrap().forget(&id).expect("saved");
        test.shared.engine.emit("timer.zero", serde_json::json!({"name": "Walk-in"}), &crate::showstate::Who::Clock);
        assert_eq!(closed_with(&mut page).await, Some(close::SIGNED_OUT));
        let (kind, _, closed) = events.next().await.expect("why it ends");
        assert_eq!((kind.as_str(), closed["code"].as_u64()), ("closed", Some(u64::from(close::SIGNED_OUT))));
    });
}

#[test]
fn every_message_counts_against_a_pages_limit_even_ones_that_make_no_sense() {
    let test = start_test("flood");
    let token = test.token();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        next_json(&mut page).await;
        for _ in 0..100 {
            page.send(tungstenite::Message::text("not json")).await.expect("sent");
        }
        // Messages that are JSON but make no sense are no more answered than the rest.
        for _ in 0..20 {
            page.send(tungstenite::Message::text(r#"{"type":"nonsense"}"#)).await.expect("sent");
        }
        // Straight after, commands are refused with their ids, never reaching the app.
        for id in 0..5 {
            let command = serde_json::json!({"type": "command", "id": id, "args": ["next"]});
            page.send(tungstenite::Message::text(command.to_string())).await.expect("sent");
        }
        // Only as many of the rest were answered as the limit allows; the others got nothing.
        let (mut answered, mut refused) = (0, 0);
        while let Ok(Some(Ok(message))) = tokio::time::timeout(Duration::from_millis(500), page.next()).await {
            if let tungstenite::Message::Text(text) = message {
                if text.contains("\"type\":\"error\"") {
                    answered += 1;
                } else if text.contains("\"type\":\"reply\"") && text.contains("\"ok\":false") {
                    refused += 1;
                }
            }
        }
        assert!((30..=45).contains(&answered), "{answered} answered");
        assert!(refused >= 4, "{refused} refused");
    });
    assert!(test.fake.commands.lock().unwrap().len() <= 1);
}

#[test]
fn a_picture_in_a_version_nobody_has_is_the_usual_one() {
    let test = start_test("versions");
    let token = test.token();
    let known = Uuid::from_u128(0x5eed);
    test.shared.set_versions([known]);
    let slide = "7f6a1c2e-0000-4000-8000-000000000001";
    for version in ["5bd2ad3e-0000-4000-8000-00000000abcd", "6cd2ad3e-0000-4000-8000-00000000abce"] {
        assert_eq!(test.get(&format!("/thumb/{slide}/{version}/00ff00ff00ff00ff.jpg"), Some(&token)).status, 200);
    }
    assert_eq!(test.get(&format!("/thumb/{slide}/{known}/00ff00ff00ff00ff.jpg"), Some(&token)).status, 200);
    let asked = test.fake.versions_asked.lock().unwrap().clone();
    assert_eq!(asked, vec![None, Some(known)], "made-up versions are the usual look, drawn once");
}

#[test]
fn only_the_local_network_is_answered() {
    for local in [
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.9",
        "172.31.255.1",
        "192.168.1.20",
        "169.254.3.4",
        "100.64.0.1",
        "100.127.9.9",
        "::1",
        "fd12::5",
        "fe80::1",
        "::ffff:192.168.0.2",
    ] {
        assert!(local_network(local.parse().unwrap()), "{local}");
    }
    for public in ["8.8.8.8", "172.32.0.1", "100.128.0.1", "1.1.1.1", "2001:db8::1", "::ffff:8.8.4.4"] {
        assert!(!local_network(public.parse().unwrap()), "{public}");
    }
}

/// Listening on this computer only, the address given is `https://127.0.0.1:PORT`: a client
/// that checks the certificate's names against those figures (a browser, or a program that
/// does) takes it, as the certificate names 127.0.0.1 as an address, and the Host check lets
/// the figures in.
#[test]
fn the_figures_this_computer_only_gives_are_named_by_the_certificate() {
    let test = start_test("figures");
    let login = test.runtime.block_on(async {
        let mut stream = test.tls_to("127.0.0.1").await.expect("the certificate names 127.0.0.1");
        let request = format!("GET /login HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n", test.host());
        stream.write_all(request.as_bytes()).await.expect("sent");
        stream.flush().await.expect("sent");
        let mut bytes = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(10), stream.read_to_end(&mut bytes)).await;
        Answer::parse(&bytes)
    });
    assert_eq!(login.status, 200, "{}", login.text());
    // Figures it doesn't name are refused by the client, so the check above is a real one.
    assert!(test.runtime.block_on(test.tls_to("192.0.2.1")).is_err());
}

#[test]
fn hosts_are_the_connections_own_address() {
    let local: SocketAddr = "192.168.1.5:4316".parse().unwrap();
    assert!(host_allowed("192.168.1.5:4316", local));
    assert!(!host_allowed("192.168.1.5", local));
    assert!(!host_allowed("192.168.1.6:4316", local));
    assert!(!host_allowed("localhost:4316", local), "localhost only on this computer");
    assert!(!host_allowed("evil.example:4316", local));
    let loopback: SocketAddr = "127.0.0.1:4316".parse().unwrap();
    assert!(host_allowed("127.0.0.1:4316", loopback), "the address This Computer Only gives");
    assert!(host_allowed("localhost:4316", loopback));
    assert!(host_allowed("LOCALHOST:4316", loopback));
    let mapped: SocketAddr = "[::ffff:10.0.0.2]:4316".parse().unwrap();
    assert!(host_allowed("10.0.0.2:4316", mapped));
    let v6: SocketAddr = "[fe80::1]:4316".parse().unwrap();
    assert!(host_allowed("[fe80::1]:4316", v6));
}

#[test]
fn on_443_a_host_may_leave_the_port_out() {
    let https: SocketAddr = "192.168.1.5:443".parse().unwrap();
    assert!(host_allowed("192.168.1.5", https));
    assert!(host_allowed("192.168.1.5:443", https));
    assert!(!host_allowed("192.168.1.5:4316", https));
    assert!(host_is("k7q2m9.r.example.com", "k7q2m9.r.example.com", 443));
    assert!(host_is("k7q2m9.r.example.com:443", "k7q2m9.r.example.com", 443));
    assert!(!host_is("k7q2m9.r.example.com", "k7q2m9.r.example.com", 4316), "the port, off 443");
    assert!(!host_is("other.r.example.com", "k7q2m9.r.example.com", 443), "a sibling name");
}

/// The public name: its certificate for that name alone (the one made here for anything else,
/// with the same key), its Host let in only while it is held, and a sibling name refused.
#[test]
fn the_public_name_gets_its_certificate_and_is_let_in_and_a_sibling_isnt() {
    const NAME: &str = "k7q2m9.r.example.com";
    let test = start_test("public-name");
    let token = test.token();
    let cookie = format!("{COOKIE}={token}");
    let key = rcgen::KeyPair::try_from(std::fs::read(test.folder.join("key.der")).unwrap().as_slice()).unwrap();
    let (pem, ca) = crate::remote::name::test_chain(&key, &[NAME], -1, 90);
    let certs = test.shared.certs().expect("started").clone();
    let host_at = |host: &str| format!("{host}:{}", test.port);
    let get_at =
        |host: &str| test.runtime.block_on(test.http("GET", "/", &[("Host", host), ("Cookie", &cookie)], b"")).status;
    // Not held yet: the name is another name.
    assert_eq!(get_at(&host_at(NAME)), 421);
    certs.set_public(Some(Arc::new(crate::remote::name::check(pem.as_bytes(), certs.key()).expect("checked"))));
    assert_eq!(get_at(&host_at(NAME)), 200);
    assert_eq!(get_at(&host_at("other.r.example.com")), 421, "a sibling name");
    assert_eq!(get_at(&host_at(&format!("x.{NAME}"))), 421);
    // What each name is presented: the public chain for the name only; both for one key.
    let presented = |name: &str, trusted: &rustls::pki_types::CertificateDer<'static>| {
        test.runtime.block_on(async {
            let mut roots = rustls::RootCertStore::empty();
            roots.add(trusted.clone()).unwrap();
            let config =
                rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))
                    .with_safe_default_protocol_versions()
                    .unwrap()
                    .with_root_certificates(roots)
                    .with_no_client_auth();
            let tcp = TcpStream::connect(("127.0.0.1", test.port)).await.unwrap();
            let name = rustls::pki_types::ServerName::try_from(name).unwrap().to_owned();
            let stream = tokio_rustls::TlsConnector::from(Arc::new(config)).connect(name, tcp).await.ok()?;
            stream.get_ref().1.peer_certificates().map(|chain| chain[0].clone())
        })
    };
    let public = presented(NAME, &ca).expect("the name is presented the public chain");
    let own = presented("localhost", &test.cert.chain[0]).expect("localhost, the one made here");
    assert_eq!(own.as_ref(), test.cert.chain[0].as_ref());
    assert!(presented("other.r.example.com", &ca).is_none(), "another name: not the public chain");
    let spki = |der: &rustls::pki_types::CertificateDer<'static>| {
        webpki::EndEntityCert::try_from(der).unwrap().subject_public_key_info().as_ref().to_vec()
    };
    assert_eq!(spki(&public), spki(&own), "one key");
    // Released: the name is refused again.
    certs.set_public(None);
    assert_eq!(get_at(&host_at(NAME)), 421);
}

/// A six-figure code that isn't `code`.
fn another_code(code: &str) -> String {
    let last = code.as_bytes()[code.len() - 1] - b'0';
    format!("{}{}", &code[..code.len() - 1], (last + 1) % 10)
}

/// An answer's JSON body.
fn said(answer: &Answer) -> serde_json::Value {
    serde_json::from_slice(&answer.body).unwrap_or_else(|_| panic!("JSON: {}", answer.text()))
}

impl Test {
    /// A code sent to pair, as a program sends it: JSON, with no Origin and no cookie.
    async fn pair_request(&self, code: &str, name: &str) -> Answer {
        let body = serde_json::json!({"code": code, "name": name}).to_string();
        self.http("POST", "/api/pair", &[("Content-Type", "application/json")], body.as_bytes()).await
    }

    fn pair(&self, code: &str, name: &str) -> Answer {
        self.runtime.block_on(self.pair_request(code, name))
    }

    /// Pairs with `code`, and the token the program was given.
    fn paired_token(&self, code: &str, name: &str) -> String {
        let answer = self.pair(code, name);
        assert_eq!(answer.status, 200, "{}", answer.text());
        said(&answer)["token"].as_str().expect("a token").to_owned()
    }

    fn paired(&self) -> Vec<auth::Device> {
        self.shared.store.lock().unwrap().saved.paired.clone()
    }
}

/// The admin's commands (setting up an OSC output or a webhook) get past the server only from a
/// page signed in with the password: a program paired with editing allowed (Control too) is
/// refused them in words, whether its token comes in a cookie or as a bearer token; each may
/// list the outputs.
#[test]
fn only_a_page_signed_in_with_the_password_sets_up_an_output() {
    let test = start_test("admin-outputs");
    let page = test.token();
    let (code, _) = test.shared.open_pairing(Role::Control).expect("opened");
    let program = test.paired_token(&code, "Companion on studio-pc");
    {
        let store = test.shared.store.lock().unwrap();
        let (page, program) = (store.device_of(&page).expect("page"), store.device_of(&program).expect("program"));
        assert_eq!((page.role, store.via(&page.id)), (Role::Control, policy::Via::Password));
        assert_eq!((program.role, store.via(&program.id)), (Role::Control, policy::Via::Paired));
    }
    test.runtime.block_on(async {
        let add = ["output", "add", "osc", "192.168.1.20:8000"];
        let mut signed_in = test.socket(&page, Some(&test.origin())).await.expect("connected");
        assert_eq!(test.command(&mut signed_in, 1, &add).await["ok"], true);
        let by_cookie = test.socket(&program, Some(&test.origin())).await.expect("connected");
        let by_bearer = test.bearer_socket(&format!("Bearer {program}")).await.expect("connected");
        for (n, mut socket) in [by_cookie, by_bearer].into_iter().enumerate() {
            let id = 10 * (n as u64 + 1);
            let refused = test.command(&mut socket, id, &add).await;
            assert_eq!(refused["ok"], false, "{refused}");
            assert!(
                refused["text"].as_str().is_some_and(|text| text.contains("signed in with the password")),
                "{refused}"
            );
            assert_eq!(test.command(&mut socket, id + 1, &["output", "list"]).await["ok"], true);
        }
    });
    let added =
        test.fake.commands.lock().unwrap().iter().filter(|args| args.get(1).is_some_and(|w| w == "add")).count();
    assert_eq!(added, 1, "only the signed-in page's add reached the app");
}

#[test]
fn a_program_paired_to_read_connects_with_its_bearer_token_and_only_reads() {
    let test = start_test("pair-read");
    let (code, _) = test.shared.open_pairing(Role::Read).expect("opened");
    let answer = test.pair(&code, "Overlay on test");
    assert_eq!(answer.status, 200, "{}", answer.text());
    let said = said(&answer);
    assert_eq!(said["device"]["role"], "read");
    let token = said["token"].as_str().expect("a token").to_owned();
    // Kept in its own list, as Read, its token only as a hash; the paired list is left alone.
    let read = test.shared.store.lock().unwrap().saved.read.clone();
    assert_eq!(read.len(), 1);
    assert_eq!((read[0].role, read[0].token.as_str()), (Role::Read, auth::token_hash(&token).as_str()));
    assert!(test.paired().is_empty());
    let page = test.token();
    test.runtime.block_on(async {
        // No Origin: its token comes as a bearer token, which no other site's page can send.
        let mut program = test.bearer_socket(&format!("Bearer {token}")).await.expect("connected");
        program.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        let snapshot = next_json(&mut program).await;
        assert_eq!(snapshot["you"]["role"], "read");
        // What reads reaches the app; anything else, and expect, is refused in its words.
        let status = serde_json::json!({"type": "command", "id": 1, "args": ["status"]});
        program.send(tungstenite::Message::text(status.to_string())).await.expect("sent");
        assert_eq!(next_json(&mut program).await["reply"]["ok"], true);
        for (id, args) in [(2, vec!["next"]), (3, vec!["clear", "all"]), (4, vec!["notices", "seen"])] {
            let command = serde_json::json!({"type": "command", "id": id, "args": args});
            program.send(tungstenite::Message::text(command.to_string())).await.expect("sent");
            let refused = next_json(&mut program).await;
            assert_eq!((refused["id"].as_i64(), refused["reply"]["ok"].as_bool()), (Some(id), Some(false)), "{args:?}");
        }
        let expect =
            serde_json::json!({"type": "command", "id": 5, "args": ["status"], "expect": {"version": 1, "parts": []}});
        program.send(tungstenite::Message::text(expect.to_string())).await.expect("sent");
        assert_eq!(next_json(&mut program).await["reply"]["ok"], false);
        // The scheme's case doesn't matter; a token that isn't one, or a second header, lets nobody in,
        // and a request with the header is never let in by a cookie beside it.
        assert!(test.bearer_socket(&format!("bearer {token}")).await.is_ok());
        for authorization in [
            format!("Basic {token}"),
            "Bearer".to_owned(),
            format!("Bearer {token}x"),
            format!("Bearer {token} {token}"),
        ] {
            assert!(test.bearer_socket(&authorization).await.is_err(), "{authorization}");
        }
        let stream = test.tls().await.expect("connected");
        let mut request = format!("wss://{}/api/ws", test.host()).into_client_request().expect("request");
        request.headers_mut().insert("Origin", test.origin().parse().unwrap());
        request.headers_mut().insert("Cookie", format!("{COOKIE}={page}").parse().unwrap());
        request.headers_mut().insert("Authorization", "Bearer nobody".parse().unwrap());
        assert!(tokio_tungstenite::client_async(request, stream).await.is_err(), "the cookie isn't read beside it");
        // A page's cookie still needs this page's Origin.
        assert!(test.socket(&page, None).await.is_err());
    });
    assert_eq!(test.fake.commands.lock().unwrap().clone(), vec![vec!["status".to_owned()]]);
    // Forgotten with every other device when the password changes.
    test.shared.store.lock().unwrap().set_password(auth::hash_password("another long password").unwrap()).unwrap();
    assert!(test.shared.store.lock().unwrap().saved.read.is_empty());
}

#[test]
fn a_program_pairs_with_the_code_and_connects_with_its_role() {
    let test = start_test("pair-buttons");
    let (code, left) = test.shared.open_pairing(Role::Buttons).expect("opened");
    assert_eq!(left, auth::PAIRING_LASTS);
    assert_eq!(test.shared.pairing_left().map(|(role, _)| role), Some(Role::Buttons));
    let answer = test.pair(&code, "Companion on test");
    assert_eq!(answer.status, 200, "{}", answer.text());
    // The token is in the answer only: no cookie is set for a program.
    assert!(answer.header("set-cookie").is_none());
    assert_eq!(answer.header("cache-control"), Some("no-store"));
    let said = said(&answer);
    assert_eq!(said["ok"], true);
    assert_eq!(said["device"]["name"], "Companion on test");
    assert_eq!(said["device"]["role"], "buttons");
    let token = said["token"].as_str().expect("a token").to_owned();
    let id = said["device"]["id"].as_str().expect("an id").to_owned();
    // Kept in the paired list, in the role the pairing was opened in, its token only as a hash.
    let paired = test.paired();
    assert_eq!(paired.len(), 1);
    assert_eq!((paired[0].id.as_str(), paired[0].role), (id.as_str(), Role::Buttons));
    assert_eq!(paired[0].token, auth::token_hash(&token));
    assert!(test.shared.store.lock().unwrap().saved.devices.is_empty());
    assert!(test.shared.pairing_left().is_none(), "the code is spent");
    test.runtime.block_on(async {
        // It connects as a page does: the token as the cookie, this server's Origin.
        let mut program = test.socket(&token, Some(&test.origin())).await.expect("connected");
        program.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        let snapshot = next_json(&mut program).await;
        assert_eq!(snapshot["you"]["role"], "buttons");
        assert_eq!(snapshot["you"]["device"], "Companion on test");
        // What Buttons keeps nothing of is refused in its words, and never reaches the app.
        let args = ["song", "delete", "X", "--yes"].map(str::to_owned);
        assert!(policy::refusal(Role::Control, &args).is_none(), "Control may");
        let words = crate::i18n::with_language(Language::English, || policy::refusal(Role::Buttons, &args))
            .expect("Buttons may not");
        let delete = serde_json::json!({"type": "command", "id": 1, "args": args});
        program.send(tungstenite::Message::text(delete.to_string())).await.expect("sent");
        let refused = next_json(&mut program).await;
        assert_eq!(refused["id"], 1);
        assert_eq!(refused["reply"]["ok"], false);
        assert_eq!(refused["reply"]["text"], words.as_str());
        // Running the show reaches it.
        let next = serde_json::json!({"type": "command", "id": 2, "args": ["next"]});
        program.send(tungstenite::Message::text(next.to_string())).await.expect("sent");
        let reply = next_json(&mut program).await;
        assert_eq!(reply["id"], 2);
        assert_eq!(reply["reply"]["ok"], true);
    });
    assert_eq!(test.fake.commands.lock().unwrap().clone(), vec![vec!["next".to_owned()]]);
}

/// Companion or a Stream Deck, paired to run the show (Buttons), sets a picture value to a web
/// address: the command reaches the app as it was sent. (The fetch keeps its own guards
/// whoever set it: `pictures::remote`.)
#[test]
fn a_program_paired_to_run_the_show_sets_a_picture_value_to_a_web_address() {
    let test = start_test("pair-buttons-picture");
    let (code, _) = test.shared.open_pairing(Role::Buttons).expect("opened");
    let answer = test.pair(&code, "Companion on test");
    assert_eq!(answer.status, 200, "{}", answer.text());
    let token = said(&answer)["token"].as_str().expect("a token").to_owned();
    let args = ["value", "set", "speaker", "https://example.org/faces/ann.jpg"].map(str::to_owned);
    test.runtime.block_on(async {
        let mut program = test.socket(&token, Some(&test.origin())).await.expect("connected");
        program.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        assert_eq!(next_json(&mut program).await["you"]["role"], "buttons");
        let set = serde_json::json!({"type": "command", "id": 1, "args": args});
        program.send(tungstenite::Message::text(set.to_string())).await.expect("sent");
        let reply = next_json(&mut program).await;
        assert_eq!((&reply["id"], &reply["reply"]["ok"]), (&serde_json::json!(1), &serde_json::json!(true)), "{reply}");
    });
    assert_eq!(test.fake.commands.lock().unwrap().clone(), vec![args.to_vec()]);
}

#[test]
fn pairing_with_editing_gives_control() {
    let test = start_test("pair-control");
    let (code, _) = test.shared.open_pairing(Role::Control).expect("opened");
    // The name it gives itself is cleaned before it is kept, logged or answered.
    let answer = test.pair(&code, "Stream\u{202e}Deck\n plugin");
    assert_eq!(answer.status, 200, "{}", answer.text());
    let said = said(&answer);
    assert_eq!(said["device"]["name"], "Stream Deck plugin");
    assert_eq!(said["device"]["role"], "control");
    let token = said["token"].as_str().expect("a token").to_owned();
    assert_eq!(test.paired()[0].name, "Stream Deck plugin");
    test.runtime.block_on(async {
        let mut program = test.socket(&token, Some(&test.origin())).await.expect("connected");
        program.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        let snapshot = next_json(&mut program).await;
        assert_eq!(snapshot["you"]["role"], "control");
        assert_eq!(snapshot["you"]["device"], "Stream Deck plugin");
        let delete = serde_json::json!({"type": "command", "id": 1, "args": ["song", "delete", "X", "--yes"]});
        program.send(tungstenite::Message::text(delete.to_string())).await.expect("sent");
        assert_eq!(next_json(&mut program).await["reply"]["ok"], true);
    });
    assert_eq!(test.fake.commands.lock().unwrap().len(), 1, "Control's command reached the app");
}

#[test]
fn a_code_is_spent_once_even_when_two_come_together() {
    let test = start_test("pair-twice");
    let (code, _) = test.shared.open_pairing(Role::Buttons).expect("opened");
    // The store is held, as the app may hold it: the program whose code was right waits for it,
    // its code spent already, so the other, sent at the same moment, is told it has run out.
    let held = Held::store(&test);
    let (first, second) = test.runtime.block_on(async {
        let one = test.pair_request(&code, "Companion one");
        let two = test.pair_request(&code, "Companion two");
        tokio::pin!(one, two);
        let either = async {
            tokio::select! {
                answer = &mut one => (answer, false),
                answer = &mut two => (answer, true),
            }
        };
        let (first, one_waits) = tokio::time::timeout(Duration::from_secs(5), either)
            .await
            .expect("one is answered while the store is held");
        assert_eq!(first.status, 410, "{}", first.text());
        // Let go, the one waiting is kept.
        assert_eq!(held.let_go(|store| store.saved.paired.len()), 0, "nothing kept while held");
        let rest = async { if one_waits { (&mut one).await } else { (&mut two).await } };
        (first, tokio::time::timeout(Duration::from_secs(5), rest).await.expect("answered once the store is let go"))
    });
    assert_eq!((first.status, second.status), (410, 200), "{}", second.text());
    assert_eq!(test.paired().len(), 1, "one device remembered");
}

#[test]
fn wrong_codes_are_counted_by_the_guard() {
    let test = start_test("pair-wrong");
    let (code, _) = test.shared.open_pairing(Role::Control).expect("opened");
    let wrong = another_code(&code);
    for _ in 0..3 {
        let answer = test.pair(&wrong, "Guesser");
        assert_eq!(answer.status, 401, "{}", answer.text());
        assert_eq!(said(&answer)["text"], "That code isn't right.");
    }
    // The fourth in a row must wait, as a fourth wrong password does; and while it waits, even
    // the right code isn't looked at, nor a password: it is the same guard.
    let slowed = test.pair(&wrong, "Guesser");
    assert_eq!(slowed.status, 429, "{}", slowed.text());
    assert_eq!(slowed.header("retry-after"), Some("1"));
    // Said of neither passwords nor codes, since the guard counts both; a sign-in says its own.
    assert_eq!(said(&slowed)["text"], "Too many wrong tries. Try again in 1 s.");
    assert_eq!(said(&slowed)["wait"], 1);
    assert_eq!(test.pair(&code, "Guesser").status, 429);
    let signing_in = test.sign_in(PASSWORD);
    assert_eq!(signing_in.status, 429, "the same guard as sign-in");
    let text = said(&signing_in)["text"].as_str().unwrap_or_default().to_owned();
    assert!(text.starts_with("Too many wrong passwords. Try again in "), "{text}");
    assert!(test.paired().is_empty(), "no device is made");
    assert!(test.shared.store.lock().unwrap().saved.devices.is_empty());
    // Waited out, the right code still works: the one refused unread didn't spend it.
    std::thread::sleep(Duration::from_millis(1100));
    assert_eq!(test.pair(&code, "Companion").status, 200);

    // The wrong code that closes the pairing (five from anywhere, Pairing's own rule) lets it
    // go: the next is told none is open. Tried here with no network, from five addresses, so no
    // one address waits; on a server of its own, so the guard above counts none of them.
    let closing = start_test("pair-closes");
    let (code, _) = closing.shared.open_pairing(Role::Buttons).expect("opened");
    let wrong = another_code(&code);
    let tried: Vec<auth::PairTry> =
        (1..=5).map(|n| closing.shared.try_pairing(&wrong, IpAddr::from([127, 0, 0, n]), Instant::now())).collect();
    let open = || auth::PairTry::Wrong { closed: false };
    assert_eq!(tried, vec![open(), open(), open(), open(), auth::PairTry::Wrong { closed: true }]);
    assert!(closing.shared.pairing_left().is_none());
    let after = closing.pair(&code, "Companion");
    assert_eq!(after.status, 409, "{}", after.text());
    assert_eq!(said(&after)["text"], "No pairing is open: choose Pair a Device in SoftPresenter first.");
    // The answer to the wrong code that closes it says so.
    let (code, _) = closing.shared.open_pairing(Role::Buttons).expect("opened");
    let wrong = another_code(&code);
    for n in 2..=5 {
        assert_eq!(closing.shared.try_pairing(&wrong, IpAddr::from([127, 0, 0, n]), Instant::now()), open());
    }
    let last = closing.pair(&wrong, "Guesser");
    assert_eq!(last.status, 401, "{}", last.text());
    assert_eq!(said(&last)["text"], "Too many wrong codes: the pairing has closed. Open it again in SoftPresenter.");
    assert_eq!(closing.pair(&code, "Companion").status, 409);
    assert!(closing.paired().is_empty());
}

#[test]
fn no_pairing_open_and_a_run_out_code_are_refused_in_words() {
    let test = start_test("pair-none");
    let none = test.pair("123456", "Companion");
    assert_eq!(none.status, 409, "{}", none.text());
    assert_eq!(said(&none)["text"], "No pairing is open: choose Pair a Device in SoftPresenter first.");
    // In the app's language.
    test.shared.set_language(Language::Spanish);
    assert_eq!(
        said(&test.pair("123456", "Companion"))["text"],
        "No hay ningún emparejamiento abierto: elige primero Emparejar un dispositivo en SoftPresenter."
    );
    test.shared.set_language(Language::English);
    // A code used once has run out for the next.
    let (code, _) = test.shared.open_pairing(Role::Buttons).expect("opened");
    assert_eq!(test.pair(&code, "Companion").status, 200);
    let again = test.pair(&code, "Another");
    assert_eq!(again.status, 410, "{}", again.text());
    assert_eq!(said(&again)["text"], "That code has run out: open Pair a Device again.");
    // Closed at the computer, none is open.
    let (code, _) = test.shared.open_pairing(Role::Buttons).expect("opened");
    test.shared.close_pairing();
    assert!(test.shared.pairing_left().is_none());
    assert_eq!(test.pair(&code, "Companion").status, 409);
    assert_eq!(test.paired().len(), 1);
}

#[test]
fn a_browser_page_elsewhere_cant_pair() {
    let test = start_test("pair-origin");
    let (code, _) = test.shared.open_pairing(Role::Control).expect("opened");
    let body = serde_json::json!({"code": code, "name": "Companion"}).to_string();
    let post =
        |headers: &[(&str, &str)]| test.runtime.block_on(test.http("POST", "/api/pair", headers, body.as_bytes()));
    // A program sends no Origin; a page elsewhere (or one that hides where it is) is refused.
    let plain_http = format!("http://{}", test.host());
    for origin in ["https://evil.example", "http://127.0.0.1", plain_http.as_str(), "null", ""] {
        let answer = post(&[("Origin", origin), ("Content-Type", "application/json")]);
        assert_eq!(answer.status, 403, "{origin:?}");
    }
    // Only JSON: a form or text post, which a page elsewhere can send unasked, is refused.
    for kind in ["text/plain", "application/x-www-form-urlencoded", "multipart/form-data"] {
        assert_eq!(post(&[("Content-Type", kind)]).status, 415, "{kind}");
    }
    assert_eq!(post(&[]).status, 415, "no Content-Type");
    // Only POST.
    let got = test.runtime.block_on(test.http("GET", "/api/pair", &[], b""));
    assert_eq!(got.status, 405);
    // Host is checked here as everywhere.
    assert_eq!(post(&[("Host", "evil.example"), ("Content-Type", "application/json")]).status, 421);
    // None of those tried the code: it still works, from this server's own page as from a program.
    assert!(test.paired().is_empty());
    let origin = test.origin();
    let answer = post(&[("Origin", origin.as_str()), ("Content-Type", "application/json")]);
    assert_eq!(answer.status, 200, "{}", answer.text());
    assert!(answer.header("set-cookie").is_none());
    assert_eq!(test.paired().len(), 1);
}

#[test]
fn pairing_when_fifty_devices_are_remembered_is_refused_and_keeps_the_code() {
    let test = start_test("pair-full");
    {
        let mut store = test.shared.store.lock().unwrap();
        let now = auth::now_seconds();
        for n in 0..auth::MOST_DEVICES {
            store.saved.devices.push(auth::Device {
                id: format!("d{n}"),
                name: "Safari on an iPad".to_owned(),
                token: auth::token_hash(&format!("token of d{n}")),
                first_seen: now,
                last_seen: now,
                ip: "127.0.0.1".to_owned(),
                role: Role::Control,
            });
        }
    }
    let (code, _) = test.shared.open_pairing(Role::Buttons).expect("opened");
    let full = test.pair(&code, "Companion");
    assert_eq!(full.status, 409, "{}", full.text());
    let text = said(&full)["text"].as_str().unwrap_or_default().to_owned();
    assert!(text.contains("devices are remembered already"), "{text}");
    assert!(test.paired().is_empty());
    assert!(test.shared.pairing_left().is_some(), "the code works again");
    // One forgotten, the same code pairs.
    assert_eq!(test.shared.store.lock().unwrap().forget("d0"), Ok(true));
    let answer = test.pair(&code, "Companion");
    assert_eq!(answer.status, 200, "{}", answer.text());
    assert_eq!(test.paired().len(), 1);
    assert_eq!(test.pair(&code, "Companion").status, 410, "and then it is spent");
}

#[test]
fn a_new_password_closes_a_paired_devices_open_socket_with_4401() {
    let test = start_test("pair-password");
    let (code, _) = test.shared.open_pairing(Role::Buttons).expect("opened");
    let token = test.paired_token(&code, "Companion on test");
    test.runtime.block_on(async {
        let mut program = test.socket(&token, Some(&test.origin())).await.expect("connected");
        program.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        assert_eq!(next_json(&mut program).await["you"]["role"], "buttons");
        test.shared.store.lock().unwrap().set_password(auth::hash_password("a new password").unwrap()).unwrap();
        test.shared.sign_out_all();
        assert_eq!(closed_with(&mut program).await, Some(close::SIGNED_OUT));
    });
    assert!(test.shared.store.lock().unwrap().device_of(&token).is_none());
    assert!(test.runtime.block_on(test.socket(&token, Some(&test.origin()))).is_err());
}

#[test]
fn a_new_password_or_forget_all_closes_an_open_pairing() {
    let test = start_test("pair-sign-out");
    let (code, _) = test.shared.open_pairing(Role::Buttons).expect("opened");
    // What a new password and Forget All both do once every device is forgotten.
    test.shared.sign_out_all();
    assert!(test.shared.pairing_left().is_none());
    let answer = test.pair(&code, "Companion");
    assert_eq!(answer.status, 409, "{}", answer.text());
    assert!(test.paired().is_empty());
}

/// The store held on a thread of its own, as the app holds it while it writes it, until it is
/// let go. Dropped (a test that failed), it is let go.
struct Held {
    then: std::sync::mpsc::Sender<WithStore>,
    thread: std::thread::JoinHandle<()>,
}

/// What is done with the store before it is let go.
type WithStore = Box<dyn FnOnce(&mut auth::Store) + Send>;

impl Held {
    fn store(test: &Test) -> Held {
        let store = test.shared.store.clone();
        let (holding, held) = std::sync::mpsc::channel();
        let (then, told) = std::sync::mpsc::channel::<WithStore>();
        let thread = std::thread::spawn(move || {
            let mut store = store.lock().expect("the store");
            let _ = holding.send(());
            if let Ok(then) = told.recv() {
                then(&mut store);
            }
        });
        held.recv().expect("held");
        Held { then, thread }
    }

    /// Does `then` with the store, lets it go, and says what `then` came to.
    fn let_go<T: Send + 'static>(self, then: impl FnOnce(&mut auth::Store) -> T + Send + 'static) -> T {
        let (came, comes) = std::sync::mpsc::channel();
        let _ = self.then.send(Box::new(move |store: &mut auth::Store| {
            let _ = came.send(then(store));
        }));
        let out = comes.recv().expect("done with the store");
        self.thread.join().expect("let go");
        out
    }
}

/// A code sent to pair while the store is held, as the app holds it while it forgets every
/// device: the code is tried and spent, and the program waits to be kept; then `wipe` is done
/// with the store, it is let go, and the answer comes.
fn pair_while_the_store_is_held(
    test: &Test,
    code: &str,
    wipe: impl FnOnce(&mut auth::Store) + Send + 'static,
) -> Answer {
    let held = Held::store(test);
    test.runtime.block_on(async {
        let pairing = test.pair_request(code, "Companion");
        tokio::pin!(pairing);
        let spent = async {
            while test.shared.pairing_left().is_some() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        tokio::select! {
            answer = &mut pairing => panic!("answered while the store was held: {}", answer.text()),
            spent = tokio::time::timeout(Duration::from_secs(5), spent) => spent.expect("the code was tried"),
        }
        held.let_go(wipe);
        tokio::time::timeout(Duration::from_secs(5), &mut pairing).await.expect("answered")
    })
}

/// What a program whose code was right is told when every device was forgotten as it waited.
const WIPED: &str = "Devices were forgotten or the password changed while pairing: open Pair a Device again.";

#[test]
fn a_right_code_waiting_while_a_new_password_is_set_keeps_nothing() {
    // As remote.rs sets one: the store's password set, then every page signed out and the
    // pairing closed, before the program waiting gets the store.
    let test = start_test("pair-wiped-password");
    let (code, _) = test.shared.open_pairing(Role::Buttons).expect("opened");
    let hash = auth::hash_password("a new password").expect("hashed");
    let shared = test.shared.clone();
    let answer = pair_while_the_store_is_held(&test, &code, move |store| {
        store.set_password(hash).expect("set");
        shared.sign_out_all();
    });
    assert_eq!(answer.status, 409, "{}", answer.text());
    assert_eq!(said(&answer)["text"], WIPED);
    assert!(test.paired().is_empty(), "no device is kept");
    assert_eq!(test.pair(&code, "Companion").status, 409);
}

#[test]
fn a_right_code_waiting_while_forget_all_wipes_the_store_keeps_nothing_and_closes_the_pairing() {
    // As remote.rs does it: the store wiped and let go, and only then the pages signed out. The
    // program waiting gets the store first; its pairing closes all the same.
    let test = start_test("pair-wiped-forget-all");
    let (code, _) = test.shared.open_pairing(Role::Control).expect("opened");
    let answer = pair_while_the_store_is_held(&test, &code, |store| store.forget_all().expect("saved"));
    assert_eq!(answer.status, 409, "{}", answer.text());
    assert_eq!(said(&answer)["text"], WIPED);
    assert!(test.paired().is_empty(), "no device is kept");
    let next = test.pair(&code, "Companion");
    assert_eq!(next.status, 409, "closed by the refusal, before the pages are signed out: {}", next.text());
    test.shared.sign_out_all();
    assert_eq!(test.pair(&code, "Companion").status, 409);
}

#[test]
fn a_browsers_question_before_a_post_from_elsewhere_gets_no_leave() {
    let test = start_test("pair-preflight");
    let answer = test.runtime.block_on(test.http(
        "OPTIONS",
        "/api/pair",
        &[
            ("Origin", "https://evil.example"),
            ("Access-Control-Request-Method", "POST"),
            ("Access-Control-Request-Headers", "content-type"),
        ],
        b"",
    ));
    assert_eq!(answer.status, 405);
    let cors: Vec<&(String, String)> =
        answer.headers.iter().filter(|(name, _)| name.starts_with("access-control-")).collect();
    assert!(cors.is_empty(), "{cors:?}");
}

#[test]
fn a_role_asked_for_in_the_body_is_not_taken() {
    let test = start_test("pair-role-asked");
    let (code, _) = test.shared.open_pairing(Role::Buttons).expect("opened");
    let body = serde_json::json!({"code": code, "name": "Companion", "role": "control"}).to_string();
    let answer =
        test.runtime.block_on(test.http("POST", "/api/pair", &[("Content-Type", "application/json")], body.as_bytes()));
    assert_eq!(answer.status, 200, "{}", answer.text());
    assert_eq!(said(&answer)["device"]["role"], "buttons");
    assert_eq!(test.paired().iter().map(|d| d.role).collect::<Vec<_>>(), [Role::Buttons]);
}

impl Test {
    /// A code sent to join the room, as the join page's script sends it (JSON, this server's
    /// Origin), with a device's cookie if `token` is given.
    async fn join_request(&self, code: &str, token: Option<&str>) -> Answer {
        let body = serde_json::json!({"code": code}).to_string();
        let (origin, cookie) = (self.origin(), token.map(|token| format!("{COOKIE}={token}")));
        let mut headers = vec![
            ("Origin", origin.as_str()),
            ("Content-Type", "application/json"),
            ("User-Agent", "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) Safari/604.1"),
        ];
        if let Some(cookie) = &cookie {
            headers.push(("Cookie", cookie.as_str()));
        }
        self.http("POST", "/api/join", &headers, body.as_bytes()).await
    }

    fn join(&self, code: &str) -> Answer {
        self.runtime.block_on(self.join_request(code, None))
    }

    /// Joins the room with `code`, and the token the phone was given as its cookie.
    fn joined_token(&self, code: &str) -> String {
        let answer = self.join(code);
        assert_eq!(answer.status, 200, "{}", answer.text());
        assert_eq!(said(&answer)["ok"], true);
        let cookie = answer.header("set-cookie").expect("a cookie").to_owned();
        for part in ["Secure", "HttpOnly", "SameSite=Strict", "Path=/"] {
            assert!(cookie.contains(part), "{cookie} lacks {part}");
        }
        cookie.strip_prefix(&format!("{COOKIE}=")).and_then(|rest| rest.split(';').next()).expect("token").to_owned()
    }

    fn room(&self) -> Vec<auth::Device> {
        self.shared.store.lock().unwrap().saved.room.clone()
    }

    /// A command a page sends, and the reply's JSON.
    async fn command(
        &self,
        page: &mut WebSocketStream<TlsStream<TcpStream>>,
        id: u64,
        args: &[&str],
    ) -> serde_json::Value {
        let command = serde_json::json!({"type": "command", "id": id, "args": args});
        page.send(tungstenite::Message::text(command.to_string())).await.expect("sent");
        let reply = next_json(page).await;
        assert_eq!(reply["id"], id);
        reply["reply"].clone()
    }
}

/// What a phone is told of a code that is wrong, spent or not drawn: the same for all three.
const ROOM_CODE_REFUSED: &str = "This code doesn't work. Each code lets in one phone, once. \
     If this phone joined already, open the page where you joined. Otherwise ask for a new code.";

#[test]
fn a_phone_joins_the_room_once_with_no_password_and_runs_only_what_room_may() {
    // No password is set: the code is the proof, and nothing asks for one.
    let test = start_test_with("room-join", false);
    let code = test.shared.open_room().expect("drawn");
    // Eight letters, a hyphen in the middle ("K7M2-9QXP").
    assert_eq!(code.len(), auth::ROOM_CODE_LETTERS + 1);
    assert_eq!(test.shared.room_code().as_deref(), Some(code.as_str()));
    // The page the QR code opens spends nothing: a link preview fetching it twice uses nothing up.
    for _ in 0..2 {
        let page = test.get(&format!("/join/{code}"), None);
        assert_eq!(page.status, 200, "{}", page.text());
        assert_eq!(page.header("content-type"), Some("text/html; charset=utf-8"));
        assert_eq!(page.header("referrer-policy"), Some("no-referrer"));
        assert!(page.header("content-security-policy").is_some_and(|policy| policy.contains("script-src 'self'")));
        let text = page.text();
        assert!(text.contains(&format!("<input type=\"hidden\" name=\"code\" value=\"{code}\">")), "{text}");
        assert!(text.contains("<form id=\"join\" class=\"lg-form\" method=\"post\" action=\"/api/join\">"), "{text}");
        assert!(text.contains("<script src=\"/join.js\"></script>") && !text.contains("<script>"), "{text}");
        assert!(text.contains("Join the room") && text.contains(">Join</button>"), "{text}");
    }
    let script = test.get("/join.js", None);
    assert_eq!(script.status, 200);
    assert_eq!(script.header("content-type"), Some("text/javascript; charset=utf-8"));
    assert!(script.text().contains("fetch(\"/api/join\""));
    assert_eq!(test.shared.room_code().as_deref(), Some(code.as_str()), "nothing was spent");
    assert!(test.room().is_empty());

    // The script's POST spends it: a cookie, as a sign-in gives, and the room phone kept.
    let answer = test.join(&code);
    assert_eq!(answer.status, 200, "{}", answer.text());
    assert_eq!(answer.header("referrer-policy"), Some("no-referrer"));
    assert_eq!(answer.header("cache-control"), Some("no-store"));
    let cookie = answer.header("set-cookie").expect("a cookie").to_owned();
    assert!(cookie.ends_with("; Path=/; Secure; HttpOnly; SameSite=Strict; Max-Age=31536000"), "{cookie}");
    let token =
        cookie.strip_prefix(&format!("{COOKIE}=")).and_then(|rest| rest.split(';').next()).expect("token").to_owned();
    let room = test.room();
    assert_eq!(room.len(), 1);
    assert_eq!((room[0].role, room[0].name.as_str()), (Role::Room, "Safari on an iPhone"));
    assert_eq!(room[0].token, auth::token_hash(&token));
    // Spent, and a new code drawn in its place: the address scanned works no more.
    let fresh = test.shared.room_code().expect("a new code");
    assert_ne!(fresh, code);
    let again = test.join(&code);
    assert_eq!(again.status, 403, "{}", again.text());
    assert_eq!(said(&again)["text"], ROOM_CODE_REFUSED);
    assert!(again.header("set-cookie").is_none());
    assert_eq!(test.room().len(), 1);
    // The log names the phone and its address, never a code.
    let logged = test.fake.logged.lock().unwrap().clone();
    assert!(logged.iter().any(|line| line.contains("joined the room from 127.0.0.1")), "{logged:?}");
    assert!(!logged.iter().any(|line| line.contains(&code) || line.contains(&fresh)), "{logged:?}");

    // Signed in as the room phone: the remote page, and its WebSocket in the Room role.
    assert_eq!(test.get("/", Some(&token)).status, 200);
    test.runtime.block_on(async {
        let mut phone = test.socket(&token, Some(&test.origin())).await.expect("connected");
        phone.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        let snapshot = next_json(&mut phone).await;
        assert_eq!(snapshot["you"]["role"], "room");
        // An ordinary computer, and a page connecting to a Room box is told that it is one.
        assert_eq!(snapshot["you"]["room_box"], false);
        test.shared.room_held_by_its_phone.store(true, std::sync::atomic::Ordering::Relaxed);
        let mut at_a_box = test.socket(&token, Some(&test.origin())).await.expect("connected");
        at_a_box.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        assert_eq!(next_json(&mut at_a_box).await["you"]["room_box"], true);
        test.shared.room_held_by_its_phone.store(false, std::sync::atomic::Ordering::Relaxed);
        drop(at_a_box);
        // A library song shown, Next, a message typed onto the screens, a song edited and one
        // layer cleared by itself: they reach the app, as from Control.
        assert_eq!(test.command(&mut phone, 1, &["go", "River Song", "2"]).await["ok"], true);
        assert_eq!(test.command(&mut phone, 2, &["next"]).await["ok"], true);
        assert_eq!(test.command(&mut phone, 3, &["message", "show", "--text", "Parking"]).await["ok"], true);
        assert_eq!(test.command(&mut phone, 4, &["song", "rename", "River Song", "Other"]).await["ok"], true);
        assert_eq!(test.command(&mut phone, 5, &["clear", "media"]).await["ok"], true);
        // A setting, a song deleted, Remote Control: refused, never sent on.
        let room_words = |command: &str| {
            format!(
                "A phone joined to the room can't use \u{201c}{command}\u{201d}; sign in with the password for that."
            )
        };
        let setting = test.command(&mut phone, 6, &["settings", "set", "continuous=on"]).await;
        assert_eq!((setting["ok"].clone(), setting["text"].clone()), (false.into(), room_words("settings set").into()));
        let delete = test.command(&mut phone, 7, &["song", "delete", "River Song", "--yes"]).await;
        assert_eq!((delete["ok"].clone(), delete["text"].clone()), (false.into(), room_words("song delete").into()));
        let remote = test.command(&mut phone, 8, &["remote", "status"]).await;
        assert_eq!(remote["ok"], false);
        let control = crate::i18n::with_language(Language::English, || {
            policy::refusal(Role::Control, &["remote".to_owned(), "status".to_owned()])
        });
        assert_eq!(remote["text"].as_str(), control.as_deref(), "refused as for any page");
        // `clear` alone takes everything off (the owner's word, 15 Dec 2026).
        assert_eq!(test.command(&mut phone, 9, &["clear"]).await["ok"], true);
    });
    let sent: Vec<Vec<String>> = test.fake.commands.lock().unwrap().clone();
    let expected: Vec<Vec<String>> = [
        &["go", "River Song", "2"][..],
        &["next"],
        &["message", "show", "--text", "Parking"],
        &["song", "rename", "River Song", "Other"],
        &["clear", "media"],
        &["clear"],
    ]
    .iter()
    .map(|args| args.iter().map(|w| (*w).to_owned()).collect())
    .collect();
    assert_eq!(sent, expected);
}

#[test]
fn a_phone_isnt_let_into_the_room_while_something_is_on_the_screens() {
    let test = start_test("room-in-use");
    let code = test.shared.open_room().expect("drawn");
    test.fake.screens_in_use.store(true, Ordering::Release);
    let refused = test.join(&code);
    assert_eq!(refused.status, 409, "{}", refused.text());
    assert_eq!(said(&refused)["text"], "The screens are in use; ask whoever is running them.");
    assert!(refused.header("set-cookie").is_none());
    assert!(test.room().is_empty());
    // The code isn't spent, and the screens in use aren't a wrong code: tried again and again,
    // the address is never made to wait.
    for _ in 0..4 {
        assert_eq!(test.join(&code).status, 409);
    }
    assert_eq!(test.shared.room_code().as_deref(), Some(code.as_str()));
    // In the app's language.
    test.shared.set_language(Language::Spanish);
    assert_eq!(said(&test.join(&code))["text"], "Las pantallas están en uso; pregunta a quien las lleva.");
    test.shared.set_language(Language::English);
    // Once the screens are clear, the same code lets the phone in.
    test.fake.screens_in_use.store(false, Ordering::Release);
    test.joined_token(&code);
    assert_eq!(test.room().len(), 1);
}

#[test]
fn the_last_phone_to_scan_takes_the_room_and_the_one_before_is_closed() {
    let test = start_test("room-last");
    let first_code = test.shared.open_room().expect("drawn");
    let first = test.joined_token(&first_code);
    let first_id = test.room()[0].id.clone();
    test.runtime.block_on(async {
        let mut before = test.socket(&first, Some(&test.origin())).await.expect("connected");
        before.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        next_json(&mut before).await;
        // The next code (drawn as the first was spent) lets a second phone in.
        let second_code = test.shared.room_code().expect("a new code");
        let answer = test.join_request(&second_code, None).await;
        assert_eq!(answer.status, 200, "{}", answer.text());
        // The phone before is closed with its own code: another phone took the room.
        assert_eq!(closed_with(&mut before).await, Some(close::TAKEN_OVER));
    });
    assert_eq!(close::TAKEN_OVER, 4409);
    let room = test.room();
    assert_eq!(room.len(), 1);
    assert_ne!(room[0].id, first_id);
    // The phone before is let in no more.
    assert_eq!(test.get("/", Some(&first)).header("location"), Some("/login"));
}

#[test]
fn a_room_phone_unused_for_twelve_hours_is_let_in_no_more() {
    let test = start_test("room-unused");
    let code = test.shared.open_room().expect("drawn");
    let token = test.joined_token(&code);
    let id = test.room()[0].id.clone();
    let now = auth::now_seconds();
    test.shared.store.lock().unwrap().saved.room[0].last_seen = now - 11 * 60 * 60;
    assert_eq!(test.get("/", Some(&token)).status, 200, "eleven hours on, it is let in");
    // Seen just now, by that request: set back again past twelve hours.
    test.shared.store.lock().unwrap().saved.room[0].last_seen = now - auth::ROOM_FORGET_UNUSED_AFTER - 1;
    assert_eq!(test.get("/", Some(&token)).header("location"), Some("/login"));
    let socket = test.runtime.block_on(test.socket(&token, Some(&test.origin())));
    assert!(socket.is_err(), "its WebSocket is refused");
    // And forgotten when devices are next looked through (every ten minutes, in the app).
    assert_eq!(test.shared.store.lock().unwrap().forget_unused(auth::now_seconds()), vec![id]);
    assert!(test.room().is_empty());
}

/// On a box that runs its screens only, the phone that joined holds the room: no code is drawn
/// in the spent one's place, so nobody joins with a code seen on the TV before, and the phone
/// is known to be here from its join and from each request of its.
#[test]
fn a_join_on_a_box_its_phone_holds_draws_no_code() {
    let test = start_test("room-held");
    test.shared.room_held_by_its_phone.store(true, std::sync::atomic::Ordering::Relaxed);
    let code = test.shared.open_room().expect("drawn");
    let before = Instant::now();
    let token = test.joined_token(&code);
    assert_eq!(test.shared.room_code(), None, "no new code");
    assert!(!test.shared.room_drawn(), "none at all");
    // While its phone holds the room, any code is told so, the one scanned before too: untried
    // and uncounted.
    let held = test.join(&code);
    assert_eq!(held.status, 409, "{}", held.text());
    assert_eq!(
        said(&held)["text"],
        "Someone is running this room now. Its code comes back on the screen when they leave."
    );
    let id = test.room()[0].id.clone();
    let joined = test.shared.room_last(&id).expect("here, from its join");
    assert!(joined >= before);
    assert_eq!(test.shared.room_last("another"), None);
    // A request of its says it is here still.
    std::thread::sleep(Duration::from_millis(20));
    assert_eq!(test.get("/", Some(&token)).status, 200);
    assert!(test.shared.room_last(&id).expect("here") > joined);
}

/// Ten wrong room codes from everywhere: a new code is drawn, the old one works no more, and
/// every join is refused for a while, the right code too.
#[test]
fn ten_wrong_room_codes_draw_a_new_code_and_refuse_every_join() {
    let test = start_test("room-many-wrong");
    let code = test.shared.open_room().expect("drawn");
    let now = Instant::now();
    // Each from an address of its own, as the server counts them (the guard of sign-ins,
    // which would make one address wait, is not what is tested here).
    for n in 1..auth::ROOM_WRONG_MOST as u8 {
        assert!(test.shared.try_room("WRNG-WRNG", IpAddr::from([10, 0, 0, n]), now).is_none());
        assert_eq!(test.shared.room_code().as_deref(), Some(code.as_str()), "the code stays after {n}");
    }
    assert!(test.shared.try_room("WRNG-WRNG", IpAddr::from([10, 0, 0, 200]), now).is_none());
    let fresh = test.shared.room_code().expect("a new code");
    assert_ne!(fresh, code);
    let elsewhere = IpAddr::from([10, 0, 1, 1]);
    assert_eq!(test.shared.room_wait(elsewhere, now), Some(auth::ROOM_REFUSED_FOR));
    assert_eq!(test.shared.room_wait(elsewhere, now + auth::ROOM_REFUSED_FOR), None);
    // Over the wire the right new code is refused meanwhile, and nothing is spent.
    let answer = test.join(&fresh);
    assert_eq!(answer.status, 429, "{}", answer.text());
    assert_eq!(test.shared.room_code().as_deref(), Some(fresh.as_str()));
    // Neither a code nor a guess is in the log.
    let logged = test.fake.logged.lock().unwrap().clone();
    assert!(logged.iter().any(|line| line.starts_with("Too many wrong room codes")), "{logged:?}");
    assert!(!logged.iter().any(|line| line.contains("WRNG") || line.contains(&code) || line.contains(&fresh)));
}

#[test]
fn wrong_room_codes_are_counted_by_the_guard() {
    let test = start_test("room-wrong");
    // With no code drawn, any code is wrong, and counted.
    let none_drawn = test.join("AAAAAAAAAAAAAAAAAAAAAA");
    assert_eq!(none_drawn.status, 403);
    assert_eq!(said(&none_drawn)["text"], ROOM_CODE_REFUSED);
    let code = test.shared.open_room().expect("drawn");
    let wrong = format!("{}{}", &code[..8], if code.ends_with('A') { 'B' } else { 'A' });
    for _ in 0..2 {
        let answer = test.join(&wrong);
        assert_eq!(answer.status, 403, "{}", answer.text());
        assert_eq!(said(&answer)["text"], ROOM_CODE_REFUSED);
    }
    // The fourth in a row must wait, as a fourth wrong password does; while it waits, even the
    // right code isn't looked at, nor a password: it is the same guard.
    let slowed = test.join(&wrong);
    assert_eq!(slowed.status, 429, "{}", slowed.text());
    assert_eq!(slowed.header("retry-after"), Some("1"));
    assert_eq!(said(&slowed)["text"], "Too many wrong tries. Try again in 1 s.");
    assert_eq!(test.join(&code).status, 429);
    assert_eq!(test.sign_in(PASSWORD).status, 429, "the same guard as sign-in");
    assert!(test.room().is_empty());
    // Waited out, the right code still works: the one refused unread didn't spend it.
    std::thread::sleep(Duration::from_millis(1100));
    test.joined_token(&code);
    // Each wrong code is in the log by its address, never by what was sent.
    let logged = test.fake.logged.lock().unwrap().clone();
    assert!(logged.iter().any(|line| line == "A wrong room code from 127.0.0.1."), "{logged:?}");
    assert!(!logged.iter().any(|line| line.contains(&wrong)), "{logged:?}");
}

#[test]
fn a_device_signed_in_already_spends_no_code_and_keeps_its_cookie() {
    let test = start_test("room-signed-in");
    let token = test.token();
    let code = test.shared.open_room().expect("drawn");
    let page = test.get(&format!("/join/{code}"), Some(&token));
    assert_eq!((page.status, page.header("location")), (303, Some("/")));
    let answer = test.runtime.block_on(test.join_request(&code, Some(&token)));
    assert_eq!(answer.status, 200, "{}", answer.text());
    assert_eq!(said(&answer)["ok"], true);
    assert!(answer.header("set-cookie").is_none(), "its cookie is left as it is");
    assert_eq!(test.shared.room_code().as_deref(), Some(code.as_str()), "nothing spent");
    assert!(test.room().is_empty());
    let devices = test.shared.store.lock().unwrap().saved.devices.clone();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].role, Role::Control);
}

#[test]
fn the_join_takes_only_its_own_pages_post_and_works_as_a_form_without_script() {
    let test = start_test("room-form");
    let code = test.shared.open_room().expect("drawn");
    let body = format!("code={code}");
    let other = "https://example.org".to_owned();
    let send = |method: &str, headers: &[(&str, &str)]| {
        test.runtime.block_on(test.http(method, "/api/join", headers, body.as_bytes()))
    };
    let form = ("Content-Type", "application/x-www-form-urlencoded");
    let origin = test.origin();
    // Not this server's page, no Origin, not a POST, not a form or JSON: refused, nothing spent.
    assert_eq!(send("POST", &[form, ("Origin", other.as_str())]).status, 403);
    assert_eq!(send("POST", &[form, ("Origin", "null")]).status, 403);
    assert_eq!(send("POST", &[form]).status, 403);
    assert_eq!(send("GET", &[form, ("Origin", origin.as_str())]).status, 405);
    assert_eq!(send("POST", &[("Content-Type", "text/plain"), ("Origin", origin.as_str())]).status, 415);
    // Another site's address for the computer (DNS rebinding) is refused before anything.
    let rebound =
        test.runtime.block_on(test.http("GET", &format!("/join/{code}"), &[("Host", "evil.example:4316")], b""));
    assert_eq!(rebound.status, 421);
    // A path that isn't shaped like a code is refused, and never put in the page.
    let odd = test.get("/join/%3Cscript%3E", None);
    assert_eq!(odd.status, 404);
    assert!(!odd.text().contains("script"), "{}", odd.text());
    assert_eq!(test.shared.room_code().as_deref(), Some(code.as_str()), "nothing spent");
    // The page's form, sent with scripts off: on to the remote page, with the cookie.
    let joined = send("POST", &[form, ("Origin", origin.as_str())]);
    assert_eq!(joined.status, 303, "{}", joined.text());
    assert_eq!(joined.header("location"), Some("/"));
    assert_eq!(joined.header("referrer-policy"), Some("no-referrer"));
    assert!(joined.header("set-cookie").is_some_and(|cookie| cookie.contains("SameSite=Strict")));
    assert_eq!(test.room().len(), 1);
    // A wrong code by the form is answered with the page to type the code, saying why.
    let wrong = send("POST", &[form, ("Origin", origin.as_str())]);
    assert_eq!(wrong.status, 403);
    assert_eq!(wrong.header("content-type"), Some("text/html; charset=utf-8"));
    let page = wrong.text();
    assert!(page.contains(&ROOM_CODE_REFUSED.replace('\'', "&#39;")), "{page}");
    assert!(page.contains("<input class=\"field lg-code\" id=\"code\" name=\"code\""), "{page}");
}

/// A page inside another app on an iPhone or iPad keeps its sign-in to itself, so there the code
/// isn't used up before the person says so; every other browser goes on by itself.
#[test]
fn a_page_inside_another_app_joins_the_room_only_when_asked() {
    let test = start_test("room-in-app");
    let code = test.shared.open_room().expect("drawn");
    let opened = |agent: &str| {
        let page = test.runtime.block_on(test.http("GET", &format!("/join/{code}"), &[("User-Agent", agent)], b""));
        assert_eq!(page.status, 200, "{agent}: {}", page.text());
        let text = page.text();
        assert!(text.contains(&format!("<input type=\"hidden\" name=\"code\" value=\"{code}\">")), "{agent}: {text}");
        text
    };
    let kit = "AppleWebKit/605.1.15 (KHTML, like Gecko)";
    let iphone = format!("Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) {kit}");
    let ipad = format!("Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X) {kit}");
    let button = "<button class=\"btn lg-go\" type=\"submit\" id=\"joinAnyway\">Join here anyway</button>";
    for agent in [
        format!("{iphone} Mobile/15E148"),
        format!("{ipad} Mobile/15E148"),
        format!("{iphone} Mobile/15E148 <script>alert(1)</script>"),
    ] {
        let text = opened(&agent);
        assert!(
            text.contains("Open this page in Safari") && text.contains("Then this phone stays signed in."),
            "{text}"
        );
        assert!(!text.contains("Joining the room"), "{text}");
        // In the form and outside any <noscript>: it sends the code with scripts on or off.
        let form = text.split_once("action=\"/api/join\">").and_then(|(_, rest)| rest.split_once("</form>"));
        assert!(form.is_some_and(|(form, _)| form.contains(button)), "{text}");
        assert!(!text.contains("<noscript>") && !text.contains("alert"), "{text}");
    }
    for agent in [
        format!("{iphone} Version/18.0 Mobile/15E148 Safari/604.1"),
        format!("{iphone} CriOS/131.0.0.0 Mobile/15E148 Safari/604.1"),
        format!("{iphone} FxiOS/133.0 Mobile/15E148 Safari/605.1.15"),
        format!("{iphone} Version/18.0 EdgiOS/131.0.0.0 Mobile/15E148 Safari/604.1"),
        format!("{ipad} Version/18.0 Mobile/15E148 Safari/604.1"),
        // An iPad that calls itself a Mac, in Safari and inside an app: not told from a computer.
        format!("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) {kit} Version/18.0 Safari/605.1.15"),
        format!("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) {kit}"),
        "Mozilla/5.0 (Linux; Android 15; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36".to_owned(),
        "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36".to_owned(),
        String::new(),
    ] {
        let text = opened(&agent);
        assert!(text.contains("Joining the room&#39;s screens…"), "{agent}: {text}");
        assert!(!text.contains("joinAnyway") && !text.contains("in Safari"), "{agent}: {text}");
    }
    // What the script does with that button: with it in the page, nothing is sent by itself. The
    // code is sent from two places only, the form's own submit and the line that asks first.
    let script = test.get("/join.js", None).text();
    assert!(script.contains("var anyway = document.getElementById(\"joinAnyway\");"), "{script}");
    assert!(script.contains("\n  if (scan && !anyway) { join(scan.value); return; }\n"), "{script}");
    assert_eq!(script.matches("join(scan.value)").count(), 2, "{script}");
    assert_eq!(script.matches("fetch(").count(), 1, "{script}");
    // A finger's size.
    let style = test.get("/join.css", None);
    assert_eq!((style.status, style.header("content-type")), (200, Some("text/css; charset=utf-8")));
    assert!(style.text().contains("#joinAnyway { height: auto; min-height: 48px;"), "{}", style.text());

    // All those pages spent nothing, and the button's form lets the phone in.
    assert_eq!(test.shared.room_code().as_deref(), Some(code.as_str()), "nothing spent");
    assert!(test.room().is_empty());
    let (origin, agent) = (test.origin(), format!("{iphone} Mobile/15E148"));
    let headers = [
        ("Content-Type", "application/x-www-form-urlencoded"),
        ("Origin", origin.as_str()),
        ("User-Agent", agent.as_str()),
    ];
    let joined = test.runtime.block_on(test.http("POST", "/api/join", &headers, format!("code={code}").as_bytes()));
    assert_eq!((joined.status, joined.header("location")), (303, Some("/")), "{}", joined.text());
    assert!(joined.header("set-cookie").is_some());
    let room = test.room();
    assert_eq!((room.len(), room[0].name.as_str()), (1, "A browser on an iPhone"));
}

#[test]
fn a_new_password_or_forget_all_closes_the_rooms_code() {
    let test = start_test("room-wiped");
    let code = test.shared.open_room().expect("drawn");
    test.shared.store.lock().unwrap().forget_all().expect("saved");
    test.shared.sign_out_all();
    assert_eq!(test.shared.room_code(), None);
    assert_eq!(test.join(&code).status, 403);
    // A code drawn before every device was forgotten, but still the room's, lets nobody in.
    let code = test.shared.open_room().expect("drawn");
    test.shared.store.lock().unwrap().forget_all().expect("saved");
    let answer = test.join(&code);
    assert_eq!(answer.status, 403, "{}", answer.text());
    assert!(test.room().is_empty());
    assert_eq!(test.shared.room_code(), None, "it closed");
}

#[test]
fn a_phone_gone_while_the_app_is_asked_leaves_the_code_working() {
    let test = start_test("room-gone");
    let code = test.shared.open_room().expect("drawn");
    test.fake.hold_screens.store(true, Ordering::Release);
    test.runtime.block_on(async {
        // The phone's join, as a browser sends it (its connection kept open for more), given up
        // on while the app is asked about the screens: the phone's connection closes.
        let mut stream = test.tls().await.expect("connected");
        let body = serde_json::json!({"code": code}).to_string();
        let request = format!(
            "POST /api/join HTTP/1.1\r\nHost: {}\r\nOrigin: {}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\n\r\n{body}",
            test.host(),
            test.origin(),
            body.len()
        );
        stream.write_all(request.as_bytes()).await.expect("sent");
        stream.flush().await.expect("sent");
        let deadline = Instant::now() + Duration::from_secs(5);
        while test.fake.held_screens.lock().unwrap().is_empty() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(test.fake.held_screens.lock().unwrap().len(), 1, "the app was asked");
        assert_eq!(test.shared.room_code(), None, "the code is in use meanwhile");
        drop(stream);
        // The server sees the connection go, and the join with it: the code works again.
        let deadline = Instant::now() + Duration::from_secs(5);
        while test.shared.room_code().is_none() && Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    });
    assert_eq!(test.shared.room_code().as_deref(), Some(code.as_str()), "the code works again");
    // The app's late answer changes nothing.
    for answer in test.fake.held_screens.lock().unwrap().drain(..) {
        let _ = answer.send(false);
    }
    assert!(test.room().is_empty());
    test.fake.hold_screens.store(false, Ordering::Release);
    test.joined_token(&code);
}

#[test]
fn a_code_in_use_as_the_server_starts_again_is_given_as_a_new_one() {
    let test = start_test("room-restart");
    let code = test.shared.open_room().expect("drawn");
    let mut room = test.shared.take_room().expect("drawn");
    assert_eq!(room.code(), code, "not in use: the same code");
    test.shared.keep_room(room);
    // In use this moment, by a join the server switching off may cut short.
    room = test.shared.take_room().expect("drawn");
    let typed = room.code().to_owned();
    assert!(room.try_code(&typed).is_some());
    test.shared.keep_room(room);
    let fresh = test.shared.take_room().expect("a new code");
    assert_ne!(fresh.code(), code);
    assert!(!fresh.spent());
}

/// The room link (`/api/room` and `room::link`), in one process: a main desk attached with the
/// code and key check, its states followed in order, and every refusal PROTOCOL.md 8.1 lists.
mod room_link {
    use super::*;
    use crate::output::OutputMsg;
    use crate::room::link::{self, Address, Tee};
    use crate::room::wire::{self as room_wire, RoomMsg};

    fn address(test: &Test) -> Address {
        Address::parse(&test.host()).expect("address")
    }

    /// Attaches a main desk as `sp room attach` does: the box's attach opened, then the code and
    /// the key check typed.
    fn attach(test: &Test) -> link::Attached {
        let (code, _) = test.shared.open_pairing(Role::Main).expect("opened");
        let check = crate::remote::key_check(&test.cert.fingerprint);
        test.runtime.block_on(link::attach(address(test), code, check, "Test main".to_owned())).expect("attached")
    }

    /// Waits up to ten seconds for `ok`.
    fn wait_for(what: &str, mut ok: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(10);
        while !ok() {
            assert!(Instant::now() < until, "waited ten seconds for {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn applied_seq(test: &Test) -> Option<u64> {
        test.shared.follow.lock().unwrap().applied.as_ref().map(|applied| applied.seq)
    }

    /// Puts `words` on the main's screens. One frame (and so one theme) for every test: the
    /// built-in theme is made with new ids each time.
    fn show(tee: &Tee, words: &str) -> crate::output::Frame {
        static BASE: std::sync::OnceLock<crate::output::Frame> = std::sync::OnceLock::new();
        let mut frame = BASE.get_or_init(room_wire::tests::frame).clone();
        frame.slide = Some(Arc::new(room_wire::tests::song_slide(words)));
        tee.take(&OutputMsg::Show(frame.clone()));
        frame
    }

    async fn room_socket(
        test: &Test,
        token: Option<&str>,
    ) -> Result<WebSocketStream<TlsStream<TcpStream>>, tungstenite::Error> {
        let stream = test.tls().await.map_err(tungstenite::Error::Io)?;
        let mut request = format!("wss://{}/api/room", test.host()).into_client_request()?;
        request.headers_mut().insert("Origin", test.origin().parse().expect("header"));
        if let Some(token) = token {
            request.headers_mut().insert("Cookie", format!("{COOKIE}={token}").parse().expect("header"));
        }
        tokio_tungstenite::client_async(request, stream).await.map(|(socket, _)| socket)
    }

    /// The close code the box sends, passing over what comes before it.
    async fn closed_with(socket: &mut WebSocketStream<TlsStream<TcpStream>>) -> Option<u16> {
        let read = async {
            while let Some(Ok(message)) = socket.next().await {
                if let tungstenite::Message::Close(frame) = message {
                    return frame.map(|frame| u16::from(frame.code));
                }
            }
            None
        };
        tokio::time::timeout(Duration::from_secs(10), read).await.expect("closed in time")
    }

    async fn next_room_message(socket: &mut WebSocketStream<TlsStream<TcpStream>>) -> RoomMsg {
        loop {
            let message = tokio::time::timeout(Duration::from_secs(10), socket.next())
                .await
                .expect("a message in time")
                .expect("open")
                .expect("read");
            if let tungstenite::Message::Text(text) = message {
                return RoomMsg::parse(text.as_str()).expect("a room message").0;
            }
        }
    }

    fn hello(protocol: u32, epoch: &str) -> tungstenite::Message {
        let hello = serde_json::json!({
            "t": "hello", "protocol": protocol, "model": 5, "app": "test", "main_id": Uuid::from_u128(9),
            "main_name": "Raw main", "epoch": epoch,
        });
        tungstenite::Message::text(hello.to_string())
    }

    /// A state message of `tee`'s, renumbered and in another epoch if asked.
    fn state_text(tee: &Tee, epoch: &str, seq: u64) -> String {
        let mut state: serde_json::Value = serde_json::from_str(&tee.current().expect("a state").text).expect("JSON");
        state["epoch"] = serde_json::json!(epoch);
        state["seq"] = serde_json::json!(seq);
        state.to_string()
    }

    #[test]
    fn a_main_attaches_with_the_key_check_and_its_states_are_followed_in_order() {
        let test = start_test("room-follow");
        let attached = attach(&test);
        {
            let store = test.shared.store.lock().unwrap();
            assert_eq!(store.saved.main.len(), 1);
            assert_eq!(store.saved.main[0].role, Role::Main);
            assert!(store.saved.paired.is_empty(), "a main desk is kept apart from paired programs");
        }
        assert_eq!(attached.room.fingerprint, test.cert.fingerprint);
        assert_eq!(attached.room.box_id, crate::room::box_id_of(&test.cert.fingerprint));
        let tee = Tee::new().expect("tee");
        show(&tee, "Verse one");
        let link = link::test_link(attached.room.clone(), attached.token.clone(), tee.clone());
        wait_for("the first state", || applied_seq(&test) == Some(1));
        wait_for("the box's status", || link.status().box_hash == link.status().sent_hash);
        assert!(link.status().connected);
        {
            let follow = test.shared.follow.lock().unwrap();
            assert!(follow.connected);
            assert_eq!(follow.words.as_deref(), Some("Verse one"));
            assert!(follow.missing.is_empty(), "the theme came first: {:?}", follow.missing);
            assert_eq!(follow.state_hash, link.status().sent_hash);
        }
        let shown = show(&tee, "Verse two");
        tee.take(&OutputMsg::Show(shown));
        wait_for("the second state", || applied_seq(&test) == Some(2));
        assert_eq!(test.shared.follow.lock().unwrap().words.as_deref(), Some("Verse two"));
        assert_eq!(tee.current().unwrap().seq, 2, "the same state again isn't numbered again");

        // A box that lost what it had (started again) gets the theme and the newest state on the
        // link's next connection: documents are counted per connection.
        *test.shared.follow.lock().unwrap() = crate::room::follow::Follower::default();
        test.shared.kick_main_link(None, close::DISCONNECTED);
        wait_for("the snapshot after reconnecting", || applied_seq(&test) == Some(2));
        let follow = test.shared.follow.lock().unwrap();
        assert!(follow.missing.is_empty(), "the theme came again: {:?}", follow.missing);
        assert_eq!(follow.words.as_deref(), Some("Verse two"));
    }

    /// `show`, with the words in a theme of its own: theme `n`.
    fn show_in_theme(tee: &Tee, n: usize) {
        // One theme with its ids for all: the built-in one is made with new ids each time.
        static BASE: std::sync::OnceLock<sp_model::Theme> = std::sync::OnceLock::new();
        let base = BASE.get_or_init(sp_model::Theme::builtin);
        let mut frame = room_wire::tests::frame();
        let theme = sp_model::Theme { name: format!("Theme {n}"), ..base.clone() };
        frame.slide = Some(Arc::new(room_wire::tests::song_slide(&format!("In theme {n}"))));
        frame.theme = Arc::new(theme);
        frame.version = None;
        tee.take(&OutputMsg::Show(frame));
    }

    /// The box holds a few themes only: one it let go of comes again before the state that names
    /// it, and one it lacks all the same is sent again with that state.
    #[test]
    fn a_theme_the_box_let_go_of_comes_again() {
        let test = start_test("room-themes");
        let attached = attach(&test);
        let tee = Tee::new().expect("tee");
        let link = link::test_link(attached.room.clone(), attached.token.clone(), tee.clone());
        let themes = room_wire::MOST_DOCS + 4;
        for n in (0..themes).chain([0, 1]) {
            show_in_theme(&tee, n);
            let seq = tee.current().expect("a state").seq;
            wait_for("the state", || applied_seq(&test) == Some(seq));
            assert!(test.shared.follow.lock().unwrap().missing.is_empty(), "theme {n} was there with its state");
        }
        // The box loses what it had with the link up: the next state in the same theme is drawn
        // with it all the same.
        *test.shared.follow.lock().unwrap() = crate::room::follow::Follower::default();
        show_in_theme(&tee, 1);
        show_in_theme(&tee, 0);
        let seq = tee.current().expect("a state").seq;
        wait_for("the theme sent again", || {
            let follow = test.shared.follow.lock().unwrap();
            follow.applied.as_ref().is_some_and(|applied| applied.seq == seq) && follow.missing.is_empty()
        });
        wait_for("the main told", || link.status().missing.is_empty());
        assert!(link.status().connected);
    }

    #[test]
    fn a_replayed_seq_is_ignored_and_a_new_epoch_is_taken() {
        let test = start_test("room-replay");
        let attached = attach(&test);
        let tee = Tee::new().expect("tee");
        show(&tee, "Kept");
        let first = state_text(&tee, "one", 5);
        show(&tee, "Replayed");
        let older = state_text(&tee, "one", 3);
        let again = state_text(&tee, "one", 5);
        let later = state_text(&tee, "two", 1);
        test.runtime.block_on(async {
            let mut socket = room_socket(&test, Some(&attached.token)).await.expect("connected");
            socket.send(hello(room_wire::PROTOCOL, "one")).await.expect("sent");
            assert!(matches!(next_room_message(&mut socket).await, RoomMsg::Welcome { applied: None, .. }));
            for text in [&first, &older, &again] {
                socket.send(tungstenite::Message::text(text.clone())).await.expect("sent");
                let RoomMsg::Status { applied, .. } = next_room_message(&mut socket).await else { panic!("a status") };
                assert_eq!(applied.map(|applied| (applied.epoch, applied.seq)), Some(("one".to_owned(), 5)));
            }
            assert_eq!(test.shared.follow.lock().unwrap().words.as_deref(), Some("Kept"));
            // The main started again: a new epoch, whatever its number.
            socket.send(tungstenite::Message::text(later.clone())).await.expect("sent");
            let RoomMsg::Status { applied, .. } = next_room_message(&mut socket).await else { panic!("a status") };
            assert_eq!(applied.map(|applied| (applied.epoch, applied.seq)), Some(("two".to_owned(), 1)));
            assert_eq!(test.shared.follow.lock().unwrap().words.as_deref(), Some("Replayed"));
            // The box's own show back on its screens: the same state sent again is taken, as a
            // link that comes back without the main starting again sends it.
            test.shared.follow.lock().unwrap().left();
            socket.send(tungstenite::Message::text(later.clone())).await.expect("sent");
            let RoomMsg::Status { applied, .. } = next_room_message(&mut socket).await else { panic!("a status") };
            assert_eq!(applied.map(|applied| (applied.epoch, applied.seq)), Some(("two".to_owned(), 1)));
            assert!(
                test.shared.follow.lock().unwrap().take_change().is_some_and(|change| change.is_some()),
                "taken again, to be drawn"
            );
        });
    }

    #[test]
    fn only_a_main_desk_is_let_in_and_its_token_nowhere_else() {
        let test = start_test("room-roles");
        let main = attach(&test).token;
        let (code, _) = test.shared.open_pairing(Role::Buttons).expect("opened");
        let buttons = test.paired_token(&code, "Stream Deck");
        let page = test.token();
        test.runtime.block_on(async {
            for other in [&buttons, &page] {
                let mut socket = room_socket(&test, Some(other)).await.expect("upgraded");
                assert_eq!(closed_with(&mut socket).await, Some(close::NOT_MAIN));
            }
            // No token: refused before any upgrade.
            match room_socket(&test, None).await {
                Err(tungstenite::Error::Http(response)) => assert_eq!(response.status().as_u16(), 401),
                other => panic!("{:?}", other.map(|_| ())),
            }
            // A main desk's token opens no page.
            match test.socket(&main, Some(&test.origin())).await {
                Err(tungstenite::Error::Http(response)) => assert_eq!(response.status().as_u16(), 401),
                other => panic!("{:?}", other.map(|_| ())),
            }
        });
        // Nor the page: it is answered as if no token came.
        let cookie = format!("{COOKIE}={main}");
        let with_main = test.runtime.block_on(test.http("GET", "/", &[("Cookie", cookie.as_str())], b""));
        let without = test.runtime.block_on(test.http("GET", "/", &[], b""));
        assert_eq!((with_main.status, with_main.body), (without.status, without.body));
    }

    #[test]
    fn the_wrong_protocol_is_refused_with_4426() {
        let test = start_test("room-protocol");
        let token = attach(&test).token;
        test.runtime.block_on(async {
            let mut socket = room_socket(&test, Some(&token)).await.expect("connected");
            socket.send(hello(room_wire::PROTOCOL + 1, "one")).await.expect("sent");
            assert!(matches!(next_room_message(&mut socket).await, RoomMsg::Refused { .. }));
            assert_eq!(closed_with(&mut socket).await, Some(close::PROTOCOL));
        });
    }

    #[test]
    fn a_message_of_1_mib_and_1_byte_is_closed_with_4413() {
        let test = start_test("room-large");
        let token = attach(&test).token;
        test.runtime.block_on(async {
            let mut socket = room_socket(&test, Some(&token)).await.expect("connected");
            socket.send(hello(room_wire::PROTOCOL, "one")).await.expect("sent");
            next_room_message(&mut socket).await;
            let large = format!("\"{}\"", "a".repeat(room_wire::MOST_TEXT_BYTES - 1));
            assert_eq!(large.len(), room_wire::MOST_TEXT_BYTES + 1);
            socket.send(tungstenite::Message::text(large)).await.expect("sent");
            assert_eq!(closed_with(&mut socket).await, Some(close::TOO_MUCH));
        });
        assert!(test.fake.logged.lock().unwrap().iter().any(|line| line.contains("1048577 bytes")));
    }

    /// What a network that stood still delivers at once: the link stays, and the newest state is
    /// the one on the screens, soon after; also when the main goes straight after sending it.
    /// (Whether they came within a second is asked only where this computer sent them so fast.)
    #[test]
    fn of_more_than_50_states_a_second_the_newest_is_followed() {
        let test = start_test("room-flood");
        let token = attach(&test).token;
        let tee = Tee::new().expect("tee");
        show(&tee, "Again and again");
        let texts = |seqs: std::ops::RangeInclusive<u64>| -> Vec<String> {
            seqs.map(|seq| state_text(&tee, "one", seq)).collect()
        };
        let (sent, rest) = (texts(1..=120), texts(121..=300));
        let at_once = test.runtime.block_on(async {
            let mut socket = room_socket(&test, Some(&token)).await.expect("connected");
            socket.send(hello(room_wire::PROTOCOL, "one")).await.expect("sent");
            next_room_message(&mut socket).await;
            let began = Instant::now();
            for text in sent {
                socket.send(tungstenite::Message::text(text)).await.expect("sent");
            }
            let mut answers = 0;
            loop {
                let RoomMsg::Status { applied, .. } = next_room_message(&mut socket).await else { panic!("a status") };
                answers += 1;
                if applied.map(|applied| applied.seq) == Some(120) {
                    break;
                }
            }
            let at_once = began.elapsed() < Duration::from_millis(900);
            assert!(answers < 120 || !at_once, "each applied, whatever their number");
            for text in rest {
                socket.send(tungstenite::Message::text(text)).await.expect("sent");
            }
            socket.close(None).await.expect("closed");
            // Read to the end: a socket gone with answers unread would cut off what it sent.
            let read = async { while let Some(Ok(_)) = socket.next().await {} };
            tokio::time::timeout(Duration::from_secs(10), read).await.expect("closed in time");
            at_once
        });
        wait_for("the last state", || applied_seq(&test) == Some(300));
        let logged = test.fake.logged.lock().unwrap().iter().filter(|line| line.contains("50 states")).count();
        assert!(logged == 1 || (logged == 0 && !at_once), "logged {logged} times");
    }

    /// A box that takes a state and says nothing back is taken for gone within seconds, and the
    /// link is made again; one with nothing to answer isn't.
    #[test]
    fn a_box_that_stops_answering_is_connected_to_again() {
        let test = start_test("room-silent");
        let attached = attach(&test);
        let tee = Tee::new().expect("tee");
        show(&tee, "Before");
        let link = link::test_link(attached.room.clone(), attached.token.clone(), tee.clone());
        wait_for("the first answer", || {
            let status = link.status();
            status.sent_hash.is_some() && status.box_hash == status.sent_hash
        });
        std::thread::sleep(Duration::from_millis(3500));
        let connected = || test.fake.logged.lock().unwrap().iter().filter(|line| line.ends_with("connected.")).count();
        assert!(link.status().connected);
        assert_eq!(connected(), 1, "answered, it was left as it is");
        // The box stands still.
        let held = test.shared.follow.lock().unwrap();
        show(&tee, "Not answered");
        // (Why is said just after it is let go.)
        wait_for("the link dropped, and why", || {
            let status = link.status();
            !status.connected && status.problem.is_some_and(|problem| problem.contains("stopped answering"))
        });
        drop(held);
        wait_for("the link again", || link.status().connected && applied_seq(&test) == Some(2));
    }

    /// A message the box refused ends the link for a while, not for good: the main says why, and
    /// tries again.
    #[test]
    fn a_main_whose_message_was_refused_tries_again() {
        let test = start_test("room-refused");
        let attached = attach(&test);
        let tee = Tee::new().expect("tee");
        show(&tee, "Before");
        let link = link::test_link(attached.room.clone(), attached.token.clone(), tee.clone());
        wait_for("the link", || applied_seq(&test) == Some(1));
        test.shared.kick_main_link(None, close::TOO_MUCH);
        wait_for("the main to say why", || {
            let status = link.status();
            !status.connected && status.problem.is_some_and(|problem| problem.contains("refused what was sent"))
        });
        assert!(!link.status().stopped);
        show(&tee, "After");
        wait_for("the link again", || applied_seq(&test) == Some(2));
        assert!(link.status().connected);
    }

    #[test]
    fn a_wrong_key_is_refused_before_anything_is_written() {
        let real = start_test("room-real-key");
        let other = start_test("room-other-key");
        let attached = attach(&real);
        // The attach: a key check that isn't the box's sends no code; the code still works.
        let (code, _) = other.shared.open_pairing(Role::Main).expect("opened");
        let check = crate::remote::key_check(&real.cert.fingerprint);
        let refused =
            other.runtime.block_on(link::attach(address(&other), code.clone(), check, "Test main".to_owned()));
        let problem = refused.err().expect("refused");
        assert!(problem.contains("doesn't match"), "{problem}");
        assert!(other.shared.store.lock().unwrap().saved.main.is_empty());
        assert_eq!(other.pair(&code, "Stream Deck").status, 200, "the code was never sent");
        // The link: the real box's pin, another box at its address.
        let mut room = attached.room.clone();
        room.address = other.host();
        let tee = Tee::new().expect("tee");
        show(&tee, "Not for that box");
        let link = link::test_link(room, attached.token.clone(), tee);
        wait_for("the refusal", || link.status().problem.is_some_and(|problem| problem.contains("another key")));
        assert!(other.shared.connects.lock().unwrap().is_empty(), "no request reached the other box");
        assert!(other.shared.follow.lock().unwrap().applied.is_none());
        assert!(!link.status().connected);
    }

    #[test]
    fn forgetting_the_main_at_the_box_closes_its_link_and_it_stops() {
        let test = start_test("room-forget");
        let attached = attach(&test);
        let tee = Tee::new().expect("tee");
        show(&tee, "Before");
        let link = link::test_link(attached.room.clone(), attached.token.clone(), tee);
        wait_for("the link", || applied_seq(&test) == Some(1));
        assert!(test.shared.store.lock().unwrap().forget(&attached.room.device) == Ok(true));
        test.shared.sign_out(&attached.room.device);
        wait_for("the link to stop", || link.status().stopped);
        assert!(link.status().problem.unwrap().contains("attach it again"));
        wait_for("the box to see it gone", || !test.shared.follow.lock().unwrap().connected);
        // The box keeps what it had.
        assert_eq!(applied_seq(&test), Some(1));
    }

    #[test]
    fn a_second_attach_replaces_the_first_and_detach_forgets_it_at_the_box() {
        let test = start_test("room-replace");
        let first = attach(&test);
        let tee = Tee::new().expect("tee");
        show(&tee, "First");
        let first_link = link::test_link(first.room.clone(), first.token.clone(), tee.clone());
        wait_for("the first link", || first_link.status().connected);
        let second = attach(&test);
        wait_for("the first link to stop", || first_link.status().stopped);
        {
            let store = test.shared.store.lock().unwrap();
            assert_eq!(store.saved.main.len(), 1);
            assert_eq!(store.saved.main[0].id, second.room.device);
        }
        let second_link = link::test_link(second.room.clone(), second.token.clone(), tee);
        wait_for("the second link", || second_link.status().connected);
        second_link.detach_for_test();
        wait_for("the box to forget it", || test.shared.store.lock().unwrap().saved.main.is_empty());
        wait_for("the box to let it go", || test.shared.follow.lock().unwrap().main.is_none());
    }

    /// Rule 4 (owner, 16 Dec): the room's admin disconnects the box from its main: the main's
    /// link closes with 4423 and the main says why; it stays paired, and is refused with 423,
    /// sending nothing, until the admin turns following back on, when it is let in again and its
    /// newest state followed.
    #[test]
    fn the_admins_disconnect_keeps_the_main_out_until_it_is_turned_back_on() {
        let test = start_test("room-admin-off");
        let attached = attach(&test);
        let tee = Tee::new().expect("tee");
        show(&tee, "Before");
        let link = link::test_link(attached.room.clone(), attached.token.clone(), tee.clone());
        wait_for("the link", || applied_seq(&test) == Some(1));
        test.shared.set_main_off(true).expect("disconnected");
        wait_for("the main to say why", || {
            let status = link.status();
            status.admin_off && !status.connected && status.problem.is_some_and(|p| p.contains("admin disconnected"))
        });
        wait_for("the box to see it gone", || !test.shared.follow.lock().unwrap().connected);
        assert!(!link.status().stopped, "it tries again");
        assert_eq!(test.shared.store.lock().unwrap().saved.main.len(), 1, "still paired");
        // Refused at the door, as a main the admin disconnected.
        test.runtime.block_on(async {
            match room_socket(&test, Some(&attached.token)).await {
                Err(tungstenite::Error::Http(response)) => assert_eq!(response.status().as_u16(), 423),
                other => panic!("let in: {:?}", other.map(|_| "a socket")),
            }
        });
        // What the main shows meanwhile isn't followed.
        show(&tee, "While disconnected");
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!(applied_seq(&test), Some(1));
        // Turned back on: let in again, and its newest state followed.
        test.shared.set_main_off(false).expect("connected");
        wait_for("the main followed again", || applied_seq(&test) == Some(2));
        wait_for("the main's status", || {
            let status = link.status();
            status.connected && !status.admin_off
        });
    }

    /// Rule 5 (owner, 16 Dec): the main lets go of the room: its link closes with 4411, the box
    /// says the main let go (so the room phone may take over, as when the main has gone), keeps
    /// what it applied, and the main doesn't come back by itself.
    #[test]
    fn a_main_that_lets_go_says_so_and_does_not_come_back_by_itself() {
        let test = start_test("room-let-go");
        let attached = attach(&test);
        let tee = Tee::new().expect("tee");
        show(&tee, "Before");
        let link = link::test_link(attached.room.clone(), attached.token.clone(), tee.clone());
        wait_for("the link", || applied_seq(&test) == Some(1));
        link.release_for_test();
        wait_for("the box to see the main let go", || {
            let follow = test.shared.follow.lock().unwrap();
            follow.let_go && !follow.connected
        });
        wait_for("the main's status", || link.status().let_go && !link.status().connected);
        assert_eq!(applied_seq(&test), Some(1), "the picture kept");
        show(&tee, "After");
        std::thread::sleep(Duration::from_millis(1500));
        assert!(!test.shared.follow.lock().unwrap().connected, "it came back by itself");
        assert_eq!(applied_seq(&test), Some(1));
        assert_eq!(test.shared.store.lock().unwrap().saved.main.len(), 1, "still paired");
        assert!(!test.shared.main_holds(Instant::now()), "the room is still kept for a main that let go");
    }

    /// A main that quits says so as its link closes, and the room is free at once; one whose link
    /// breaks off without a word has the room kept for it for a time.
    #[test]
    fn a_main_that_quits_frees_the_room_at_once_and_a_link_lost_does_not() {
        let test = start_test("room-goodbye");
        let attached = attach(&test);
        let tee = Tee::new().expect("tee");
        show(&tee, "Before");
        let link = link::test_link(attached.room.clone(), attached.token.clone(), tee.clone());
        wait_for("the link", || applied_seq(&test) == Some(1));
        assert!(test.shared.main_holds(Instant::now()));
        drop(link);
        wait_for("the box to see the main gone", || !test.shared.follow.lock().unwrap().connected);
        assert!(!test.shared.main_holds(Instant::now()), "kept for a main that quit");
        // Linked, and cut without a close.
        test.runtime.block_on(async {
            let mut socket = room_socket(&test, Some(&attached.token)).await.expect("connected");
            let hello = RoomMsg::Hello {
                protocol: room_wire::PROTOCOL,
                model: sp_model::FORMAT_VERSION,
                app: "test".to_owned(),
                main_id: sp_model::Uuid::from_u128(7),
                main_name: "Test main".to_owned(),
                epoch: "two".to_owned(),
            };
            let hello = serde_json::to_string(&hello).expect("json");
            socket.send(tungstenite::Message::text(hello)).await.expect("sent");
            while !test.shared.follow.lock().unwrap().connected {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        });
        wait_for("the box to see the link lost", || !test.shared.follow.lock().unwrap().connected);
        let now = Instant::now();
        assert!(test.shared.main_holds(now), "a hiccup frees the room");
        assert!(!test.shared.main_holds(now + crate::room::follow::MAIN_LOST_FOR));
    }
}

/// Pictures and videos sent from a page (`upload`).
mod uploads {
    use std::path::Path;

    use super::*;

    const GIB: u64 = 1024 * 1024 * 1024;

    /// A disk with room to spare.
    fn plenty(_: &Path) -> Option<u64> {
        Some(100 * GIB)
    }

    /// A disk with 3000 bytes free.
    fn nearly_full(_: &Path) -> Option<u64> {
        Some(3000)
    }

    /// A disk whose free space can't be read.
    fn unknown(_: &Path) -> Option<u64> {
        None
    }

    /// An MP4's first 64 bytes.
    fn ftyp_mp4() -> Vec<u8> {
        let mut head = b"\0\0\0\x18ftypisom\0\0\x02\0isomiso2".to_vec();
        head.resize(64, 0);
        head
    }

    /// A PNG's first bytes, then `size` bytes in all, made different by `mark`.
    fn png(size: usize, mark: u8) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.resize(size, mark);
        bytes
    }

    /// Percent-encoded, as the page's `encodeURIComponent` sends a name.
    fn encoded(name: &str) -> String {
        name.bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect()
    }

    struct Folders {
        media: PathBuf,
        uploading: PathBuf,
    }

    impl Folders {
        fn in_media(&self) -> Vec<String> {
            names_in(&self.media)
        }

        fn left_writing(&self) -> Vec<String> {
            names_in(&self.uploading)
        }
    }

    fn names_in(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .map(|entries| entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        names.sort();
        names
    }

    impl Test {
        /// Takes files into the test's own folders, leaving `keep_free` on a disk with `free`.
        fn take_files(&self, keep_free: u64, free: fn(&Path) -> Option<u64>) -> Folders {
            let folders = Folders { media: self.folder.join("Media"), uploading: self.folder.join(".uploading") };
            self.shared.set_upload_place(Some(upload::Place {
                media: folders.media.clone(),
                uploading: folders.uploading.clone(),
                keep_free,
                free,
            }));
            folders
        }

        /// A file sent as the page sends it: this server's Origin, the device's cookie, the bytes
        /// as `application/octet-stream`, the name percent-encoded; `?check` with `check` as the
        /// size the page says, and `body` the first bytes.
        async fn upload_request(&self, token: Option<&str>, name: &str, body: &[u8], check: Option<u64>) -> Answer {
            let (origin, name) = (self.origin(), encoded(name));
            let cookie = token.map(|token| format!("{COOKIE}={token}"));
            let size = check.map(|size| size.to_string());
            let mut headers = vec![
                ("Origin", origin.as_str()),
                ("Content-Type", "application/octet-stream"),
                ("X-SP-Name", name.as_str()),
            ];
            if let Some(cookie) = &cookie {
                headers.push(("Cookie", cookie.as_str()));
            }
            if let Some(size) = &size {
                headers.push(("X-SP-Size", size.as_str()));
            }
            let path = if check.is_some() { "/api/media/upload?check" } else { "/api/media/upload" };
            self.post(path, &headers, body).await
        }

        /// A POST with its body in the same write as its head, and the answer read even when the
        /// server answers before reading the body (a refusal), as a browser reads it.
        async fn post(&self, path: &str, headers: &[(&str, &str)], body: &[u8]) -> Answer {
            let mut stream = self.tls().await.expect("connected");
            let mut request = format!(
                "POST {path} HTTP/1.1\r\nConnection: close\r\nHost: {}\r\nContent-Length: {}\r\n",
                self.host(),
                body.len()
            );
            for (name, value) in headers {
                request.push_str(&format!("{name}: {value}\r\n"));
            }
            request.push_str("\r\n");
            let mut bytes = request.into_bytes();
            bytes.extend_from_slice(body);
            let _ = stream.write_all(&bytes).await;
            let _ = stream.flush().await;
            let mut answer = Vec::new();
            let _ = tokio::time::timeout(Duration::from_secs(10), stream.read_to_end(&mut answer)).await;
            Answer::parse(&answer)
        }

        fn upload(&self, token: Option<&str>, name: &str, body: &[u8]) -> Answer {
            self.runtime.block_on(self.upload_request(token, name, body, None))
        }

        fn upload_check(&self, token: &str, name: &str, size: u64, head: &[u8]) -> Answer {
            self.runtime.block_on(self.upload_request(Some(token), name, head, Some(size)))
        }

        /// A file begun and not finished: `sent` of the `size` bytes it says, on a connection
        /// held open until it is dropped.
        async fn upload_begun(&self, token: &str, name: &str, size: usize, sent: usize) -> TlsStream<TcpStream> {
            let mut stream = self.tls().await.expect("connected");
            let head = format!(
                "POST /api/media/upload HTTP/1.1\r\nConnection: close\r\nHost: {}\r\nOrigin: {}\r\nCookie: {COOKIE}={token}\r\n\
                 Content-Type: application/octet-stream\r\nX-SP-Name: {}\r\nContent-Length: {size}\r\n\r\n",
                self.host(),
                self.origin(),
                encoded(name)
            );
            stream.write_all(head.as_bytes()).await.expect("sent");
            stream.write_all(&png(size, 1)[..sent]).await.expect("sent");
            stream.flush().await.expect("sent");
            stream
        }
    }

    fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
        let until = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < until, "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_picture_sent_from_a_page_is_written_moved_into_media_and_added() {
        let test = start_test("upload-added");
        let folders = test.take_files(0, plenty);
        let token = test.token();
        let answer = test.upload(Some(&token), "Sky.png", &png(3000, 1));
        assert_eq!(answer.status, 200, "{}", answer.text());
        assert_eq!(said(&answer)["ok"], true);
        assert_eq!(said(&answer)["text"], "Added Sky.png to the media bin.");
        // The connection let last for the sending ends with it.
        assert_eq!(answer.header("connection"), Some("close"));
        assert_eq!(folders.in_media(), ["Sky.png"]);
        assert_eq!(std::fs::read(folders.media.join("Sky.png")).expect("kept"), png(3000, 1));
        assert!(folders.left_writing().is_empty(), "{:?}", folders.left_writing());
        // Another picture of the same name is numbered, never written over the first.
        let answer = test.upload(Some(&token), "Sky.png", &png(3000, 2));
        assert_eq!(answer.status, 200, "{}", answer.text());
        assert_eq!(folders.in_media(), ["Sky 2.png", "Sky.png"]);
        // The same picture again is the one there: nothing more is kept.
        let answer = test.upload(Some(&token), "Again.png", &png(3000, 1));
        assert_eq!(answer.status, 200, "{}", answer.text());
        assert_eq!(folders.in_media(), ["Sky 2.png", "Sky.png"]);
        assert!(folders.left_writing().is_empty(), "{:?}", folders.left_writing());
        let uploaded = test.fake.uploaded.lock().unwrap().clone();
        let expected = [
            (folders.media.join("Sky.png"), true),
            (folders.media.join("Sky 2.png"), true),
            (folders.media.join("Sky.png"), false),
        ];
        assert_eq!(uploaded, expected);
    }

    /// A file the app takes long to read (a long video on a small computer) is no failure: the page
    /// is told in time that it came and is still being read, and the same device's next file is
    /// taken meanwhile.
    #[test]
    fn a_file_still_being_read_is_said_so_and_holds_up_no_other() {
        let test = start_test("upload-reading");
        let _folders = test.take_files(0, plenty);
        let token = test.token();
        let started = Instant::now();
        let (first, second) = (png(3000, 1), png(3000, 2));
        let (slow, next) = test.runtime.block_on(async {
            let slow = test.upload_request(Some(&token), "Slow.png", &first, None);
            let next = async {
                while test.fake.reading.lock().unwrap().is_empty() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                let answer = test.upload_request(Some(&token), "Sky.png", &second, None).await;
                (answer, started.elapsed())
            };
            tokio::join!(slow, next)
        });
        let (next, taken) = next;
        assert_eq!(next.status, 200, "{}", next.text());
        assert!(taken < Duration::from_millis(500), "the next waited for the first: {taken:?}");
        assert!(started.elapsed() < Duration::from_secs(10));
        assert_eq!(slow.status, 200, "{}", slow.text());
        assert!(slow.text().contains("Slow.png was sent, and is still being read."), "{}", slow.text());
        assert!(slow.text().contains("\"reading\":true"), "{}", slow.text());
    }

    #[test]
    fn a_file_larger_than_what_is_gathered_at_once_comes_whole_and_in_order() {
        let test = start_test("upload-large");
        let folders = test.take_files(0, plenty);
        let token = test.token();
        // A PNG's head, then 2.5 MB that differ from place to place, so a piece written twice,
        // left out or out of order shows.
        let mut bytes = png(16, 0);
        bytes.extend((0..5 * 1024 * 1024 / 2).map(|at: u32| (at.wrapping_mul(2_654_435_761) >> 13) as u8));
        let answer = test.upload(Some(&token), "Large.png", &bytes);
        assert_eq!(answer.status, 200, "{}", answer.text());
        let kept = std::fs::read(folders.media.join("Large.png")).expect("kept");
        assert_eq!(kept.len(), bytes.len());
        assert!(kept == bytes, "the file kept isn't the one sent");
        assert!(folders.left_writing().is_empty(), "{:?}", folders.left_writing());
    }

    #[test]
    fn only_a_device_that_runs_the_show_from_this_page_may_send_a_file() {
        let test = start_test("upload-who");
        let folders = test.take_files(0, plenty);
        // No device.
        let answer = test.upload(None, "Sky.png", &png(300, 1));
        assert_eq!(answer.status, 401, "{}", answer.text());
        assert_eq!(said(&answer)["text"], "Sign in again to add pictures and videos from here.");
        // A program paired for buttons.
        let (code, _) = test.shared.open_pairing(Role::Buttons).expect("opened");
        let buttons = test.paired_token(&code, "Deck");
        let answer = test.upload(Some(&buttons), "Sky.png", &png(300, 1));
        assert_eq!(answer.status, 403, "{}", answer.text());
        assert_eq!(said(&answer)["text"], "This device can't add pictures and videos.");
        // A signed-in page elsewhere: no Origin of this server's.
        let token = test.token();
        let cookie = format!("{COOKIE}={token}");
        let headers = [
            ("Origin", "https://elsewhere.example"),
            ("Cookie", cookie.as_str()),
            ("Content-Type", "application/octet-stream"),
            ("X-SP-Name", "Sky.png"),
        ];
        let answer = test.runtime.block_on(test.post("/api/media/upload", &headers, &png(300, 1)));
        assert_eq!(answer.status, 403, "{}", answer.text());
        // As a form or as text, which another site's page could send without asking first.
        for kind in ["text/plain", "multipart/form-data; boundary=x", "application/x-www-form-urlencoded"] {
            let origin = test.origin();
            let headers = [
                ("Origin", origin.as_str()),
                ("Cookie", cookie.as_str()),
                ("Content-Type", kind),
                ("X-SP-Name", "Sky.png"),
            ];
            let answer = test.runtime.block_on(test.post("/api/media/upload", &headers, &png(300, 1)));
            assert_eq!(answer.status, 415, "{kind}: {}", answer.text());
        }
        // A GET, told what is taken.
        let get = test.get("/api/media/upload", Some(&token));
        assert_eq!((get.status, get.header("allow")), (405, Some("POST")));
        assert!(folders.in_media().is_empty() && folders.left_writing().is_empty());
        assert!(test.fake.uploaded.lock().unwrap().is_empty());
        // The room's phone may, as a page signed in with the password may.
        let code = test.shared.open_room().expect("a code");
        let room = test.joined_token(&code);
        let answer = test.upload(Some(&room), "Room.png", &png(300, 3));
        assert_eq!(answer.status, 200, "{}", answer.text());
        let answer = test.upload(Some(&token), "Desk.png", &png(300, 4));
        assert_eq!(answer.status, 200, "{}", answer.text());
        assert_eq!(folders.in_media(), ["Desk.png", "Room.png"]);
    }

    #[test]
    fn the_wrong_kind_and_too_little_room_are_refused_and_leave_nothing() {
        let test = start_test("upload-limits");
        let folders = test.take_files(0, plenty);
        let token = test.token();
        // Neither a picture nor a video, by its name.
        for name in ["notes.txt", "song.pro", "show.exe", "Sky", "Sky.png.exe", ".png", "Sky.svg", "Sky.psd"] {
            let answer = test.upload(Some(&token), name, &png(300, 1));
            assert_eq!(answer.status, 415, "{name}: {}", answer.text());
        }
        // A picture by its name that isn't one by its bytes, or another kind than its name says.
        let mut jpeg = vec![0xFF, 0xD8, 0xFF, 0xE0];
        jpeg.resize(300, 0);
        for (name, bytes) in
            [("Sky.png", jpeg.clone()), ("Sky.jpg", png(300, 1)), ("Clip.mp4", png(300, 1)), ("Sky.png", vec![0; 300])]
        {
            let answer = test.upload(Some(&token), name, &bytes);
            assert_eq!(answer.status, 415, "{name}: {}", answer.text());
            assert_eq!(said(&answer)["text"], format!("{name} isn't what its name says it is, so it isn't added."));
        }
        // A JPEG named as one is taken.
        let answer = test.upload(Some(&token), "Sky.JPG", &jpeg);
        assert_eq!(answer.status, 200, "{}", answer.text());
        assert_eq!(folders.in_media(), ["Sky.jpg"]);
        // Leaving less than the floor: 3000 free, 2000 to keep, 1500 asked.
        let test = start_test("upload-floor");
        let folders = test.take_files(2000, nearly_full);
        let token = test.token();
        let answer = test.upload(Some(&token), "Sky.png", &png(1500, 1));
        assert_eq!(answer.status, 507, "{}", answer.text());
        assert_eq!(
            said(&answer)["text"],
            "There isn't room for Sky.png on this computer: it would leave less than 1 MB free."
        );
        let answer = test.upload(Some(&token), "Small.png", &png(900, 1));
        assert_eq!(answer.status, 200, "{}", answer.text());
        assert_eq!(folders.in_media(), ["Small.png"]);
        assert!(folders.left_writing().is_empty(), "{:?}", folders.left_writing());
    }

    #[test]
    fn a_name_with_folders_dots_or_hidden_characters_is_kept_as_its_last_part() {
        let test = start_test("upload-names");
        let folders = test.take_files(0, plenty);
        let token = test.token();
        let sent = [
            ("../../Escape.png", "Escape.png"),
            ("/etc/Rooted.png", "Rooted.png"),
            ("C:\\Users\\Back.png", "Back.png"),
            ("..Hidden.png", "Hidden.png"),
            ("\u{202E}Turned.png", "Turned.png"),
            ("Colon: and star*.png", "Colon- and star-.png"),
        ];
        for (at, (name, _)) in sent.iter().enumerate() {
            let answer = test.upload(Some(&token), name, &png(300, at as u8));
            assert_eq!(answer.status, 200, "{name}: {}", answer.text());
        }
        let mut kept: Vec<String> = sent.iter().map(|(_, kept)| (*kept).to_owned()).collect();
        kept.sort();
        assert_eq!(folders.in_media(), kept);
        // Nothing outside the Media folder.
        assert_eq!(names_in(&test.folder).iter().filter(|name| name.ends_with(".png")).count(), 0);
        // A name that turns `.exe` around to look like a picture's is no picture's.
        let answer = test.upload(Some(&token), "Photo\u{202E}gnp.exe", &png(300, 9));
        assert_eq!(answer.status, 415, "{}", answer.text());
    }

    #[test]
    fn one_file_at_a_time_from_a_device_and_two_in_all() {
        let test = start_test("upload-one-at-a-time");
        let folders = test.take_files(0, plenty);
        let first = test.token();
        let second = test.token();
        let third = test.token();
        let mut going = test.runtime.block_on(test.upload_begun(&first, "Slow.png", 5000, 100));
        wait_until("the first file is being written", || folders.left_writing().len() == 1);
        // The same device again, sending or asking first.
        let answer = test.upload(Some(&first), "Other.png", &png(300, 1));
        assert_eq!(answer.status, 409, "{}", answer.text());
        assert_eq!(said(&answer)["text"], "One file at a time: wait until the one being sent is in.");
        assert_eq!(test.upload_check(&first, "Other.png", 300, &png(64, 1)).status, 409);
        // Another device may send one meanwhile.
        let mut also = test.runtime.block_on(test.upload_begun(&second, "Also.png", 5000, 100));
        wait_until("the second file is being written", || folders.left_writing().len() == 2);
        // A third waits for one of them.
        let answer = test.upload(Some(&third), "Third.png", &png(300, 1));
        assert_eq!(answer.status, 429, "{}", answer.text());
        assert!(answer.header("retry-after").is_some(), "{:?}", answer.headers);
        // The first is given up part way: its file goes, and its device may send again.
        test.runtime.block_on(async {
            let _ = going.shutdown().await;
        });
        drop(going);
        wait_until("the file given up is taken away", || folders.left_writing().len() == 1);
        let answer = test.upload(Some(&first), "Next.png", &png(300, 2));
        assert_eq!(answer.status, 200, "{}", answer.text());
        // The second finishes.
        test.runtime.block_on(async {
            also.write_all(&png(5000, 1)[100..]).await.expect("sent");
            also.flush().await.expect("sent");
            let mut bytes = Vec::new();
            let _ = tokio::time::timeout(Duration::from_secs(10), also.read_to_end(&mut bytes)).await;
            let answer = Answer::parse(&bytes);
            assert_eq!(answer.status, 200, "{}", answer.text());
        });
        assert_eq!(folders.in_media(), ["Also.png", "Next.png"]);
        assert!(folders.left_writing().is_empty(), "{:?}", folders.left_writing());
    }

    /// A program paired with editing allowed sends its token as `Authorization: Bearer`, with no
    /// Origin: its file is taken as a page's is, and one it was sending as it was forgotten isn't.
    #[test]
    fn a_program_that_edits_sends_a_file_with_its_bearer_token_until_it_is_forgotten() {
        let test = start_test("upload-bearer");
        let folders = test.take_files(0, plenty);
        let (code, _) = test.shared.open_pairing(Role::Control).expect("opened");
        let token = test.paired_token(&code, "A program that edits");
        let bearer = format!("Bearer {token}");
        let headers = [
            ("Authorization", bearer.as_str()),
            ("Content-Type", "application/octet-stream"),
            ("X-SP-Name", "Sky.png"),
        ];
        let answer = test.runtime.block_on(test.post("/api/media/upload", &headers, &png(300, 1)));
        assert_eq!(answer.status, 200, "{}", answer.text());
        assert_eq!(folders.in_media(), ["Sky.png"]);
        // Forgotten part way.
        let id = test.paired()[0].id.clone();
        test.runtime.block_on(async {
            let mut stream = test.tls().await.expect("connected");
            let bytes = png(5000, 2);
            let head = format!(
                "POST /api/media/upload HTTP/1.1\r\nConnection: close\r\nHost: {}\r\nAuthorization: {bearer}\r\n\
                 Content-Type: application/octet-stream\r\nX-SP-Name: Late.png\r\nContent-Length: 5000\r\n\r\n",
                test.host()
            );
            stream.write_all(head.as_bytes()).await.expect("sent");
            stream.write_all(&bytes[..100]).await.expect("sent");
            stream.flush().await.expect("sent");
            while folders.left_writing().is_empty() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            test.shared.store.lock().unwrap().forget(&id).expect("kept");
            stream.write_all(&bytes[100..]).await.expect("sent");
            stream.flush().await.expect("sent");
            let mut answer = Vec::new();
            let _ = tokio::time::timeout(Duration::from_secs(10), stream.read_to_end(&mut answer)).await;
            let answer = Answer::parse(&answer);
            assert_eq!(answer.status, 401, "{}", answer.text());
        });
        assert_eq!(folders.in_media(), ["Sky.png"]);
        assert!(folders.left_writing().is_empty());
    }

    /// What is being sent already counts as taken: a second file that fits only without the first
    /// is refused, and taken once the first is given up.
    #[test]
    fn a_file_being_sent_counts_against_the_room_left() {
        let test = start_test("upload-counted");
        let folders = test.take_files(500, nearly_full);
        let (first, second) = (test.token(), test.token());
        let going = test.runtime.block_on(test.upload_begun(&first, "Slow.png", 2000, 100));
        wait_until("the first file is being written", || folders.left_writing().len() == 1);
        assert_eq!(test.upload(Some(&second), "Sky.png", &png(900, 1)).status, 507);
        assert_eq!(test.upload_check(&second, "Sky.png", 900, &png(64, 1)).status, 507);
        drop(going);
        wait_until("the file given up is taken away", || folders.left_writing().is_empty());
        assert_eq!(test.upload(Some(&second), "Sky.png", &png(900, 1)).status, 200);
    }

    #[test]
    fn a_check_says_what_a_send_would_and_writes_nothing() {
        let test = start_test("upload-check");
        let folders = test.take_files(0, plenty);
        let token = test.token();
        let answer = test.upload_check(&token, "Sky.png", 900, &png(64, 1));
        assert_eq!((answer.status, said(&answer)["ok"].clone()), (200, serde_json::json!(true)), "{}", answer.text());
        assert!(folders.in_media().is_empty() && folders.left_writing().is_empty());
        // No largest file: 60 GB is taken on a disk with 100 GB free and 2 GB to keep, 99 GB isn't.
        let test = start_test("upload-check-size");
        let folders = test.take_files(2 * GIB, plenty);
        let token = test.token();
        assert_eq!(test.upload_check(&token, "Long.mp4", 60 * GIB, &ftyp_mp4()).status, 200);
        let answer = test.upload_check(&token, "Long.mp4", 99 * GIB, &ftyp_mp4());
        assert_eq!(answer.status, 507, "{}", answer.text());
        assert_eq!(
            said(&answer)["text"],
            "There isn't room for Long.mp4 on this computer: it would leave less than 2.0 GB free."
        );
        assert!(folders.in_media().is_empty() && folders.left_writing().is_empty());
        // Free space that can't be read takes nothing.
        let test = start_test("upload-check-unknown");
        let folders = test.take_files(2 * GIB, unknown);
        let token = test.token();
        assert_eq!(test.upload_check(&token, "Sky.png", 900, &png(64, 1)).status, 507);
        assert_eq!(test.upload(Some(&token), "Sky.png", &png(900, 1)).status, 507);
        assert!(folders.in_media().is_empty() && folders.left_writing().is_empty());
        let test = start_test("upload-check-more");
        let folders = test.take_files(0, nearly_full);
        let token = test.token();
        assert_eq!(test.upload_check(&token, "Sky.png", 5000, &png(64, 1)).status, 507);
        assert_eq!(test.upload_check(&token, "Sky.jpg", 900, &png(64, 1)).status, 415);
        assert_eq!(test.upload_check(&token, "Sky.txt", 900, &png(64, 1)).status, 415);
        assert_eq!(test.upload_check(&token, "Sky.png", 0, &png(64, 1)).status, 411);
        assert!(folders.in_media().is_empty() && folders.left_writing().is_empty());
        assert!(test.fake.uploaded.lock().unwrap().is_empty());
    }

    #[test]
    fn what_a_stop_left_part_way_is_taken_away_when_the_server_starts() {
        let test = start_test("upload-sweep");
        let uploading = test.folder.join(".uploading");
        std::fs::create_dir_all(&uploading).expect("made");
        std::fs::write(uploading.join("up-0123.png"), b"part").expect("written");
        std::fs::write(uploading.join("keep.txt"), b"not ours").expect("written");
        test.take_files(0, plenty);
        assert_eq!(names_in(&uploading), ["keep.txt"]);
    }
}

// API audit, 18 Dec 2026. The finding's number
// is in each test's name. One still ignored is the contract its fix should meet: run it with
// `--ignored` to see the finding, and un-ignore it with its fix.

/// A page or program that must wait is told for how long (`Retry-After`), as a sign-in that must
/// wait is: a program can't count down from words.
#[test]
fn audit_a3_a_device_that_connected_too_often_is_told_when_to_try_again() {
    let test = start_test("audit-a3");
    let token = test.token();
    test.runtime.block_on(async {
        let origin = test.origin();
        for _ in 0..20 {
            match test.socket(&token, Some(&origin)).await {
                Ok(mut page) => {
                    let _ = page.close(None).await;
                    tokio::time::sleep(Duration::from_millis(150)).await;
                }
                Err(tungstenite::Error::Http(answer)) => {
                    assert_eq!(answer.status().as_u16(), 429);
                    assert!(
                        answer.headers().get("retry-after").is_some(),
                        "a 429 without Retry-After: {:?}",
                        answer.headers()
                    );
                    let seconds: u64 = answer.headers()["retry-after"].to_str().unwrap().parse().unwrap();
                    assert!((1..=5).contains(&seconds), "retry after {seconds} seconds");
                    return;
                }
                Err(other) => panic!("{other}"),
            }
        }
        panic!("never refused");
    });
}

/// A 405 names the methods the address takes (RFC 9110 §15.5.6: the server MUST send `Allow`).
#[test]
fn audit_a4_a_wrong_method_is_told_which_one_is_right() {
    let test = start_test("audit-a4");
    let login = test.get("/api/login", None);
    assert_eq!(login.status, 405);
    assert_eq!(login.header("allow"), Some("POST"), "{:?}", login.headers);
    for path in ["/api/pair", "/api/logout", "/api/join"] {
        let answer = test.get(path, None);
        assert_eq!(answer.status, 405);
        assert_eq!(answer.header("allow"), Some("POST"), "{:?}", answer.headers);
    }
    let token = test.token();
    let cookie = format!("{COOKIE}={token}");
    let page = test.runtime.block_on(test.http("DELETE", "/", &[("Cookie", &cookie)], b""));
    assert_eq!(page.status, 405);
    assert!(page.header("allow").is_some_and(|allow| allow.contains("GET")), "{:?}", page.headers);
    assert_eq!(page.header("allow"), Some("GET, HEAD"));
    let socket =
        test.runtime.block_on(test.http("POST", "/api/ws", &[("Cookie", &cookie), ("Origin", &test.origin())], b""));
    assert_eq!(socket.status, 405);
    assert_eq!(socket.header("allow"), Some("GET"));
}

/// Every refusal says what kind of refusal it is in a word a program can match, whatever language
/// the app speaks: `code` beside the words (`commands::codes`), at the top of the reply, as `ok`
/// and `text` are.
#[test]
fn audit_a1_every_refusal_carries_a_code_beside_its_words() {
    let test = start_test("audit-a1");
    // HTTP: no pairing open.
    let answer = test.pair("123456", "Companion");
    assert_eq!(answer.status, 409, "{}", answer.text());
    assert_eq!(said(&answer)["code"], "nothing_done", "{}", answer.text());
    // HTTP: a body that isn't the right shape is JSON with its code too.
    let wrong = test.runtime.block_on(test.http(
        "POST",
        "/api/pair",
        &[("Content-Type", "application/json")],
        br#"{"nope": 1}"#,
    ));
    assert_eq!(wrong.status, 400);
    let body: serde_json::Value = serde_json::from_slice(&wrong.body).unwrap_or_default();
    assert_eq!(body["code"], "bad_request", "not JSON with a code: {}", wrong.text());
    assert_eq!(body["ok"], false, "{}", wrong.text());
    // WebSocket: a command closed to pages.
    let token = test.token();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        next_json(&mut page).await;
        let command = serde_json::json!({"type": "command", "id": 1, "args": ["remote", "off"]});
        page.send(tungstenite::Message::text(command.to_string())).await.expect("sent");
        let reply = next_json(&mut page).await;
        assert_eq!(reply["reply"]["ok"], false, "{reply}");
        assert_eq!(reply["reply"]["code"], "refused_here", "done at the computer only: {reply}");
        // A message of no known type: its code, and its id given back.
        page.send(tungstenite::Message::text(r#"{"type":"frobnicate","id":"m-1"}"#)).await.expect("sent");
        let error = next_json(&mut page).await;
        assert_eq!(
            (&error["type"], &error["code"], &error["id"]),
            (&"error".into(), &"bad_request".into(), &"m-1".into())
        );
    });
}

/// A message past the limit closes the page with 1009 (message too big), so a program knows why
/// and doesn't reconnect and send it again.
#[test]
fn audit_a5_a_message_past_the_limit_is_closed_as_too_big() {
    let test = start_test("audit-a5");
    let token = test.token();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let big = format!(r#"{{"type":"command","id":1,"args":["{}"]}}"#, "x".repeat(MOST_MESSAGE_BYTES + 10));
        let _ = page.send(tungstenite::Message::text(big)).await;
        assert_eq!(closed_with(&mut page).await, Some(1009), "0 means no close frame at all");
    });
}

/// An event stream read as a program reads it: the answer's head, then each event.
struct Events {
    stream: TlsStream<TcpStream>,
    got: String,
    at: usize,
}

impl Events {
    async fn open(test: &Test, path: &str, headers: &[(&str, &str)]) -> Events {
        let mut stream = test.tls().await.expect("connected");
        let mut request = format!("GET {path} HTTP/1.1\r\nHost: {}\r\n", test.host());
        for (name, value) in headers {
            request.push_str(&format!("{name}: {value}\r\n"));
        }
        request.push_str("\r\n");
        stream.write_all(request.as_bytes()).await.expect("sent");
        stream.flush().await.expect("sent");
        Events { stream, got: String::new(), at: 0 }
    }

    async fn more(&mut self) -> bool {
        let mut buffer = [0u8; 16 * 1024];
        match tokio::time::timeout(Duration::from_secs(5), self.stream.read(&mut buffer)).await {
            Ok(Ok(read)) if read > 0 => {
                self.got.push_str(&String::from_utf8_lossy(&buffer[..read]));
                true
            }
            _ => false,
        }
    }

    /// The status line and headers.
    async fn head(&mut self) -> String {
        loop {
            if let Some(end) = self.got.find("\r\n\r\n") {
                self.at = end + 4;
                return self.got[..end].to_owned();
            }
            assert!(self.more().await, "no head: {}", self.got);
        }
    }

    /// The next event (beats and the chunks' sizes passed over): its type, id and JSON; `None`
    /// when the stream has ended.
    async fn next(&mut self) -> Option<(String, String, serde_json::Value)> {
        loop {
            if let Some(start) = self.got[self.at..].find("event: ").map(|start| self.at + start)
                && let Some(end) = self.got[start..].find("\n\n")
            {
                let block = self.got[start..start + end].to_owned();
                self.at = start + end + 2;
                let (mut kind, mut id, mut data) = (String::new(), String::new(), String::new());
                for line in block.lines() {
                    if let Some(word) = line.strip_prefix("event: ") {
                        kind = word.to_owned();
                    } else if let Some(word) = line.strip_prefix("id: ") {
                        id = word.to_owned();
                    } else if let Some(word) = line.strip_prefix("data: ") {
                        data.push_str(word);
                    }
                }
                return Some((kind, id, serde_json::from_str(&data).expect("JSON")));
            }
            if !self.more().await {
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

/// Nothing in an answer lets another site's page read it.
fn not_for_other_sites(answer: &Answer) {
    assert!(answer.headers.iter().all(|(name, _)| !name.starts_with("access-control-")), "{:?}", answer.headers);
    assert_eq!(answer.header("cross-origin-resource-policy"), Some("same-origin"));
    assert_eq!(answer.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(answer.header("cache-control"), Some("no-store"));
}

#[test]
fn a_program_reads_the_state_over_http_and_another_sites_page_cant() {
    let test = start_test("api-state");
    let (code, _) = test.shared.open_pairing(Role::Read).expect("opened");
    let bearer = format!("Bearer {}", test.paired_token(&code, "Overlay"));
    let engine = test.shared.engine.clone();
    let publish = |words: &str| {
        engine.publish([("live", format!("{{\"words\":\"{words}\"}}")), ("now", format!("{{\"words\":\"{words}\"}}"))])
    };
    publish("Grace");
    let ask = |method: &str, path: &str, headers: &[(&str, &str)]| {
        test.runtime.block_on(test.http(method, path, headers, b""))
    };
    let get = |path: &str, headers: &[(&str, &str)]| ask("GET", path, headers);
    let refreshed = test.fake.refreshed.load(Ordering::Acquire);
    let state = get("/api/v1/state", &[("Authorization", &bearer)]);
    assert_eq!(state.status, 200, "{}", state.text());
    not_for_other_sites(&state);
    assert_eq!(state.header("content-type"), Some("application/json"));
    assert!(test.fake.refreshed.load(Ordering::Acquire) > refreshed, "the app published it first");
    let body = said(&state);
    assert_eq!(body["api"], 1);
    assert!(body["now"].as_u64().is_some());
    assert_eq!(body["parts"]["now"]["words"], "Grace");
    let tag = format!("\"{}.{}\"", body["epoch"].as_str().expect("an epoch"), body["version"]);
    assert_eq!(state.header("etag"), Some(tag.as_str()));
    // Asked again with its tag: unchanged, until a part changes.
    let same = get("/api/v1/state", &[("Authorization", &bearer), ("If-None-Match", &tag)]);
    assert_eq!((same.status, same.body.len()), (304, 0));
    assert_eq!(same.header("etag"), Some(tag.as_str()));
    not_for_other_sites(&same);
    publish("Mercy");
    assert_eq!(get("/api/v1/state", &[("Authorization", &bearer), ("If-None-Match", &tag)]).status, 200);
    // One part, and `now` as the short way to it.
    for path in ["/api/v1/state/now", "/api/v1/now"] {
        let part = get(path, &[("Authorization", &bearer)]);
        assert_eq!(part.status, 200, "{path}");
        let body = said(&part);
        assert_eq!((body["api"].as_u64(), body["part"].as_str()), (Some(1), Some("now")));
        assert_eq!(body["value"]["words"], "Mercy");
    }
    assert_eq!(get("/api/v1/state/nothing", &[("Authorization", &bearer)]).status, 404);
    // An output that has only just come on: nothing is published for it yet, and `now` and the rest may
    // be hours old.
    let output = engine.listen(&["now"], &[]);
    for path in ["/api/v1/now", "/api/v1/state/live"] {
        *test.shared.refreshed.blocking_lock() = None;
        let refreshed = test.fake.refreshed.load(Ordering::Acquire);
        get(path, &[("Authorization", &bearer)]);
        assert_eq!(test.fake.refreshed.load(Ordering::Acquire) - refreshed, 1, "{path}");
    }
    // Once the app has published for it, which reads `now` alone: `now` is as it published it, and
    // the bin, which is made for nobody then, is asked for anew.
    engine.went_through(&[]);
    for (path, anew) in [("/api/v1/now", 0), ("/api/v1/state/live", 0), ("/api/v1/state/bin", 1), ("/api/v1/state", 1)]
    {
        *test.shared.refreshed.blocking_lock() = None;
        let refreshed = test.fake.refreshed.load(Ordering::Acquire);
        get(path, &[("Authorization", &bearer)]);
        assert_eq!(test.fake.refreshed.load(Ordering::Acquire) - refreshed, anew, "{path}");
    }
    drop(output);
    let head = ask("HEAD", "/api/v1/now", &[("Authorization", &bearer)]);
    assert_eq!((head.status, head.body.len()), (200, 0));
    // Only GET and HEAD: a preflight is refused with no Access-Control header.
    for method in ["POST", "OPTIONS", "DELETE"] {
        let answer = ask(
            method,
            "/api/v1/state",
            &[("Authorization", &bearer), ("Origin", "https://example.com"), ("Access-Control-Request-Method", "GET")],
        );
        assert_eq!(answer.status, 405, "{method}");
        assert_eq!(answer.header("allow"), Some("GET, HEAD"));
        not_for_other_sites(&answer);
    }
    // No token, or one that isn't one: refused.
    let none = get("/api/v1/now", &[]);
    assert_eq!((none.status, none.header("www-authenticate")), (401, Some("Bearer")));
    assert_eq!(get("/api/v1/now", &[("Authorization", "Bearer nobody")]).status, 401);
    // A program's token is taken whatever page it says it is from; a page's cookie only from
    // this page (or from none, an address typed).
    assert_eq!(get("/api/v1/now", &[("Authorization", &bearer), ("Origin", "https://example.com")]).status, 200);
    let cookie = format!("{COOKIE}={}", test.token());
    let origin = test.origin();
    for (headers, status) in [
        (vec![], 200),
        (vec![("Origin", origin.as_str()), ("Sec-Fetch-Site", "same-origin")], 200),
        (vec![("Sec-Fetch-Site", "none")], 200),
        (vec![("Origin", "https://example.com")], 403),
        (vec![("Origin", "null")], 403),
        (vec![("Sec-Fetch-Site", "cross-site")], 403),
        (vec![("Sec-Fetch-Site", "same-site")], 403),
    ] {
        let mut headers = headers;
        headers.push(("Cookie", cookie.as_str()));
        assert_eq!(get("/api/v1/now", &headers).status, status, "{headers:?}");
    }
    // A device asking too often is told to wait.
    let answers: Vec<Answer> = (0..40).map(|_| get("/api/v1/now", &[("Cookie", &cookie)])).collect();
    let slowed = answers.iter().find(|answer| answer.status == 429).expect("slowed down");
    assert_eq!(slowed.header("retry-after"), Some("1"));
}

/// The app is asked for what nothing read until now, and is busy: a second program that asks
/// meanwhile, beside a page that has just begun to read it, waits for the same publish. It was told
/// "No such part", or what was so hours ago. So with the bin, which seldom changes, and with `now`.
#[test]
fn a_program_that_asks_while_another_is_waiting_has_the_same_fresh_part() {
    for part in ["bin", "now"] {
        second_asker_has_what_the_first_asked_for(part);
    }
}

fn second_asker_has_what_the_first_asked_for(part: &'static str) {
    let test = start_test(&format!("api-two-askers-{part}"));
    let path = format!("/api/v1/state/{part}");
    let (code, _) = test.shared.open_pairing(Role::Read).expect("opened");
    let bearer = format!("Bearer {}", test.paired_token(&code, "Overlay"));
    let headers = [("Authorization", bearer.as_str())];
    let (engine, fake) = (&test.shared.engine, &test.fake);
    let _output = engine.listen(&["now"], &[]);
    let _page = engine.subscribe();
    let before = fake.refreshed.load(Ordering::Acquire);
    fake.hold_refresh.store(true, Ordering::Release);
    let asked = || async {
        for _ in 0..2_000 {
            if fake.refreshed.load(Ordering::Acquire) > before {
                return;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("the app was never asked");
    };
    let (first, second, ()) = test.runtime.block_on(async {
        tokio::join!(
            test.http("GET", &path, &headers, b""),
            async {
                asked().await;
                test.http("GET", &path, &headers, b"").await
            },
            async {
                asked().await;
                tokio::time::sleep(Duration::from_millis(150)).await;
                engine.publish([(part, r#"{"words":"Sky"}"#.to_owned())]);
                fake.hold_refresh.store(false, Ordering::Release);
                for reply in fake.held_refresh.lock().expect("kept").drain(..) {
                    let _ = reply.send(());
                }
            }
        )
    });
    for answer in [first, second] {
        assert_eq!(answer.status, 200, "{part}: {}", answer.text());
        assert_eq!(said(&answer)["value"]["words"], "Sky");
    }
    // Published for the page, it is kept up: nobody asks the app for it again.
    engine.went_through(&["bin"]);
    *test.shared.refreshed.blocking_lock() = None;
    let before = fake.refreshed.load(Ordering::Acquire);
    assert_eq!(test.runtime.block_on(test.http("GET", &path, &headers, b"")).status, 200);
    assert_eq!(fake.refreshed.load(Ordering::Acquire), before);
}

#[test]
fn a_program_follows_the_state_and_the_events_as_a_stream_and_takes_up_where_it_was() {
    let test = start_test("api-events");
    let (code, _) = test.shared.open_pairing(Role::Read).expect("opened");
    let bearer = format!("Bearer {}", test.paired_token(&code, "Overlay"));
    let engine = test.shared.engine.clone();
    let publish =
        |n: u64| engine.publish([("live", format!("{{\"slide\":{n}}}")), ("now", format!("{{\"slide\":{n}}}"))]);
    let say = |event: &str, n: u64| engine.emit(event, serde_json::json!({"n": n}), &crate::showstate::Who::Clock);
    publish(1);
    say("slide.changed", 0);
    let asked = "/api/v1/events?parts=now&events=slide.%2A";
    let last = test.runtime.block_on(async {
        let mut events = Events::open(&test, asked, &[("Authorization", &bearer)]).await;
        let head = events.head().await.to_lowercase();
        assert!(head.starts_with("http/1.1 200"), "{head}");
        for line in
            ["content-type: text/event-stream", "connection: close", "cross-origin-resource-policy: same-origin"]
        {
            assert!(head.contains(line), "{head}");
        }
        assert!(!head.contains("access-control-"), "{head}");
        // A snapshot of the part it asked for, its id where it is.
        let (kind, id, snapshot) = events.next().await.expect("a snapshot");
        assert_eq!(kind, "snapshot");
        assert_eq!((snapshot["api"].as_u64(), snapshot["you"]["role"].as_str()), (Some(1), Some("read")));
        assert_eq!(snapshot["parts"].as_object().unwrap().keys().collect::<Vec<_>>(), ["now"]);
        assert_eq!(id, format!("{}.{}.1", snapshot["epoch"].as_str().unwrap(), snapshot["version"]));
        assert_eq!(test.shared.pages().len(), 1, "it is a page connected");
        assert!(engine.reads("now") && !engine.reads("bin"), "it reads what it asked for");
        // A change, then the events it asked for, and only those.
        publish(2);
        let (kind, _, change) = events.next().await.expect("a change");
        assert_eq!((kind.as_str(), change["parts"]["now"]["slide"].as_u64()), ("change", Some(2)));
        say("timer.zero", 1);
        say("slide.changed", 2);
        let (kind, id, event) = events.next().await.expect("an event");
        assert_eq!(
            (kind.as_str(), event["event"].as_str(), event["seq"].as_u64()),
            ("event", Some("slide.changed"), Some(3))
        );
        assert_eq!(event["by"]["kind"], "clock");
        assert!(id.ends_with(".3"), "{id}");
        id
    });
    // Gone: its place is given back.
    wait_until("the stream's place given back", || test.shared.pages().is_empty());
    // Away, it misses a change and three events; back with its last id: the change and the
    // two slide events, no snapshot.
    publish(3);
    say("slide.changed", 3);
    say("timer.zero", 4);
    say("slide.changed", 5);
    test.runtime.block_on(async {
        let mut events = Events::open(&test, asked, &[("Authorization", &bearer), ("Last-Event-ID", &last)]).await;
        events.head().await;
        let (kind, _, change) = events.next().await.expect("what it missed");
        assert_eq!((kind.as_str(), change["parts"]["now"]["slide"].as_u64()), ("change", Some(3)));
        let mut seqs = Vec::new();
        for _ in 0..2 {
            let (kind, _, event) = events.next().await.expect("an event it missed");
            assert_eq!(kind, "event");
            seqs.push(event["seq"].as_u64().unwrap());
        }
        assert_eq!(seqs, [4, 6]);
        // Signed out at the computer: told why, and the stream ends.
        let device = test.shared.store.lock().unwrap().saved.read[0].id.clone();
        test.shared.sign_out(&device);
        let (kind, _, closed) = events.next().await.expect("why it ends");
        assert_eq!((kind.as_str(), closed["code"].as_u64()), ("closed", Some(u64::from(close::SIGNED_OUT))));
        assert!(events.next().await.is_none(), "ended");
    });
    wait_until("the signed-out stream's place given back", || test.shared.pages().is_empty());
    // An id from another run: a snapshot, of every part when it names none.
    test.runtime.block_on(async {
        let mut events =
            Events::open(&test, "/api/v1/events", &[("Authorization", &bearer), ("Last-Event-ID", "other.1.1")]).await;
        events.head().await;
        let (kind, _, snapshot) = events.next().await.expect("a snapshot");
        assert_eq!((kind.as_str(), snapshot["parts"].as_object().map(|parts| parts.len())), ("snapshot", Some(2)));
    });
    // A page's cookie from another site's page: refused, and nothing is started.
    let cookie = format!("{COOKIE}={}", test.token());
    test.runtime.block_on(async {
        let mut events =
            Events::open(&test, "/api/v1/events", &[("Cookie", &cookie), ("Origin", "https://example.com")]).await;
        assert!(events.head().await.starts_with("HTTP/1.1 403"));
        let mut events = Events::open(&test, "/api/v1/events?events=Slide", &[("Authorization", &bearer)]).await;
        assert!(events.head().await.starts_with("HTTP/1.1 400"));
    });
    wait_until("no stream left", || test.shared.pages().is_empty());
}

#[test]
fn a_stream_whose_reader_takes_nothing_is_let_go_and_gives_its_place_back() {
    let test = start_test("api-slow");
    let (code, _) = test.shared.open_pairing(Role::Read).expect("opened");
    test.paired_token(&code, "Overlay");
    let device = test.shared.store.lock().unwrap().saved.read[0].clone();
    let caller = Caller {
        client: 9,
        device: device.id,
        name: device.name,
        ip: IpAddr::from([127, 0, 0, 1]),
        role: Role::Read,
        via: policy::Via::Paired,
        seen: None,
    };
    let engine = test.shared.engine.clone();
    test.runtime.block_on(async {
        let kick = Arc::new(Kick::default());
        let registered = register(&test.shared, &caller, kick.clone()).expect("a place");
        let (frames, never_taken) = mpsc::channel(api::EVENTS_WAITING);
        let running = tokio::spawn(api::stream_for_test(test.shared.clone(), caller, kick, registered, frames));
        for n in 0..3 * api::EVENTS_WAITING {
            engine.publish([("now", format!("{{\"n\":{n}}}"))]);
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(test.shared.pages().len(), 1, "still waiting for room");
        tokio::time::timeout(WRITE_WITHIN + Duration::from_secs(3), running)
            .await
            .expect("let go in time")
            .expect("ran");
        assert!(test.shared.pages().is_empty(), "its place given back");
        drop(never_taken);
    });
}

/// How the screens go out and which services are connected (the `outputs` and `integrations`
/// parts) go to every role but a room phone. For a phone that scanned the room's code they don't
/// exist: not in a snapshot, a change or a resume, not when asked for by name, not over HTTP or
/// the event stream, and an expect naming one is refused as one naming a part the app doesn't
/// have.
#[test]
fn a_room_phone_is_never_sent_the_outputs_or_integrations_parts_and_every_other_role_is() {
    let test = start_test("parts-roles");
    let engine = test.shared.engine.clone();
    let (step, slide) = (std::cell::Cell::new(0u64), std::cell::Cell::new(1u64));
    // Each call changes the outputs part, and the live part too when `live` is set.
    let publish = |live: bool| {
        step.set(step.get() + 1);
        slide.set(slide.get() + u64::from(live));
        let n = step.get();
        engine.publish([
            ("live", format!("{{\"slide\":{}}}", slide.get())),
            ("outputs", format!("{{\"outputs\":[{{\"id\":\"a\",\"health\":{{\"state\":\"s{n}\"}}}}]}}")),
            ("integrations", r#"{"integrations":{"voxlive":{"connected":true,"syncing":false}}}"#.to_owned()),
        ])
    };
    publish(false);
    let control = test.token();
    let (code, _) = test.shared.open_pairing(Role::Read).expect("opened");
    let read = test.paired_token(&code, "Overlay");
    let (code, _) = test.shared.open_pairing(Role::Buttons).expect("opened");
    let buttons = test.paired_token(&code, "Companion");
    let code = test.shared.open_room().expect("drawn");
    let room = test.joined_token(&code);
    let keys = |message: &serde_json::Value| -> Vec<String> {
        let mut keys: Vec<String> =
            message["parts"].as_object().map(|parts| parts.keys().cloned().collect()).unwrap_or_default();
        keys.sort();
        keys
    };
    let words = |list: &[&str]| list.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
    for (token, role) in [(&control, "control"), (&read, "read"), (&buttons, "buttons"), (&room, "room")] {
        let withheld = role == "room";
        let every = if withheld { words(&["live"]) } else { words(&["integrations", "live", "outputs"]) };
        let (epoch, had) = test.runtime.block_on(async {
            let mut page = test.socket(token, Some(&test.origin())).await.expect("connected");
            page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
            let snapshot = next_json(&mut page).await;
            assert_eq!(snapshot["you"]["role"], role);
            assert_eq!(keys(&snapshot), every, "{role}: the parts it is sent");
            // Asked for by name: the same.
            let subscribe = serde_json::json!({"type": "subscribe", "parts": ["outputs", "integrations", "live"]});
            page.send(tungstenite::Message::text(subscribe.to_string())).await.expect("sent");
            let asked = next_json(&mut page).await;
            assert_eq!(asked["type"], "snapshot");
            assert_eq!(keys(&asked), every, "{role}: asked for by name");
            let had = (asked["epoch"].as_str().expect("an epoch").to_owned(), asked["version"].as_u64().unwrap());
            // Only the outputs change: a room phone is sent nothing; then the slide too: only that.
            publish(false);
            if withheld {
                assert!(tokio::time::timeout(Duration::from_millis(300), next_text(&mut page)).await.is_err());
            } else {
                assert_eq!(keys(&next_json(&mut page).await), words(&["outputs"]), "{role}");
            }
            publish(true);
            let change = next_json(&mut page).await;
            let changed = if withheld { words(&["live"]) } else { words(&["live", "outputs"]) };
            assert_eq!(keys(&change), changed, "{role}");
            if withheld {
                // An expect naming a part it isn't sent: refused as one the app doesn't have,
                // before the app; one naming a part it is sent goes through.
                let expect = |id: u64, part: &str| {
                    serde_json::json!({"type": "command", "id": id, "args": ["next"],
                        "expect": {"epoch": had.0, "version": had.1, "parts": [part]}})
                };
                page.send(tungstenite::Message::text(expect(7, "outputs").to_string())).await.expect("sent");
                let refused = next_json(&mut page).await;
                let reply = &refused["reply"];
                assert_eq!((reply["ok"].as_bool(), reply["code"].as_str()), (Some(false), Some("bad_request")));
                assert!(refused["reply"]["text"].as_str().is_some_and(|text| text.contains("outputs")), "{refused}");
                page.send(tungstenite::Message::text(expect(8, "live").to_string())).await.expect("sent");
                assert_eq!(next_json(&mut page).await["reply"]["ok"], true);
            }
            had
        });
        // Back after the outputs changed: what it is sent of what it missed.
        test.runtime.block_on(async {
            let mut page = test.socket(token, Some(&test.origin())).await.expect("connected");
            let hello = serde_json::json!({"type": "hello", "resume": {"epoch": epoch, "version": had}});
            page.send(tungstenite::Message::text(hello.to_string())).await.expect("sent");
            let caught_up = next_json(&mut page).await;
            assert_eq!(caught_up["type"], "change");
            let missed = if withheld { words(&["live"]) } else { words(&["live", "outputs"]) };
            assert_eq!(keys(&caught_up), missed, "{role}: resumed");
        });
        // Over HTTP, with its cookie: the whole state, and each part by name.
        let cookie = format!("{COOKIE}={token}");
        let get = |path: &str| test.runtime.block_on(test.http("GET", path, &[("Cookie", &cookie)], b""));
        let state = get("/api/v1/state");
        assert_eq!(state.status, 200, "{role}: {}", state.text());
        assert_eq!(keys(&said(&state)), every, "{role}: /api/v1/state");
        for part in ["outputs", "integrations"] {
            let answer = get(&format!("/api/v1/state/{part}"));
            assert_eq!(answer.status, if withheld { 404 } else { 200 }, "{role}: {part}");
        }
        assert_eq!(get("/api/v1/state/live").status, 200, "{role}");
        // The event stream, asked for them by name.
        test.runtime.block_on(async {
            let asked = "/api/v1/events?parts=outputs,integrations,live";
            let mut events = Events::open(&test, asked, &[("Cookie", &cookie)]).await;
            let head = events.head().await.to_lowercase();
            assert!(head.starts_with("http/1.1 200"), "{role}: {head}");
            let (kind, _, snapshot) = events.next().await.expect("a snapshot");
            assert_eq!(kind, "snapshot");
            assert_eq!(keys(&snapshot), every, "{role}: the event stream");
        });
    }
}

/// The overlay pages over Remote Control: who is given them, and how a browser source pairs.
mod overlays;

/// It hears so even when it reads that only a moment later, with more of its own on the way: the
/// connection isn't cut off under it.
#[test]
fn a_page_whose_message_was_too_long_hears_why_while_it_is_still_sending() {
    let test = start_test("too-long-heard");
    let token = test.token();
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&test.origin())).await.expect("connected");
        let _ = page.send(tungstenite::Message::text("x".repeat(MOST_MESSAGE_BYTES + 10))).await;
        for _ in 0..3 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            page.send(tungstenite::Message::Pong(Default::default())).await.expect("not cut off");
        }
        assert_eq!(closed_with(&mut page).await, Some(1009));
    });
}
