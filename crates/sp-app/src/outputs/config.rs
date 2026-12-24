//! What each output is: its kind, where it sends, and what of the show it sends. Kept in the data
//! folder as `outputs.json`, which only its user may read (mode 600 on a Mac and on Linux: a
//! webhook's address can hold a key), written whole. A webhook's secret is never in it: it is
//! kept in the system's store of secrets (`crate::secrets`), under the output's id.
//!
//! An output's id says its kind (`osc-1`, `files-2`, `webhook-1`), and an output in the file
//! whose id names another kind is left out, so the words of a command tell what kind of output it
//! is about (`kind_of_id`) without looking anything up: the remote page's policy decides by them.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::whole_file::{Unread, What};

use crate::i18n::{t, tf};
use crate::sources::net::{Scheme, Url, UrlProblem, local_host};

/// The settings file's name, in the data folder.
pub const FILE_NAME: &str = "outputs.json";
/// The most outputs there can be.
pub const MOST_OUTPUTS: usize = 16;
/// How many times a second an OSC output sends the timers while one runs, usually, and at most.
pub const USUAL_RATE: u32 = 10;
pub const MOST_RATE: u32 = 30;
/// The most event patterns an output takes, and the longest one.
const MOST_PATTERNS: usize = 32;
const LONGEST_PATTERN: usize = 64;
/// The longest folder path taken.
const LONGEST_FOLDER: usize = 4096;

/// The keys of the `now` set, as the show-state engine gives them: what `--keys` may name.
/// `timers` and `values` are sent under their own addresses, by id and by name.
pub const NOW_KEYS: &[&str] = &[
    "song",
    "song_id",
    "item",
    "item_uid",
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
    "media_started_at",
    "media_duration_ms",
    "audio",
    "audio_started_at",
    "message",
    "props",
    "stage_message",
    "audience_on",
    "stage_on",
    "timers",
    "values",
];

/// Where an output sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// OSC messages over UDP, to a program on the local network.
    Osc,
    /// Text files in a folder on this computer.
    Files,
    /// A signed JSON POST for each event.
    Webhook,
}

impl Kind {
    pub fn word(self) -> &'static str {
        match self {
            Kind::Osc => "osc",
            Kind::Files => "files",
            Kind::Webhook => "webhook",
        }
    }

    /// The kind a command names: these three words only, in any case, and nothing else, so the
    /// policy that reads the same word can't be walked round by another way of writing it.
    pub fn from_word(word: &str) -> Option<Kind> {
        [Kind::Osc, Kind::Files, Kind::Webhook].into_iter().find(|kind| word.eq_ignore_ascii_case(kind.word()))
    }

    /// Its name in a sentence.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Osc => t("outputs.kind.osc", "OSC"),
            Kind::Files => t("outputs.kind.files", "files"),
            Kind::Webhook => t("outputs.kind.webhook", "webhook"),
        }
    }
}

/// An id as a command gives it: without spaces around it, in lower case.
pub fn normal_id(word: &str) -> String {
    word.trim().to_ascii_lowercase()
}

/// The kind an id names: `osc-2` an OSC output's, and so on. `None` for a word that isn't an
/// output's id at all.
pub fn kind_of_id(word: &str) -> Option<Kind> {
    let id = normal_id(word);
    let (kind, number) = id.rsplit_once('-')?;
    let number_ok =
        (1..=3).contains(&number.len()) && number.bytes().all(|b| b.is_ascii_digit()) && !number.starts_with('0');
    number_ok.then(|| Kind::from_word(kind)).flatten()
}

/// The first id free for a new output of `kind`.
pub fn free_id(kind: Kind, outputs: &[OutputConfig]) -> String {
    (1..)
        .map(|n| format!("{}-{n}", kind.word()))
        .find(|id| !outputs.iter().any(|output| output.id == *id))
        .unwrap_or_default()
}

/// One output, as saved.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutputConfig {
    /// `osc-1`, `files-1`, `webhook-1`: its kind and a number.
    pub id: String,
    pub kind: Kind,
    /// OSC: `HOST:PORT` (an IPv6 address in brackets). Files: the folder's full path. Webhook:
    /// the address.
    pub target: String,
    /// OSC: the keys of `now` it sends; none listed is all of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub keys: Vec<String>,
    /// OSC: how many times a second the timers are sent while one runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rate: Option<u32>,
    /// OSC and webhooks: the events sent, as names (`slide.changed`) or a name's start
    /// (`timer.*`). `None` is every event; an empty list none (OSC only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events: Option<Vec<String>>,
    /// It doesn't run at this computer. Kept for each computer by itself (`gear::here`), so never
    /// written to the settings, and what they say of it isn't read.
    #[serde(skip)]
    pub paused: bool,
    /// Where it sends was chosen from a remote page (signed in with the password), not at the
    /// computer: it never sends to this computer itself, whatever its name resolves to
    /// (`reach::judge_from_page`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub from_page: bool,
}

impl std::fmt::Debug for OutputConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OutputConfig")
            .field("id", &self.id)
            .field("kind", &self.kind)
            .field("target", &self.shown_target())
            .field("paused", &self.paused)
            .field("from_page", &self.from_page)
            .finish_non_exhaustive()
    }
}

impl OutputConfig {
    /// A new output with the usual settings.
    pub fn new(id: String, kind: Kind, target: String) -> OutputConfig {
        OutputConfig { id, kind, target, keys: Vec::new(), rate: None, events: None, paused: false, from_page: false }
    }

    /// Where it sends, as the computer's list shows it: a webhook's address with anything in it
    /// that looks like a key hidden.
    pub fn shown_target(&self) -> String {
        match self.kind {
            Kind::Webhook => Url::parse(&self.target).map_or_else(|_| "***".to_owned(), |url| url.redacted()),
            Kind::Osc | Kind::Files => self.target.clone(),
        }
    }

    /// How many times a second an OSC output sends running timers.
    pub fn rate(&self) -> u32 {
        self.rate.unwrap_or(USUAL_RATE)
    }

    /// Whether an OSC output sends this key of `now`.
    pub fn takes_key(&self, key: &str) -> bool {
        self.keys.is_empty() || self.keys.iter().any(|have| have == key)
    }

    /// Whether it can be used: what [`add`](super::commands) checks, and what loading checks of
    /// each output in the file. The error is a sentence.
    pub fn check(&self) -> Result<(), String> {
        if kind_of_id(&self.id) != Some(self.kind) || normal_id(&self.id) != self.id {
            return Err(t("outputs.bad_id", "An output's id is its kind and a number, such as osc-1.").to_owned());
        }
        match self.kind {
            Kind::Osc => {
                osc_target(&self.target)?;
            }
            Kind::Files => {
                folder(&self.target)?;
            }
            Kind::Webhook => {
                webhook_url(&self.target)?;
            }
        }
        for key in &self.keys {
            if self.kind != Kind::Osc || !NOW_KEYS.contains(&key.as_str()) {
                return Err(keys_problem());
            }
        }
        if let Some(rate) = self.rate
            && (self.kind != Kind::Osc || !(1..=MOST_RATE).contains(&rate))
        {
            return Err(rate_problem());
        }
        if let Some(events) = &self.events {
            let none_allowed = self.kind == Kind::Osc;
            if self.kind == Kind::Files
                || (events.is_empty() && !none_allowed)
                || events.len() > MOST_PATTERNS
                || !events.iter().all(|pattern| check_pattern(pattern))
            {
                return Err(events_problem());
            }
        }
        Ok(())
    }
}

/// `HOST:PORT` for OSC, as the computer's own network writes it: the host and port, with the host
/// in lower case. The host must be written as this computer or its network (an address in the
/// private, link-local or shared ranges, a name with no dot, or a `.local`, `.lan`, `.internal` or
/// `.home.arpa` name); what it resolves to is checked again each time it is looked up, by the
/// sender (`reach`).
pub fn osc_target(text: &str) -> Result<(String, u16), String> {
    let text = text.trim();
    let (host, port) = if let Some(inside) = text.strip_prefix('[') {
        let (host, after) = inside.split_once(']').ok_or_else(osc_problem)?;
        host.parse::<std::net::Ipv6Addr>().map_err(|_| osc_problem())?;
        (host, after.strip_prefix(':').ok_or_else(osc_problem)?)
    } else {
        text.rsplit_once(':').filter(|(host, _)| !host.contains(':')).ok_or_else(osc_problem)?
    };
    let name_ok = !host.is_empty()
        && host.len() <= 253
        && (text.starts_with('[') || host.chars().all(|c| c.is_ascii_alphanumeric() || "-._".contains(c)));
    let port = (!port.is_empty() && port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit()))
        .then(|| port.parse::<u16>().ok())
        .flatten()
        .filter(|port| *port != 0);
    let (true, Some(port)) = (name_ok, port) else { return Err(osc_problem()) };
    let host = host.to_ascii_lowercase();
    if !local_host(&host) {
        return Err(t(
            "outputs.osc_not_local",
            "OSC is sent to the local network only: give an address such as 192.168.1.20:8000, or a name on the network.",
        )
        .to_owned());
    }
    Ok((host, port))
}

/// The target as kept: `host:port`, or `[v6]:port`.
pub fn osc_target_text(host: &str, port: u16) -> String {
    if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") }
}

/// A webhook's address: `https` anywhere, or `http` to a host written as this computer or its
/// own network (what it resolves to is checked again as it is sent: `reach`). No user name or
/// password in it.
pub fn webhook_url(text: &str) -> Result<Url, String> {
    let url = Url::parse(text).map_err(|problem| match problem {
        UrlProblem::UserInfo => {
            t("outputs.url_user", "Leave the user name and password out of the address.").to_owned()
        }
        UrlProblem::Scheme | UrlProblem::Bad => url_problem(),
    })?;
    match url.scheme {
        Scheme::Https => Ok(url),
        Scheme::Http if local_host(&url.host) => Ok(url),
        Scheme::Http => Err(t(
            "outputs.url_http_outside",
            "A webhook outside this network must use https: song words and notices aren't sent across the internet unencrypted.",
        )
        .to_owned()),
        Scheme::Ws | Scheme::Wss => Err(url_problem()),
    }
}

/// A files output's folder: a full path, with no `..` in it (so the folder is the one it reads
/// as). Nothing is looked at on the disk here: the folder is made, if it isn't there, by the
/// output's own thread as it first writes.
pub fn folder(text: &str) -> Result<PathBuf, String> {
    let path = Path::new(text);
    let ok = !text.is_empty()
        && text.len() <= LONGEST_FOLDER
        && !text.contains('\0')
        && path.is_absolute()
        && !path.components().any(|part| matches!(part, Component::ParentDir));
    if ok {
        Ok(path.to_path_buf())
    } else {
        Err(t("outputs.folder_problem", "Give the folder by its full path, from the top of the disk.").to_owned())
    }
}

/// `--keys`: `all`, or keys of `now` apart by commas.
pub fn parse_keys(text: &str) -> Result<Vec<String>, String> {
    if text.trim().eq_ignore_ascii_case("all") {
        return Ok(Vec::new());
    }
    let keys: Vec<String> = text.split(',').map(|key| key.trim().to_ascii_lowercase()).collect();
    if keys.iter().all(|key| NOW_KEYS.contains(&key.as_str())) {
        let mut keys = keys;
        keys.dedup();
        Ok(keys)
    } else {
        Err(keys_problem())
    }
}

/// `--rate`: 1 to 30.
pub fn parse_rate(text: &str) -> Result<u32, String> {
    text.trim().parse::<u32>().ok().filter(|rate| (1..=MOST_RATE).contains(rate)).ok_or_else(rate_problem)
}

/// `--events`: `all`, `none` (OSC only), or patterns apart by commas.
pub fn parse_events(text: &str, kind: Kind) -> Result<Option<Vec<String>>, String> {
    let text = text.trim();
    if text.eq_ignore_ascii_case("all") {
        return Ok(None);
    }
    if text.eq_ignore_ascii_case("none") {
        // A webhook sends only events: one sending none would be paused.
        return if kind == Kind::Osc { Ok(Some(Vec::new())) } else { Err(events_problem()) };
    }
    let patterns: Vec<String> = text.split(',').map(|pattern| pattern.trim().to_ascii_lowercase()).collect();
    if patterns.len() <= MOST_PATTERNS && patterns.iter().all(|pattern| check_pattern(pattern)) {
        Ok(Some(patterns))
    } else {
        Err(events_problem())
    }
}

/// Whether an event named `name` is one `pattern` names: the name itself, or a start of names
/// (`timer.*`), or `*` for all.
pub fn pattern_matches(pattern: &str, name: &str) -> bool {
    match pattern.strip_suffix('*') {
        Some(start) => name.starts_with(start),
        None => pattern == name,
    }
}

/// An event name (`slide.changed`), its start (`timer.*`), or `*`.
fn check_pattern(pattern: &str) -> bool {
    let name = pattern.strip_suffix(".*").unwrap_or(pattern);
    pattern == "*"
        || (pattern.len() <= LONGEST_PATTERN
            && !name.is_empty()
            && name
                .split('.')
                .all(|part| !part.is_empty() && part.bytes().all(|b| b.is_ascii_lowercase() || b == b'_')))
}

fn osc_problem() -> String {
    t("outputs.osc_problem", "Give the OSC program's address and port, such as 192.168.1.20:8000.").to_owned()
}

fn url_problem() -> String {
    t("outputs.url_problem", "Give the webhook's full address, starting with https://.").to_owned()
}

fn keys_problem() -> String {
    tf("outputs.keys_problem", "--keys takes all, or keys apart by commas: {keys}.", &[("keys", &NOW_KEYS.join(","))])
}

fn rate_problem() -> String {
    let most = MOST_RATE.to_string();
    tf("outputs.rate_problem", "--rate is how many times a second, 1 to {most}.", &[("most", &most)])
}

fn events_problem() -> String {
    t(
        "outputs.events_problem",
        "--events takes all, or event names apart by commas, such as slide.changed,timer.* (an OSC output also takes none).",
    )
    .to_owned()
}

/// The settings file, as written.
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    outputs: Vec<OutputConfig>,
}

/// Where the settings are kept in `folder`.
pub fn path_in(folder: &Path) -> PathBuf {
    folder.join(FILE_NAME)
}

/// What [`load`] found.
#[derive(Debug, Default, PartialEq)]
pub struct Loaded {
    pub outputs: Vec<OutputConfig>,
    /// Some in the file were left out: the file was kept beside itself, and `outputs` are to be
    /// saved in its place.
    pub left_out: bool,
    /// The file was there and couldn't be read at all: for the operator to be told.
    pub unread: Option<Unread>,
}

/// The outputs saved in `folder`, read as the sources' file is (`sources::config::load`): none
/// saved is none; a file that can't be read is kept beside itself and the app starts with none;
/// an output that can't be used, a second of one id, or one past [`MOST_OUTPUTS`] is left out and
/// the file kept beside itself, so it is never saved over. The log says only how many.
pub fn load(folder: &Path) -> Loaded {
    let path = path_in(folder);
    keep_private(&path);
    // What is wrong is said by its place only: the text beside it may be a key.
    let read = crate::whole_file::read(&path, What::Outputs, |text| {
        serde_json::from_str::<Saved>(text)
            .map(|saved| (saved, text.to_owned()))
            .map_err(|e| format!("it couldn't be read as settings (line {}, column {})", e.line(), e.column()))
    });
    let (saved, text) = match read {
        Ok(Some(read)) => read,
        Ok(None) => return Loaded::default(),
        Err(unread) => return Loaded { unread: Some(unread), ..Loaded::default() },
    };
    let listed = saved.outputs.len();
    let mut outputs: Vec<OutputConfig> = Vec::new();
    for output in saved.outputs {
        if outputs.len() < MOST_OUTPUTS && output.check().is_ok() && !outputs.iter().any(|other| other.id == output.id)
        {
            outputs.push(output);
        }
    }
    let left_out = outputs.len() < listed;
    if left_out {
        let why = format!(
            "{FILE_NAME} has {} of its {listed} outputs that can't be used, or one too many; they were left out.",
            listed - outputs.len()
        );
        if crate::whole_file::set_aside(&path, Some(text.as_bytes()), &why).is_err() {
            return Loaded { outputs, left_out: false, unread: None };
        }
    }
    Loaded { outputs, left_out, unread: None }
}

/// The settings file's bytes for `outputs`.
pub fn to_bytes(outputs: &[OutputConfig]) -> Vec<u8> {
    let saved = Saved { version: 1, outputs: outputs.to_vec() };
    let mut bytes = serde_json::to_vec_pretty(&saved).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

/// Writes `bytes` whole as the settings in `folder`, as the sources' file is written: to a new
/// file of its own beside it that only its user may read (made new, so never through a link),
/// flushed to the disk, then renamed into place, and the folder flushed.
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

    fn osc(target: &str) -> OutputConfig {
        OutputConfig::new("osc-1".to_owned(), Kind::Osc, target.to_owned())
    }

    #[test]
    fn a_file_that_cant_be_read_is_kept_aside_and_told() {
        let good = to_bytes(&[osc("192.168.1.2:9000")]);
        crate::whole_file::tests::check_loader(
            FILE_NAME,
            What::Outputs,
            &good,
            |path| load(path.parent().expect("a folder")).unread,
            |path| write(path.parent().expect("a folder"), &to_bytes(&[])).expect("written"),
        );
    }

    #[test]
    fn an_id_says_its_kind_and_nothing_else_does() {
        assert_eq!(kind_of_id("osc-1"), Some(Kind::Osc));
        assert_eq!(kind_of_id(" FILES-12 "), Some(Kind::Files));
        assert_eq!(kind_of_id("webhook-999"), Some(Kind::Webhook));
        for not in ["osc", "osc-", "osc-0", "osc-01", "osc-1000", "file-1", "folder-1", "osc-1a", "files-1-2", "", "-1"]
        {
            assert_eq!(kind_of_id(not), None, "{not}");
        }
        assert_eq!(Kind::from_word("FILES"), Some(Kind::Files));
        for not in ["file", "folder", "osc ", "webhooks", "http"] {
            assert_eq!(Kind::from_word(not), None, "{not}");
        }
        let taken = vec![osc("192.168.1.2:9000"), OutputConfig::new("osc-3".into(), Kind::Osc, "10.0.0.2:1".into())];
        assert_eq!(free_id(Kind::Osc, &taken), "osc-2");
        assert_eq!(free_id(Kind::Webhook, &taken), "webhook-1");
    }

    #[test]
    fn osc_goes_to_the_local_network_only() {
        assert_eq!(osc_target("192.168.1.20:8000"), Ok(("192.168.1.20".to_owned(), 8000)));
        assert_eq!(osc_target("Lights.local:53000"), Ok(("lights.local".to_owned(), 53000)));
        assert_eq!(osc_target("desk:9000"), Ok(("desk".to_owned(), 9000)));
        assert_eq!(osc_target("[fe80::1]:9000"), Ok(("fe80::1".to_owned(), 9000)));
        assert_eq!(osc_target_text("fe80::1", 9000), "[fe80::1]:9000");
        for refused in [
            "8.8.8.8:53",
            "example.org:9000",
            "[2001:4860:4860::8888]:9000",
            "192.168.1.20",
            "192.168.1.20:0",
            "192.168.1.20:70000",
            "192.168.1.20:80a",
            ":9000",
            "fe80::1:9000",
            "a b:9000",
        ] {
            assert!(osc_target(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_webhook_is_https_anywhere_or_http_to_this_network() {
        assert!(webhook_url("https://hooks.example.org/softpresenter?token=abc").is_ok());
        assert!(webhook_url("https://192.168.1.5:8443/hook").is_ok());
        assert!(webhook_url("http://192.168.1.5:1880/softpresenter").is_ok());
        assert!(webhook_url("http://nodered.local:1880/x").is_ok());
        assert!(webhook_url("http://localhost:1880/x").is_ok());
        for refused in [
            "http://hooks.example.org/x",
            "http://8.8.8.8/x",
            "https://user:pass@example.org/",
            "ftp://example.org/",
            "wss://example.org/",
            "file:///etc/passwd",
            "example.org/hook",
        ] {
            assert!(webhook_url(refused).is_err(), "{refused}");
        }
    }

    #[test]
    fn a_folder_is_a_full_path_with_no_way_up() {
        let root = if cfg!(windows) { "C:\\Stream" } else { "/srv/stream" };
        assert!(folder(root).is_ok());
        for refused in ["stream", "./stream", "", "/srv/../etc", "/srv/stream/..", "/srv/x\0y"] {
            assert!(folder(refused).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn keys_rates_and_events_are_checked() {
        assert_eq!(parse_keys("all"), Ok(vec![]));
        assert_eq!(
            parse_keys("song, WORDS,timers"),
            Ok(vec!["song".to_owned(), "words".to_owned(), "timers".to_owned()])
        );
        assert!(parse_keys("song,lyrics").is_err());
        assert_eq!(parse_rate("30"), Ok(30));
        assert!(parse_rate("0").is_err() && parse_rate("31").is_err() && parse_rate("x").is_err());
        assert_eq!(parse_events("all", Kind::Webhook), Ok(None));
        assert_eq!(parse_events("none", Kind::Osc), Ok(Some(vec![])));
        assert!(parse_events("none", Kind::Webhook).is_err());
        assert_eq!(
            parse_events("slide.changed,timer.*", Kind::Webhook),
            Ok(Some(vec!["slide.changed".to_owned(), "timer.*".to_owned()]))
        );
        for bad in ["slide changed", "slide..changed", "*.changed", "slide.*.x", "/softpresenter", ""] {
            assert!(parse_events(bad, Kind::Webhook).is_err(), "{bad}");
        }
    }

    #[test]
    fn settings_that_dont_belong_to_the_kind_are_refused() {
        let mut files = OutputConfig::new("files-1".into(), Kind::Files, "/srv/stream".into());
        if cfg!(windows) {
            files.target = "C:\\Stream".into();
        }
        assert_eq!(files.check(), Ok(()));
        let mut bad = files.clone();
        bad.rate = Some(10);
        assert!(bad.check().is_err());
        let mut bad = files.clone();
        bad.keys = vec!["song".into()];
        assert!(bad.check().is_err());
        let mut bad = files.clone();
        bad.id = "osc-1".into();
        assert!(bad.check().is_err(), "an id of another kind");
        let mut bad = files;
        bad.id = "Files-1".into();
        assert!(bad.check().is_err(), "an id not written as kept");
        let mut hook = OutputConfig::new("webhook-1".into(), Kind::Webhook, "https://example.org/".into());
        hook.events = Some(vec![]);
        assert!(hook.check().is_err(), "a webhook sending nothing");
    }

    #[test]
    fn a_webhooks_key_is_hidden_from_debug_and_the_list() {
        let hook = OutputConfig::new(
            "webhook-1".into(),
            Kind::Webhook,
            "https://ha.example.org/api/webhook/x7Kq2mP9vR4tY8wZ1nB5cD3f?token=abc".into(),
        );
        for shown in [format!("{hook:?}"), hook.shown_target()] {
            assert!(!shown.contains("x7Kq2mP9vR4tY8wZ1nB5cD3f") && !shown.contains("token=abc"), "{shown}");
        }
    }

    #[test]
    fn the_settings_are_written_whole_only_for_this_user_and_read_leniently() {
        let folder = crate::test_folder::folder().join(format!("sp-outputs-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a folder");
        assert_eq!(load(&folder), Loaded::default(), "nothing saved is none");
        let mut one = osc("192.168.1.20:8000");
        one.rate = Some(20);
        one.keys = vec!["words".into()];
        write(&folder, &to_bytes(std::slice::from_ref(&one))).expect("written");
        write(&folder, &to_bytes(std::slice::from_ref(&one))).expect("written again");
        assert_eq!(load(&folder), Loaded { outputs: vec![one], left_out: false, unread: None });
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
        }
        // A damaged file is kept aside, not saved over.
        std::fs::write(path_in(&folder), b"{ not json").expect("written");
        let loaded = load(&folder);
        assert!(loaded.outputs.is_empty() && !loaded.left_out);
        assert!(loaded.unread.is_some_and(|unread| unread.kept.is_ok()), "told");
        assert!(!path_in(&folder).exists(), "moved aside");
        // An output that couldn't be added is left out, and the file kept as it was.
        let text = r#"{"version": 1, "outputs": [
            {"id": "osc-1", "kind": "osc", "target": "192.168.1.20:8000"},
            {"id": "osc-2", "kind": "osc", "target": "8.8.8.8:53"},
            {"id": "files-1", "kind": "osc", "target": "10.0.0.1:9"},
            {"id": "webhook-1", "kind": "webhook", "target": "http://hooks.example.org/"},
            {"id": "osc-1", "kind": "osc", "target": "10.0.0.2:9"}
        ]}"#;
        std::fs::write(path_in(&folder), text).expect("written");
        let loaded = load(&folder);
        assert_eq!(loaded.outputs, vec![osc("192.168.1.20:8000")]);
        assert!(loaded.left_out);
        let kept = folder.join("outputs (could not be read 2).json");
        assert_eq!(std::fs::read_to_string(&kept).expect("kept beside it"), text);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
