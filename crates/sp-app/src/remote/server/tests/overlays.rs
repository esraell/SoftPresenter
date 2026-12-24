//! The overlay pages over Remote Control (HTTPS): their files for anyone, the pages for a device
//! remembered, the page to pair for any other, and the pairing that gives a browser its cookie.

use super::*;

impl Test {
    /// A code sent as an overlay page sends it: JSON, from this server's own page unless
    /// `origin` says otherwise.
    fn overlay_pair(&self, code: &str, origin: Option<&str>, kind: &str) -> Answer {
        let body = serde_json::json!({"code": code, "name": "An overlay"}).to_string();
        let mut headers = vec![("Content-Type", kind)];
        if let Some(origin) = origin {
            headers.push(("Origin", origin));
        }
        self.runtime.block_on(self.http("POST", "/api/overlay/pair", &headers, body.as_bytes()))
    }
}

/// The token in an answer's cookie, which must be a page's: kept from scripts and other sites.
fn cookie_token(answer: &Answer) -> String {
    let cookie = answer.header("set-cookie").expect("a cookie").to_owned();
    for part in ["Secure", "HttpOnly", "SameSite=Strict", "Path=/"] {
        assert!(cookie.contains(part), "{cookie} lacks {part}");
    }
    cookie.strip_prefix(&format!("{COOKIE}=")).and_then(|rest| rest.split(';').next()).expect("token").to_owned()
}

#[test]
fn the_overlay_pages_are_for_a_device_remembered_and_any_other_is_asked_to_pair() {
    let test = start_test("overlay-pages");
    // The files are for anyone who can reach the server, as the sign-in page's are.
    for (path, kind) in [
        ("/overlay/overlay.css", "text/css; charset=utf-8"),
        ("/overlay/overlay.js", "text/javascript; charset=utf-8"),
        ("/overlay/pair.js", "text/javascript; charset=utf-8"),
        ("/overlay/index.js", "text/javascript; charset=utf-8"),
        ("/overlay/fonts/SoftPresenterSans-Bold.woff2", "font/woff2"),
        ("/overlay/fonts/InterVariable.woff2", "font/woff2"),
    ] {
        let answer = test.get(path, None);
        assert_eq!((answer.status, answer.header("content-type")), (200, Some(kind)), "{path}");
        assert!(answer.header("content-security-policy").is_some_and(|policy| policy.contains("script-src 'self'")));
        assert!(answer.headers.iter().all(|(name, _)| !name.starts_with("access-control-")), "{path}");
    }
    // A browser that isn't remembered gets the page to pair, whatever page it asked for, and
    // never the corner mark.
    for path in ["/overlay", "/overlay/", "/overlay/words", "/overlay/timer/Sermon", "/overlay/all?show=words,song"] {
        let answer = test.get(path, None);
        let text = answer.text();
        assert_eq!(answer.status, 401, "{path}");
        assert!(text.contains("id=\"pair\"") && text.contains("/overlay/pair.js"), "{path}: {text}");
        assert!(!text.contains("/overlay/overlay.js"), "{path}");
    }
    assert_eq!(test.get("/overlay/logo", None).status, 401);
    // Signed in, each page is the one page whose script draws every kind.
    let token = test.token();
    for path in [
        "/overlay/words",
        "/overlay/song?pos=top-left&size=120",
        "/overlay/next",
        "/overlay/message",
        "/overlay/bug?text=LIVE",
        "/overlay/all?show=words,song",
        "/overlay/timer",
        "/overlay/timer/Sermon",
        "/overlay/value/Building%20fund",
    ] {
        let answer = test.get(path, Some(&token));
        let text = answer.text();
        assert_eq!(answer.status, 200, "{path}");
        assert!(text.starts_with("<!doctype html>\n<html lang=\"en\">"), "{path}: {text}");
        assert!(text.contains("src=\"/overlay/overlay.js\"") && text.contains("data-next=\"Next\""), "{path}");
        // Nothing of the address is ever written into the page.
        assert!(!text.contains("Sermon") && !text.contains("LIVE") && !text.contains("top-left"), "{path}");
        assert_eq!(answer.header("cache-control"), Some("no-store"));
    }
    // The list gives each page's address at the name it was asked by.
    let list = test.get("/overlay/", Some(&token)).text();
    assert!(list.contains(&format!("value=\"https://{}/overlay/words\"", test.host())), "{list}");
    assert!(list.contains("src=\"/overlay/index.js\""));
    // In the app's language.
    test.shared.set_language(Language::Spanish);
    let spanish = test.get("/overlay/next", Some(&token)).text();
    assert!(spanish.contains("<html lang=\"es\">") && spanish.contains("data-next=\"Siguiente\""), "{spanish}");
    test.shared.set_language(Language::English);
    // Nothing else is under /overlay, and the stream isn't here: over HTTPS it is /api/v1/events.
    for path in [
        "/overlay/nope",
        "/overlay/words/more",
        "/overlay/timer/a/b",
        "/overlay/events",
        // Nor are a person's own pages, or what they read: the listener on this computer alone.
        "/overlay/now",
        "/overlay/custom/fund/",
        "/overlay/custom/fund",
        "/overlay/custom/fund/index.html",
        "/overlay/custom/example/",
        "/overlay/fonts/app.js",
        "/overlay/fonts/..%2Fapp.js",
        "/overlay/app.js",
        "/overlay/index.html",
    ] {
        assert_eq!(test.get(path, Some(&token)).status, 404, "{path}");
    }
    for path in ["/overlay/now", "/overlay/custom/fund/", "/overlay/custom/example/index.html"] {
        assert_eq!(test.get(path, None).status, 404, "{path}, not signed in");
    }
    assert!(!list.contains("Your own") && !list.contains("/overlay/custom/"), "{list}");
    // Only read, and only at this server's own names.
    let cookie = format!("{COOKIE}={token}");
    let post = test.runtime.block_on(test.http("POST", "/overlay/words", &[("Cookie", &cookie)], b""));
    assert_eq!(post.status, 405);
    let elsewhere = test.runtime.block_on(test.http(
        "GET",
        "/overlay/words",
        &[("Host", "evil.example"), ("Cookie", &cookie)],
        b"",
    ));
    assert_eq!(elsewhere.status, 421);
}

#[test]
fn a_browser_source_pairs_with_a_code_opened_to_read_and_is_given_a_cookie_that_only_reads() {
    let test = start_test("overlay-pair");
    let origin = test.origin();
    let json = "application/json";
    let (code, _) = test.shared.open_pairing(Role::Read).expect("opened");
    // Only from this server's own page, and only as JSON: nothing is tried, so the code stays good.
    assert_eq!(test.overlay_pair(&code, None, json).status, 403, "a program's way, with no Origin, isn't taken");
    assert_eq!(test.overlay_pair(&code, Some("https://evil.example"), json).status, 403);
    assert_eq!(test.overlay_pair(&code, Some("null"), json).status, 403);
    assert_eq!(test.overlay_pair(&code, Some(&origin), "text/plain").status, 415);
    let get = test.get("/api/overlay/pair", None);
    assert_eq!(get.status, 405);
    // The right code: a cookie, and no token anywhere in the body.
    let answer = test.overlay_pair(&code, Some(&origin), json);
    assert_eq!(answer.status, 200, "{}", answer.text());
    let token = cookie_token(&answer);
    assert!(!answer.text().contains(&token) && said(&answer).get("token").is_none(), "{}", answer.text());
    assert_eq!(said(&answer)["device"]["role"], "read");
    // Kept as a device that only reads, its token only as a hash.
    let read = test.shared.store.lock().unwrap().saved.read.clone();
    assert_eq!(read.len(), 1);
    assert_eq!((read[0].role, read[0].token.as_str()), (Role::Read, auth::token_hash(&token).as_str()));
    assert!(test.paired().is_empty() && test.shared.store.lock().unwrap().saved.devices.is_empty());
    // The code is spent.
    assert_eq!(test.overlay_pair(&code, Some(&origin), json).status, 410);
    test.shared.engine.publish([("now", r#"{"words":"A"}"#.to_owned())]);
    // The cookie opens the pages and reads the state; it changes nothing.
    assert_eq!(test.get("/overlay/words", Some(&token)).status, 200);
    assert_eq!(test.get("/api/v1/now", Some(&token)).status, 200);
    test.runtime.block_on(async {
        let mut page = test.socket(&token, Some(&origin)).await.expect("connected");
        page.send(tungstenite::Message::text(r#"{"type":"hello"}"#)).await.expect("sent");
        assert_eq!(next_json(&mut page).await["you"]["role"], "read");
        for (id, args) in [(1, vec!["next"]), (2, vec!["clear", "all"]), (3, vec!["remote", "overlays", "on"])] {
            let command = serde_json::json!({"type": "command", "id": id, "args": args});
            page.send(tungstenite::Message::text(command.to_string())).await.expect("sent");
            assert_eq!(next_json(&mut page).await["reply"]["ok"], false, "{args:?}");
        }
    });
    assert!(test.fake.commands.lock().unwrap().is_empty(), "nothing reached the app");
    // Forgotten at the computer, it is asked to pair again and reads nothing.
    let id = read[0].id.clone();
    assert!(test.shared.store.lock().unwrap().forget(&id) == Ok(true));
    test.shared.sign_out(&id);
    assert_eq!(test.get("/overlay/words", Some(&token)).status, 401);
    assert_eq!(test.get("/api/v1/now", Some(&token)).status, 401);
}

#[test]
fn a_pairing_opened_for_anything_but_reading_is_never_spent_by_a_browser_source() {
    let test = start_test("overlay-pair-role");
    let origin = test.origin();
    for role in [Role::Buttons, Role::Control, Role::Main] {
        let (code, _) = test.shared.open_pairing(role).expect("opened");
        let answer = test.overlay_pair(&code, Some(&origin), "application/json");
        assert_eq!(answer.status, 409, "{role:?}: {}", answer.text());
        assert!(answer.header("set-cookie").is_none());
        assert!(said(&answer)["text"].as_str().is_some_and(|text| text.contains("overlay")), "{}", answer.text());
        // Neither spent nor counted wrong: the program it was opened for still pairs with it.
        assert_eq!(test.shared.pairing_left().map(|(role, _)| role), Some(role));
        assert_eq!(test.shared.wrong_passwords_lately(), 0);
    }
    let (code, _) = test.shared.open_pairing(Role::Buttons).expect("opened");
    assert_eq!(test.overlay_pair(&code, Some(&origin), "application/json").status, 409);
    assert_eq!(said(&test.pair(&code, "Buttons on test"))["device"]["role"], "buttons");
    let kept = test.shared.store.lock().unwrap().saved.clone();
    assert!(kept.read.is_empty() && kept.devices.is_empty(), "no browser was let in");
    // One spent, and a wrong code for one that reads, are refused as a program's are.
    assert_eq!(test.overlay_pair("000000", Some(&origin), "application/json").status, 410);
    let (code, _) = test.shared.open_pairing(Role::Read).expect("opened");
    let wrong = test.overlay_pair(&another_code(&code), Some(&origin), "application/json");
    assert_eq!(wrong.status, 401);
    assert!(wrong.header("set-cookie").is_none());
    assert_eq!(test.shared.wrong_passwords_lately(), 1, "counted by the guard that counts wrong passwords");
}

#[test]
fn the_corner_mark_is_the_one_picture_kept_at_the_computer() {
    let test = start_test("overlay-logo");
    let token = test.token();
    assert_eq!(test.get("/overlay/logo", Some(&token)).status, 404, "none chosen");
    let kept = test.folder.join(super::super::overlays::LOGO_FILE);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend_from_slice(&[0u8; 32]);
    std::fs::write(&kept, &png).expect("written");
    let answer = test.get("/overlay/logo", Some(&token));
    assert_eq!((answer.status, answer.header("content-type")), (200, Some("image/png")));
    assert_eq!(answer.body, png);
    assert_eq!(answer.header("x-content-type-options"), Some("nosniff"));
    // What isn't a picture is never sent, whatever it is called.
    std::fs::write(&kept, b"<script>alert(1)</script>").expect("written");
    assert_eq!(test.get("/overlay/logo", Some(&token)).status, 404);
}
