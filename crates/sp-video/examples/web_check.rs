//! Checks the web engine outside the app: opens a page from a server on this computer, takes
//! its pictures 30 times a second for a few seconds, and reports what came back.
//!
//!     cargo run -p sp-video --example web_check -- http://127.0.0.1:PORT/page.html
//!
//! It also asks the page to go to a file on this computer, which must be refused. Its window is
//! far off every screen, and it takes no keyboard.
//!
//! With a network connection and a macOS window session, check the compiled WebKit rules:
//!
//!     SOFTPRESENTER_QUIET=1 cargo run -p sp-video --example web_check -- --local-rules

fn main() {
    let address = std::env::args().nth(1).unwrap_or_else(|| "http://127.0.0.1:8765/anim.html".to_owned());
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSApplication, NSApplicationActivationPolicy};
        let mtm = objc2::MainThreadMarker::new().expect("the main thread");
        NSApplication::sharedApplication(mtm).setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
    }
    if address == "--local-rules" {
        #[cfg(target_os = "macos")]
        {
            outside_pages_cannot_reach_loopback();
            return;
        }
        #[cfg(not(target_os = "macos"))]
        panic!("The WebKit rule check requires macOS.");
    }
    let page = match sp_video::WebPage::open(&address, 1920, 1080) {
        Ok(page) => page,
        Err(problem) => {
            println!("could not open: {problem}");
            std::process::exit(1);
        }
    };
    let frames = page.frames();
    let started = std::time::Instant::now();
    let mut pictures = 0;
    let mut last = None;
    let mut marks: Vec<u32> = Vec::new();
    while started.elapsed().as_secs_f64() < 5.0 {
        page.capture();
        sp_video::web::pump(1.0 / 30.0);
        if let Some(frame) = frames.next() {
            pictures += 1;
            // The test page writes its frame number into the colour of its top-left corner.
            let mark = u32::from(frame.rgba[4 * (4 * frame.width as usize + 4)])
                + 256 * u32::from(frame.rgba[4 * (4 * frame.width as usize + 4) + 1]);
            marks.push(mark);
            last = Some(frame);
        }
    }
    println!("loading: {:?}; pictures in 5 s: {pictures}", page.loading());
    let distinct = {
        let mut seen = marks.clone();
        seen.dedup();
        seen.len()
    };
    println!("page frames seen: first {:?}, last {:?}, {distinct} different pictures", marks.first(), marks.last());
    if let Some(frame) = &last {
        let alpha = |x: usize, y: usize| frame.rgba[(y * frame.width as usize + x) * 4 + 3];
        println!(
            "picture {}x{}; alpha at the top-left mark {} and in an empty corner {}",
            frame.width,
            frame.height,
            alpha(4, 4),
            alpha(frame.width as usize - 4, frame.height as usize - 4)
        );
    }
    // A page sent to a file on this computer must stay where it is.
    let answer = std::rc::Rc::new(std::cell::RefCell::new(None));
    page.ask("location.href = 'file:///etc/hosts'; 'asked'", |_| {});
    sp_video::web::pump(1.0);
    let into = answer.clone();
    page.ask("JSON.stringify(location.href)", move |text| *into.borrow_mut() = text);
    sp_video::web::pump(0.5);
    println!("after asking for a local file the page is at: {:?}", answer.borrow());
}

#[cfg(target_os = "macos")]
fn outside_pages_cannot_reach_loopback() {
    use std::io::{BufRead, BufReader, ErrorKind, Write};
    use std::net::TcpListener;
    use std::time::{Duration, Instant};

    use sp_video::WebPage;
    use sp_video::web::{Loading, pump};

    const OUTSIDE: &str = "https://example.com";
    let listener = || {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind a loopback listener");
        listener.set_nonblocking(true).expect("poll the listener without blocking");
        listener
    };

    // Start with a local box while the rule list still needs compiling. Its initial request
    // must arrive, but its outside destination must be subject to the same rules as a fresh box.
    let redirect = listener();
    let local = format!("http://{}/start", redirect.local_addr().unwrap());
    let page = WebPage::open(&local, 64, 64).expect("open the local box");
    let deadline = Instant::now() + Duration::from_secs(30);
    // WebKit may open a spare connection and send nothing on it, then send the request on
    // another: take connections until one carries the request.
    let (mut stream, mut request, mut line) = loop {
        match redirect.accept() {
            Ok((stream, _)) => {
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(Duration::from_millis(500))).unwrap();
                stream.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut request = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                match request.read_line(&mut line) {
                    Ok(read) if read > 0 && line.starts_with("GET /start ") => break (stream, request, line),
                    Ok(read) if read > 0 => panic!("the local page asked for {line:?}"),
                    _ => assert!(Instant::now() < deadline, "the local page never sent its request"),
                }
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline, "the local page never reached its listener");
                pump(0.02);
            }
            Err(error) => panic!("accepting the local page's request: {error}"),
        }
    };
    stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    loop {
        line.clear();
        assert!(request.read_line(&mut line).unwrap() > 0, "incomplete local request");
        if line == "\r\n" {
            break;
        }
    }
    write!(stream, "HTTP/1.1 302 Found\r\nLocation: {OUTSIDE}/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .unwrap();
    drop(stream);
    check_loopback_probes(&page, &listener(), OUTSIDE);
    drop(page);

    let page = WebPage::open(OUTSIDE, 64, 64).expect("open a fresh outside box");
    check_loopback_probes(&page, &listener(), OUTSIDE);
    println!("WebKit blocked all five loopback probes in both boxes.");

    fn check_loopback_probes(page: &WebPage, listener: &TcpListener, outside: &str) {
        use std::cell::RefCell;
        use std::rc::Rc;

        let deadline = Instant::now() + Duration::from_secs(30);
        while page.loading() == Loading::Loading && Instant::now() < deadline {
            pump(0.02);
        }
        assert_eq!(page.loading(), Loading::Loaded, "the outside HTTPS page must load");

        // A TCP connection counts even if TLS fails. HTTPS and WSS avoid mixed-content
        // checks that could prevent the probes from reaching the URL filter.
        let addr = listener.local_addr().unwrap();
        let script = format!(
            r#"
            fetch("https://{addr}/fetch").catch(() => {{}});
            for (const tag of ["img", "script", "iframe"]) {{
                const element = document.createElement(tag);
                element.src = "https://{addr}/" + tag;
                document.body.appendChild(element);
            }}
            window.ruleCheckSocket = new WebSocket("wss://{addr}/socket");
            location.origin;
            "#
        );
        let reply = Rc::new(RefCell::new(None));
        let result = Rc::clone(&reply);
        page.ask(&script, move |text| *result.borrow_mut() = text);
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            match listener.accept() {
                Err(error) if error.kind() == ErrorKind::WouldBlock => {}
                Err(error) => panic!("checking the loopback listener: {error}"),
                Ok(_) => panic!("an outside web box connected to the loopback listener"),
            }
            if Instant::now() >= deadline {
                break;
            }
            pump(0.02);
        }
        assert_eq!(reply.borrow().as_deref(), Some(outside), "probes ran on the outside page");
    }
}
