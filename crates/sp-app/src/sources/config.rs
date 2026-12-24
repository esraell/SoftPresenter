//! What each source is: its kind, where it reads from, how often, its headers and how what it
//! sends maps to values. Kept in the data folder as `sources.json`, which only its user may read
//! (mode 600 on a Mac and on Linux: its headers can hold keys), written whole.
//!
//! A secret (a header named like a key, or marked secret, the message a WebSocket source sends
//! after connecting, and what looks like a key in an address) is never shown: lists, the status
//! and `Debug` all show [`HIDDEN`] in its place ([`SourceConfig::redacted`]).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::whole_file::{Unread, What};

use super::net::{HIDDEN, Url, UrlProblem, secret_name};
use crate::i18n::{t, tf};

/// The most sources there can be.
pub const MOST_SOURCES: usize = 32;
/// The shortest and longest time between two fetches, in seconds, and the usual one.
pub const SHORTEST_INTERVAL: u64 = 1;
pub const LONGEST_INTERVAL: u64 = 86_400;
pub const USUAL_INTERVAL: u64 = 5;
const MOST_HEADERS: usize = 32;
const MOST_RULES: usize = 256;
const LONGEST_NAME: usize = 40;
const LONGEST_FIELD: usize = 512;
const LONGEST_HEADER_VALUE: usize = 8 * 1024;
const LONGEST_SUBSCRIBE: usize = 64 * 1024;
const LONGEST_PATH: usize = 256;
const MOST_PATH_PARTS: usize = 16;
const LONGEST_FILE_PATH: usize = 4096;

/// The settings file's name, in the data folder.
pub const FILE_NAME: &str = "sources.json";

/// How a source gets its data.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// An HTTP GET every `interval_secs`.
    Fetch,
    /// A Server-Sent Events stream, held open.
    Sse,
    /// A WebSocket held open.
    Websocket,
    /// A file on this computer, read again when it changes.
    File,
}

impl Kind {
    pub fn from_word(word: &str) -> Option<Kind> {
        match word.to_ascii_lowercase().as_str() {
            "fetch" | "http" => Some(Kind::Fetch),
            "sse" => Some(Kind::Sse),
            "websocket" | "ws" => Some(Kind::Websocket),
            "file" => Some(Kind::File),
            _ => None,
        }
    }
}

/// What the data is written in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Json,
    Csv,
    Xml,
    /// RSS or Atom: its items, as a list.
    Rss,
    Text,
}

impl Format {
    pub fn word(self) -> &'static str {
        match self {
            Format::Json => "json",
            Format::Csv => "csv",
            Format::Xml => "xml",
            Format::Rss => "rss",
            Format::Text => "text",
        }
    }

    pub fn from_word(word: &str) -> Option<Format> {
        match word.to_ascii_lowercase().as_str() {
            "json" => Some(Format::Json),
            "csv" => Some(Format::Csv),
            "xml" => Some(Format::Xml),
            "rss" | "atom" => Some(Format::Rss),
            "text" | "txt" => Some(Format::Text),
            _ => None,
        }
    }
}

/// A header sent with every request (or the WebSocket's opening).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Header {
    pub name: String,
    pub value: String,
    /// Shown hidden even though its name doesn't look like a key's.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub secret: bool,
}

impl Header {
    /// Whether its value is never shown.
    pub fn is_secret(&self) -> bool {
        self.secret || secret_name(&self.name)
    }

    /// From `Name: value`.
    pub fn parse(text: &str, secret: bool) -> Result<Header, String> {
        let (name, value) = text.split_once(':').ok_or_else(header_problem)?;
        let header = Header { name: name.trim().to_owned(), value: value.trim().to_owned(), secret };
        header.check()?;
        Ok(header)
    }

    fn check(&self) -> Result<(), String> {
        let token = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c);
        if self.name.is_empty() || self.name.len() > 64 || !self.name.chars().all(token) {
            return Err(header_problem());
        }
        // Visible ASCII, spaces and tabs only: never a line break that would start a header of
        // its own.
        if self.value.len() > LONGEST_HEADER_VALUE || !self.value.chars().all(|c| c == '\t' || (' '..='~').contains(&c))
        {
            return Err(header_problem());
        }
        let lower = self.name.to_ascii_lowercase();
        let reserved =
            ["host", "content-length", "transfer-encoding", "connection", "upgrade", "te", "trailer", "keep-alive"];
        if reserved.contains(&lower.as_str()) || lower.starts_with("sec-websocket-") || lower.starts_with("proxy-") {
            return Err(tf(
                "sources.header_reserved",
                "SoftPresenter sets the {name} header itself.",
                &[("name", &self.name)],
            ));
        }
        Ok(())
    }
}

impl std::fmt::Debug for Header {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let value = if self.is_secret() { HIDDEN } else { self.value.as_str() };
        f.debug_struct("Header").field("name", &self.name).field("value", &value).finish()
    }
}

fn header_problem() -> String {
    t("sources.header", "A header is written as Name: value, on one line, in plain letters.").to_owned()
}

/// One part of what a source sends, set as one value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rule {
    /// Where in the document: a dotted path (`data.total`, `items.0.title`), a JSON pointer
    /// (`/data/total`), or empty for the whole document.
    #[serde(default)]
    pub from: String,
    /// The value it sets (`fundraiser.raised`).
    pub to: String,
    /// For a stream: only events of this name (an SSE event's `event:`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<String>,
}

/// One source, as saved.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct SourceConfig {
    pub name: String,
    pub kind: Kind,
    /// The address (http, https, ws or wss), or for a file its full path.
    pub url: String,
    #[serde(default)]
    pub format: Format,
    /// Seconds between two fetches (fetch only).
    #[serde(default = "usual_interval")]
    pub interval_secs: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<Header>,
    /// The parts it sets. With none, the whole document is set as the value `into`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub map: Vec<Rule>,
    /// Where the whole document goes when there is no mapping: the source's name if not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub into: Option<String>,
    /// For a WebSocket: a message sent each time it connects (often a subscription, which can
    /// hold a token, so it is never shown).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscribe: Option<String>,
    /// It doesn't run at this computer. Kept for each computer by itself (`gear::here`):
    /// [`to_bytes`] leaves it out, and what the settings file says of it isn't taken.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub paused: bool,
    /// For a file: its path was a link when it was given (added, or its path changed), so the
    /// link was chosen and is followed. Otherwise a link put in the file's place is not.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub follow_link: bool,
}

fn usual_interval() -> u64 {
    USUAL_INTERVAL
}

impl std::fmt::Debug for SourceConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "SourceConfig {}", self.redacted())
    }
}

impl SourceConfig {
    /// A new source with the usual settings.
    pub fn new(name: &str, kind: Kind, url: &str) -> SourceConfig {
        SourceConfig {
            name: name.to_owned(),
            kind,
            url: url.to_owned(),
            format: Format::default(),
            interval_secs: USUAL_INTERVAL,
            headers: Vec::new(),
            map: Vec::new(),
            into: None,
            subscribe: None,
            paused: false,
            follow_link: false,
        }
    }

    /// Notes whether its path is a link now, as it is given: a file source follows a link only
    /// when its path was one then ([`SourceConfig::follow_link`]).
    pub fn note_link(&mut self) {
        self.follow_link = self.kind == Kind::File
            && std::fs::symlink_metadata(&self.url).is_ok_and(|about| about.file_type().is_symlink());
    }

    /// Where the whole document goes when there is no mapping.
    pub fn target(&self) -> &str {
        self.into.as_deref().unwrap_or(&self.name)
    }

    /// The address, read (not for a file).
    pub fn address(&self) -> Result<Url, String> {
        Url::parse(&self.url).map_err(|problem| url_problem(problem, self.kind))
    }

    /// Whether everything in it can be used, saying what can't in plain words.
    pub fn check(&self) -> Result<(), String> {
        check_name(&self.name)?;
        match self.kind {
            Kind::File => {
                if self.url.len() > LONGEST_FILE_PATH || !Path::new(&self.url).is_absolute() {
                    return Err(t("sources.file_path", "A file is given by its full path.").to_owned());
                }
            }
            kind => {
                let url = self.address()?;
                let fits = if kind == Kind::Websocket { !url.scheme.is_web() } else { url.scheme.is_web() };
                if !fits {
                    return Err(url_problem(UrlProblem::Scheme, kind));
                }
            }
        }
        if !(SHORTEST_INTERVAL..=LONGEST_INTERVAL).contains(&self.interval_secs) {
            return Err(t("sources.interval", "The time between fetches is 1 to 86,400 seconds.").to_owned());
        }
        if self.headers.len() > MOST_HEADERS {
            return Err(tf(
                "sources.too_many_headers",
                "A source can have at most {n} headers.",
                &[("n", &MOST_HEADERS.to_string())],
            ));
        }
        for header in &self.headers {
            header.check()?;
        }
        if self.map.len() > MOST_RULES {
            return Err(tf(
                "sources.too_many_rules",
                "A source can have at most {n} mappings.",
                &[("n", &MOST_RULES.to_string())],
            ));
        }
        for rule in &self.map {
            check_path(&rule.to)?;
            let event_fits = rule.event.as_ref().is_none_or(|event| !event.is_empty() && event.len() <= 64);
            if rule.from.len() > LONGEST_FIELD || rule.from.chars().any(char::is_control) || !event_fits {
                return Err(tf(
                    "sources.field",
                    "A mapping's field is at most {n} characters, on one line.",
                    &[("n", &LONGEST_FIELD.to_string())],
                ));
            }
        }
        check_path(self.target())?;
        if let Some(message) = &self.subscribe
            && (self.kind != Kind::Websocket || message.len() > LONGEST_SUBSCRIBE)
        {
            return Err(t(
                "sources.subscribe",
                "A message sent after connecting is for WebSocket sources only, and at most 64 KB.",
            )
            .to_owned());
        }
        Ok(())
    }

    /// It as lists and the status show it: every secret hidden.
    pub fn redacted(&self) -> serde_json::Value {
        let mut shown = self.clone();
        if self.kind != Kind::File {
            shown.url = Url::parse(&self.url).map_or_else(|_| HIDDEN.to_owned(), |url| url.redacted());
        }
        for header in &mut shown.headers {
            if header.is_secret() {
                header.value = HIDDEN.to_owned();
            }
        }
        if shown.subscribe.is_some() {
            shown.subscribe = Some(HIDDEN.to_owned());
        }
        serde_json::to_value(&shown).unwrap_or_default()
    }
}

/// Whether `name` can name a source.
pub fn check_name(name: &str) -> Result<(), String> {
    let fits = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
    if name.is_empty() || name.len() > LONGEST_NAME || !name.chars().all(fits) {
        return Err(t("sources.name", "A source's name is 1 to 40 letters, digits, hyphens or underscores.").to_owned());
    }
    Ok(())
}

/// Whether `path` can name a value: parts of letters, digits, hyphens and underscores, with
/// dots between them.
pub fn check_path(path: &str) -> Result<(), String> {
    let part_fits = |part: &str| {
        !part.is_empty() && part.len() <= 64 && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    if path.is_empty()
        || path.len() > LONGEST_PATH
        || path.split('.').count() > MOST_PATH_PARTS
        || !path.split('.').all(part_fits)
    {
        return Err(tf(
            "sources.path",
            "{path} isn't a value's name: use letters, digits, hyphens and underscores, with dots between parts.",
            &[("path", path)],
        ));
    }
    Ok(())
}

fn url_problem(problem: UrlProblem, kind: Kind) -> String {
    match problem {
        UrlProblem::Scheme if kind == Kind::Websocket => {
            t("sources.url.scheme_ws", "A WebSocket source's address starts with ws:// or wss://.")
        }
        UrlProblem::Scheme => t("sources.url.scheme_http", "The address starts with http:// or https://."),
        UrlProblem::UserInfo => {
            t("sources.url.user", "The address can't hold a user name or password: put them in a header instead.")
        }
        UrlProblem::Bad => t("sources.url.bad", "That isn't a web address SoftPresenter can read."),
    }
    .to_owned()
}

/// The settings file, as written.
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    sources: Vec<SourceConfig>,
}

/// Where the settings are kept in `folder`.
pub fn path_in(folder: &Path) -> PathBuf {
    folder.join(FILE_NAME)
}

/// What [`load`] found.
#[derive(Debug, Default, PartialEq)]
pub struct Loaded {
    /// The sources that can be run.
    pub sources: Vec<SourceConfig>,
    /// Some in the file were left out: the file was kept beside itself, and `sources` are to be
    /// saved in its place.
    pub left_out: bool,
    /// The file was there and couldn't be read at all: for the operator to be told.
    pub unread: Option<Unread>,
}

/// The sources saved in `folder`. None saved is none. A file that can't be read is kept beside
/// itself (`sources (could not be read).json`) and the app starts with none, so what was in it
/// is never saved over. Each source is checked as one added is ([`SourceConfig::check`]): one
/// that can't be used (a header with a line break in it, a file given by half its path, a value's
/// name that isn't one), a second of one name, or one past [`MOST_SOURCES`] is left out, and the
/// file is kept beside itself the same way, so it is never saved over either. The log says only
/// how many: a name in the file may be an address typed in the wrong place.
pub fn load(folder: &Path) -> Loaded {
    let path = path_in(folder);
    keep_private(&path);
    // What is wrong is said by its place only: the text beside it may be a key.
    let read = crate::whole_file::read(&path, What::Sources, |text| {
        serde_json::from_str::<Saved>(text)
            .map(|saved| (saved, text.to_owned()))
            .map_err(|e| format!("it couldn't be read as settings (line {}, column {})", e.line(), e.column()))
    });
    let (saved, text) = match read {
        Ok(Some(read)) => read,
        Ok(None) => return Loaded::default(),
        Err(unread) => return Loaded { unread: Some(unread), ..Loaded::default() },
    };
    let listed = saved.sources.len();
    let mut sources: Vec<SourceConfig> = Vec::new();
    for source in saved.sources {
        if sources.len() < MOST_SOURCES
            && source.check().is_ok()
            && !sources.iter().any(|other| other.name.eq_ignore_ascii_case(&source.name))
        {
            sources.push(source);
        }
    }
    let left_out = sources.len() < listed;
    if left_out {
        let why = format!(
            "{FILE_NAME} has {} of its {listed} sources that can't be used, or one too many; they were left out.",
            listed - sources.len()
        );
        if crate::whole_file::set_aside(&path, Some(text.as_bytes()), &why).is_err() {
            // Not kept: the file stays as it is until the next change saves over it.
            return Loaded { sources, left_out: false, unread: None };
        }
    }
    Loaded { sources, left_out, unread: None }
}

/// The settings file's bytes for `sources`.
pub fn to_bytes(sources: &[SourceConfig]) -> Vec<u8> {
    let shared = sources.iter().map(|source| SourceConfig { paused: false, ..source.clone() }).collect();
    let saved = Saved { version: 1, sources: shared };
    let mut bytes = serde_json::to_vec_pretty(&saved).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

/// Writes `bytes` whole as the settings in `folder`: to a new file of its own beside it that
/// only its user may read (made new, so never through a link), flushed to the disk, then renamed
/// into place, and the folder flushed.
pub fn write(folder: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let path = path_in(folder);
    let stamp =
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.subsec_nanos());
    for attempt in 0..16 {
        let part = folder.join(format!(".{FILE_NAME}.{}-{stamp}-{attempt}.part", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut out = match options.open(&part) {
            Ok(out) => out,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        };
        let written = out.write_all(bytes).and_then(|()| out.sync_all());
        drop(out);
        let done = written.and_then(|()| std::fs::rename(&part, &path));
        if done.is_err() {
            let _ = std::fs::remove_file(&part);
        } else {
            crate::whole_file::flush_folder(folder);
        }
        return done;
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "no free name for a new file"))
}

/// [`write`], to the settings file at `path`.
pub fn write_at(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write(path.parent().unwrap_or(Path::new("")), bytes)
}

/// A settings file others may read (copied in, or made by hand) is made this user's alone.
fn keep_private(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(path)
            && meta.permissions().mode() & 0o077 != 0
        {
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fetch(url: &str) -> SourceConfig {
        SourceConfig::new("fundraiser", Kind::Fetch, url)
    }

    #[test]
    fn a_plain_source_is_accepted() {
        let mut source = fetch("https://example.org/total.json");
        source.headers.push(Header::parse("Authorization: Bearer abc", false).expect("a header"));
        source.map.push(Rule { from: "data.total".to_owned(), to: "fundraiser.raised".to_owned(), event: None });
        assert_eq!(source.check(), Ok(()));
        assert_eq!(source.target(), "fundraiser");
        let mut ws = SourceConfig::new("needs", Kind::Websocket, "wss://example.org/live");
        ws.subscribe = Some("{\"subscribe\":\"needs\"}".to_owned());
        assert_eq!(ws.check(), Ok(()));
    }

    #[test]
    fn what_cant_be_used_is_refused() {
        let refused = |source: SourceConfig| assert!(source.check().is_err(), "{source:?}");
        refused(fetch("ws://example.org/"));
        refused(SourceConfig::new("x", Kind::Websocket, "https://example.org/"));
        refused(SourceConfig::new("x", Kind::Sse, "file:///etc/passwd"));
        refused(fetch("https://user:secret@example.org/"));
        refused(SourceConfig::new("has space", Kind::Fetch, "https://example.org/"));
        refused(SourceConfig::new("", Kind::Fetch, "https://example.org/"));
        refused(SourceConfig::new("x", Kind::File, "relative/file.json"));
        let mut source = fetch("https://example.org/");
        source.interval_secs = 0;
        refused(source.clone());
        source.interval_secs = 1;
        assert_eq!(source.check(), Ok(()));
        source.into = Some("bad path!".to_owned());
        refused(source.clone());
        source.into = Some("a..b".to_owned());
        refused(source.clone());
        source.into = None;
        source.subscribe = Some("x".to_owned());
        refused(source);
    }

    #[test]
    fn a_header_never_carries_a_line_break_or_a_header_set_here() {
        assert!(Header::parse("X-Event: fund\r\nHost: evil", false).is_err());
        assert!(Header::parse("X-Event: fund\nX: y", false).is_err());
        assert!(Header::parse("Bad Name: x", false).is_err());
        assert!(Header::parse("no colon", false).is_err());
        assert!(Header::parse("Host: example.org", false).is_err());
        assert!(Header::parse("Sec-WebSocket-Key: x", false).is_err());
        let header = Header::parse("  X-Event :  fund  ", false).expect("a header");
        assert_eq!((header.name.as_str(), header.value.as_str()), ("X-Event", "fund"));
    }

    #[test]
    fn secrets_are_hidden_from_lists_and_debug() {
        let mut source = fetch("https://example.org/feed?token=tok-123456&event=fund");
        source.headers.push(Header::parse("Authorization: Bearer sk-live-SECRET", false).expect("a header"));
        source.headers.push(Header::parse("X-Api-Key: key-SECRET", false).expect("a header"));
        source.headers.push(Header::parse("X-Custom: hidden-SECRET", true).expect("a header"));
        source.headers.push(Header::parse("Accept-Language: es", false).expect("a header"));
        let mut ws = SourceConfig::new("ws", Kind::Websocket, "wss://example.org/");
        ws.subscribe = Some("{\"token\":\"sub-SECRET\"}".to_owned());
        for shown in
            [source.redacted().to_string(), format!("{source:?}"), ws.redacted().to_string(), format!("{ws:?}")]
        {
            assert!(!shown.contains("SECRET") && !shown.contains("tok-123456"), "{shown}");
        }
        let shown = source.redacted().to_string();
        assert!(
            shown.contains("Accept-Language") && shown.contains("\"es\"") && shown.contains("event=fund"),
            "{shown}"
        );
        assert!(shown.contains("token=***"), "{shown}");
    }

    #[test]
    fn the_settings_are_written_whole_and_only_for_this_user() {
        let folder = crate::test_folder::folder().join(format!("sp-sources-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        assert_eq!(load(&folder), Loaded::default(), "nothing saved is none");
        let mut source = fetch("https://example.org/");
        source.headers.push(Header::parse("Authorization: Bearer abc", false).expect("a header"));
        write(&folder, &to_bytes(std::slice::from_ref(&source))).expect("written");
        write(&folder, &to_bytes(std::slice::from_ref(&source))).expect("written again");
        assert_eq!(load(&folder), Loaded { sources: vec![source], left_out: false, unread: None });
        let names: Vec<String> = std::fs::read_dir(&folder)
            .expect("the folder")
            .map(|entry| entry.expect("an entry").file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, [FILE_NAME], "nothing half-written is left");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(path_in(&folder)).expect("the file").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
            // One others could read is made private when it is read.
            std::fs::set_permissions(path_in(&folder), std::fs::Permissions::from_mode(0o644)).expect("opened up");
            let _ = load(&folder);
            let mode = std::fs::metadata(path_in(&folder)).expect("the file").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_file_that_cant_be_read_is_kept_aside_and_told() {
        let good = to_bytes(&[SourceConfig::new("fund", Kind::Fetch, "https://example.org/total.json")]);
        crate::whole_file::tests::check_loader(
            FILE_NAME,
            What::Sources,
            &good,
            |path| load(path.parent().expect("a folder")).unread,
            |path| write(path.parent().expect("a folder"), &to_bytes(&[])).expect("written"),
        );
    }

    #[test]
    fn a_damaged_settings_file_is_kept_aside_not_saved_over() {
        let folder = crate::test_folder::folder().join(format!("sp-sources-damaged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        std::fs::write(path_in(&folder), b"{ not json").expect("written");
        let loaded = load(&folder);
        assert!(loaded.sources.is_empty() && !loaded.left_out);
        assert!(loaded.unread.is_some_and(|unread| unread.kept.is_ok()), "told");
        assert!(!path_in(&folder).exists(), "moved aside");
        assert_eq!(std::fs::read_dir(&folder).expect("the folder").count(), 1, "kept beside it");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A settings file written by hand (or copied in) is checked as a source added is: a header
    /// that would start one of its own, a file given by half its path, a second of one name are
    /// left out, and the file is kept beside itself as it was.
    #[test]
    fn a_source_in_the_file_that_couldnt_be_added_is_left_out_and_kept_aside() {
        let folder = crate::test_folder::folder().join(format!("sp-sources-unchecked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        let text = r#"{"version": 1, "sources": [
            {"name": "good", "kind": "fetch", "url": "https://example.org/total.json"},
            {"name": "smuggled", "kind": "fetch", "url": "https://example.org/",
             "headers": [{"name": "X-Event", "value": "fund\r\nHost: elsewhere.example"}]},
            {"name": "half", "kind": "file", "url": "relative/score.json"},
            {"name": "GOOD", "kind": "fetch", "url": "https://example.org/other.json"}
        ]}"#;
        std::fs::write(path_in(&folder), text).expect("written");
        let loaded = load(&folder);
        assert_eq!(loaded.sources, vec![SourceConfig::new("good", Kind::Fetch, "https://example.org/total.json")]);
        assert!(loaded.left_out);
        let kept = folder.join("sources (could not be read).json");
        assert_eq!(std::fs::read_to_string(&kept).expect("kept beside it"), text, "kept as it was");
        assert!(!path_in(&folder).exists(), "what runs is saved in its place by the engine");
        let _ = std::fs::remove_dir_all(&folder);
    }
}
