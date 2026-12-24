//! The overlay pages: what is on screen as transparent web pages for a streaming program's
//! browser source (the words as a lower third, the song's title, what comes next, a timer, a
//! live value, the message, a corner mark). The pages are built into the app, as the remote page
//! is, and read the `now` part as Server-Sent Events from the address they came from.
//!
//! They are served two ways:
//!
//! - **By Remote Control, over HTTPS** ([`at`]), to a device remembered: `/overlay/…` and the
//!   programs' stream (`/api/v1/events?parts=now`), with the browser's cookie. A browser source
//!   on another computer is paired once in its own window: an overlay page opened by a browser
//!   that isn't remembered is the page to type a pairing's code ([`pair`]), and the browser keeps
//!   the cookie it is answered with. Only a pairing opened to read is taken there, so the cookie
//!   is a device that only reads, listed and forgotten at the computer as any device is. No
//!   address ever carries a secret.
//! - **By a listener of their own, plain HTTP on 127.0.0.1 only** ([`Local`]), off until it is
//!   switched on at the computer, for a streaming program on this computer whose browser won't
//!   take the certificate made here. It answers `GET` and `HEAD` for the pages, their files and
//!   their stream of the `now` part ([`overlay_now`]: what the pages draw, nothing more), and
//!   nothing else: no command, no other part, no sign-in. Its `Host` must be `127.0.0.1:PORT` or
//!   `localhost:PORT` (else `421`: a page elsewhere that got its name pointed here is refused),
//!   a request another site's page made is refused (`403`), and no answer carries an
//!   `Access-Control-*` header.
//!
//! Nothing is served from a path in a request: the files are a fixed table, the corner mark is
//! one picture chosen at the computer, and a timer's or a value's name in an address is only
//! read by the page's own script.

use std::convert::Infallible;
use std::net::{Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::body::{Body, Bytes};
use axum::extract::{Request, State};
use axum::http::{HeaderValue, Method, Response, StatusCode, header, request::Parts};
use tokio::sync::{mpsc, oneshot, watch};

use super::{
    BEAT_EVERY, Backend, HEADERS_WITHIN, LONGEST_CONNECTION, MOST_HEADER_BYTES, Shared, WRITE_WITHIN, api, escaped,
    file_tag, finish, gate, host_is, html, now_ms, only_get, page_file, plain,
};
use crate::i18n::{Language, t, tf};
use crate::showstate::{API, Engine};

/// The port the listener on this computer takes unless another is chosen.
pub const LOCAL_PORT: u16 = 4317;
/// The most connections the listener on this computer holds at once, and the most streams.
pub const MOST_LOCAL_CONNECTIONS: usize = 48;
pub const MOST_LOCAL_STREAMS: usize = 16;
/// The largest picture taken as the corner mark.
pub const MOST_LOGO_BYTES: u64 = 2 * 1024 * 1024;
/// The corner mark as it is kept, in Remote Control's own folder.
pub const LOGO_FILE: &str = "overlay-logo";
/// The longest name of a timer or a value in an address.
const LONGEST_NAME: usize = 200;
/// The folder in the data folder that holds a person's own overlay pages, a folder each.
pub const CUSTOM_FOLDER: &str = "overlays";
/// The largest file of a person's own page that is served.
pub const MOST_CUSTOM_BYTES: u64 = 16 * 1024 * 1024;
/// How deep a file of a person's own page may lie, its page's folder counted.
const MOST_CUSTOM_DEPTH: usize = 6;
/// The longest name of a folder or file of a person's own page.
const LONGEST_CUSTOM_WORD: usize = 100;
/// The page the example is, written only when asked for (`sp remote overlays custom example`).
pub const EXAMPLE_HTML: &str = include_str!("../overlay/example.html");

const OVERLAY_CSS: &str = include_str!("../overlay/overlay.css");
const OVERLAY_JS: &str = include_str!("../overlay/overlay.js");
const PAIR_JS: &str = include_str!("../overlay/pair.js");
const INDEX_JS: &str = include_str!("../overlay/index.js");

/// The pages there are, by the word after `/overlay/`: a layer each, and `all` for several in
/// one page. `timer` and `value` take a name after them.
pub const PAGES: [&str; 8] = ["words", "song", "next", "message", "bug", "all", "timer", "value"];

/// What an address under `/overlay` asks for.
#[derive(Debug, PartialEq)]
enum Asked {
    /// `/overlay/`: the list of pages.
    Index,
    /// An overlay page: one script draws every kind, from the address.
    Page,
    /// One of the pages' files: its kind and its bytes.
    File(&'static str, &'static [u8]),
    /// The stream of the `now` part (the listener on this computer only).
    Events,
    /// The corner mark chosen at the computer.
    Logo,
    /// What the pages draw from, once, as JSON (the listener on this computer only).
    Now,
    /// A file of a person's own page, by the names from its folder down (the listener on this
    /// computer only): `["fundraiser", "index.html"]`.
    Custom(Vec<String>),
    /// A person's own page asked for without the `/` its files are found from: sent on to it.
    CustomSlash(String),
}

/// Whether a word may name a folder or a file of a person's own page: letters, figures, `-`,
/// `_` and `.`, never beginning with a `.` (so never `..`, and nothing hidden).
pub fn custom_word(word: &str) -> bool {
    !word.is_empty()
        && word.len() <= LONGEST_CUSTOM_WORD
        && !word.starts_with('.')
        && word.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// What comes after `/overlay/custom/`, read: a page's folder and a file under it, every word
/// of it checked. A folder alone, with its `/`, is its `index.html`.
fn custom_asked(rest: &str) -> Option<Asked> {
    let mut words: Vec<&str> = rest.split('/').collect();
    if let [page] = words[..] {
        return custom_word(page).then(|| Asked::CustomSlash(page.to_owned()));
    }
    if words.last() == Some(&"") {
        words.pop();
        words.push("index.html");
    }
    (words.len() <= MOST_CUSTOM_DEPTH && words.iter().all(|word| custom_word(word)))
        .then(|| Asked::Custom(words.into_iter().map(str::to_owned).collect()))
}

/// What a file of a person's own page is sent as, by its name's ending: a short list, and
/// nothing else is served.
fn custom_kind(name: &str) -> Option<&'static str> {
    Some(match name.rsplit_once('.')?.1.to_ascii_lowercase().as_str() {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => return None,
    })
}

/// A file of a person's own page, read: `words` from the folder `root` down. Only a file that
/// is really inside `root` once every link is followed (a link out of the folder leads
/// nowhere), of a kind on the list, and no larger than is served.
fn custom_in(root: &Path, words: &[String]) -> Option<(&'static str, Vec<u8>)> {
    let kind = custom_kind(words.last()?)?;
    if !words.iter().all(|word| custom_word(word)) {
        return None;
    }
    let root = root.canonicalize().ok()?;
    let path = words.iter().fold(root.clone(), |path, word| path.join(word)).canonicalize().ok()?;
    if !path.starts_with(&root) {
        return None;
    }
    let about = std::fs::metadata(&path).ok()?;
    if !about.is_file() || about.len() > MOST_CUSTOM_BYTES {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    (bytes.len() as u64 <= MOST_CUSTOM_BYTES).then_some((kind, bytes))
}

/// The person's own pages there are in `root`: each folder with a name that can be asked for
/// and an `index.html` in it, in order.
pub fn custom_names(root: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| custom_word(name) && custom_in(root, &[name.clone(), "index.html".to_owned()]).is_some())
        .collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.truncate(60);
    names
}

/// Reads a request's path: a fixed table of exact names, and a page's name. `None` for
/// anything else.
fn asked(path: &str) -> Option<Asked> {
    let rest = match path.strip_prefix("/overlay") {
        Some("") => return Some(Asked::Index),
        Some(rest) => rest.strip_prefix('/')?,
        None => return None,
    };
    let script = "text/javascript; charset=utf-8";
    match rest {
        "" => Some(Asked::Index),
        "overlay.css" => Some(Asked::File("text/css; charset=utf-8", OVERLAY_CSS.as_bytes())),
        "overlay.js" => Some(Asked::File(script, OVERLAY_JS.as_bytes())),
        "pair.js" => Some(Asked::File(script, PAIR_JS.as_bytes())),
        "index.js" => Some(Asked::File(script, INDEX_JS.as_bytes())),
        "events" => Some(Asked::Events),
        "now" => Some(Asked::Now),
        "logo" => Some(Asked::Logo),
        "words" | "song" | "next" | "message" | "bug" | "all" | "timer" | "value" => Some(Asked::Page),
        _ => {
            if let Some(file) = rest.strip_prefix("fonts/") {
                // The faces the remote page has, by their exact names there.
                let known = [
                    "SoftPresenterSans-Regular.woff2",
                    "SoftPresenterSans-Bold.woff2",
                    "SoftPresenterSans-Italic.woff2",
                    "InterVariable.woff2",
                    "JetBrainsMono-Medium.woff2",
                    "JetBrainsMono-Bold.woff2",
                    "OFL.txt",
                    "Inter-LICENSE.txt",
                    "JetBrainsMono-OFL.txt",
                ];
                let name = known.into_iter().find(|name| *name == file)?;
                let (kind, body, _) = page_file(&format!("/fonts/{name}"))?;
                return Some(Asked::File(kind, body));
            }
            if let Some(custom) = rest.strip_prefix("custom/") {
                return custom_asked(custom);
            }
            let (kind, name) = rest.split_once('/')?;
            let named = !name.is_empty() && !name.contains('/') && name.len() <= LONGEST_NAME;
            (matches!(kind, "timer" | "value") && named).then_some(Asked::Page)
        }
    }
}

/// A built-in file as it is sent: with a tag, so a browser that has it is told so, and asked
/// about again each time, so a new build's is fetched.
fn sent(parts: &Parts, kind: &'static str, body: &'static [u8]) -> Response<Body> {
    let tag = file_tag(body);
    let fresh = parts.headers.get(header::IF_NONE_MATCH).and_then(|value| value.to_str().ok()) == Some(tag.as_str());
    let builder = Response::builder()
        .header(header::CONTENT_TYPE, kind)
        .header(header::ETAG, tag)
        .header(header::CACHE_CONTROL, "no-cache");
    let response = if fresh {
        builder.status(StatusCode::NOT_MODIFIED).body(Body::empty())
    } else {
        builder.body(Body::from(Bytes::from_static(body)))
    };
    response.unwrap_or_default()
}

/// An overlay page: the same for every kind, with the app's language and the one word the
/// pages say by themselves.
fn page_html(language: Language) -> String {
    let next = crate::i18n::with_language(language, || escaped(t("remote.overlays.next", "Next")));
    format!(
        "<!doctype html>\n<html lang=\"{code}\">\n<head>\n<meta charset=\"utf-8\">\n<title>SoftPresenter</title>\n\
         <link rel=\"stylesheet\" href=\"/overlay/overlay.css\">\n</head>\n<body data-next=\"{next}\">\n\
         <div id=\"stage\"></div>\n<script src=\"/overlay/overlay.js\"></script>\n</body>\n</html>\n",
        code = language.code(),
    )
}

/// The page a browser that isn't remembered is given in an overlay's place: where the code of
/// a pairing opened at the computer is typed, once.
fn pair_html(language: Language) -> String {
    crate::i18n::with_language(language, || {
        format!(
            "<!doctype html>\n<html lang=\"{code}\" class=\"plain pairing\">\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{title}</title>\n\
             <link rel=\"stylesheet\" href=\"/overlay/overlay.css\">\n</head>\n<body>\n\
             <main class=\"pair\" id=\"pair\" data-name=\"{name}\" data-failed=\"{failed}\">\n<h1>{title}</h1>\n<p>{about}</p>\n\
             <form id=\"form\" autocomplete=\"off\">\n\
             <input id=\"code\" inputmode=\"numeric\" maxlength=\"6\" aria-label=\"{code_label}\" placeholder=\"000000\">\n\
             <button type=\"submit\" disabled>{pair}</button>\n</form>\n<p class=\"said\" id=\"said\" role=\"status\"></p>\n\
             </main>\n<script src=\"/overlay/pair.js\"></script>\n</body>\n</html>\n",
            code = language.code(),
            title = escaped(t("remote.overlays.pair.title", "Pair this overlay")),
            about = escaped(t(
                "remote.overlays.pair.about",
                "In SoftPresenter, open Settings › Phone remote › Overlays and choose Pair an Overlay, then type its code here. This is asked once: the browser is remembered until it is forgotten there.",
            )),
            code_label = escaped(t("remote.overlays.pair.code", "The code")),
            pair = escaped(t("remote.overlays.pair.key", "Pair")),
            name = escaped(t("remote.overlays.pair.name", "An overlay")),
            failed = escaped(t("remote.overlays.pair.failed", "That didn't work. Try again.")),
        )
    })
}

/// The names of the timers and of the values in a `now` part, for the list of pages.
fn names_in(now: Option<&str>) -> (Vec<String>, Vec<String>) {
    let Some(now) = now.and_then(|now| serde_json::from_str::<serde_json::Value>(now).ok()) else {
        return (Vec::new(), Vec::new());
    };
    let timers = now["timers"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(_, timer)| timer["name"].as_str().map(str::to_owned))
        .collect();
    let values = now["values"].as_object().into_iter().flatten().map(|(name, _)| name.clone()).collect();
    (timers, values)
}

/// A word made safe as one piece of an address's path.
fn in_path(word: &str) -> String {
    let mut out = String::with_capacity(word.len());
    for byte in word.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// The list of pages, each with its address under `base` (`http://127.0.0.1:4317`) to copy
/// into a browser source, and what the addresses take after a `?`.
fn index_html(language: Language, base: &str, now: Option<&str>, customs: Option<&[String]>) -> String {
    let (timers, values) = names_in(now);
    crate::i18n::with_language(language, || {
        let copy = escaped(t("remote.copy", "Copy"));
        let copied = escaped(t("remote.overlays.copied", "Copied"));
        let try_it = escaped(t("remote.overlays.try", "Sample"));
        let mut number = 0;
        let mut item = |name: &str, about: &str, path: &str| {
            number += 1;
            let address = escaped(&format!("{base}/overlay/{path}"));
            let sample =
                escaped(&format!("/overlay/{path}{}sample=1&backdrop=1", if path.contains('?') { '&' } else { '?' }));
            format!(
                "<div class=\"item\"><div><b>{name}</b><span>{about}</span></div>\
                 <input id=\"a{number}\" readonly value=\"{address}\">\
                 <button class=\"quiet\" data-copy=\"a{number}\" data-done=\"{copied}\">{copy}</button>\
                 <a href=\"{sample}\" target=\"_blank\" rel=\"noopener\">{try_it}</a></div>\n",
                name = escaped(name),
                about = escaped(about),
            )
        };
        let mut pages = String::new();
        pages += &item(
            t("remote.overlays.words", "Words"),
            t("remote.overlays.words.about", "The slide's lines, as a lower third"),
            "words",
        );
        pages += &item(
            t("remote.overlays.words_full", "Words, whole picture"),
            t("remote.overlays.words_full.about", "Large, in the middle, no plate"),
            "words?style=full&pos=center",
        );
        pages += &item(
            t("remote.overlays.song", "Song"),
            t("remote.overlays.song.about", "The title and who wrote it"),
            "song",
        );
        pages +=
            &item(t("remote.overlays.next", "Next"), t("remote.overlays.next.about", "What Next would show"), "next");
        pages += &item(
            t("remote.overlays.message", "Message"),
            t("remote.overlays.message.about", "The message on the screens"),
            "message",
        );
        pages += &item(
            t("remote.overlays.bug", "Corner mark"),
            t("remote.overlays.bug.about", "The picture chosen in SoftPresenter, or a word"),
            "bug?text=LIVE",
        );
        pages += &item(
            t("remote.overlays.all", "Several in one"),
            t("remote.overlays.all.about", "One browser source for many layers"),
            "all?show=words,song",
        );
        let timer = t("remote.overlays.timer", "Timer");
        let value = t("remote.overlays.value", "Live value");
        let mut named = String::new();
        if timers.is_empty() {
            named += &item(timer, t("remote.overlays.timer.about", "A timer by its name"), "timer/NAME");
        }
        for name in timers.iter().take(24) {
            named += &item(&format!("{timer}: {name}"), "", &format!("timer/{}", in_path(name)));
        }
        if values.is_empty() {
            named += &item(value, t("remote.overlays.value.about", "A live value by its name"), "value/NAME");
        }
        for name in values.iter().take(24) {
            named += &item(&format!("{value}: {name}"), "", &format!("value/{}", in_path(name)));
        }
        // A person's own pages, where they are served: on this computer only.
        let mut custom = String::new();
        if let Some(customs) = customs {
            custom += &format!(
                "<h2>{}</h2>\n<p>{}</p>\n",
                escaped(t("remote.overlays.index.custom", "Your own")),
                escaped(t(
                    "remote.overlays.index.custom.about",
                    "Pages of your own making: each a folder with an index.html, in the overlays folder of SoftPresenter's data folder. They get the same live data, and are served on this computer only. sp remote overlays custom says where the folder is.",
                )),
            );
            for (at, name) in customs.iter().enumerate() {
                custom += &format!(
                    "<div class=\"item\"><div><b>{name}</b></div><input id=\"c{at}\" readonly value=\"{address}\">\
                     <button class=\"quiet\" data-copy=\"c{at}\" data-done=\"{copied}\">{copy}</button><span></span></div>\n",
                    name = escaped(name),
                    address = escaped(&format!("{base}/overlay/custom/{name}/")),
                );
            }
        }
        let row = |key: &str, about: &str| format!("<tr><td>{}</td><td>{}</td></tr>\n", escaped(key), escaped(about));
        let options = [
            row("pos=", t("remote.overlays.opt.pos", "Where: top-left, top, top-right, left, center, right, bottom-left, bottom, bottom-right")),
            row("size=", t("remote.overlays.opt.size", "How large, in percent: 30 to 300 (100 as drawn)")),
            row("color=  bg=  accent=", t("remote.overlays.opt.colors", "The words, the plate and the accent, as hex: ffffff, 0b0d11cc (the last two figures are how solid it is)")),
            row("font=", t("remote.overlays.opt.font", "The face: sans (SoftPresenter Sans), inter or mono")),
            row("fade=", t("remote.overlays.opt.fade", "How long a change fades, in milliseconds: 0 to 5000")),
            row("margin=", t("remote.overlays.opt.margin", "The safe margin, in percent of the picture: 0 to 20")),
            row("plate=0  upper=1  align=", t("remote.overlays.opt.plate", "No plate behind the words; capitals; words set left, center or right")),
            row("style=", t("remote.overlays.opt.style", "Words: lower or full. A value: number, bar (with goal=) or text")),
            row("label=", t("remote.overlays.opt.label", "A timer's, a value's or Next's heading: your own words, or 0 for none")),
            row("hold=", t("remote.overlays.opt.hold", "The song's title leaves after this many seconds")),
            row("goal=", t("remote.overlays.opt.goal", "A value's goal, for its bar")),
            row("text=", t("remote.overlays.opt.text", "The corner mark's word, in place of the picture")),
            row("show=", t("remote.overlays.opt.show", "For Several in one: words,song,next,message,bug,timer:NAME,value:NAME; a choice for one layer is written song.pos=top-left")),
            row("sample=1  backdrop=1", t("remote.overlays.opt.sample", "Sample words, and a picture behind, for lining a page up")),
        ]
        .concat();
        format!(
            "<!doctype html>\n<html lang=\"{code}\" class=\"plain\">\n<head>\n<meta charset=\"utf-8\">\n\
             <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{title}</title>\n\
             <link rel=\"stylesheet\" href=\"/overlay/overlay.css\">\n</head>\n<body>\n<main class=\"list\">\n\
             <h1>{title}</h1>\n<p>{about}</p>\n<h2>{pages_title}</h2>\n{pages}<h2>{named_title}</h2>\n{named}{custom}\
             <h2>{options_title}</h2>\n<p>{options_about}</p>\n<table>\n{options}</table>\n</main>\n\
             <script src=\"/overlay/index.js\"></script>\n</body>\n</html>\n",
            code = language.code(),
            title = escaped(t("remote.overlays.title", "Overlays")),
            about = escaped(t(
                "remote.overlays.index.about",
                "Each address is a transparent page for a streaming program's browser source, 1920 × 1080 or any size. It shows what SoftPresenter has on screen, fades as it changes, and shows nothing while SoftPresenter isn't there.",
            )),
            pages_title = escaped(t("remote.overlays.index.pages", "Pages")),
            named_title = escaped(t("remote.overlays.index.named", "Timers and live values")),
            options_title = escaped(t("remote.overlays.index.options", "Choices")),
            options_about = escaped(&tf(
                "remote.overlays.index.options.about",
                "Added to an address after a ?, with & between them: {example}",
                &[("example", "words?pos=bottom-left&size=120&accent=3fa9f5")],
            )),
        )
    })
}

/// What the overlay pages draw from, out of the `now` part: its keys the pages read and no
/// others, so the listener on this computer says nothing the screens don't (not the stage's
/// message, not the ids). `None` when `now` can't be read.
pub fn overlay_now(now: &str) -> Option<String> {
    const KEPT: [&str; 23] = [
        "song",
        "song_credits",
        "slide",
        "slides",
        "group",
        "label",
        "words",
        "lines",
        "words_hidden",
        "next_kind",
        "next_song",
        "next_slide",
        "next_group",
        "next_words",
        "media",
        "message",
        "message_text",
        "value_data",
        "props",
        "audience_on",
        "timers",
        "values",
        "value_numbers",
    ];
    let serde_json::Value::Object(now) = serde_json::from_str(now).ok()? else { return None };
    let kept: serde_json::Map<String, serde_json::Value> =
        now.into_iter().filter(|(key, _)| KEPT.contains(&key.as_str())).collect();
    Some(serde_json::Value::Object(kept).to_string())
}

/// The corner mark kept in `folder`, if one is and it is a picture: its kind, by its first
/// bytes (PNG, JPEG or WebP; never by a name), and its bytes.
fn logo_in(folder: &Path) -> Option<(&'static str, Vec<u8>)> {
    let path = folder.join(LOGO_FILE);
    let size = std::fs::metadata(&path).ok()?.len();
    if size == 0 || size > MOST_LOGO_BYTES {
        return None;
    }
    let bytes = std::fs::read(&path).ok()?;
    Some((picture_kind(&bytes)?, bytes))
}

/// What kind of picture these bytes begin as, of those a corner mark may be.
pub fn picture_kind(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

async fn logo(folder: Option<PathBuf>) -> Response<Body> {
    let found = match folder {
        Some(folder) => tokio::task::spawn_blocking(move || logo_in(&folder)).await.ok().flatten(),
        None => None,
    };
    match found {
        Some((kind, bytes)) => Response::builder()
            .header(header::CONTENT_TYPE, kind)
            .header(header::CACHE_CONTROL, "no-cache")
            .body(Body::from(bytes))
            .unwrap_or_default(),
        None => Response::builder()
            .status(StatusCode::NOT_FOUND)
            .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
            .body(Body::from("No picture is chosen."))
            .unwrap_or_default(),
    }
}

/// `/overlay/…` on Remote Control's server: the pages' files for anyone who can reach it (as
/// the sign-in page's are), the pages, their list and the corner mark for a device remembered.
/// A browser that isn't is given the page to pair in their place.
pub(super) async fn at(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let (parts, _) = request.into_parts();
    let gate = match gate(&shared, &parts) {
        Ok(gate) => gate,
        Err(answer) => return *answer,
    };
    let host = gate.host.as_str();
    let Some(asked) = asked(parts.uri.path()) else {
        return plain(StatusCode::NOT_FOUND, host, "Not here.");
    };
    if let Some(answer) = only_get(&parts, host) {
        return answer;
    }
    let language = shared.language();
    match asked {
        Asked::File(kind, body) => finish(sent(&parts, kind, body), host),
        // Over HTTPS the pages read the programs' stream, `/api/v1/events`.
        // And a person's own pages are the listener's alone: their scripts never share this
        // server's origin, where a signed-in browser's cookie is.
        Asked::Events | Asked::Now | Asked::Custom(_) | Asked::CustomSlash(_) => {
            plain(StatusCode::NOT_FOUND, host, "Not here.")
        }
        Asked::Logo if gate.device.is_none() => plain(StatusCode::UNAUTHORIZED, host, "Sign in first."),
        Asked::Index | Asked::Page if gate.device.is_none() => {
            html(StatusCode::UNAUTHORIZED, host, pair_html(language))
        }
        Asked::Logo => {
            let folder = shared.store.lock().ok().map(|store| store.folder().to_owned());
            finish(logo(folder).await, host)
        }
        Asked::Page => html(StatusCode::OK, host, page_html(language)),
        Asked::Index => {
            api::fresh(&shared, Some("now")).await;
            let now = shared.engine.hub().part("now");
            html(StatusCode::OK, host, index_html(language, &format!("https://{host}"), now.as_deref(), None))
        }
    }
}

/// `POST /api/overlay/pair` `{"code": "123456"}`: a browser source sends the code of a pairing
/// opened at the computer to read, and is answered with the cookie a page carries, which its
/// browser keeps. As `POST /api/pair`, with three differences: it must come from this server's
/// own page (its `Origin`), only a pairing opened to read is taken (any other is left open and
/// unspent), and the token is never in the answer's body.
pub(super) async fn pair(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    super::pair_as(shared, request, true).await
}

// ---- The listener on this computer ---------------------------------------------------------

/// What the listener's connections share.
struct Here {
    engine: Arc<Engine>,
    backend: Box<dyn Backend>,
    /// Remote Control's own folder, where the corner mark is kept.
    folder: Option<PathBuf>,
    /// The folder of a person's own pages.
    custom: Option<PathBuf>,
    port: u16,
    connections: AtomicUsize,
    streams: AtomicUsize,
    /// When the app was last asked to publish for a reader.
    refreshed: Mutex<Option<Instant>>,
    closing: watch::Sender<bool>,
}

/// One counted in, counted out when dropped.
struct Counted {
    here: Arc<Here>,
    stream: bool,
}

impl Counted {
    fn take(here: &Arc<Here>, stream: bool) -> Option<Counted> {
        let (count, most) =
            if stream { (&here.streams, MOST_LOCAL_STREAMS) } else { (&here.connections, MOST_LOCAL_CONNECTIONS) };
        count
            .try_update(Ordering::AcqRel, Ordering::Acquire, |held| (held < most).then_some(held + 1))
            .ok()
            .map(|_| Counted { here: here.clone(), stream })
    }
}

impl Drop for Counted {
    fn drop(&mut self) {
        let count = if self.stream { &self.here.streams } else { &self.here.connections };
        count.fetch_sub(1, Ordering::AcqRel);
    }
}

/// The overlay pages' own listener while it runs: plain HTTP on 127.0.0.1 only. Dropping it (or
/// [`Local::stop`]) switches it off.
pub struct Local {
    stop: Option<oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
    here: Arc<Here>,
    pub local: SocketAddr,
}

impl Local {
    /// Starts listening on 127.0.0.1 at `port` (at once, so a port in use is said now) and
    /// serving on a thread of its own. `folder` is where the corner mark is kept, `custom` the
    /// folder of a person's own pages.
    pub fn start(
        port: u16,
        engine: Arc<Engine>,
        backend: Box<dyn Backend>,
        folder: Option<PathBuf>,
        custom: Option<PathBuf>,
    ) -> Result<Local, String> {
        if (1..1024).contains(&port) {
            return Err(t("remote.overlays.port.low", "Choose a port from 1024 up.").to_owned());
        }
        // This computer only, always: there is no other choice to make.
        let listener = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, port)).map_err(|e| match e.kind() {
            std::io::ErrorKind::AddrInUse => tf(
                "remote.overlays.port.in_use",
                "Port {port} is in use by another program; choose another.",
                &[("port", &port.to_string())],
            ),
            _ => format!("Could not listen on port {port}: {e}"),
        })?;
        listener.set_nonblocking(true).map_err(|e| e.to_string())?;
        let local = listener.local_addr().map_err(|e| e.to_string())?;
        let here = Arc::new(Here {
            engine,
            backend,
            folder,
            custom,
            port: local.port(),
            connections: AtomicUsize::new(0),
            streams: AtomicUsize::new(0),
            refreshed: Mutex::new(None),
            closing: watch::channel(false).0,
        });
        let (stop_tx, stop_rx) = oneshot::channel();
        let serving = here.clone();
        let thread = std::thread::Builder::new()
            .name("overlays".to_owned())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_current_thread()
                    .enable_io()
                    .enable_time()
                    .max_blocking_threads(2)
                    .thread_name("overlays-work")
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(e) => {
                        serving.backend.log(&format!("The overlay pages could not start: {e}"));
                        return;
                    }
                };
                runtime.block_on(serve(listener, serving, stop_rx));
                runtime.shutdown_timeout(Duration::from_secs(1));
            })
            .map_err(|e| format!("Could not start the overlay pages: {e}"))?;
        Ok(Local { stop: Some(stop_tx), thread: Some(thread), here, local })
    }

    /// How many pages read its stream now.
    pub fn streams(&self) -> usize {
        self.here.streams.load(Ordering::Acquire)
    }

    /// Switches it off: every connection closes, and the port is let go once the returned
    /// thread ends.
    pub fn stop(mut self) -> Option<std::thread::JoinHandle<()>> {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        self.thread.take()
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
    }
}

async fn serve(listener: std::net::TcpListener, here: Arc<Here>, mut stop: oneshot::Receiver<()>) {
    let listener = match tokio::net::TcpListener::from_std(listener) {
        Ok(listener) => listener,
        Err(e) => {
            here.backend.log(&format!("The overlay pages could not listen: {e}"));
            return;
        }
    };
    let mut tasks = tokio::task::JoinSet::new();
    loop {
        let accepted = tokio::select! {
            _ = &mut stop => break,
            accepted = listener.accept() => accepted,
            // Connections that ended are cleared away as they end.
            Some(_) = tasks.join_next() => continue,
        };
        let Ok((tcp, peer)) = accepted else {
            tokio::time::sleep(Duration::from_millis(50)).await;
            continue;
        };
        // Bound to this computer, so nothing else can come; checked all the same.
        if !peer.ip().is_loopback() {
            continue;
        }
        let Some(counted) = Counted::take(&here, false) else { continue };
        let _ = tcp.set_nodelay(true);
        let here = here.clone();
        tasks.spawn(async move {
            let _counted = counted;
            let streaming = Arc::new(api::Streaming::new());
            let held = streaming.clone();
            let service = hyper::service::service_fn(move |request: Request<hyper::body::Incoming>| {
                let (here, streaming) = (here.clone(), held.clone());
                async move { Ok::<_, Infallible>(answer(&here, streaming, request.map(Body::new)).await) }
            });
            let mut http = hyper::server::conn::http1::Builder::new();
            http.timer(hyper_util::rt::TokioTimer::new())
                .header_read_timeout(HEADERS_WITHIN)
                .max_buf_size(MOST_HEADER_BYTES.max(8192))
                .max_headers(64)
                .keep_alive(true);
            let serving = http.serve_connection(hyper_util::rt::TokioIo::new(tcp), service);
            tokio::pin!(serving);
            if tokio::time::timeout(LONGEST_CONNECTION, serving.as_mut()).await.is_err() {
                // A stream outlives the limit for as long as its reader takes what it is sent.
                while let Some(left) = streaming.left() {
                    if tokio::time::timeout(left, serving.as_mut()).await.is_ok() {
                        break;
                    }
                }
            }
        });
    }
    // Every stream ends, and every connection with it: nothing is left reading once it is off.
    here.closing.send_replace(true);
    drop(listener);
    tasks.shutdown().await;
}

/// The headers every answer of the listener carries: only its own scripts, styles, fonts and
/// pictures, its own stream, never in a frame, never sniffed, readable by no other site.
fn finish_here(mut response: Response<Body>) -> Response<Body> {
    let headers = response.headers_mut();
    // (A person's own page comes with a policy of its own.)
    headers.entry(header::CONTENT_SECURITY_POLICY).or_insert(HeaderValue::from_static(
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; font-src 'self'; \
             connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; \
             require-trusted-types-for 'script'; trusted-types 'none'",
    ));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    headers.insert("cross-origin-opener-policy", HeaderValue::from_static("same-origin"));
    headers.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    headers.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    response
}

fn said_here(status: StatusCode, words: &'static str) -> Response<Body> {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from(words))
        .unwrap_or_default()
}

/// Whether a request to the listener was sent to it, by its `Host`: `127.0.0.1:PORT` or
/// `localhost:PORT` and nothing else, said once, and the same place in its first line if that
/// names one.
fn host_here(parts: &Parts, port: u16) -> bool {
    let mut hosts = parts.headers.get_all(header::HOST).iter();
    let (Some(host), None) = (hosts.next(), hosts.next()) else { return false };
    let Ok(host) = host.to_str() else { return false };
    // Never without the port: `host_is` lets it be left out on 443 alone, which is refused here.
    let named = port != super::HTTPS_PORT && (host_is(host, "127.0.0.1", port) || host_is(host, "localhost", port));
    named && parts.uri.authority().is_none_or(|authority| authority.as_str().eq_ignore_ascii_case(host))
}

/// Whether a request came from one of the listener's own pages, or was typed, as far as its
/// browser says: an `Origin` must be this listener's, and a `Sec-Fetch-Site` must say the same
/// origin, or none.
fn from_here(parts: &Parts) -> bool {
    let host = parts.headers.get(header::HOST).and_then(|host| host.to_str().ok()).unwrap_or_default();
    let origin = parts.headers.get(header::ORIGIN).is_none_or(|origin| {
        origin.to_str().is_ok_and(|origin| origin.eq_ignore_ascii_case(&format!("http://{host}")))
    });
    let site = parts
        .headers
        .get("sec-fetch-site")
        .is_none_or(|site| site.to_str().is_ok_and(|site| matches!(site, "same-origin" | "none")));
    origin && site
}

/// The listener's answer to one request: the checks, in order, then the page, file or stream.
async fn answer(here: &Arc<Here>, streaming: Arc<api::Streaming>, request: Request) -> Response<Body> {
    let (parts, _) = request.into_parts();
    finish_here(answer_to(here, streaming, &parts).await)
}

async fn answer_to(here: &Arc<Here>, streaming: Arc<api::Streaming>, parts: &Parts) -> Response<Body> {
    if !host_here(parts, here.port) {
        return said_here(StatusCode::MISDIRECTED_REQUEST, "This address isn't one SoftPresenter serves.");
    }
    if parts.method != Method::GET && parts.method != Method::HEAD {
        let mut answer = said_here(StatusCode::METHOD_NOT_ALLOWED, "Only GET and HEAD.");
        answer.headers_mut().insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
        return answer;
    }
    if !from_here(parts) {
        return said_here(StatusCode::FORBIDDEN, "Not from this page.");
    }
    let Some(asked) = asked(parts.uri.path()) else {
        return said_here(StatusCode::NOT_FOUND, "Only the overlay pages are here: /overlay/");
    };
    let language = crate::i18n::current();
    let page = |page: String| {
        Response::builder()
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .body(Body::from(page))
            .unwrap_or_default()
    };
    match asked {
        Asked::File(kind, body) => sent(parts, kind, body),
        Asked::Page => page(page_html(language)),
        Asked::Logo => logo(here.folder.clone()).await,
        Asked::Index => {
            refresh(here).await;
            let now = here.engine.hub().part("now");
            let host = parts.headers.get(header::HOST).and_then(|host| host.to_str().ok()).unwrap_or_default();
            let customs = match here.custom.clone() {
                Some(root) => tokio::task::spawn_blocking(move || custom_names(&root)).await.unwrap_or_default(),
                None => Vec::new(),
            };
            let base = format!("http://{}", host.to_ascii_lowercase());
            page(index_html(language, &base, now.as_deref(), Some(&customs)))
        }
        Asked::Now => {
            refresh(here).await;
            match here.engine.hub().part("now").and_then(|now| overlay_now(&now)) {
                Some(now) => Response::builder()
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(snapshot(&now)))
                    .unwrap_or_default(),
                None => said_here(StatusCode::SERVICE_UNAVAILABLE, "Nothing is known yet; ask again."),
            }
        }
        // Made from the name alone, which was checked letter by letter.
        Asked::CustomSlash(page) => Response::builder()
            .status(StatusCode::PERMANENT_REDIRECT)
            .header(header::LOCATION, format!("/overlay/custom/{page}/"))
            .body(Body::empty())
            .unwrap_or_default(),
        Asked::Custom(words) => {
            let found = match here.custom.clone() {
                Some(root) => tokio::task::spawn_blocking(move || custom_in(&root, &words)).await.ok().flatten(),
                None => None,
            };
            match found {
                // A person's own page may carry its script and style in the page, as a page
                // made by hand does; it still loads from, and connects to, this listener alone.
                Some((kind, bytes)) => Response::builder()
                    .header(header::CONTENT_TYPE, kind)
                    .header(header::CACHE_CONTROL, "no-cache")
                    .header(
                        header::CONTENT_SECURITY_POLICY,
                        "default-src 'self'; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; \
                         img-src 'self' data: blob:; font-src 'self' data:; connect-src 'self'; media-src 'self'; \
                         object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
                    )
                    .body(Body::from(bytes))
                    .unwrap_or_default(),
                None => said_here(StatusCode::NOT_FOUND, "No such file among your own overlay pages."),
            }
        }
        Asked::Events => {
            if parts.method == Method::HEAD {
                return api::stream_response(Body::empty());
            }
            let Some(counted) = Counted::take(here, true) else {
                return said_here(StatusCode::SERVICE_UNAVAILABLE, "Too many pages are connected; close one first.");
            };
            let (frames, taken) = mpsc::channel::<Bytes>(api::EVENTS_WAITING);
            tokio::spawn(stream(here.clone(), counted, frames));
            api::stream_response(api::stream_body(taken, streaming))
        }
    }
}

/// Asks the app to publish the state as it is now, at most five times a second.
async fn refresh(here: &Here) {
    let due = here.refreshed.lock().is_ok_and(|mut at| {
        let due = at.is_none_or(|at| at.elapsed() >= Duration::from_millis(200));
        if due {
            *at = Some(Instant::now());
        }
        due
    });
    if due {
        let _ = tokio::time::timeout(Duration::from_secs(2), here.backend.refresh()).await;
    }
}

/// One Server-Sent Event carrying what the pages draw from: the same shape the programs'
/// stream gives a snapshot, with the `now` part alone.
fn frame(now: &str) -> Bytes {
    Bytes::from(format!("event: snapshot\ndata: {}\n\n", snapshot(now)))
}

/// What a frame carries, and what `/overlay/now` answers: the computer's clock and the `now`
/// part the pages draw from.
fn snapshot(now: &str) -> String {
    format!("{{\"type\":\"snapshot\",\"api\":{API},\"now\":{},\"parts\":{{\"now\":{now}}}}}", now_ms())
}

/// One page's stream, while it lasts: what the pages draw from, each time it changes, and a
/// beat between. It counts as a reader of the show's state, so the app publishes while it is
/// there; a reader too slow to take what it is sent is let go.
async fn stream(here: Arc<Here>, _counted: Counted, frames: mpsc::Sender<Bytes>) {
    let reading = here.engine.subscribe();
    reading.read_only(Some(&["now".to_owned()]));
    let mut changes = here.engine.versions();
    let mut closing = here.closing.subscribe();
    let mut beat = tokio::time::interval(BEAT_EVERY);
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    beat.tick().await;
    refresh(&here).await;
    changes.borrow_and_update();
    let mut last: Option<String> = None;
    loop {
        let now = here.engine.hub().part("now").and_then(|now| overlay_now(&now));
        if let Some(now) = now.filter(|now| last.as_ref() != Some(now)) {
            if frames.send_timeout(frame(&now), WRITE_WITHIN).await.is_err() {
                return;
            }
            last = Some(now);
        }
        tokio::select! {
            _ = frames.closed() => return,
            _ = closing.changed() => return,
            changed = changes.changed() => {
                if changed.is_err() {
                    return;
                }
            }
            _ = beat.tick() => {
                if frames.send_timeout(Bytes::from_static(b": beat\n\n"), WRITE_WITHIN).await.is_err() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
