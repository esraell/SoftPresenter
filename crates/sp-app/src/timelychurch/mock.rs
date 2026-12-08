//! A stand-in for TimelyChurch, for the tests and for trying the app: a small HTTP server on
//! this computer (std::net only) serving a demo church in the shapes of TimelyChurch's OpenAPI
//! file for its Worship API (`TimelyChurch Worship API` 1.0.0).
//!
//! The demo church has two services (a setlist today and a plan in a week), a two-language
//! song whose chorus is sung three times, a song in one language, and a song it has deleted
//! (404). It answers "nothing changed" (304) to the ETag it gave, says how long the list stays
//! fresh as TimelyChurch does (`Cache-Control: private, max-age=N, must-revalidate`, N 30 s with
//! a service today or tomorrow, else 300 s), refuses a song use as TimelyChurch would (422 for a
//! field it doesn't take, 403 `insufficient_scope` without the scope), records each once by its
//! idempotency key (200 with `Idempotent-Replay` for the same key and body again, 409 for the
//! same key with another body), counts how many requests it was answering at once, and can be
//! changed while it runs:
//!
//! - `POST /_mock/next`: the next version of the church (first: a song's words changed, the
//!   plan removed, a new setlist; then: the two-language song's bridge changed);
//! - `POST /_mock/disconnect`: every token given so far revoked (401, `device_revoked`); a token
//!   it never gave is a 401 `unauthenticated`;
//! - `POST /_mock/refuse`: every request refused for now from now on (403, as for a church whose
//!   subscription isn't active), the token still taken; the request's body, if it has one, is
//!   the 403's body (`{"error": "plan_feature_missing", "message": "…"}`), else
//!   `subscription_inactive` with a message; `POST /_mock/allow` ends it;
//! - `POST /_mock/wait`: the next request is asked to wait (429, a second unless a test says
//!   otherwise);
//! - `Demo::off` (tests only): the Worship API switched off for the church, every request a 404;
//! - `GET /_mock/uses`: the song uses recorded, and how many were sent in all.
//!
//! To try the app against it: `cargo test -p sp-app timelychurch::mock::serve -- --ignored
//! --nocapture` serves it at <http://127.0.0.1:4320/api/v1/worship> until stopped (the pairing
//! code is `DEMO-2026`); start a test copy with
//! `SOFTPRESENTER_TIMELYCHURCH_URL=http://127.0.0.1:4320/api/v1/worship`.
//! Every word in it was written for it.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// The pairing code the demo church takes.
pub const CODE: &str = "DEMO-2026";

/// Where the Worship API is, on the stand-in's own address, as on TimelyChurch's.
pub const ROOT: &str = "/api/v1/worship";

/// The demo church's state.
#[derive(Debug)]
pub struct Demo {
    /// 0 as it starts; each `next` adds one.
    pub version: u32,
    /// Tokens given and still taken.
    pub tokens: Vec<String>,
    /// Tokens given and revoked since (`device_revoked`).
    pub revoked: Vec<String>,
    /// The church pairing names (`id` and `name`).
    pub church: serde_json::Value,
    /// What a token given may do.
    pub scopes: Vec<&'static str>,
    /// Song uses recorded: each idempotency key once, with what was sent.
    pub uses: Vec<(String, serde_json::Value)>,
    /// Every song use sent, retries included.
    pub use_posts: usize,
    /// Each request: its line and the headers that matter.
    pub requests: Vec<String>,
    /// The next this many requests are asked to wait.
    pub wait_next: u32,
    /// How long a 429 asks to wait, in seconds (its `Retry-After`, and `retry_after` in its body).
    pub wait_secs: u64,
    /// A 429 says how long only in its body, with no `Retry-After` header.
    pub wait_in_body_only: bool,
    /// Every request refused for now (403) with this body, the token still taken.
    pub refuse: Option<String>,
    /// The day the services are dated from.
    pub today: chrono::NaiveDate,
    /// The Worship API switched off for the church: every request under it is a 404.
    pub off: bool,
    /// The list's `max-age`, when a test sets it; else as TimelyChurch's (30 s or 300 s).
    pub max_age: Option<u64>,
    /// Each request takes this long to answer (milliseconds), so requests at once would overlap.
    pub slow_ms: u64,
    /// The next request for this song is asked to wait (429), once.
    pub wait_song: Option<String>,
    /// Every request for this song fails on the server's side (503, no Retry-After).
    pub fail_song: Option<String>,
    /// A refusal for now (`refuse`) says when to ask again (`Retry-After`, seconds).
    pub refuse_retry_after: Option<u64>,
    /// Every request with a token it gave is answered 401 with this body (empty: none), as a
    /// passing fault or a proxy in front may answer.
    pub answer_401: Option<String>,
}

/// The demo church, serving.
pub struct MockChurch {
    /// Its own address (`http://127.0.0.1:PORT`), where `/_mock/…` is.
    pub address: String,
    /// Where its Worship API is, as the app is given it (`…/api/v1/worship`, as TimelyChurch's).
    pub base: String,
    state: Arc<Mutex<Demo>>,
    /// Requests being answered now, and the most there ever were at once.
    at_once: Arc<(AtomicUsize, AtomicUsize)>,
}

impl MockChurch {
    /// On a free port of this computer.
    pub fn start() -> MockChurch {
        MockChurch::start_at(0).expect("a port of this computer")
    }

    pub fn start_at(port: u16) -> std::io::Result<MockChurch> {
        let listener = std::net::TcpListener::bind(("127.0.0.1", port))?;
        let address = format!("http://{}", listener.local_addr()?);
        let state = Arc::new(Mutex::new(Demo {
            version: 0,
            tokens: Vec::new(),
            revoked: Vec::new(),
            church: serde_json::json!({"id": 7, "name": "Demo Church"}),
            scopes: vec!["worship:read", "song-use:write"],
            uses: Vec::new(),
            use_posts: 0,
            requests: Vec::new(),
            wait_next: 0,
            wait_secs: 1,
            wait_in_body_only: false,
            refuse: None,
            today: chrono::Local::now().date_naive(),
            off: false,
            max_age: None,
            slow_ms: 0,
            wait_song: None,
            fail_song: None,
            refuse_retry_after: None,
            answer_401: None,
        }));
        let at_once = Arc::new((AtomicUsize::new(0), AtomicUsize::new(0)));
        let (serving, counting) = (state.clone(), at_once.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let (state, at_once) = (serving.clone(), counting.clone());
                std::thread::spawn(move || {
                    if let Some(request) = read_request(&mut stream) {
                        // Counted from the request read to just before its answer is written: a
                        // client that waits for each answer never has two here.
                        let now = at_once.0.fetch_add(1, Ordering::SeqCst) + 1;
                        at_once.1.fetch_max(now, Ordering::SeqCst);
                        let slow = state.lock().map_or(0, |demo| demo.slow_ms);
                        std::thread::sleep(std::time::Duration::from_millis(slow));
                        let reply = answer(&state, &request);
                        at_once.0.fetch_sub(1, Ordering::SeqCst);
                        let _ = stream.write_all(&reply);
                    }
                });
            }
        });
        let base = format!("{address}{ROOT}");
        Ok(MockChurch { address, base, state, at_once })
    }

    /// The most requests it was answering at once.
    pub fn most_at_once(&self) -> usize {
        self.at_once.1.load(Ordering::SeqCst)
    }

    /// Looks at or changes the church.
    pub fn with<R>(&self, change: impl FnOnce(&mut Demo) -> R) -> R {
        change(&mut self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner))
    }
}

struct Request {
    method: String,
    path: String,
    query: String,
    headers: Vec<(String, String)>,
    body: String,
}

impl Request {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(have, _)| have == name).map(|(_, value)| value.as_str())
    }
}

fn read_request(stream: &mut std::net::TcpStream) -> Option<Request> {
    let mut bytes = Vec::new();
    let mut chunk = [0_u8; 4096];
    let head_end = loop {
        if let Some(at) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(n) => bytes.extend_from_slice(&chunk[..n]),
        }
    };
    let head = String::from_utf8_lossy(&bytes[..head_end]).into_owned();
    let mut lines = head.lines();
    let mut first = lines.next()?.split_whitespace();
    let (method, target) = (first.next()?.to_owned(), first.next()?.to_owned());
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_lowercase(), value.trim().to_owned()))
        .collect();
    let length = headers.iter().find(|(name, _)| name == "content-length").and_then(|(_, v)| v.parse().ok());
    let length: usize = length.unwrap_or(0).min(1 << 20);
    while bytes.len() < head_end + length {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => bytes.extend_from_slice(&chunk[..n]),
        }
    }
    let body = String::from_utf8_lossy(&bytes[head_end..(head_end + length).min(bytes.len())]).into_owned();
    let (path, query) =
        target.split_once('?').map_or((target.clone(), String::new()), |(p, q)| (p.to_owned(), q.to_owned()));
    Some(Request { method, path, query, headers, body })
}

fn reply(status: &str, headers: &[(&str, String)], body: &str) -> Vec<u8> {
    let mut out = format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    if !body.is_empty() {
        out.push_str("Content-Type: application/json\r\n");
    }
    for (name, value) in headers {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str("\r\n");
    out.push_str(body);
    out.into_bytes()
}

fn json(status: &str, value: &serde_json::Value) -> Vec<u8> {
    reply(status, &[], &value.to_string())
}

fn answer(state: &Mutex<Demo>, request: &Request) -> Vec<u8> {
    let mut demo = state.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let none_match = request.header("if-none-match").unwrap_or("-");
    let idempotency = request.header("idempotency-key").unwrap_or("-");
    demo.requests.push(format!(
        "{} {}{} | if-none-match: {none_match} | idempotency-key: {idempotency}",
        request.method,
        request.path,
        if request.query.is_empty() { String::new() } else { format!("?{}", request.query) }
    ));
    let api = ROOT;
    match (request.method.as_str(), request.path.as_str()) {
        ("POST", "/_mock/next") => {
            demo.version += 1;
            return json("200 OK", &serde_json::json!({"version": demo.version}));
        }
        ("POST", "/_mock/disconnect") => {
            let given = std::mem::take(&mut demo.tokens);
            demo.revoked.extend(given);
            return json("200 OK", &serde_json::json!({}));
        }
        ("POST", "/_mock/refuse") => {
            demo.refuse = Some(if request.body.trim().is_empty() {
                serde_json::json!({"error": "subscription_inactive", "message": "This church's TimelyChurch subscription is inactive. An administrator can renew it under Billing."}).to_string()
            } else {
                request.body.clone()
            });
            return json("200 OK", &serde_json::json!({}));
        }
        ("POST", "/_mock/allow") => {
            demo.refuse = None;
            return json("200 OK", &serde_json::json!({}));
        }
        ("POST", "/_mock/wait") => {
            demo.wait_next = 1;
            return json("200 OK", &serde_json::json!({}));
        }
        ("GET", "/_mock/uses") => {
            let uses: Vec<serde_json::Value> =
                demo.uses.iter().map(|(key, used)| serde_json::json!({"idempotency_key": key, "use": used})).collect();
            return json("200 OK", &serde_json::json!({"uses": uses, "posts": demo.use_posts}));
        }
        _ => {}
    }
    if demo.wait_next > 0 {
        demo.wait_next -= 1;
        return rate_limited(&demo);
    }
    if demo.off && request.path.starts_with(api) {
        return not_found();
    }
    let retry_after: Vec<(&str, String)> =
        demo.refuse_retry_after.map(|seconds| ("Retry-After", seconds.to_string())).into_iter().collect();
    let refused = |body: &str| reply("403 Forbidden", &retry_after, body);
    if request.method == "POST" && request.path == format!("{api}/devices/pair") {
        if let Some(body) = &demo.refuse {
            return refused(body);
        }
        let sent: serde_json::Value = serde_json::from_str(&request.body).unwrap_or_default();
        if sent.get("pairing_code").and_then(serde_json::Value::as_str) != Some(CODE) {
            return json(
                "422 Unprocessable Content",
                &serde_json::json!({"error": "invalid_pairing_code", "message": "That pairing code isn't valid."}),
            );
        }
        // 44 letters starting `tcw_`, as TimelyChurch's.
        let token = format!("tcw_demo{:036}", demo.tokens.len() + demo.revoked.len() + 1);
        demo.tokens.push(token.clone());
        let label: String = sent["device_name"].as_str().unwrap_or("").chars().take(60).collect();
        return json(
            "201 Created",
            &serde_json::json!({
                "token": token, "token_type": "Bearer", "device": {"id": 12, "label": label},
                "church": demo.church, "scopes": demo.scopes, "expires_after_idle_days": 90
            }),
        );
    }
    let token = request.header("authorization").and_then(|value| value.strip_prefix("Bearer ")).unwrap_or("");
    let unauthorized = |code: &str, message: &str| {
        reply(
            "401 Unauthorized",
            &[("WWW-Authenticate", "Bearer".to_owned())],
            &serde_json::json!({"error": code, "message": message}).to_string(),
        )
    };
    if demo.revoked.iter().any(|have| have == token) {
        return unauthorized("device_revoked", "This device was disconnected from the demo church. Pair it again.");
    }
    if !demo.tokens.iter().any(|have| have == token) {
        return unauthorized("unauthenticated", "This device isn't connected to the demo church. Pair it again.");
    }
    if let Some(body) = &demo.answer_401 {
        return reply("401 Unauthorized", &[], body);
    }
    if let Some(body) = &demo.refuse {
        return refused(body);
    }
    if request.method == "GET" && request.path == format!("{api}/services") {
        let per_page = query(&request.query, "per_page").map_or(Some(100), |n| n.parse::<u32>().ok());
        if per_page.is_none_or(|n| !(1..=200).contains(&n)) {
            return invalid("per_page is 1 to 200.");
        }
        let from = query(&request.query, "from").map_or_else(|| day(demo.today, 0), str::to_owned);
        let to = query(&request.query, "to").map_or_else(|| day(demo.today, 27), str::to_owned);
        let etag = format!("\"demo-v{}\"", demo.version);
        let list = services(demo.version, demo.today);
        // As TimelyChurch: 30 s while a service in the answer is today or tomorrow, else 300 s.
        let soon = [day(demo.today, 0), day(demo.today, 1)];
        let near = list
            .as_array()
            .is_some_and(|all| all.iter().any(|s| s["date"].as_str().is_some_and(|d| soon.iter().any(|n| n == d))));
        let max_age = demo.max_age.unwrap_or(if near { 30 } else { 300 });
        let fresh = ("Cache-Control", format!("private, max-age={max_age}, must-revalidate"));
        let vary = ("Vary", "Authorization".to_owned());
        if request.header("if-none-match") == Some(etag.as_str()) {
            return reply("304 Not Modified", &[("ETag", etag), fresh, vary], "");
        }
        let body = serde_json::json!({"from": from, "to": to, "services": list, "next_cursor": null});
        return reply("200 OK", &[("ETag", etag), fresh, vary], &body.to_string());
    }
    if request.method == "GET"
        && let Some(id) = request.path.strip_prefix(&format!("{api}/songs/"))
    {
        if demo.fail_song.as_deref() == Some(id) {
            return json("503 Service Unavailable", &serde_json::json!({"error": "unavailable"}));
        }
        if demo.wait_song.as_deref() == Some(id) {
            demo.wait_song = None;
            return rate_limited(&demo);
        }
        return match song(id, demo.version) {
            Some(song) => json("200 OK", &song),
            None => not_found(),
        };
    }
    if request.method == "POST" && request.path == format!("{api}/song-uses") {
        demo.use_posts += 1;
        if !demo.scopes.contains(&super::wire::SONG_USE_SCOPE) {
            return json(
                "403 Forbidden",
                &serde_json::json!({"error": "insufficient_scope", "message": "This device may not report song use."}),
            );
        }
        let key = request.header("idempotency-key").unwrap_or("").to_owned();
        if !(8..=64).contains(&key.len()) || !key.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')) {
            return invalid("Idempotency-Key is 8 to 64 letters, figures, - and _.");
        }
        let used: serde_json::Value = serde_json::from_str(&request.body).unwrap_or_default();
        if let Err(why) = a_song_use(&used) {
            return invalid(why);
        }
        if let Some(at) = demo.uses.iter().position(|(have, _)| *have == key) {
            if demo.uses[at].1 != used {
                return json(
                    "409 Conflict",
                    &serde_json::json!({"error": "idempotency_key_reused", "message": "That key came with another song use."}),
                );
            }
            let recorded = serde_json::json!({"id": at + 1, "recorded": true}).to_string();
            return reply("200 OK", &[("Idempotent-Replay", "true".to_owned())], &recorded);
        }
        // A song it doesn't have (or has deleted): a 404, as for any id it doesn't know.
        let song_id = match &used["song_id"] {
            serde_json::Value::Number(number) => number.to_string(),
            other => other.as_str().unwrap_or_default().to_owned(),
        };
        if song(&song_id, demo.version).is_none() {
            return not_found();
        }
        demo.uses.push((key, used));
        return json("201 Created", &serde_json::json!({"id": demo.uses.len(), "recorded": true}));
    }
    not_found()
}

fn not_found() -> Vec<u8> {
    json("404 Not Found", &serde_json::json!({"error": "not_found", "message": "Not found."}))
}

/// A 429, as TimelyChurch's `RateLimited`: how long to wait in `Retry-After` and in the body.
fn rate_limited(demo: &Demo) -> Vec<u8> {
    let secs = demo.wait_secs;
    let body = serde_json::json!({"error": "rate_limited", "message": "Wait a moment.", "retry_after": secs});
    let header: Vec<(&str, String)> =
        (!demo.wait_in_body_only).then(|| ("Retry-After", secs.to_string())).into_iter().collect();
    reply("429 Too Many Requests", &header, &body.to_string())
}

fn invalid(why: &str) -> Vec<u8> {
    json("422 Unprocessable Content", &serde_json::json!({"error": "invalid_request", "message": why}))
}

/// A query's value by its name.
fn query<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| pair.split_once('=').filter(|(have, _)| *have == name).map(|(_, value)| value))
}

/// A song use's body as TimelyChurch takes it (its `SongUseRequest`), or why not.
fn a_song_use(used: &serde_json::Value) -> Result<(), &'static str> {
    let id = |value: &serde_json::Value| match value {
        serde_json::Value::Number(number) => number.as_u64().is_some_and(|n| n >= 1),
        serde_json::Value::String(text) => !text.is_empty() && text.chars().all(|c| c.is_ascii_digit()),
        _ => false,
    };
    if !id(&used["song_id"]) {
        return Err("song_id is a whole number.");
    }
    if !used["arrangement_id"].is_null() && !id(&used["arrangement_id"]) {
        return Err("arrangement_id is a whole number, or null.");
    }
    if used["used_at"].as_str().is_none_or(|at| chrono::DateTime::parse_from_rfc3339(at).is_err()) {
        return Err("used_at is a date and time.");
    }
    let service = used["service_id"].as_str();
    let kind = service.and_then(|id| id.split_once('-')).filter(|(kind, number)| {
        matches!(*kind, "setlist" | "plan") && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
    });
    if !used["service_id"].is_null() && kind.is_none() {
        return Err("service_id is setlist-N or plan-N.");
    }
    if let Some(said) = used["service_type"].as_str()
        && kind.is_some_and(|(kind, _)| kind != said)
    {
        return Err("service_type is the service_id's type.");
    }
    if used["key"].as_str().is_some_and(|key| key.chars().count() > super::wire::LONGEST_KEY) {
        return Err("key is 8 letters at most.");
    }
    Ok(())
}

fn day(today: chrono::NaiveDate, after: i64) -> String {
    (today + chrono::Duration::days(after)).format("%Y-%m-%d").to_string()
}

/// An item as TimelyChurch sends it: every field, `null` where it has none.
fn item(order: u32, kind: &str, title: &str) -> serde_json::Value {
    serde_json::json!({"order": order, "type": kind, "title": title, "song_id": null, "arrangement_id": null,
        "arrangement": null, "key": null, "capo": null, "notes": null, "worship_spot": null, "reference": null,
        "song_updated_at": null})
}

/// A song's item, saying when the song last changed (as the song itself says, in the version the
/// church is at).
fn song_item(order: u32, id: u64, title: &str, key: &str, spot: &str, version: u32) -> serde_json::Value {
    let mut item = item(order, "song", title);
    item["song_id"] = serde_json::json!(id);
    item["key"] = serde_json::json!(key);
    item["worship_spot"] = serde_json::json!(spot);
    item["song_updated_at"] =
        song(&id.to_string(), version).map_or(serde_json::Value::Null, |s| s["updated_at"].clone());
    item
}

/// The demo church's services, in the version it is at.
fn services(version: u32, today: chrono::NaiveDate) -> serde_json::Value {
    let changed = version >= 1;
    let mut list = vec![serde_json::json!({
        "id": "setlist-501", "type": "setlist", "name": "Sunday Morning (Demo)", "date": day(today, 0),
        "time": "10:00", "event_id": null,
        "updated_at": match version {
            0 => "2026-11-20T10:00:00Z",
            1 => "2026-11-24T08:00:00Z",
            _ => "2026-11-24T09:00:00Z",
        },
        "items": [
            song_item(1, 101, "Morning Light", "G", "Opening", version),
            song_item(2, 102, "Quiet Evening", if changed { "E" } else { "D" }, "Opening", version),
            song_item(3, 103, "An Old Song", "C", "Response", version)
        ]
    })];
    if changed {
        list.push(serde_json::json!({
            "id": "setlist-502", "type": "setlist", "name": "Midweek Prayer (Demo)", "date": day(today, 3),
            "time": "19:00", "event_id": null, "updated_at": "2026-11-24T08:00:00Z",
            "items": [song_item(1, 101, "Morning Light", "F", "Worship", version)]
        }));
    } else {
        let mut reading = item(3, "scripture", "Reading");
        reading["reference"] = serde_json::json!("Psalm 23");
        list.push(serde_json::json!({
            "id": "plan-601", "type": "plan", "name": "Evening Service (Demo)", "date": day(today, 7),
            "time": "18:00", "event_id": null, "updated_at": "2026-11-21T09:00:00Z",
            "items": [
                item(1, "section", "Welcome"),
                song_item(2, 102, "Quiet Evening", "D", "Worship", version),
                reading,
                item(4, "sermon", "Message"),
                song_item(5, 101, "Morning Light", "G", "Worship", version)
            ]
        }));
    }
    serde_json::Value::Array(list)
}

/// A demo song by its id (and `?arrangement=`, not asked for here), in the version the church
/// is at; `None` for one it doesn't have.
fn song(id: &str, version: u32) -> Option<serde_json::Value> {
    match id {
        "101" => Some(serde_json::json!({
            "id": 101,
            "title": "Morning Light",
            "artist": "Demo Writer",
            "composer": null,
            "authors": ["Demo Writer"],
            "ccli_number": "0000101",
            "copyright_info": "© 2026 Demo Songs",
            "default_key": "G",
            "key": "G",
            "bpm": 72,
            "arrangement": {"id": 1011, "name": "Default", "key": "G", "is_default": true},
            "arrangements": [{"id": 1011, "name": "Default", "key": "G", "is_default": true}],
            "sections": [
                {"name": "Verse 1", "lines": ["Morning light is on the hill", "Every field is waking still", "",
                                              "Open doors and open hands", "Walk together through the lands"]},
                {"name": "Chorus", "lines": ["Sing, sing the morning song", "Sing it all the day long"]},
                {"name": "Verse 2", "lines": ["Noon is high and work is near", "Every voice is ringing clear"]},
                {"name": "Bridge", "lines": [if version >= 2 { "Hold on, hold fast" } else { "Hold on, hold on" }]}
            ],
            "sequence": ["Verse 1", "Chorus", "Verse 2", "Chorus", "Bridge", "Chorus"],
            "translations": [{
                "language": "es",
                "title": "Luz de la mañana",
                "status": "published",
                "sections": [
                    {"name": "Verse 1", "lines": ["La luz ya está en el monte", "Cada campo se despierta", null,
                                                  "Puertas y manos abiertas", "Caminamos por las tierras"]},
                    {"name": "Chorus", "lines": ["Canta, canta la canción", "Cántala todo el día"]},
                    {"name": "Verse 2", "lines": ["El mediodía está alto", null]},
                    {"name": "Bridge", "lines": ["Espera, espera"]}
                ]
            }],
            "updated_at": if version >= 2 { "2026-11-24T09:00:00Z" } else { "2026-11-20T10:00:00Z" }
        })),
        "102" => Some(serde_json::json!({
            "id": 102,
            "title": "Quiet Evening",
            "artist": "Demo Writer",
            "composer": "Second Writer",
            "authors": ["Demo Writer", "Second Writer"],
            "ccli_number": null,
            "copyright_info": "2025 Demo Songs",
            "default_key": "D",
            "key": "D",
            "bpm": null,
            "arrangement": {"id": 1021, "name": "Default Arrangement", "key": "D", "is_default": true},
            "arrangements": [{"id": 1021, "name": "Default Arrangement", "key": "D", "is_default": true}],
            "sections": [
                {"name": "Verse 1", "lines": [
                    if version >= 1 { "Quiet evening, gentle light" } else { "Quiet evening, gentle rest" },
                    "Every road is ending best"
                ]},
                {"name": "Chorus", "lines": ["Rest now, rest now"]}
            ],
            "sequence": ["Verse 1", "Chorus", "Verse 1", "Chorus"],
            "translations": [],
            "updated_at": if version >= 1 { "2026-11-24T08:00:00Z" } else { "2026-11-19T12:00:00Z" }
        })),
        _ => None,
    }
}

#[test]
#[ignore = "serves the demo church until stopped, for trying the app by hand"]
fn serve() {
    let church = MockChurch::start_at(4320).unwrap_or_else(|_| MockChurch::start());
    println!("The demo church is at {} (pairing code {CODE}).", church.base);
    println!("Start a test copy with SOFTPRESENTER_TIMELYCHURCH_URL={}", church.base);
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}
