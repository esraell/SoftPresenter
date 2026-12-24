//! Live values' sources: data SoftPresenter fetches or subscribes to, outward, so that a server
//! anywhere (a Cloudflare Worker, a scoreboard on the church's network, a published spreadsheet)
//! can feed the screens of a computer or a Pi behind a router, which nothing outside can reach.
//! docs/live-values-sources.md is the guide.
//!
//! - **fetch** (`fetch`): an HTTP GET every few seconds, with ETag and Last-Modified, so an
//!   unchanged document costs a `304`.
//! - **sse** (`sse`): a Server-Sent Events stream, held open and opened again with
//!   `Last-Event-ID` after a drop.
//! - **websocket** (`ws`): a WebSocket held open, with a message sent each time it connects.
//! - **file** (`file`): a file on this computer, read again when it changes.
//!
//! Each source runs on a thread of its own, never the screens' or the window's, and hands what
//! its mapping (`mapping`) picks to a [`ValueSink`]: the engine knows nothing of the values
//! store. A source that fails keeps its last values (it sends nothing), waits 1 s, then 2, 4…
//! up to 60 s between tries, and its [`SourceState`] says why.
//!
//! `config` is what is saved (`sources.json`, mode 600); `engine` runs the sources and is what
//! the commands (`commands`) drive. The app starts them with the values (`live_feed`), whose
//! sink sets each batch in the values store on the app's thread.

mod commands;
mod config;
mod engine;
mod fetch;
mod file;
mod mapping;
pub(crate) mod net;
mod run;
mod sse;
mod ws;

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::{Duration, SystemTime};

pub use commands::{Planned, carry_out, plan, run as command, test_in_background};
use config::{Format, SourceConfig};
pub use engine::Sources;

use crate::i18n::{t, tf};

/// Where a source's values and state go: the values store (`live_feed`). Called on the source's
/// own thread; it must not wait long, and must never call back into [`Sources`].
pub trait ValueSink: Send + Sync {
    /// Values the source's mapping picked, set together.
    fn set_many(&self, source: &str, batch: Vec<(String, serde_json::Value)>);
    /// How the source is doing, each time that changes.
    fn source_state(&self, source: &str, state: SourceState);
    /// The source was heard from at `at`, and what it set at `paths` still holds: the same
    /// answer again, "not modified", a file unchanged, or a stream still open. At most about
    /// once a second.
    fn still_good(&self, _source: &str, _paths: &Paths, _at: SystemTime) {}
    /// A save of the sources' settings is done, or failed.
    fn saved(&self) {}
}

/// Where a source's values go: the paths it set.
pub type Paths = Arc<Vec<String>>;

/// What a source is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Opening its connection, or making its first fetch.
    Connecting,
    /// Answering: its values are current.
    Live,
    /// Waiting to try again after trouble; its values are its last good ones.
    Backoff { retry_in: Duration },
    /// Paused by the operator.
    Paused,
}

/// How a source is doing: what it is doing, when its values last changed and it was last heard
/// from, and the trouble it had last (never with a secret: a closed list of kinds).
#[derive(Clone, Debug, PartialEq)]
pub struct SourceState {
    pub phase: Phase,
    pub last_update: Option<SystemTime>,
    pub last_contact: Option<SystemTime>,
    pub error: Option<Trouble>,
    /// Tries that failed in a row.
    pub failures: u32,
}

impl SourceState {
    pub fn new(phase: Phase) -> SourceState {
        SourceState { phase, last_update: None, last_contact: None, error: None, failures: 0 }
    }

    /// The state as data, for lists and the status.
    pub fn to_json(&self) -> serde_json::Value {
        let ms = |time: Option<SystemTime>| {
            time.and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|since| since.as_millis() as u64)
        };
        let (phase, retry_in_ms) = match self.phase {
            Phase::Connecting => ("connecting", None),
            Phase::Live => ("live", None),
            Phase::Backoff { retry_in } => ("backoff", Some(retry_in.as_millis() as u64)),
            Phase::Paused => ("paused", None),
        };
        serde_json::json!({
            "phase": phase,
            "retry_in_ms": retry_in_ms,
            "last_update_ms": ms(self.last_update),
            "last_contact_ms": ms(self.last_contact),
            "error": self.error.map(|error| error.code()),
            "error_text": self.error.map(|error| error.text()),
            "failures": self.failures,
        })
    }

    /// The state in a few words, for a list.
    pub fn words(&self) -> String {
        let phase = match self.phase {
            Phase::Connecting => t("sources.phase.connecting", "connecting").to_owned(),
            Phase::Live => t("sources.phase.live", "live").to_owned(),
            Phase::Backoff { retry_in } => tf(
                "sources.phase.backoff",
                "trying again in {seconds} s",
                &[("seconds", &retry_in.as_secs().max(1).to_string())],
            ),
            Phase::Paused => t("sources.phase.paused", "paused").to_owned(),
        };
        match self.error {
            Some(error) if self.phase != Phase::Paused => format!("{phase}: {}", error.text()),
            _ => phase,
        }
    }
}

/// What went wrong with a source, as one of a closed list: never a network library's own words,
/// which can hold the address and so a token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    TimedOut,
    HostNotFound,
    Unreached,
    /// Its secure connection couldn't be checked (a certificate nobody vouches for, or none).
    Tls,
    /// An HTTP status other than success or "not modified".
    Status(u16),
    /// A document, event or message bigger than allowed.
    TooLarge,
    /// A redirect too many, or to somewhere not allowed.
    Redirect,
    /// An address outside whose name leads to this computer or its own network.
    Local,
    /// What came couldn't be read in the source's format.
    Unreadable(Format),
    /// The server closed the connection.
    Closed,
    /// Nothing came for too long.
    Idle,
    /// The file couldn't be read.
    NoFile,
    /// It answers well, but this many of the fields its mapping takes weren't in its document.
    /// Their values keep what they had.
    Missing(usize),
    /// Any other network trouble.
    Network,
}

impl Trouble {
    /// A short code for programs.
    pub fn code(self) -> String {
        match self {
            Trouble::TimedOut => "timed_out".to_owned(),
            Trouble::HostNotFound => "host_not_found".to_owned(),
            Trouble::Unreached => "unreached".to_owned(),
            Trouble::Tls => "tls".to_owned(),
            Trouble::Status(status) => format!("status_{status}"),
            Trouble::TooLarge => "too_large".to_owned(),
            Trouble::Redirect => "redirect".to_owned(),
            Trouble::Local => "local_address".to_owned(),
            Trouble::Unreadable(format) => format!("unreadable_{}", format.word()),
            Trouble::Closed => "closed".to_owned(),
            Trouble::Idle => "idle".to_owned(),
            Trouble::NoFile => "no_file".to_owned(),
            Trouble::Missing(_) => "fields_missing".to_owned(),
            Trouble::Network => "network".to_owned(),
        }
    }

    /// One plain sentence, in the window's language.
    pub fn text(self) -> String {
        match self {
            Trouble::TimedOut => t("sources.trouble.timed_out", "It didn't answer within 10 seconds.").to_owned(),
            Trouble::HostNotFound => t("sources.trouble.host_not_found", "Its address couldn't be found.").to_owned(),
            Trouble::Unreached => t("sources.trouble.unreached", "It couldn't be reached.").to_owned(),
            Trouble::Tls => t("sources.trouble.tls", "Its secure connection couldn't be checked.").to_owned(),
            Trouble::Status(status) => tf(
                "sources.trouble.status",
                "It answered with HTTP status {status}.",
                &[("status", &status.to_string())],
            ),
            Trouble::TooLarge => t("sources.trouble.too_large", "What it sent is bigger than allowed.").to_owned(),
            Trouble::Redirect => {
                t("sources.trouble.redirect", "It sent SoftPresenter on somewhere that isn't allowed.").to_owned()
            }
            Trouble::Local => {
                t("sources.trouble.local", "Its address leads to this computer or its network, which isn't allowed.")
                    .to_owned()
            }
            Trouble::Unreadable(format) => tf(
                "sources.trouble.unreadable",
                "What it sent couldn't be read as {format}.",
                &[("format", &format.word().to_uppercase())],
            ),
            Trouble::Closed => t("sources.trouble.closed", "It closed the connection.").to_owned(),
            Trouble::Idle => t("sources.trouble.idle", "Nothing came from it for too long.").to_owned(),
            Trouble::NoFile => t("sources.trouble.no_file", "The file couldn't be read.").to_owned(),
            Trouble::Missing(count) => tf(
                "sources.trouble.missing",
                "Fields not found in what it sent: {count}.",
                &[("count", &count.to_string())],
            ),
            Trouble::Network => t("sources.trouble.network", "The connection failed.").to_owned(),
        }
    }
}
