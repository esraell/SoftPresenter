//! Each test runs its own small HTTP server on 127.0.0.1 and asks for pictures from it; nothing
//! reaches the internet. Fetches that must reach it allow local addresses; the ones that must
//! not leave that off and are refused before connecting.

use std::io::{BufRead as _, BufReader, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// What the test server answers a request with.
enum Answer {
    /// A picture's bytes, with what to check it by.
    Picture {
        bytes: Vec<u8>,
        etag: Option<&'static str>,
        last_modified: Option<&'static str>,
    },
    /// Any bytes, said to be a PNG, with their length said or not (then the connection's end
    /// ends them).
    Bytes {
        bytes: Vec<u8>,
        length: Option<u64>,
    },
    NotModified,
    Status(u16),
    Redirect(String),
    /// Nothing at all, for longer than a fetch may take.
    Hang,
}

/// A request the server saw: its path and its headers, by lowercase name.
#[derive(Clone, Debug)]
struct Seen {
    path: String,
    headers: Vec<(String, String)>,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(named, _)| named == name).map(|(_, value)| value.as_str())
    }
}

struct Server {
    port: u16,
    seen: Arc<Mutex<Vec<Seen>>>,
    connections: Arc<AtomicUsize>,
}

impl Server {
    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

/// Starts a server that answers each request as `answer` says, given the request and how many
/// came before it.
fn serve(answer: impl Fn(&Seen, usize) -> Answer + Send + Sync + 'static) -> Server {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let connections = Arc::new(AtomicUsize::new(0));
    let answer = Arc::new(answer);
    let (seen_by_server, counted) = (seen.clone(), connections.clone());
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            counted.fetch_add(1, Ordering::SeqCst);
            let (answer, seen) = (answer.clone(), seen_by_server.clone());
            std::thread::spawn(move || {
                let _ = answer_one(stream, &*answer, &seen);
            });
        }
    });
    Server { port, seen, connections }
}

fn answer_one(stream: TcpStream, answer: &dyn Fn(&Seen, usize) -> Answer, seen: &Mutex<Vec<Seen>>) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let path = line.split_whitespace().nth(1).unwrap_or_default().to_owned();
    let mut headers = Vec::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            headers.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
    }
    let request = Seen { path, headers };
    let before = {
        let mut seen = seen.lock().unwrap();
        seen.push(request.clone());
        seen.len() - 1
    };
    let mut stream = stream;
    let mut send = |status: &str, headers: &[(&str, String)], body: &[u8]| -> io::Result<()> {
        let mut head = format!("HTTP/1.1 {status}\r\nConnection: close\r\n");
        for (name, value) in headers {
            head.push_str(&format!("{name}: {value}\r\n"));
        }
        head.push_str("\r\n");
        stream.write_all(head.as_bytes())?;
        stream.write_all(body)
    };
    match answer(&request, before) {
        Answer::Picture { bytes, etag, last_modified } => {
            let mut headers =
                vec![("Content-Type", "image/png".to_owned()), ("Content-Length", bytes.len().to_string())];
            headers.extend(etag.map(|etag| ("ETag", etag.to_owned())));
            headers.extend(last_modified.map(|when| ("Last-Modified", when.to_owned())));
            send("200 OK", &headers, &bytes)
        }
        Answer::Bytes { bytes, length } => {
            let mut headers = vec![("Content-Type", "image/png".to_owned())];
            headers.extend(length.map(|length| ("Content-Length", length.to_string())));
            send("200 OK", &headers, &bytes)
        }
        Answer::NotModified => send("304 Not Modified", &[], &[]),
        Answer::Status(status) => send(&format!("{status} Trouble"), &[("Content-Length", "0".to_owned())], &[]),
        Answer::Redirect(to) => send("302 Found", &[("Location", to), ("Content-Length", "0".to_owned())], &[]),
        Answer::Hang => {
            std::thread::sleep(Duration::from_secs(4));
            Ok(())
        }
    }
}

/// A PNG of one colour.
fn png(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let picture = image::RgbaImage::from_pixel(width, height, image::Rgba([rgb[0], rgb[1], rgb[2], 255]));
    let mut bytes = Cursor::new(Vec::new());
    picture.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
    bytes.into_inner()
}

/// The library for tests: one picture, `face.png`. A name that climbs out, or a whole path,
/// never reaches it.
fn library(name: &str, _side: u32) -> Option<Picture> {
    assert!(!name.starts_with('/') && !name.contains(".."), "{name} reached the library");
    (name == "face.png").then(|| Picture::from_rgba(2, 2, vec![255; 16]).unwrap())
}

/// Limits for tests: the real sizes, and a failed fetch not tried again during the test (so
/// the server sees only what the test asks for).
fn quick() -> Limits {
    Limits { timeout: Duration::from_secs(5), first_wait: Duration::from_secs(60), ..Limits::default() }
}

fn pictures(limits: Limits, folder: Option<PathBuf>, wakes: &Arc<AtomicUsize>) -> RemotePictures {
    pictures_checking(limits, folder, LocalCheck::default(), wakes)
}

fn pictures_checking(
    limits: Limits,
    folder: Option<PathBuf>,
    local: LocalCheck,
    wakes: &Arc<AtomicUsize>,
) -> RemotePictures {
    let wakes = wakes.clone();
    RemotePictures::with(limits, folder, library, local, move || {
        wakes.fetch_add(1, Ordering::SeqCst);
    })
}

/// Asks until the answer is no longer "not yet" (a few seconds at most).
fn settled(pictures: &RemotePictures, picture: &PictureRef, allow_local: bool) -> PictureState {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        match pictures.request(picture, allow_local) {
            PictureState::Loading if Instant::now() < until => std::thread::sleep(Duration::from_millis(10)),
            other => return other,
        }
    }
}

/// Waits until the entry for a picture says `done`.
fn wait_for(pictures: &RemotePictures, picture: &PictureRef, allow_local: bool, done: impl Fn(&Entry) -> bool) {
    let key = Key { picture: picture.clone(), allow_local };
    let until = Instant::now() + Duration::from_secs(10);
    while !pictures.shared.lock().entries.get(&key).is_some_and(&done) {
        assert!(Instant::now() < until, "the picture's worker never finished");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn ready(state: PictureState) -> Picture {
    match state {
        PictureState::Ready(picture) => picture,
        other => panic!("not ready: {other:?}"),
    }
}

fn failed(state: PictureState) -> Failure {
    match state {
        PictureState::Failed(failure) => failure,
        other => panic!("not failed: {other:?}"),
    }
}

/// A folder of the test's own, made empty; removed by its exact name at the end.
fn folder(name: &str) -> PathBuf {
    let folder = crate::test_folder::folder().join(format!("sp-value-pictures-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    folder
}

#[test]
fn the_limits_are_the_ones_promised() {
    let limits = Limits::default();
    assert_eq!(limits.timeout, Duration::from_secs(10));
    assert_eq!(limits.redirects, 3);
    assert_eq!(limits.bytes, 10 * 1024 * 1024);
    assert_eq!(limits.side, 8000);
    assert_eq!(limits.shrink_to, 1920);
    assert_eq!(limits.memory, 64 * 1024 * 1024);
}

/// Asked for, a picture is "not yet" at once (the asking thread never waits), then ready,
/// decoded at its size, and the waker was called. A large one is shrunk to 1920 on its longer
/// side.
#[test]
fn a_picture_is_fetched_off_the_asking_thread_and_is_then_ready() {
    let server = serve(|seen, _| {
        let bytes = if seen.path == "/large.png" { png(2400, 1200, [10, 200, 10]) } else { png(3, 2, [200, 40, 40]) };
        Answer::Picture { bytes, etag: None, last_modified: None }
    });
    let wakes = Arc::new(AtomicUsize::new(0));
    let pictures = pictures(quick(), None, &wakes);
    let face = PictureRef::Web(server.url("/face.png"));
    let asked = Instant::now();
    assert!(matches!(pictures.request(&face, true), PictureState::Loading));
    assert!(asked.elapsed() < Duration::from_millis(100), "asking waited {:?}", asked.elapsed());
    let picture = ready(settled(&pictures, &face, true));
    assert_eq!((picture.width(), picture.height()), (3, 2));
    assert!(wakes.load(Ordering::SeqCst) >= 1, "the screens were woken");
    // Asked again: the same picture, not fetched again (it is fresh).
    assert!(ready(pictures.request(&face, true)).same_as(&picture));
    assert_eq!(server.seen().len(), 1);
    let large = ready(settled(&pictures, &PictureRef::Web(server.url("/large.png")), true));
    assert_eq!((large.width(), large.height()), (1920, 960));
}

/// More than 10 MB is refused: said in advance, or found while reading when nothing was said.
/// More than 8000 pixels a side is refused from the picture's header.
#[test]
fn a_picture_too_big_is_refused() {
    let server = serve(|seen, _| match seen.path.as_str() {
        "/said.png" => Answer::Bytes { bytes: png(2, 2, [1, 2, 3]), length: Some(20 * 1024 * 1024) },
        "/unsaid.png" => {
            let mut bytes = png(2, 2, [1, 2, 3]);
            bytes.resize(10 * 1024 * 1024 + 1, 0);
            Answer::Bytes { bytes, length: None }
        }
        _ => Answer::Picture { bytes: png(8001, 1, [1, 2, 3]), etag: None, last_modified: None },
    });
    let wakes = Arc::new(AtomicUsize::new(0));
    let pictures = pictures(quick(), None, &wakes);
    for (path, why) in
        [("/said.png", Failure::TooBig), ("/unsaid.png", Failure::TooBig), ("/wide.png", Failure::TooManyPixels)]
    {
        let asked = PictureRef::Web(server.url(path));
        assert_eq!(failed(settled(&pictures, &asked, true)), why, "{path}");
    }
}

/// A picture there is too little memory for now says that, not that it has too many pixels.
#[test]
fn a_picture_with_no_memory_for_it_says_so() {
    let fits = (1920, 1080);
    let why = |refused: Refused| Failure::from(refused).code();
    assert_eq!(why(Refused::NoMemory { needs: 1 << 30, fits }), "no_memory");
    assert_eq!(why(Refused::TooLarge { width: 9000, height: 9000, fits }), "too_many_pixels");
    assert_eq!(why(Refused::Damaged), "damaged");
}

/// Bytes that aren't a picture of a type this build reads are refused, whatever the server
/// says they are; an address that isn't a web address is refused without asking anyone.
#[test]
fn what_isnt_a_picture_or_a_web_address_is_refused() {
    let server = serve(|seen, _| match seen.path.as_str() {
        "/page.png" => {
            let bytes = b"<!doctype html><p>Not a picture</p>".to_vec();
            Answer::Bytes { length: Some(bytes.len() as u64), bytes }
        }
        "/broken.png" => {
            let mut bytes = png(40, 40, [9, 9, 9]);
            bytes.truncate(60);
            Answer::Bytes { length: Some(bytes.len() as u64), bytes }
        }
        _ => Answer::Status(404),
    });
    let wakes = Arc::new(AtomicUsize::new(0));
    let pictures = pictures(quick(), None, &wakes);
    let ask = |path: &str| failed(settled(&pictures, &PictureRef::Web(server.url(path)), true));
    assert_eq!(ask("/page.png"), Failure::NotAPicture);
    assert_eq!(ask("/broken.png"), Failure::Damaged);
    assert_eq!(ask("/gone.png"), Failure::Server(404));
    for address in ["ftp://example.org/a.png", "https://name:secret@example.org/a.png", "https://", "a.png"] {
        let asked = PictureRef::Web(address.to_owned());
        assert_eq!(failed(settled(&pictures, &asked, true)), Failure::BadAddress, "{address}");
    }
    assert_eq!(server.connections.load(Ordering::SeqCst), 3, "only the three web addresses were asked");
}

/// A server that says nothing is given up on after the time allowed.
#[test]
fn a_server_that_says_nothing_times_out() {
    let server = serve(|_, _| Answer::Hang);
    let wakes = Arc::new(AtomicUsize::new(0));
    let pictures = pictures(Limits { timeout: Duration::from_millis(400), ..quick() }, None, &wakes);
    let asked = Instant::now();
    assert_eq!(failed(settled(&pictures, &PictureRef::Web(server.url("/slow.png")), true)), Failure::TimedOut);
    assert!(asked.elapsed() < Duration::from_secs(3), "took {:?}", asked.elapsed());
}

/// A kept picture is checked with its server once it is no longer fresh, by its ETag and
/// Last-Modified: "the same" keeps it (no new picture), and a new one replaces it.
#[test]
fn a_kept_picture_is_checked_again_with_its_server() {
    let server = serve(|seen, before| match before {
        0 => Answer::Picture { bytes: png(4, 4, [1, 1, 1]), etag: Some("\"v1\""), last_modified: Some(WHEN) },
        1 if seen.header("if-none-match") == Some("\"v1\"") => Answer::NotModified,
        1 => Answer::Status(500),
        _ => Answer::Picture { bytes: png(5, 5, [2, 2, 2]), etag: Some("\"v2\""), last_modified: None },
    });
    const WHEN: &str = "Wed, 16 Dec 2026 10:00:00 GMT";
    let wakes = Arc::new(AtomicUsize::new(0));
    let pictures = pictures(Limits { fresh_for: Duration::ZERO, ..quick() }, None, &wakes);
    let face = PictureRef::Web(server.url("/face.png"));
    let first = ready(settled(&pictures, &face, true));
    // No longer fresh: asked for, it is the kept picture at once, checked meanwhile.
    assert!(ready(pictures.request(&face, true)).same_as(&first));
    wait_for(&pictures, &face, true, |entry| !entry.busy);
    let seen = server.seen();
    assert_eq!(seen.len(), 2);
    assert_eq!(seen[1].header("if-none-match"), Some("\"v1\""));
    assert_eq!(seen[1].header("if-modified-since"), Some(WHEN));
    assert!(seen[0].header("if-none-match").is_none(), "the first fetch asks for the picture whole");
    assert!(ready(pictures.request(&face, true)).same_as(&first), "the same picture: the server said so");
    wait_for(&pictures, &face, true, |entry| !entry.busy && entry.validators.etag.as_deref() == Some("\"v2\""));
    let second = ready(pictures.request(&face, true));
    assert_eq!((second.width(), second.height()), (5, 5));
}

/// A fetch that fails keeps the last good picture; one with nothing to show fails, and is
/// tried again on its own (no one asking) until it comes.
#[test]
fn a_failed_fetch_keeps_the_last_good_picture_and_is_tried_again() {
    // The other picture fails until this is set, then comes.
    let mended = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let is_mended = mended.clone();
    let server = serve(move |seen, before| match (seen.path.as_str(), before) {
        ("/face.png", 0) => Answer::Picture { bytes: png(4, 4, [1, 1, 1]), etag: Some("\"a\""), last_modified: None },
        ("/face.png", _) => Answer::Status(503),
        _ if !is_mended.load(Ordering::SeqCst) => Answer::Status(500),
        _ => Answer::Picture { bytes: png(6, 6, [3, 3, 3]), etag: None, last_modified: None },
    });
    let wakes = Arc::new(AtomicUsize::new(0));
    let limits = Limits { fresh_for: Duration::ZERO, first_wait: Duration::from_millis(50), ..quick() };
    let pictures = pictures(limits, None, &wakes);
    let face = PictureRef::Web(server.url("/face.png"));
    let good = ready(settled(&pictures, &face, true));
    assert!(ready(pictures.request(&face, true)).same_as(&good));
    wait_for(&pictures, &face, true, |entry| !entry.busy && entry.failures == 1);
    assert!(ready(pictures.request(&face, true)).same_as(&good), "the last good picture stays");

    let later = PictureRef::Web(server.url("/later.png"));
    assert_eq!(failed(settled(&pictures, &later, true)), Failure::Server(500));
    // Nobody asks: the worker tries again after its wait, twice as long the second time.
    wait_for(&pictures, &later, true, |entry| entry.failures >= 2);
    mended.store(true, Ordering::SeqCst);
    wait_for(&pictures, &later, true, |entry| entry.picture.is_some());
    // The screens are woken for the face, and for each try of the other: a failure is news too. The
    // worker keeps what came first and wakes them right after, so the last wake is waited for.
    let tries = server.seen().iter().filter(|seen| seen.path == "/later.png").count();
    let until = Instant::now() + Duration::from_secs(10);
    while wakes.load(Ordering::SeqCst) < 1 + tries {
        assert!(Instant::now() < until, "the screens were woken when it came");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(wakes.load(Ordering::SeqCst), 1 + tries);
    assert_eq!(ready(pictures.request(&later, true)).width(), 6);
}

/// A picture fetched is kept on disk, named by a hash, and shows after a restart while its
/// server is down, checked with it by its ETag.
#[test]
fn a_picture_kept_on_disk_shows_after_a_restart_with_its_server_down() {
    let down = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let is_down = down.clone();
    let server = serve(move |_, _| {
        if is_down.load(Ordering::SeqCst) {
            Answer::Status(503)
        } else {
            Answer::Picture { bytes: png(7, 3, [5, 5, 5]), etag: Some("\"k\""), last_modified: None }
        }
    });
    let kept = folder("disk");
    let wakes = Arc::new(AtomicUsize::new(0));
    let face = PictureRef::Web(server.url("/face.png"));
    {
        let first = pictures(quick(), Some(kept.clone()), &wakes);
        ready(settled(&first, &face, true));
    }
    let names: Vec<String> = std::fs::read_dir(&kept)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
    assert!(names.iter().all(|name| name.len() == 64 + name.rsplit('.').next().unwrap().len() + 1), "{names:?}");
    down.store(true, Ordering::SeqCst);
    let again = pictures(quick(), Some(kept.clone()), &wakes);
    let picture = ready(settled(&again, &face, true));
    assert_eq!((picture.width(), picture.height()), (7, 3));
    wait_for(&again, &face, true, |entry| !entry.busy);
    assert_eq!(server.seen().last().unwrap().header("if-none-match"), Some("\"k\""));
    assert!(ready(again.request(&face, true)).same_as(&picture), "kept while the server is down");
    // What a request that could reach local addresses kept is not shown to one that can't.
    assert!(again.shared.kept_on_disk(&server.url("/face.png"), false).is_none());
    drop(again);
    std::fs::remove_dir_all(&kept).unwrap();
}

/// The room on disk counts each picture's note as well as its bytes: here two pictures' bytes
/// fit, but not with their notes (each names a long address), so the older goes.
#[test]
fn the_room_on_disk_counts_each_pictures_note_too() {
    let server = serve(|_, _| Answer::Picture { bytes: png(2, 2, [9, 9, 9]), etag: None, last_modified: None });
    let kept = folder("notes");
    let wakes = Arc::new(AtomicUsize::new(0));
    let long = |name: &str| server.url(&format!("/{name}.png?{}", "q".repeat(1000)));
    let first_url = long("first");
    let picture_bytes = png(2, 2, [9, 9, 9]).len() as u64;
    // Room for both pictures' bytes, and for one picture with its note, not two.
    let limits = Limits { disk: 2 * picture_bytes + 1100, ..quick() };
    let pictures = pictures(limits, Some(kept.clone()), &wakes);
    ready(settled(&pictures, &PictureRef::Web(first_url.clone()), true));
    let (first, first_note) = pictures.shared.disk_files(&first_url, true).unwrap();
    let note = std::fs::metadata(&first_note).unwrap().len();
    assert!(first.exists() && (1000..1100).contains(&note), "{note}");
    std::fs::File::options()
        .append(true)
        .open(&first)
        .and_then(|file| file.set_modified(SystemTime::now() - Duration::from_secs(60)))
        .unwrap();
    let second_url = long("second");
    ready(settled(&pictures, &PictureRef::Web(second_url.clone()), true));
    let (second, second_note) = pictures.shared.disk_files(&second_url, true).unwrap();
    let names: Vec<String> = std::fs::read_dir(&kept)
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names.len(), 2, "one picture and its note: {names:?}");
    assert!(second.exists() && second_note.exists() && !first.exists());
    drop(pictures);
    std::fs::remove_dir_all(&kept).unwrap();
}

/// What the disk holds is counted as pictures are written: the folder is listed once, not at
/// every picture kept, while there is room.
#[test]
fn the_folder_on_disk_is_listed_rarely_not_at_every_picture() {
    let server = serve(|_, _| Answer::Picture { bytes: png(2, 2, [4, 4, 4]), etag: None, last_modified: None });
    let kept = folder("listed");
    let wakes = Arc::new(AtomicUsize::new(0));
    let pictures = pictures(quick(), Some(kept.clone()), &wakes);
    for n in 0..10 {
        ready(settled(&pictures, &PictureRef::Web(server.url(&format!("/{n}.png"))), true));
    }
    let count = pictures.shared.disk.lock().unwrap();
    assert_eq!((count.listed, count.writes), (1, 9), "listed at the first picture only");
    let on_disk: u64 = std::fs::read_dir(&kept).unwrap().flatten().map(|entry| entry.metadata().unwrap().len()).sum();
    assert_eq!(count.bytes, Some(on_disk), "the count is what the files take");
    drop(count);
    drop(pictures);
    std::fs::remove_dir_all(&kept).unwrap();
}

/// By default a web address may not reach this computer or its local network: refused before
/// connecting, by name or by number, and after a redirect too.
#[test]
fn local_addresses_are_refused_by_default() {
    let server = serve(|_, _| Answer::Picture { bytes: png(2, 2, [1, 1, 1]), etag: None, last_modified: None });
    let wakes = Arc::new(AtomicUsize::new(0));
    let pictures = pictures(quick(), None, &wakes);
    let port = server.port;
    for address in [
        server.url("/face.png"),
        format!("http://localhost:{port}/face.png"),
        format!("http://[::1]:{port}/face.png"),
        format!("http://0x7f.1:{port}/face.png"),
        "http://192.168.1.1/face.png".to_owned(),
        "http://printer.local/face.png".to_owned(),
    ] {
        assert_eq!(
            failed(settled(&pictures, &PictureRef::Web(address.clone()), false)),
            Failure::LocalAddress,
            "{address}"
        );
    }
    assert_eq!(server.connections.load(Ordering::SeqCst), 0, "nothing reached the server");
    // The same address, allowed: fetched.
    ready(settled(&pictures, &PictureRef::Web(server.url("/face.png")), true));
    assert_eq!(server.connections.load(Ordering::SeqCst), 1);
}

/// An outside address that redirects to a local one is refused at the redirect: every address
/// connected to is checked. (Here 127.0.0.1 stands in for the outside and 127.0.0.2 for the
/// local network.)
#[test]
fn a_redirect_to_a_local_address_is_refused() {
    let server = serve(|seen, _| match seen.path.as_str() {
        "/moved.png" => Answer::Redirect("/face.png".to_owned()),
        "/away.png" => Answer::Redirect(format!("http://127.0.0.2:{}/face.png", 9)),
        _ => Answer::Picture { bytes: png(2, 2, [1, 1, 1]), etag: None, last_modified: None },
    });
    let local = LocalCheck { host: |_| false, address: |ip| ip == IpAddr::V4(Ipv4Addr::new(127, 0, 0, 2)) };
    let wakes = Arc::new(AtomicUsize::new(0));
    let pictures = pictures_checking(quick(), None, local, &wakes);
    // A redirect within the outside is followed.
    ready(settled(&pictures, &PictureRef::Web(server.url("/moved.png")), false));
    let away = PictureRef::Web(server.url("/away.png"));
    assert_eq!(failed(settled(&pictures, &away, false)), Failure::LocalAddress);
    let paths: Vec<String> = server.seen().into_iter().map(|seen| seen.path).collect();
    assert_eq!(paths, ["/moved.png", "/face.png", "/away.png"]);
}

/// A library picture is read by its plain name; a whole path, or one that climbs out of the
/// library, never reaches the library's code.
#[test]
fn a_library_picture_is_read_by_its_plain_name_only() {
    let wakes = Arc::new(AtomicUsize::new(0));
    let pictures = pictures(quick(), None, &wakes);
    let face = ready(settled(&pictures, &PictureRef::Image("face.png".to_owned()), false));
    assert_eq!(face.width(), 2);
    for name in ["missing.png", "/etc/hosts", "../Songs/a.png", "Images/../../x.png", ""] {
        let asked = PictureRef::Image(name.to_owned());
        assert_eq!(failed(settled(&pictures, &asked, false)), Failure::NotInLibrary, "{name:?}");
    }
}

/// Memory holds what its budget allows: past it, the pictures asked for longest ago are let go
/// (and fetched again if asked for again).
#[test]
fn memory_lets_the_pictures_asked_for_longest_ago_go() {
    let server = serve(|_, _| Answer::Picture { bytes: png(100, 100, [4, 4, 4]), etag: None, last_modified: None });
    let wakes = Arc::new(AtomicUsize::new(0));
    // Room for two pictures of 100 × 100.
    let pictures = pictures(Limits { memory: 2 * 100 * 100 * 4, ..quick() }, None, &wakes);
    let ask = |n: usize| PictureRef::Web(server.url(&format!("/{n}.png")));
    for n in 0..3 {
        ready(settled(&pictures, &ask(n), true));
    }
    let state = pictures.shared.lock();
    assert!(state.bytes <= 2 * 100 * 100 * 4, "{}", state.bytes);
    let key = |n| Key { picture: ask(n), allow_local: true };
    assert!(!state.entries.contains_key(&key(0)), "the first was let go");
    assert!(state.entries.contains_key(&key(2)));
}

/// The line of work is never longer than the pictures remembered: a picture asked for while it
/// is full waits, "not yet", until it is asked for again with room.
#[test]
fn the_line_of_work_is_held_to_the_pictures_remembered() {
    let wakes = Arc::new(AtomicUsize::new(0));
    let pictures = pictures(quick(), None, &wakes);
    {
        // Workers busy elsewhere: fill the line by hand.
        let mut state = pictures.shared.lock();
        state.workers = WORKERS;
        for n in 0..MOST_ENTRIES {
            let key = Key { picture: PictureRef::Image(format!("{n}.png")), allow_local: false };
            state.entries.insert(key.clone(), Entry { busy: true, ..Entry::default() });
            state.queue.push_back(key);
        }
    }
    let more = PictureRef::Image("face.png".to_owned());
    assert!(matches!(pictures.request(&more, false), PictureState::Loading));
    let state = pictures.shared.lock();
    assert_eq!(state.queue.len(), MOST_ENTRIES);
    let key = Key { picture: more, allow_local: false };
    assert!(state.entries.get(&key).is_some_and(|entry| !entry.busy), "not put in line");
}
