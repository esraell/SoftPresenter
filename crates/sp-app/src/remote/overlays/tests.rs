//! The overlay pages as the app holds them: what is kept, the listener switched on and off and
//! moved to another port, the corner mark taken, and a song's credits.

use super::*;

fn folder(name: &str) -> PathBuf {
    let folder = crate::test_folder::folder().join(format!("sp-overlays-kept-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("a folder");
    folder
}

fn bridge() -> Bridge {
    Bridge::new(|_| true)
}

/// A port nothing listens on now.
fn free_port() -> u16 {
    std::net::TcpListener::bind(("127.0.0.1", 0)).and_then(|listener| listener.local_addr()).expect("a port").port()
}

fn reaches(port: u16) -> bool {
    std::net::TcpStream::connect(("127.0.0.1", port)).is_ok()
}

#[test]
fn the_listener_is_off_until_switched_on_and_the_choice_is_kept() {
    let folder = folder("switch");
    let engine = crate::showstate::Engine::new();
    let mut overlays = Overlays::open(Some(folder.clone()));
    assert!(!overlays.wanted() && !overlays.is_on(), "off unless switched on");
    assert_eq!((overlays.port(), overlays.address()), (LOCAL_PORT, None));
    let port = free_port();
    overlays.set_port(port, &engine, bridge).expect("kept");
    assert!(!overlays.is_on(), "a port chosen switches nothing on");
    overlays.switch(true, &engine, bridge).expect("on");
    assert!(overlays.is_on() && reaches(port));
    assert_eq!(overlays.address(), Some(format!("http://127.0.0.1:{port}/overlay/")));
    // Kept: another run reads it, and listens again when told the window is there.
    let mut again = Overlays::open(Some(folder.clone()));
    assert!(again.wanted() && !again.is_on());
    assert_eq!(again.port(), port);
    // Its port is taken by the first, so it says so in the log and stays off, not at another.
    again.start_as_kept(&engine, bridge);
    assert!(!again.is_on());
    // Off: nothing listens, and that is kept too.
    overlays.switch(false, &engine, bridge).expect("off");
    assert!(!overlays.is_on() && !reaches(port));
    assert!(!Overlays::open(Some(folder.clone())).wanted());
    again.start_as_kept(&engine, bridge);
    assert!(again.is_on() && reaches(port), "as it was kept when this one was read");
    // The file is private to this user, as the rest of Remote Control's folder is.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(folder.join(KEPT_FILE)).expect("kept").permissions().mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
    }
    drop((overlays, again));
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_new_port_is_listened_on_at_once_and_one_that_cant_be_had_changes_nothing() {
    let folder = folder("port");
    let engine = crate::showstate::Engine::new();
    let mut overlays = Overlays::open(Some(folder.clone()));
    let first = free_port();
    overlays.set_port(first, &engine, bridge).expect("kept");
    overlays.switch(true, &engine, bridge).expect("on");
    let second = free_port();
    overlays.set_port(second, &engine, bridge).expect("moved");
    assert!(reaches(second) && !reaches(first));
    assert_eq!(overlays.port(), second);
    // Below 1024, or in use by another program: refused in words, and it listens where it did.
    for port in [0, 80, 1023] {
        assert!(overlays.set_port(port, &engine, bridge).is_err(), "{port}");
    }
    let taken = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a port");
    let problem = overlays.set_port(taken.local_addr().expect("its port").port(), &engine, bridge).expect_err("in use");
    assert!(problem.contains("in use"), "{problem}");
    assert!(reaches(second));
    assert_eq!((overlays.port(), Overlays::open(Some(folder.clone())).port()), (second, second));
    drop(overlays);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_kept_file_that_cant_be_read_is_off() {
    let folder = folder("unread");
    for kept in ["", "not json", "[]", "{\"local\": \"yes\"}"] {
        std::fs::write(folder.join(KEPT_FILE), kept).expect("written");
        let overlays = Overlays::open(Some(folder.clone()));
        assert!(!overlays.wanted(), "{kept}");
        assert_eq!(overlays.port(), LOCAL_PORT);
    }
    // Only the switch: the usual port.
    std::fs::write(folder.join(KEPT_FILE), "{\"local\": true}").expect("written");
    let overlays = Overlays::open(Some(folder.clone()));
    assert!(overlays.wanted());
    assert_eq!(overlays.port(), LOCAL_PORT);
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn the_corner_mark_is_a_small_picture_given_by_its_full_path() {
    let folder = folder("logo");
    let mut overlays = Overlays::open(Some(folder.clone()));
    assert!(!overlays.has_logo());
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend_from_slice(&[1u8; 100]);
    let picture = folder.join("mark.png");
    std::fs::write(&picture, &png).expect("written");
    overlays.set_logo(picture.to_str().expect("a path")).expect("taken");
    assert!(overlays.has_logo());
    assert_eq!(std::fs::read(folder.join(LOGO_FILE)).expect("kept"), png);
    // Not a picture, too large, or no full path: refused in words, and the one kept stays.
    let page = folder.join("mark.svg");
    std::fs::write(&page, b"<svg xmlns='http://www.w3.org/2000/svg'><script>alert(1)</script></svg>").expect("written");
    assert!(overlays.set_logo(page.to_str().expect("a path")).expect_err("refused").contains("PNG"));
    let large = folder.join("large.png");
    let mut bytes = png.clone();
    bytes.resize(MOST_LOGO_BYTES as usize + 1, 0);
    std::fs::write(&large, &bytes).expect("written");
    assert!(overlays.set_logo(large.to_str().expect("a path")).expect_err("refused").contains("2 MB"));
    assert!(overlays.set_logo("mark.png").expect_err("refused").contains("full path"));
    assert_eq!(std::fs::read(folder.join(LOGO_FILE)).expect("kept"), png);
    assert!(overlays.clear_logo() && !overlays.has_logo() && !overlays.clear_logo());
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_songs_credits_are_its_writer_and_who_holds_it() {
    let credits = |author: &str, artist: &str, year: &str, publisher: &str| {
        song_credits(&sp_model::Copyright {
            artist: artist.to_owned(),
            author: author.to_owned(),
            publisher: publisher.to_owned(),
            year: year.to_owned(),
            ccli_song: "1234567".to_owned(),
        })
    };
    assert_eq!(credits("John Newton", "", "", ""), Some("John Newton".to_owned()));
    assert_eq!(credits("", "A Band", "2019", "A Publisher"), Some("A Band \u{b7} \u{a9} 2019 A Publisher".to_owned()));
    assert_eq!(credits(" ", "", "", "A Publisher"), Some("\u{a9} A Publisher".to_owned()));
    assert_eq!(credits("", "", "", ""), None, "a catalogue number alone is no credit");
}

#[test]
fn the_example_is_written_only_when_asked_and_never_over_a_page_that_is_there() {
    // Remote Control's folder is `remote` in the data folder; the pages are in `overlays` beside it.
    let data = folder("example");
    let remote = data.join("remote");
    std::fs::create_dir_all(&remote).expect("a folder");
    let engine = crate::showstate::Engine::new();
    let mut overlays = Overlays::open(Some(remote));
    assert_eq!(overlays.custom_folder(), Some(data.join("overlays").as_path()));
    assert!(overlays.custom_pages().is_empty());
    assert!(!data.join("overlays").exists(), "nothing is written unasked");
    let port = free_port();
    overlays.set_port(port, &engine, bridge).expect("kept");
    overlays.switch(true, &engine, bridge).expect("on");
    assert!(!data.join("overlays").exists(), "nor by switching the pages on");
    let file = overlays.write_example().expect("written");
    assert_eq!(file, data.join("overlays/example/index.html"));
    assert_eq!(overlays.custom_pages(), ["example"]);
    // The listener serves it as it stands.
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).expect("connected");
    use std::io::{Read, Write};
    write!(stream, "GET /overlay/custom/example/ HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n")
        .expect("sent");
    let mut answer = String::new();
    stream.read_to_string(&mut answer).expect("read");
    assert!(answer.starts_with("HTTP/1.1 200") && answer.contains("new EventSource(\"/overlay/events\")"), "{answer}");
    // A page changed by its owner is never written over.
    std::fs::write(&file, "mine").expect("written");
    assert!(overlays.write_example().expect_err("refused").contains("already"));
    assert_eq!(std::fs::read_to_string(&file).expect("read"), "mine");
    drop(overlays);
    let _ = std::fs::remove_dir_all(&data);
}
