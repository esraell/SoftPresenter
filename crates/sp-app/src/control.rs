//! Controlling a running SoftPresenter from outside its window: `softpresenter ctl …`.
//!
//! While it runs, the app listens on a socket file that only the user it runs as can reach (it
//! sits in a folder only that user may use: `private_folder` says how that is kept on each
//! system). The command line sends one request, a line of
//! JSON with the words typed, and gets one reply. Each command is carried out on the app's
//! main thread by the same code the window's buttons use, so the two can never disagree.
//!
//! Who can use it: programs running as the same user, who could change the app's files anyway.
//! Nothing listens on the network, so no web page or other computer can reach it.

use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read, Write};
#[cfg(unix)]
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use sp_engine::{Command, Layer, SlideRef};
// Windows has the same kind of socket (a file, reached only from this computer); the standard
// library doesn't offer it there yet.
#[cfg(windows)]
use uds_windows::{UnixListener, UnixStream};

use crate::commands::codes::{Code, Warning};
use crate::commands::ids::find as find_by_id;
use crate::commands::structured::{self, Giver};
use crate::host::Host;
use crate::private_folder;

// The video inputs (`inputs`) and the media bin's input tiles (`media input …`).
mod inputs;
pub(crate) use inputs::USAGE as INPUT_USAGE;
// The keys that run the show (Settings › Keys), from the command line.
pub(crate) mod show_keys;
// Each kept thing's revision, what a change made or changed, and `if_rev`.
pub(crate) mod dry;
pub(crate) mod revs;
pub(crate) mod until;

// The reply of `media add`, held until its pictures have been read.
pub(crate) mod adding;

/// Changes when requests or replies change shape, so an older command line is told so. 2: a
/// request may carry `mcp` (it comes from an AI assistant); an app from before refuses it, rather
/// than carrying it out unchecked, as it would if it only ignored the field. 3: a request may
/// carry an `id`, given back in its reply, and a `key`, so that the same change sent again is
/// done once. 4: a request may carry `dry_run`, to be only told what would happen; an app from
/// before ignored the field and carried the command out, so it must refuse the request instead.
/// This app takes versions 1 (without the mark, as from an older `sp` at the computer) to 4.
pub const PROTOCOL: u32 = 4;

/// The version a dry run is sent as, and the first that takes one (see [`PROTOCOL`]).
pub(crate) const DRY_RUN: u32 = 4;

/// The version `sp` sends: 2, which every app since the mark takes, as it carries no id or key.
const SENT: u32 = 2;

/// Said by a command whose actions were dropped with a chain of slides' (`App::run_actions`).
const CHAIN_STOPPED: &str = "Slides were setting each other going, and were stopped just then; try again.";

/// Why a slide named by its number isn't there: "River Song has 6 slides; there is no slide 9.",
/// in the window's language for a remote page (`sp`'s replies are given back in English).
pub(crate) fn no_such_slide(title: &str, count: usize, number: &str) -> String {
    crate::i18n::tn(
        "remote.refused.no_slide",
        count as u64,
        "{title} has {n} slide; there is no slide {number}.",
        "{title} has {n} slides; there is no slide {number}.",
        &[("title", title), ("number", number)],
    )
}

/// The status's first line: what is on screen (`App::live_words`), and while the slide's words
/// are hidden (Hide the Words), that they are: "On screen: River Song, slide 2 of 3 (Verse 2)
/// (words hidden)."
pub(crate) fn on_screen_line(live_words: String, words_hidden: bool) -> String {
    if !words_hidden {
        return live_words;
    }
    let said = live_words.strip_suffix('.').unwrap_or(&live_words);
    format!("{said} {}.", crate::i18n::t("notices.status.words_hidden", "(words hidden)"))
}

/// What is on screen (`App::live_words`) with the click its slide is at, for one that has any:
/// "On screen: Talk, slide 3 of 8 (Points), step 2 of 7."
fn at_click(live_words: String, (click, clicks): (usize, usize)) -> String {
    if clicks == 0 {
        return live_words;
    }
    let said = live_words.strip_suffix('.').unwrap_or(&live_words);
    format!("{said}, step {click} of {clicks}.")
}

/// The most a request may be; a longer one is refused.
const MAX_REQUEST: u64 = 64 * 1024;

/// The most connections read and answered at once, each on a thread of its own; one more is
/// refused at once with [`NO_ANSWER`], as a busy app's reply is. (A wait for a change, a track
/// or a camera moves to a thread of its own and stops counting here: those have their own
/// limits.)
const MOST_CONNECTIONS: usize = 16;

/// How long a caller has to send its whole request.
const REQUEST_WITHIN: Duration = Duration::from_secs(5);

/// How long a refused connection is kept for its caller's request to come in (see [`Refusals`]):
/// `sp` sends its own as soon as it has connected.
const REFUSED_WITHIN: Duration = Duration::from_secs(2);

/// The most refused connections kept at once; and as many again may be on their way to the
/// thread that keeps them. Few, as each is an open file of the app's, and macOS gives a program
/// 256 unless it asks for more.
const MOST_REFUSED: usize = 16;

/// How often the refused connections in hand are read.
const REFUSED_LOOK_EVERY: Duration = Duration::from_millis(5);

/// The reply when the app doesn't answer in time, or too many connections are open at once.
const NO_ANSWER: &str = "SoftPresenter did not answer in time.";

/// What the command line says when nothing listens at the socket.
const NOT_LISTENING: &str = "SoftPresenter isn't running (or isn't listening for commands). Open it, then try again.";

/// How `bible`'s `--expect` is used, for one without its mark or without `--show`.
const EXPECT_USAGE: &str = "bible REFERENCE --show --expect MARK   (the mark bible text --json gives)";

/// How long a program is asked to wait before it asks again, when too much is waiting already.
const BUSY_WAIT: Duration = Duration::from_secs(1);

/// One request: the words typed after `ctl`, or (version 3) the same command in the structured
/// form, `cmd` and `params`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Request {
    pub v: u32,
    #[serde(default)]
    pub args: Vec<String>,
    /// Set by `sp mcp` on each request it sends for an AI assistant: the app then checks the
    /// request against Settings › AI assistants and `mcp::policy`, not as the
    /// computer's own user's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mcp: Option<McpCall>,
    /// (Version 3.) The request's own id, given back in its reply: a number, or a word of at
    /// most 64 characters.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<serde_json::Value>,
    /// (Version 3.) A change sent again with the same key within ten minutes isn't made again:
    /// it is answered with the first one's reply and the warning `repeated` ([`REPEATS`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// (Version 3.) What the change depends on: each thing as `KIND:ID` with the revision it was
    /// read at (`{"song:ID": "REV"}`). If any has changed since, nothing is done, and the reply is
    /// `changed` (`revs`). `sp` sends it for `--if-rev KIND:ID=REV`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub if_rev: Option<serde_json::Value>,
    /// (Version 3.) The command in the structured form, in place of `args`: its id, as
    /// `sp help --json` gives it (`playlist.go`), with its params by key in `params`. It is
    /// turned into the row's words (`commands::structured`), which go on as typed words do.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cmd: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params: Option<serde_json::Value>,
    /// (Version 3.) Only say what would happen, carrying nothing out: the command is read and
    /// put to the same decision, and what it names is looked for (`control::dry`). Never kept by
    /// a key.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
}

impl Request {
    /// Whether it is only a dry run: marked so itself, or by `sp mcp` (`McpCall::dry_run`).
    pub fn is_dry_run(&self) -> bool {
        self.dry_run || self.mcp.as_ref().is_some_and(|call| call.dry_run)
    }
}

/// The replies kept by their requests' `key`, so a program that sends a change again, not knowing
/// whether the first went through (no answer in time, a lost connection), doesn't make it twice:
/// the most recent [`MOST_KEPT`], each for [`KEPT_FOR`]. A change done is kept when its reply is
/// handed over, so one that answered too late is kept as well; a refusal isn't kept, and the
/// same key may try again.
static REPEATS: std::sync::Mutex<Vec<Kept>> = std::sync::Mutex::new(Vec::new());
const MOST_KEPT: usize = 256;
const KEPT_FOR: Duration = Duration::from_secs(10 * 60);

/// A key's request and, once done, its reply. The key is kept with whose it is (an assistant's
/// through `sp mcp`, or the computer's), so one can't be answered with the other's reply.
struct Kept {
    whose: (bool, String),
    /// The request's words, as a hash: the same key with other words is refused.
    words: u64,
    at: Instant,
    reply: Option<Reply>,
}

/// A keyed request being carried out: when its reply is handed over it is kept ([`REPEATS`]); if
/// it never is, the key is let go, for the same key to try again.
pub struct KeyGuard(Option<(bool, String)>);

impl KeyGuard {
    fn done(mut self, reply: &Reply) {
        let Some(whose) = self.0.take() else { return };
        let mut kept = REPEATS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(at) = kept.iter().position(|one| one.whose == whose) {
            if reply.ok {
                kept[at].reply = Some(reply.clone());
                kept[at].at = Instant::now();
            } else {
                kept.remove(at);
            }
        }
    }
}

impl Drop for KeyGuard {
    fn drop(&mut self) {
        if let Some(whose) = self.0.take() {
            REPEATS.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|one| one.whose != whose);
        }
    }
}

/// What a request carries for its reply (version 3): its id to give back, and for a change with a
/// key, its place among the replies kept; or the answer it gets at once: an id or key of the
/// wrong shape, the kept reply of a change already done with that key, or `busy` while the first
/// is still being carried out. A command in the structured form is turned into its words here,
/// first (or refused, [`structured_words`]); a dry run is never kept by a key.
fn begin(request: &mut Request) -> Result<(Option<serde_json::Value>, Option<KeyGuard>), Reply> {
    // An older request can't carry them: refused, never carried out as if it didn't.
    if request.v < 3 && (request.cmd.is_some() || request.params.is_some()) {
        return Err(Reply::refused(
            Code::BadRequest,
            crate::i18n::t("control.structured.older", "cmd and params come with version 3 of the protocol."),
        ));
    }
    if request.v < DRY_RUN && request.is_dry_run() {
        return Err(Reply::refused(
            Code::BadRequest,
            crate::i18n::t(
                "control.dry_run.older",
                "dry_run comes with version 4 of the protocol: an app from before carries the command out.",
            ),
        ));
    }
    if request.v < 3 {
        return Ok((None, None));
    }
    let id = match &request.id {
        None => None,
        Some(id) if id.is_u64() || id.is_i64() || id.as_str().is_some_and(|id| !id.is_empty() && id.len() <= 64) => {
            Some(id.clone())
        }
        Some(_) => {
            return Err(Reply::refused(
                Code::BadRequest,
                "A request's id is a number, or a word of at most 64 characters.",
            ));
        }
    };
    let refused = |reply: Reply| Err(with_id(reply, &id));
    if let Err(reply) = structured_words(request) {
        return refused(reply);
    }
    if request.is_dry_run() {
        return Ok((id, None));
    }
    let Some(key) = &request.key else { return Ok((id, None)) };
    if key.is_empty() || key.len() > 128 {
        return refused(Reply::refused(Code::BadRequest, "A request's key is a word of at most 128 characters."));
    }
    // A read is answered afresh each time: there is nothing to keep.
    if only_reads(&request.args) {
        return Ok((id, None));
    }
    let whose = (request.mcp.is_some(), key.clone());
    let words = hash_of(&request.args.join("\u{1f}"));
    let now = Instant::now();
    let mut kept = REPEATS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    kept.retain(|one| now.duration_since(one.at) < KEPT_FOR);
    match kept.iter().find(|one| one.whose == whose) {
        Some(one) if one.words != words => {
            refused(Reply::refused(Code::BadRequest, "This key was sent before with other words; use a new key."))
        }
        Some(Kept { reply: Some(reply), .. }) => {
            let mut again = reply.clone();
            again.warn(Warning::Repeated, "This key was sent before: this is its reply, and nothing was done again.");
            refused(again)
        }
        Some(_) => refused(
            Reply::refused(Code::Busy, "The request with this key is still being carried out; ask again in a moment.")
                .retry_after(BUSY_WAIT),
        ),
        None => {
            if kept.len() >= MOST_KEPT
                && let Some(oldest) = (0..kept.len()).min_by_key(|at| kept[*at].at)
            {
                kept.remove(oldest);
            }
            kept.push(Kept { whose: whose.clone(), words, at: now, reply: None });
            Ok((id, Some(KeyGuard(Some(whose)))))
        }
    }
}

/// Whether a request's line gives `args` (a request read already, so it is JSON).
fn gives_args(line: &str) -> bool {
    #[derive(Deserialize)]
    struct Given {
        args: Option<serde::de::IgnoredAny>,
    }
    serde_json::from_str::<Given>(line).is_ok_and(|given| given.args.is_some())
}

/// A request's command in the structured form (`cmd`, `params`) as its words, in `args`, made as
/// the row's handler reads them (`commands::structured`); an assistant's through `sp mcp` as an
/// assistant gives it, so a file or a secret is refused before it is put in any words. Refused:
/// both forms at once, or `params` without `cmd` (`bad_request`), and whatever the structured
/// form refuses, naming the param.
fn structured_words(request: &mut Request) -> Result<(), Reply> {
    let Some(cmd) = &request.cmd else {
        if request.params.is_some() {
            return Err(Reply::refused(
                Code::BadRequest,
                crate::i18n::t("control.structured.params_alone", "params go with cmd, a command's id."),
            ));
        }
        return Ok(());
    };
    if !request.args.is_empty() {
        return Err(Reply::refused(
            Code::BadRequest,
            crate::i18n::t("control.structured.both", "A command is given as args or as cmd, not both."),
        ));
    }
    let giver = if request.mcp.is_some() { Giver::Assistant } else { Giver::Computer };
    match structured::words_of(cmd, request.params.as_ref(), giver) {
        Ok((_, words)) => {
            request.args = words;
            Ok(())
        }
        Err(refused) => Err(refused.reply()),
    }
}

/// The reply with its request's id, when it gave one.
fn with_id(reply: Reply, id: &Option<serde_json::Value>) -> Reply {
    match id {
        Some(id) => Reply { id: Some(Box::new(id.clone())), ..reply },
        None => reply,
    }
}

/// What `sp mcp` says about a request it sends: which of its tools sent it, whether the person
/// said yes to its question, and whether the app is only to say if it would allow it.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpCall {
    /// The tool (or `resource …`, `tasks/get`), for the log.
    pub tool: String,
    /// True when the person said yes to the question the server asked first; a change to the
    /// screens, or a removal, is refused without it.
    #[serde(default)]
    pub asked: bool,
    /// True to be told whether it would be allowed, without carrying it out.
    #[serde(default)]
    pub check: bool,
    /// True for `run_command`'s dry run: the decision at the level chosen, with the yes and
    /// without, and what the command names looked for (`control::dry`); nothing carried out or
    /// asked. Sent with `check` too, so an app that doesn't know it only checks.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dry_run: bool,
    /// The screen and changes as they were when the setup question was made.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub screen_setup: Option<String>,
    /// Which `sp mcp` sent it: a random id that process makes when it starts. Any program running
    /// as the user could send another, so the app no longer reads it: who sent a request is the
    /// session its token names ([`McpCall::session`]). Still sent, for an app from before that.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    /// The assistant app's own name for itself, as its client said it (`clientInfo`). Read as
    /// `session_id` is: the name that counts is the one its hello gave, kept with its session.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client: Option<String>,
    /// The token the app gave this `sp mcp` at its hello (`agent hello NAME`), sent with every
    /// request after: the session it names is who sent the request (`mcp::grant::Grants`). Needed
    /// while Full control is the choice; one that names no session is refused at any level, and
    /// `sp mcp` says hello again. Never logged, never shown to the assistant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    /// A refusal `sp mcp` made itself (the person's No, a client that can't ask, `run_command`'s
    /// own), for the assistants' log only: sent with the words [`McpRefusal::ARGS`], which no
    /// handler takes, so an app that doesn't know this field refuses the request and carries out
    /// nothing; the app that does only adds one refusal line (`mcp::audit::refusal_record`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refusal: Option<McpRefusal>,
    /// The token a `needs_confirmation` reply gave (`data.confirm.token`), sent again with the
    /// same command once the person has answered the question in SoftPresenter's window
    /// (`mcp::confirm`). Good once, for that session and those words. Never logged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<String>,
    /// The revision of the playlist whose item the command names, as `read_playlist` gave it
    /// (`items_rev`): the command is refused as `changed` when the playlist is at another.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub items_rev: Option<String>,
}

/// Shown without its session's token or a confirmation's, wherever it is printed.
impl std::fmt::Debug for McpCall {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("McpCall")
            .field("tool", &self.tool)
            .field("asked", &self.asked)
            .field("check", &self.check)
            .field("screen_setup", &self.screen_setup)
            .field("session_id", &self.session_id)
            .field("client", &self.client)
            .field("session", &self.session.as_ref().map(|_| "…"))
            .field("refusal", &self.refusal)
            .field("confirm", &self.confirm.as_ref().map(|_| "…"))
            .field("items_rev", &self.items_rev)
            .finish()
    }
}

/// A refusal made in `sp mcp`, told to the app for its log of what assistants do.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpRefusal {
    /// `refused_assistant`, `nothing_done` (the person said no) or `bad_request`.
    pub code: String,
    /// The command's words, as the log keeps any (`grant::AuditRecord::params_of`).
    #[serde(default)]
    pub words: Vec<String>,
    /// Why, on one line.
    #[serde(default)]
    pub text: String,
}

impl McpRefusal {
    /// The words such a request is sent with: never a command.
    pub const ARGS: [&str; 2] = ["mcp", "refusal"];
}

/// One reply: whether it worked, what to tell the person, and the same as data for programs.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Reply {
    pub ok: bool,
    /// What kind of refusal or failure it is, in a word a program can match whatever language
    /// the app speaks (`commands::codes`); none on success. Read as words, so a code from a newer
    /// app still reads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<Box<str>>,
    /// The request's own id, given back (socket protocol 3): a number or a short word. (Boxed,
    /// as the code is, to keep a reply small: it is handed between threads by value.)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Box<serde_json::Value>>,
    pub text: String,
    /// The same as data. A change names what it made or changed in `data.changed` (`{kind, id,
    /// …}`), and the state after it in `data.state`.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub data: serde_json::Value,
    /// What went through but needs attention, each `{code, text}` (`commands::codes::Warning`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<Warned>,
    /// For a refusal a program may simply send again later: how long to wait first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retry_after_ms: Option<u32>,
}

/// What came of the song packs in a command that names several files, for its reply.
#[derive(Clone, Default)]
pub(crate) struct PacksAsked {
    /// What was said of the packs brought in (or refused) at once, and whether any came in.
    done: Vec<String>,
    ok: bool,
    /// What was said of those still being brought in, and their jobs, which `sp` waits for by
    /// itself.
    going: Vec<String>,
    jobs: Vec<u64>,
    /// The command named nothing but packs.
    alone: bool,
}

/// What `song import` was asked, before what its files are is known.
struct SongImport {
    options: crate::one_step_cli::ImportOptions,
    to: crate::SongsTo,
    /// Where the songs go, in words for the reply.
    into_words: String,
    asked: crate::coming_in::Asked,
}

/// The songs of a `song import` still to be read, and what the reply is made from.
struct SongsToRead {
    paths: Vec<std::path::PathBuf>,
    to: crate::SongsTo,
    done: crate::Imported,
    place: Option<crate::one_step_cli::ImportPlace>,
    into_words: String,
    asked: crate::coming_in::Asked,
}

/// How a `song import` goes on once what its files are is known.
enum Started {
    Done(Reply),
    Reading(Box<SongsToRead>),
}

impl PacksAsked {
    fn is_empty(&self) -> bool {
        self.done.is_empty() && self.going.is_empty()
    }

    fn add_to(self, reply: &mut Reply) {
        if self.is_empty() {
            return;
        }
        // Slides still being made (`with_deck_jobs`) are no more in yet than packs being brought in.
        let slides = reply.data.get("so_far").cloned();
        let theirs = slides.as_ref().map_or(reply.ok, |told| told["ok"] == true);
        let ok = self.ok || (theirs && !self.alone);
        let beside = |text: &str| {
            let said = self.done.iter().map(String::as_str).chain([text]).filter(|text| !text.is_empty());
            said.collect::<Vec<_>>().join("\n")
        };
        let shown = beside(&reply.text);
        let at_once = slides.as_ref().and_then(|told| told["text"].as_str());
        let so_far = at_once.map_or_else(|| shown.clone(), beside);
        reply.ok = ok || !self.jobs.is_empty() || slides.is_some();
        reply.code = if reply.ok { None } else { reply.code.take().or_else(|| Some(Code::Failed.word().into())) };
        reply.text = [shown.as_str()]
            .into_iter()
            .chain(self.going.iter().map(String::as_str))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if self.jobs.is_empty() {
            if slides.is_some() {
                reply.data["so_far"] = serde_json::json!({ "ok": ok, "text": so_far });
            }
            return;
        }
        let numbers = self.jobs.iter().map(u64::to_string).collect::<Vec<_>>().join(", ");
        reply.text.push_str(&format!("\n(jobs {numbers}; sp job N says how each went)"));
        if let serde_json::Value::Object(map) = &mut reply.data {
            let slides = map.get("jobs").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
            let jobs: Vec<serde_json::Value> =
                slides.into_iter().chain(self.jobs.iter().map(|&job| job.into())).collect();
            map.insert("jobs".to_owned(), serde_json::json!(jobs));
            map.insert("so_far".to_owned(), serde_json::json!({ "ok": ok, "text": so_far }));
            map.insert("wait".to_owned(), serde_json::json!(true));
        }
    }
}

/// One of a reply's warnings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Warned {
    pub code: String,
    pub text: String,
}

impl Reply {
    pub(crate) fn done(text: impl Into<String>) -> Reply {
        Reply { ok: true, text: text.into(), ..Reply::default() }
    }

    pub(crate) fn with(text: impl Into<String>, data: serde_json::Value) -> Reply {
        Reply { ok: true, text: text.into(), data, ..Reply::default() }
    }

    /// A failure with nothing more said of its kind: the code `failed`.
    pub(crate) fn failed(text: impl Into<String>) -> Reply {
        Reply::refused(Code::Failed, text)
    }

    /// A refusal or failure of this kind.
    pub(crate) fn refused(code: Code, text: impl Into<String>) -> Reply {
        Reply { ok: false, code: Some(code.word().into()), text: text.into(), ..Reply::default() }
    }

    /// Its code, when this build knows it.
    pub(crate) fn code(&self) -> Option<Code> {
        self.code.as_deref().and_then(Code::of_word)
    }

    /// Asks a program to wait this long before it sends the same again.
    pub(crate) fn retry_after(mut self, wait: Duration) -> Reply {
        self.retry_after_ms = Some(wait.as_millis().try_into().unwrap_or(u32::MAX).max(1));
        self
    }

    pub(crate) fn warn(&mut self, warning: Warning, text: impl Into<String>) {
        self.warnings.push(Warned { code: warning.word().to_owned(), text: text.into() });
    }

    /// Says that what the command changed holds in the app but isn't on the disk, and why: a script
    /// must be able to tell, and must not make the change again (`data.applied`).
    pub(crate) fn not_saved(&mut self, why: impl Into<String>) {
        let why = why.into();
        self.text.push('\n');
        self.text.push_str(&why);
        self.warn(Warning::NotSaved, why);
        self.put("applied", serde_json::json!(true));
    }

    /// Puts `value` under `key` in `data`, when `data` is nothing yet or an object (a list's
    /// data is left as it is: a list has nothing to add).
    pub(crate) fn put(&mut self, key: &str, value: serde_json::Value) {
        match &mut self.data {
            serde_json::Value::Object(map) => {
                map.insert(key.to_owned(), value);
            }
            data @ serde_json::Value::Null => {
                *data = serde_json::Value::Object(serde_json::Map::from_iter([(key.to_owned(), value)]));
            }
            _ => {}
        }
    }

    /// Names something the command made or changed in `data.changed`: `{kind, id, …}`.
    pub(crate) fn changed(&mut self, thing: serde_json::Value) {
        let mut list = match self.data.get_mut("changed") {
            Some(serde_json::Value::Array(list)) => std::mem::take(list),
            _ => Vec::new(),
        };
        list.push(thing);
        self.put("changed", serde_json::Value::Array(list));
    }

    /// The whole envelope as `sp --json` prints it: every field, `code` null on success and
    /// `warnings` empty when there are none, so a program can rely on finding each.
    pub(crate) fn envelope(&self) -> serde_json::Value {
        let mut envelope = serde_json::json!({
            "ok": self.ok,
            "code": self.code,
            "text": self.text,
            "data": self.data,
            "warnings": self.warnings,
        });
        if let Some(id) = &self.id {
            envelope["id"] = (**id).clone();
        }
        if let Some(wait) = self.retry_after_ms {
            envelope["retry_after_ms"] = serde_json::json!(wait);
        }
        envelope
    }
}

/// The state as a reply gives it (`data.state`): `version`, the number of the last event said
/// (the `seq` the event stream and snapshots carry), which every change moves on, so anything
/// read at that number or later has the change in it; and `token`, what `status --wait --since`
/// takes.
fn state_of(token: &str) -> serde_json::Value {
    serde_json::json!({"version": crate::showstate::for_run().seq(), "token": token})
}

/// The revision of a song: a hash of the form it is saved in, as a playlist's (`Service::rev`).
pub(crate) fn song_rev(song: &sp_model::Presentation) -> String {
    format!("{:016x}", hash_of(&sp_model::to_library_json(song)))
}

thread_local! {
    /// What the last name that couldn't be resolved was refused for, as data: the code
    /// (`not_found`, `ambiguous`) and what a program needs (`param`, `candidates`), with the
    /// words it was refused in. Noted where a name is resolved (`find`), taken when the command's
    /// refusal is answered (`refusal_of`), and only when its words are in the refusal's, so a
    /// note from a name a handler went on past never marks another refusal.
    static NOTED: std::cell::RefCell<Option<Noted>> = const { std::cell::RefCell::new(None) };
}

struct Noted {
    text: String,
    code: Code,
    data: serde_json::Value,
}

/// Notes why a name was refused (see [`NOTED`]).
pub(crate) fn note_refusal(text: &str, code: Code, data: serde_json::Value) {
    NOTED.with(|noted| *noted.borrow_mut() = Some(Noted { text: text.to_owned(), code, data }));
}

/// Gives each candidate of the noted ambiguity its id, by its number in the list it was found
/// in, where the caller knows ids (a song's, an item's `uid`).
pub(crate) fn note_candidate_ids(id_of: impl Fn(usize) -> Option<String>) {
    NOTED.with(|noted| {
        let mut noted = noted.borrow_mut();
        let Some(candidates) = noted.as_mut().and_then(|noted| noted.data.get_mut("candidates")) else { return };
        for candidate in candidates.as_array_mut().into_iter().flatten() {
            let id = candidate["number"].as_u64().and_then(|number| id_of(number as usize));
            if let Some(id) = id {
                candidate["id"] = serde_json::json!(id);
            }
        }
    });
}

/// `text` in place of `why`, the refusal just noted, when it was that there is no such thing
/// (`not_found`); its code and facts stay. Any other `why` is given back as it is.
fn not_found_said(why: String, text: String) -> String {
    NOTED.with(|noted| match noted.borrow_mut().as_mut() {
        Some(noted) if noted.code == Code::NotFound && noted.text == why => {
            noted.text.clone_from(&text);
            text
        }
        _ => why,
    })
}

pub(crate) fn forget_noted() {
    NOTED.with(|noted| noted.borrow_mut().take());
}

/// The refusal of a first word that is no command: `unknown_command`.
fn unknown_command(word: &str) -> String {
    let text = format!("SoftPresenter doesn't know the command \u{201c}{word}\u{201d}. See: sp help");
    note_refusal(&text, Code::UnknownCommand, serde_json::Value::Null);
    text
}

/// A command's refusal (`Err` from its handler) as a reply with its code: what the name it
/// couldn't resolve was noted for; else `usage` when the words are the command's usage line (it
/// starts with the command, typed in lower case); else `failed`.
pub(crate) fn refusal_of(text: String, command: &str) -> Reply {
    let noted = NOTED.with(|noted| noted.borrow_mut().take());
    if let Some(noted) = noted.filter(|noted| !noted.text.is_empty() && text.contains(&noted.text)) {
        let mut reply = Reply::refused(noted.code, text);
        reply.data = noted.data;
        return reply;
    }
    let usage = !command.is_empty()
        && (text == command || text.starts_with(&format!("{command} ")) || text.starts_with(&format!("{command}|")));
    Reply::refused(if usage { Code::Usage } else { Code::Failed }, text)
}

fn nothing_to_undo(redo: bool) -> &'static str {
    use crate::i18n::t;
    if redo {
        t("control.undo.nothing_to_redo", "There is nothing to redo.")
    } else {
        t("control.undo.nothing_to_undo", "There is nothing to undo.")
    }
}

/// A request that has come in, with where its reply goes.
pub struct Incoming {
    pub request: Request,
    pub reply: ReplyTo,
}

/// Where a request's reply goes: the main thread hands it over here, and the thread that read
/// the request writes it back. A reply handed over counts as unwritten until it has been written
/// and its connection closed, or dropped unwritten, and the app doesn't end before then
/// ([`finish_replies`]): `menu Quit`'s reply is handed over as the app begins to leave, and the
/// program could end before it was written, so that `sp` read nothing ("EOF while parsing").
/// A request still waiting for its reply (`status --wait`, held) counts for nothing.
pub struct ReplyTo {
    to: Sender<Handed>,
    /// Whether this connection has room to wait for a track to open.
    waits_for_audio: bool,
    /// When the app's main thread took the request up, for the timing a tester may ask for
    /// (`cli_timing`).
    taken_up: Option<std::time::Instant>,
    /// When it carried the request out, for a reply it held to send later (a track asked to
    /// play: `answer_audio`), for the same timing.
    held: Option<std::time::Instant>,
    /// A change sent with a key: its reply is kept when it is handed over ([`REPEATS`]).
    keyed: std::sync::Mutex<Option<KeyGuard>>,
    /// An assistant's: the computer's paths in it are cut to file names, as in a page's
    /// (`remote::reply_for_page`).
    assistant: bool,
}

impl ReplyTo {
    /// Notes that an assistant reads the reply, so the computer's folders stay out of it.
    pub fn for_an_assistant(&mut self) {
        self.assistant = true;
    }

    pub fn waits_for_audio(&self) -> bool {
        self.waits_for_audio
    }

    /// Notes that the app's main thread has taken the request up (for `cli_timing`).
    pub fn taken_up(&mut self) {
        self.taken_up = Some(std::time::Instant::now());
    }

    /// Notes that the main thread carried the request out at `at` and held its reply, which it
    /// sends now (for `cli_timing`).
    pub fn held_from(&mut self, at: std::time::Instant) {
        self.held = Some(at);
    }

    /// Hands the reply over to be written. Gives it back when nobody waits for it any more (the
    /// connection gave up).
    pub fn send(&self, reply: Reply) -> Result<(), Reply> {
        let reply = if self.assistant { crate::remote::reply_for_page(reply) } else { reply };
        if let Some(keyed) = self.keyed.lock().ok().and_then(|mut keyed| keyed.take()) {
            keyed.done(&reply);
        }
        let turn = Turn { taken_up: self.taken_up, held: self.held, handed: std::time::Instant::now() };
        self.to.send(Handed { reply, turn, _unwritten: Unwritten::counted() }).map_err(|handed| handed.0.reply)
    }
}

/// A reply handed over, with when the main thread took its request up and handed it back, and
/// its place in the count of replies not yet written.
struct Handed {
    reply: Reply,
    turn: Turn,
    _unwritten: Unwritten,
}

/// When the main thread took a request up (if it said), carried it out if it held the reply
/// after that, and handed its reply back.
#[derive(Clone, Copy, Debug)]
struct Turn {
    taken_up: Option<std::time::Instant>,
    held: Option<std::time::Instant>,
    handed: std::time::Instant,
}

/// Replies handed over and not yet written and closed, or dropped.
static UNWRITTEN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// One of [`UNWRITTEN`], for as long as it is kept.
struct Unwritten;

impl Unwritten {
    fn counted() -> Unwritten {
        UNWRITTEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Unwritten
    }
}

impl Drop for Unwritten {
    fn drop(&mut self) {
        UNWRITTEN.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Waits, as the app ends, until every reply handed over has been written and its connection
/// closed, for at most `within`. Returns how many were still unwritten then.
pub fn finish_replies(within: Duration) -> usize {
    let began = std::time::Instant::now();
    loop {
        let left = UNWRITTEN.load(std::sync::atomic::Ordering::SeqCst);
        if left == 0 || began.elapsed() >= within {
            return left;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Where the socket is: `SOFTPRESENTER_CONTROL_SOCKET` if set (for tests, whose folders have
/// paths too long for a socket); else, on a Mac, in ~/Library/Caches/SoftPresenter/control,
/// outside the library in Documents (which macOS guards, and may sync), so `sp` reaches the app
/// from any terminal or over ssh; on Windows, in SoftPresenter\control in the user's local app
/// data folder (the one that stays on this computer, not the one a network account carries from
/// computer to computer); else the `control` folder in the app's data folder (as for a test copy
/// with a data folder of its own).
pub fn socket_path() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    socket_path_on(std::env::consts::OS, var, crate::bible_store::data_dir)
}

/// Where the socket is on a system (`macos`, `windows`, or another), given the environment's
/// variables and the app's data folder.
fn socket_path_on(
    system: &str,
    var: impl Fn(&str) -> Option<PathBuf>,
    data_dir: impl FnOnce() -> Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(path) = var("SOFTPRESENTER_CONTROL_SOCKET") {
        return Some(path);
    }
    if system == "macos"
        && var("SOFTPRESENTER_DATA").is_none()
        && let Some(home) = var("HOME")
    {
        return Some(home.join("Library/Caches/SoftPresenter/control/ctl.sock"));
    }
    // Never the app data folder a network account carries about: without the local one there
    // is no socket.
    if system == "windows" && var("SOFTPRESENTER_DATA").is_none() {
        return Some(var("LOCALAPPDATA")?.join("SoftPresenter").join("control").join("ctl.sock"));
    }
    data_dir().map(|dir| dir.join("control").join("ctl.sock"))
}

/// The socket file while the app listens; dropping it removes the file.
pub struct Listening {
    path: PathBuf,
}

impl Drop for Listening {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Starts listening, on a thread of its own. Each connection is read on a thread of its own (at
/// most [`MOST_CONNECTIONS`] at once), so one that says nothing holds up no other; its request
/// is handed to `deliver`, which wakes the app's main thread with it, and the reply is written
/// back when the main thread sends it. The main thread takes requests up one at a time.
pub fn listen(deliver: impl Fn(Incoming) + Send + Sync + 'static) -> Result<Listening, String> {
    let path = socket_path().ok_or("Could not find where to keep the control socket.")?;
    listen_at(path, deliver)
}

/// Starts listening at a socket file of that path, in a folder kept to this user. If the folder
/// can't be kept private, nothing listens.
pub(crate) fn listen_at(
    path: PathBuf,
    deliver: impl Fn(Incoming) + Send + Sync + 'static,
) -> Result<Listening, String> {
    // A socket path must be short (about 104 bytes on macOS).
    if path.as_os_str().len() > 100 {
        return Err(format!("The control socket's path is too long: {}", path.display()));
    }
    let folder = path.parent().ok_or("The control socket has no folder.")?;
    let private = private_folder::keep_private(folder)?;
    // A socket left by an app that stopped is removed; one another running copy is listening on
    // is left alone.
    if let Ok(meta) = std::fs::symlink_metadata(&path) {
        if !private_folder::is_socket(&meta) {
            return Err(format!("{} is in the way of the control socket.", path.display()));
        }
        // On Windows a socket keeps the access list it was made with: one that lets others in
        // is in the way too, and is neither asked nor replaced. (Nothing to look at on Unix.)
        private.check_existing(&path)?;
        if UnixStream::connect(&path).is_ok() {
            return Err("Another SoftPresenter is already listening for commands.".to_owned());
        }
        let _ = std::fs::remove_file(&path);
    }
    let listener = UnixListener::bind(&path).map_err(|e| format!("Could not listen at {}: {e}", path.display()))?;
    if let Err(problem) = private.check_socket(&path) {
        drop(listener);
        let _ = std::fs::remove_file(&path);
        return Err(problem);
    }
    let deliver: Deliver = std::sync::Arc::new(deliver);
    // One thread for every caller refused, however many: the accepting thread never waits for
    // it, nor for a caller. If it can't be started, `refused` takes nothing, and a caller refused
    // is closed at once; every other command is still answered.
    let (refused, to_refuse) = std::sync::mpsc::sync_channel(MOST_REFUSED);
    let _ = std::thread::Builder::new().name("control-refused".to_owned()).spawn(move || see_refused_off(&to_refuse));
    std::thread::Builder::new()
        .name("control".to_owned())
        .spawn(move || {
            let waiting = Arc::new(WaitingReplies::default());
            let active = Arc::new(AtomicUsize::new(0));
            for stream in listener.incoming() {
                let Ok(stream) = stream else { continue };
                let Some(leaving) = Leaving::take(&active, MOST_CONNECTIONS) else {
                    // Written at once, as the reply is far smaller than what a new connection
                    // holds for its caller. With no room to keep the connection it is closed.
                    if stream.set_nonblocking(true).is_ok() {
                        write_reply_now(&stream, Reply::refused(Code::Busy, NO_ANSWER).retry_after(BUSY_WAIT));
                        let _ = stream.shutdown(std::net::Shutdown::Write);
                        let _ = refused.try_send(stream);
                    }
                    continue;
                };
                let deliver = deliver.clone();
                let waiting = waiting.clone();
                let _ = std::thread::Builder::new().name("control-connection".to_owned()).spawn(move || {
                    let _leaving = leaving;
                    answer(stream, &deliver, &waiting);
                });
            }
        })
        .map_err(|e| format!("Could not start listening for commands: {e}"))?;
    Ok(Listening { path })
}

/// Refused connections, their refusal written, each kept until its caller's request has come in.
/// Windows drops a connection closed with words in it unread, or sent words after it closed, and
/// the refusal with it: the caller read "forcibly closed by the remote host" and not that the
/// app was busy.
///
/// What a caller can take up is bounded: [`REFUSED_WITHIN`] of time, [`MAX_REQUEST`] of bytes,
/// and [`MOST_REFUSED`] places, where one more takes the place of the one kept longest (a caller
/// that means to ask has long since asked). No read here waits.
#[derive(Default)]
struct Refusals {
    kept: VecDeque<Refused>,
}

struct Refused {
    stream: UnixStream,
    until: Instant,
    /// How many more bytes are read from it.
    left: usize,
}

impl Refusals {
    fn keep(&mut self, stream: UnixStream, now: Instant) {
        let mut refused = Refused { stream, until: now + REFUSED_WITHIN, left: MAX_REQUEST as usize };
        if refused.still_to_come(now) {
            if self.kept.len() >= MOST_REFUSED {
                self.kept.pop_front();
            }
            self.kept.push_back(refused);
        }
    }

    /// Reads what has come in, and closes the connections that are done with.
    fn look(&mut self, now: Instant) {
        self.kept.retain_mut(|refused| refused.still_to_come(now));
    }
}

impl Refused {
    /// Reads what has come in and lets it go. False once the connection may be closed: its
    /// request is in, its caller is gone, or its time or bytes are used up.
    fn still_to_come(&mut self, now: Instant) -> bool {
        let mut read = [0; 4096];
        // A few reads at a time, so one caller with much to say doesn't hold up the others.
        for _ in 0..4 {
            let most = self.left.min(read.len());
            match self.stream.read(&mut read[..most]) {
                Ok(0) => return false,
                Ok(count) if read[..count].contains(&b'\n') => return false,
                Ok(count) => self.left -= count,
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return false,
            }
        }
        self.left > 0 && now < self.until
    }
}

/// Keeps the refused connections handed over until each may be closed. It sleeps while there
/// are none.
fn see_refused_off(refused: &std::sync::mpsc::Receiver<UnixStream>) {
    use std::sync::mpsc::RecvTimeoutError;
    let mut kept = Refusals::default();
    let mut look_at = Instant::now();
    loop {
        let next = if kept.kept.is_empty() {
            refused.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            refused.recv_timeout(look_at.saturating_duration_since(Instant::now()))
        };
        let now = Instant::now();
        match next {
            Ok(stream) => kept.keep(stream, now),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        if now >= look_at {
            kept.look(now);
            look_at = now + REFUSED_LOOK_EVERY;
        }
    }
}

/// What hands a request to the app's main thread; shared with the threads that wait for a
/// change.
type Deliver = std::sync::Arc<dyn Fn(Incoming) + Send + Sync>;

/// The longest `status --wait` waits for a change, in seconds.
pub const MOST_WAIT: f64 = 30.0;

/// The most connections waiting for a change at once; one more is refused at once, without
/// waking the app, so a page that keeps asking can't pile up threads.
const MOST_WAITING: usize = 8;

/// The most socket replies that can wait for a track to open at once.
const MOST_WAITING_FOR_AUDIO: usize = 8;

#[derive(Default)]
struct WaitingReplies {
    status: Arc<AtomicUsize>,
    /// `until`s held, counted apart from `status --wait`s.
    until: Arc<AtomicUsize>,
    audio: Arc<AtomicUsize>,
    media: Arc<AtomicUsize>,
}

/// One connection fewer waiting, when it is dropped: when its thread ends, or when the thread
/// couldn't be started.
struct Leaving(Arc<AtomicUsize>);

impl Leaving {
    fn take(count: &Arc<AtomicUsize>, limit: usize) -> Option<Self> {
        count
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |waiting| (waiting < limit).then_some(waiting + 1))
            .ok()?;
        Some(Self(Arc::clone(count)))
    }
}

impl Drop for Leaving {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// `status --wait SECONDS [--since TOKEN]`: how long to wait for a change, and the token the
/// change is from (`None`: from now). `None` for any other command; an error for a wait asked
/// for wrongly.
pub fn wait_for(args: &[String]) -> Option<Result<(Duration, Option<String>), String>> {
    if !args.first().is_some_and(|word| word.eq_ignore_ascii_case("status")) {
        return None;
    }
    let at = args.iter().position(|word| word == "--wait")?;
    let usage = format!("status --wait SECONDS [--since TOKEN]   (SECONDS from 0 to {MOST_WAIT})");
    let seconds = match args.get(at + 1).and_then(|word| word.parse::<f64>().ok()) {
        Some(seconds) if (0.0..=MOST_WAIT).contains(&seconds) => seconds,
        Some(seconds) if seconds.is_finite() => {
            return Some(Err(format!("A wait is 0 to {MOST_WAIT} seconds, not {seconds}.")));
        }
        _ => return Some(Err(usage)),
    };
    let since = match args.iter().position(|word| word == "--since") {
        Some(at) => match args.get(at + 1).filter(|token| !token.starts_with("--")) {
            Some(token) => Some(token.clone()),
            None => return Some(Err(usage)),
        },
        None => None,
    };
    Some(Ok((Duration::from_secs_f64(seconds), since)))
}

/// Whether a command's reply may wait to hear whether a track can be played (`audio play`,
/// `audio next`, `audio previous`; see `answer_audio`), or whether the sound desk took a mute
/// (`mixer mute`, `mixer unmute`, `mixer toggle`; see `answer_mixer`): the socket then answers it
/// on a thread of its own, as it does a wait for a change.
fn waits_for_audio(args: &[String]) -> bool {
    let word = |at: usize| args.get(at).map(|word| word.to_lowercase());
    matches!(
        (word(0).as_deref(), word(1).as_deref()),
        (Some("audio"), Some("play" | "next" | "previous" | "prev" | "back"))
            | (Some("mixer"), Some("mute" | "unmute" | "toggle"))
    )
}

/// `media add`: its reply waits until its pictures have been read.
fn adds_media(args: &[String]) -> bool {
    args.first().is_some_and(|word| word.eq_ignore_ascii_case("media"))
        && args.get(1).is_some_and(|word| word.eq_ignore_ascii_case("add"))
}

/// What is answered once work on a thread of its own is done (`bringing`): `backdrop set`, `prop
/// new`, `prop set … picture=`, `object add … media` and `media samples`, whose pictures are
/// copied first, `song import`, whose files are read first, and
/// `media input add|set`, which waits to hear whether the camera may be used.
fn waits_for_work(args: &[String]) -> bool {
    let words: Vec<String> = args.iter().map(|word| word.to_lowercase()).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["backdrop", "set", ..] | ["prop", "new", ..] | ["media", "input", "add" | "set", ..] => true,
        ["song", "import", ..] | ["media", "samples", ..] => true,
        ["prop", "set", rest @ ..] => rest.iter().any(|word| word.starts_with("picture=")),
        ["object", "add", rest @ ..] => rest.contains(&"media"),
        _ => false,
    }
}

fn shows_media(args: &[String]) -> bool {
    args.first().is_some_and(|word| word.eq_ignore_ascii_case("media"))
        && args.get(1).is_some_and(|word| word.eq_ignore_ascii_case("show"))
}

/// Reads a connection until a moment, however slowly its words come: a limit on each read alone
/// would let a caller that sends a byte now and then keep its place.
struct ReadUntil<'a> {
    stream: &'a UnixStream,
    until: Instant,
}

impl Read for ReadUntil<'_> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        // (Windows counts in milliseconds, and takes none for no limit.)
        if left < Duration::from_millis(1) {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        let _ = self.stream.set_read_timeout(Some(left));
        self.stream.read(into)
    }
}

/// Reads one request from a connection, hands it to the app and writes back its reply. A wait
/// for a change, a track or a camera is answered on its own thread, so other commands go on.
fn answer(stream: UnixStream, deliver: &Deliver, waiting: &WaitingReplies) {
    let taken = std::time::Instant::now();
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut line = String::new();
    let request = ReadUntil { stream: &stream, until: taken + REQUEST_WITHIN };
    let read = BufReader::new(request.take(MAX_REQUEST)).read_line(&mut line);
    // When the request was read, and its words as the log may show them, for the timing a tester
    // may ask for (`cli_timing`); nothing is kept for it otherwise.
    let mut timing = crate::cli_timing::asked().is_some().then(|| Timing {
        what: "a request it couldn't read".to_owned(),
        taken,
        read: std::time::Instant::now(),
    });
    let too_long = line.len() as u64 >= MAX_REQUEST && !line.ends_with('\n');
    // The request's id, given back (version 3).
    let mut echo = None;
    let (reply, unwritten, turn) = match read.map_err(|e| e.to_string()).and_then(|_| {
        if too_long {
            return Err(format!("A command may be at most {} KB.", MAX_REQUEST / 1024));
        }
        serde_json::from_str::<Request>(line.trim())
            .map_err(|e| format!("Not a request SoftPresenter understands: {e}"))
            .and_then(|request| {
                // `args` may be left out only for `cmd`, which stands in for it.
                if request.cmd.is_none() && !gives_args(line.trim()) {
                    return Err("Not a request SoftPresenter understands: it gives no args.".to_owned());
                }
                Ok(request)
            })
    }) {
        Err(problem) => (Reply::refused(Code::BadRequest, problem), None, None),
        // An older command line (version 1) can't carry an assistant's mark, so its requests are
        // the computer's own and still welcome: `sp menu Quit` from the build before an update.
        // Only a version 1 request that carries the mark is refused, with any version unknown.
        Ok(request) if !(2..=PROTOCOL).contains(&request.v) && !(request.v == 1 && request.mcp.is_none()) => (
            Reply::refused(
                Code::BadRequest,
                format!(
                    "This command line speaks version {} of the protocol, the running app version {PROTOCOL}. Use the same build for both.",
                    request.v
                ),
            ),
            None,
            None,
        ),
        Ok(mut request) => {
            let keyed = match begin(&mut request) {
                Ok((id, keyed)) => {
                    echo = id;
                    keyed
                }
                Err(answer) => {
                    write_reply(&stream, answer);
                    say_timing(timing, None);
                    return;
                }
            };
            if let Some(timing) = timing.as_mut() {
                timing.what = format!("{:?}", shown_args(&request.args));
            }
            match wait_for(&request.args) {
                // A dry run carries nothing out, so nothing is waited for: answered at once.
                _ if request.is_dry_run() => ask(deliver, request, Duration::from_secs(15), false, keyed),
                Some(Ok((wait, _))) => {
                    if let Some(leaving) = Leaving::take(&waiting.status, MOST_WAITING) {
                        let (deliver, echo) = (deliver.clone(), echo.clone());
                        // The app answers at the change or when the wait is up; past that, as for
                        // any command, it is given 15 seconds more. A thread that can't be started
                        // drops the connection unanswered, and `leaving` with it.
                        let _ = std::thread::Builder::new().name("control-wait".to_owned()).spawn(move || {
                            let _leaving = leaving;
                            let (reply, unwritten, turn) =
                                ask(&deliver, request, wait + Duration::from_secs(15), false, keyed);
                            write_reply(&stream, with_id(reply, &echo));
                            say_timing(timing, turn);
                            drop(stream);
                            drop(unwritten);
                        });
                        return;
                    }
                    (
                        Reply::refused(
                            Code::Busy,
                            format!(
                                "{MOST_WAITING} connections are already waiting for a change; ask again in a moment, or without --wait."
                            ),
                        )
                        .retry_after(BUSY_WAIT),
                        None,
                        None,
                    )
                }
                // An `until`, as a wait for a change: the app answers when it holds or its time
                // is up, and is given 15 seconds more past that.
                _ if until::wait_of(&request.args).is_some_and(|wait| !wait.is_zero()) => {
                    let wait = until::wait_of(&request.args).unwrap_or_default();
                    if let Some(leaving) = Leaving::take(&waiting.until, MOST_WAITING) {
                        let (deliver, echo) = (deliver.clone(), echo.clone());
                        let _ = std::thread::Builder::new().name("control-until".to_owned()).spawn(move || {
                            let _leaving = leaving;
                            let (reply, unwritten, turn) =
                                ask(&deliver, request, wait + Duration::from_secs(15), false, keyed);
                            write_reply(&stream, with_id(reply, &echo));
                            say_timing(timing, turn);
                            drop(stream);
                            drop(unwritten);
                        });
                        return;
                    }
                    (
                        Reply::refused(
                            Code::Busy,
                            format!(
                                "{MOST_WAITING} connections are already waiting with until; ask again in a moment."
                            ),
                        )
                        .retry_after(BUSY_WAIT),
                        None,
                        None,
                    )
                }
                // With room, a thread waits for the result. Audio also has an immediate reply
                // when there is no room to wait.
                _ if waits_for_audio(&request.args)
                    || shows_media(&request.args)
                    || adds_media(&request.args)
                    || waits_for_work(&request.args) =>
                {
                    let audio = waits_for_audio(&request.args);
                    let (count, limit) =
                        if audio { (&waiting.audio, MOST_WAITING_FOR_AUDIO) } else { (&waiting.media, MOST_WAITING) };
                    if let Some(leaving) = Leaving::take(count, limit) {
                        let (deliver, echo) = (deliver.clone(), echo.clone());
                        // A thread that can't be started drops the connection unanswered, and
                        // `leaving` with it, as for a wait.
                        let _ = std::thread::Builder::new().name("control-opening".to_owned()).spawn(move || {
                            let _leaving = leaving;
                            let (reply, unwritten, turn) =
                                ask(&deliver, request, Duration::from_secs(15), audio, keyed);
                            write_reply(&stream, with_id(reply, &echo));
                            say_timing(timing, turn);
                            drop(stream);
                            drop(unwritten);
                        });
                        return;
                    }
                    if audio {
                        ask(deliver, request, Duration::from_secs(15), false, keyed)
                    } else {
                        (
                            Reply::refused(
                                Code::Busy,
                                "Several media requests are already waiting. Try again in a moment.",
                            )
                            .retry_after(BUSY_WAIT),
                            None,
                            None,
                        )
                    }
                }
                _ => ask(deliver, request, Duration::from_secs(15), false, keyed),
            }
        }
    };
    write_reply(&stream, with_id(reply, &echo));
    say_timing(timing, turn);
    if too_long {
        // As for a caller refused ([`Refusals`]): what is left of its request is read, up to as
        // much again, or Windows would drop the reply.
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let rest = ReadUntil { stream: &stream, until: Instant::now() + REFUSED_WITHIN };
        let _ = std::io::copy(&mut rest.take(MAX_REQUEST), &mut std::io::sink());
    }
    // Closed before the reply stops counting as unwritten: all of it is the other end's then.
    drop(stream);
    drop(unwritten);
}

/// A request's timing, for the app's log when a tester asks (`cli_timing`): its words as the log
/// shows them (`shown_args`), when its connection was taken and when it was read.
struct Timing {
    what: String,
    taken: std::time::Instant,
    read: std::time::Instant,
}

/// Says in the log, with its reply just written, how long a request took in the app, when a
/// tester asks (`cli_timing`).
fn say_timing(timing: Option<Timing>, turn: Option<Turn>) {
    if let Some(timing) = timing {
        crate::applog::event("control", &timing_words(&timing, turn, std::time::Instant::now()));
    }
}

/// How long a request took in the app: read after its connection was taken; taken up by the main
/// thread, carried out, held (a reply that waits to hear a track) and handed back (when it
/// reached the main thread); its reply written.
fn timing_words(timing: &Timing, turn: Option<Turn>, written: std::time::Instant) -> String {
    let ms = |from: std::time::Instant, to: std::time::Instant| {
        format!("{:.1} ms", to.saturating_duration_since(from).as_micros() as f64 / 1000.0)
    };
    let mut said =
        format!("timing of {}: read {} after its connection was taken", timing.what, ms(timing.taken, timing.read));
    match turn {
        Some(Turn { taken_up: Some(up), held: Some(held), handed }) => said.push_str(&format!(
            "; the main thread took it up {} later and carried it out in {}; its reply, held to hear whether the \
             track plays, was handed back {} after that; the reply was written {} after that",
            ms(timing.read, up),
            ms(up, held),
            ms(held, handed),
            ms(handed, written)
        )),
        Some(Turn { taken_up: Some(up), held: None, handed }) => said.push_str(&format!(
            "; the main thread took it up {} later and carried it out in {}; the reply was written {} after that",
            ms(timing.read, up),
            ms(up, handed),
            ms(handed, written)
        )),
        Some(Turn { taken_up: None, handed, .. }) => said.push_str(&format!(
            "; the main thread answered it {} later; the reply was written {} after that",
            ms(timing.read, handed),
            ms(handed, written)
        )),
        None => said.push_str(&format!(
            "; answered without the main thread, the reply written {} after it was read",
            ms(timing.read, written)
        )),
    }
    said.push_str(&format!("; {} from the request read to the reply written", ms(timing.read, written)));
    said
}

/// A `status --wait` the app holds: answered when something changes from its token, or when
/// its time is up.
pub struct Waiter {
    reply: ReplyTo,
    since: String,
    until: std::time::Instant,
    seconds: f64,
}

/// How long a command's reply waits to hear whether the track it asked to play can be played
/// (`audio play`, `audio next`, `audio previous`): if it is still opening then, the reply says
/// so.
pub const AUDIO_WAIT: Duration = Duration::from_secs(5);

/// How often a reply held for a track looks again at whether it is heard.
const AUDIO_LOOK_EVERY: Duration = Duration::from_millis(5);

/// A reply held until the track a command asked to play is heard, refused or put aside, or
/// [`AUDIO_WAIT`] is up (`answer_audio`, from `about_to_wait`), so the window goes on meanwhile.
pub struct AudioReply {
    track: sp_model::Uuid,
    name: String,
    until: std::time::Instant,
    settled: bool,
    /// The reply as the command made it, replaced if the track is refused or put aside.
    reply: Reply,
    /// Sends it, and says in the log how the command went, as for a reply sent at once.
    send: Box<dyn FnOnce(Reply)>,
}

impl AudioReply {
    fn send_or_hold(
        held: &mut Vec<Self>,
        track: sp_model::Uuid,
        name: String,
        reply: Reply,
        wait: bool,
        send: impl FnOnce(Reply) + 'static,
    ) {
        if wait {
            let until = std::time::Instant::now() + AUDIO_WAIT;
            held.push(Self { track, name, until, settled: false, reply, send: Box::new(send) });
        } else {
            send(audio_reply_without_wait(reply, &name));
        }
    }

    /// Keeps the result of each held reply before Play or Stop changes what the player knows.
    pub(crate) fn settle_before(held: &mut [Self], player: &crate::audio::Player, change: AudioOpening<'_>) {
        let now = std::time::Instant::now();
        for reply in held {
            reply.ready(player.outcome(reply.track), change, now, false);
        }
    }

    /// Keeps an outcome the player reported even if the track ends before replies are sent.
    pub(crate) fn note_outcome(held: &mut [Self], track: sp_model::Uuid, outcome: Result<(), &str>) {
        for reply in held.iter_mut().filter(|reply| reply.track == track && !reply.settled) {
            if outcome.is_ok() {
                reply.reply.put("sound", serde_json::json!("playing"));
            }
            reply.settle(outcome.err().map(Reply::failed));
        }
    }

    fn settle(&mut self, replacement: Option<Reply>) {
        if let Some(reply) = replacement {
            self.reply = reply;
        }
        self.settled = true;
    }

    fn ready(
        &mut self,
        outcome: Option<Result<(), String>>,
        opening: AudioOpening<'_>,
        now: std::time::Instant,
        all: bool,
    ) -> bool {
        if self.settled {
            return true;
        }
        let outcome_known = outcome.as_ref().map(Result::is_ok);
        let replacement = match audio_answer(&self.name, outcome, opening, self.until, now, all) {
            AudioAnswer::Held => return false,
            AudioAnswer::AsMade => {
                if matches!(outcome_known, Some(true)) {
                    self.reply.put("sound", serde_json::json!("playing"));
                }
                None
            }
            AudioAnswer::Waiting(words) => {
                self.reply.text = words;
                self.reply.put("sound", serde_json::json!("waiting_for_output"));
                None
            }
            AudioAnswer::StillOpening(words) => {
                self.reply.text = words;
                self.reply.put("sound", serde_json::json!("opening"));
                None
            }
            AudioAnswer::Refused(problem) => Some(Reply::failed(problem)),
            AudioAnswer::PutAside => Some(Reply::failed(crate::i18n::tf(
                "control.audio.put_aside",
                "{name} was put aside before it started. Another track or Stop came first.",
                &[("name", &self.name)],
            ))),
        };
        self.settle(replacement);
        true
    }
}

#[derive(Clone, Copy)]
pub(crate) enum AudioOpening<'a> {
    Pending,
    /// Still on its way, waiting for the sound output to start (a Mac's display asleep, or an
    /// output slow to start), for longer than an output that runs takes
    /// ([`crate::audio::REPLY_WAITING_AFTER`]); paused meanwhile, or not.
    WaitingForOutput {
        paused: bool,
        /// It waits for a fill to be on a display ([`crate::audio::Player::waiting_for_a_fill`]).
        for_a_fill: bool,
    },
    /// Waiting for the sound output to start as the app quits: it won't be heard.
    QuitWaiting,
    Gone,
    ReplacedBy(&'a str),
    Stopped,
}

/// What becomes of a reply held for a track, from what the player says of the track now.
#[derive(Debug, PartialEq, Eq)]
enum AudioAnswer {
    /// Sent as the command made it: the deck has started playing the track, or the app is
    /// quitting with no outcome known.
    AsMade,
    /// Refused, with why the track can't be played.
    Refused(String),
    /// Another track was asked for, or the audio stopped, before this track opened.
    PutAside,
    /// Held on: the track is still opening.
    Held,
    /// Sent now, saying the track waits for the sound output to start and plays once it does
    /// (in these words): it may wait much longer than a reply is held.
    Waiting(String),
    /// Sent now, saying (in these words) that the track is still opening: the wait is up, and
    /// whether it can be played isn't known yet.
    StillOpening(String),
}

/// [`AudioAnswer`] for a track the player says `outcome` of (`audio::Player::outcome`), still
/// opening or put aside, whose wait is up at `until`. With `all`, nothing is held on: the app is
/// quitting, and each reply is sent with what is known.
fn audio_answer(
    name: &str,
    outcome: Option<Result<(), String>>,
    opening: AudioOpening<'_>,
    until: std::time::Instant,
    now: std::time::Instant,
    all: bool,
) -> AudioAnswer {
    use crate::i18n::tf;
    match outcome {
        Some(Ok(())) => AudioAnswer::AsMade,
        Some(Err(problem)) => AudioAnswer::Refused(problem),
        None => match opening {
            AudioOpening::ReplacedBy(next) => AudioAnswer::Refused(tf(
                "control.audio.replaced",
                "{name} didn't start because a new request to play {next} came while it was opening.",
                &[("name", name), ("next", next)],
            )),
            AudioOpening::Stopped => AudioAnswer::Refused(tf(
                "control.audio.stopped",
                "{name} didn't start because Stop was asked for while it was opening.",
                &[("name", name)],
            )),
            // Why the output hasn't started isn't known (a display asleep, a Bluetooth or AirPlay
            // output slow to start), so it isn't guessed at.
            AudioOpening::WaitingForOutput { paused: false, for_a_fill: true } => AudioAnswer::Waiting(tf(
                "control.audio.waiting_for_a_fill",
                "{name} is waiting: only keys are on displays, and a key's display never carries the sound. It plays \
                 once a fill is on one.",
                &[("name", name)],
            )),
            AudioOpening::WaitingForOutput { paused: true, for_a_fill: true } => AudioAnswer::Waiting(tf(
                "control.audio.waiting_for_a_fill_paused",
                "{name} is waiting for a fill to be on a display, as a key's display never carries the sound, and is \
                 paused.",
                &[("name", name)],
            )),
            AudioOpening::WaitingForOutput { paused: false, .. } => AudioAnswer::Waiting(tf(
                "control.audio.waiting_for_output",
                "{name} is waiting for the sound output to start. It plays once the output starts.",
                &[("name", name)],
            )),
            AudioOpening::WaitingForOutput { paused: true, .. } => AudioAnswer::Waiting(tf(
                "control.audio.waiting_for_output_paused",
                "{name} is waiting for the sound output to start, and is paused.",
                &[("name", name)],
            )),
            AudioOpening::QuitWaiting => AudioAnswer::Refused(tf(
                "control.audio.quit_waiting",
                "{name} didn't start because SoftPresenter quit while it waited for the sound output to start.",
                &[("name", name)],
            )),
            AudioOpening::Gone if !all => AudioAnswer::PutAside,
            AudioOpening::Pending if !all && now < until => AudioAnswer::Held,
            AudioOpening::Pending if !all => AudioAnswer::StillOpening(tf(
                "control.audio.still_opening",
                "{name} is still opening. It plays once it is open; if it can't be played, SoftPresenter says so in its notices.",
                &[("name", name)],
            )),
            _ => AudioAnswer::AsMade,
        },
    }
}

/// How a held reply's track stands while it has `waited` for the sound output to start (`None`:
/// it doesn't wait): said once it has waited longer than an output that runs takes, paused or
/// not; and, with `all` (quitting), however short the wait, as it won't be heard.
fn while_waiting(
    waited: Option<std::time::Duration>,
    paused: bool,
    for_a_fill: bool,
    all: bool,
) -> Option<AudioOpening<'static>> {
    let waited = waited?;
    if all {
        Some(AudioOpening::QuitWaiting)
    } else {
        (waited >= crate::audio::REPLY_WAITING_AFTER).then_some(AudioOpening::WaitingForOutput { paused, for_a_fill })
    }
}

fn audio_reply_without_wait(mut reply: Reply, name: &str) -> Reply {
    reply.text = crate::i18n::tf(
        "control.audio.without_wait",
        "Started opening {name}. With {limit} audio replies already waiting, this reply comes before the outcome.",
        &[("name", name), ("limit", &MOST_WAITING_FOR_AUDIO.to_string())],
    );
    reply
}

/// A reply to a mute sent to the sound desk, held until the desk says it took it, says otherwise,
/// or [`crate::mixer::MUTE_WAIT`] is up.
pub(crate) struct MixerReply {
    sent: crate::mixer::SentMute,
    until: Instant,
    reply: Reply,
    send: Box<dyn FnOnce(Reply)>,
}

/// The reply to a change of the live values' sources or the outputs, held until the thread that
/// saves them is done, so it can say if it couldn't, or until [`SAVE_WAIT`] is up.
pub(crate) struct SavingReply {
    saving: Vec<crate::gear::here::Saving>,
    until: Instant,
    reply: Reply,
    send: Box<dyn FnOnce(Reply)>,
}

/// How long such a reply waits: a save takes a few milliseconds, but a network folder may never
/// answer.
const SAVE_WAIT: Duration = Duration::from_secs(5);

/// A media show reply waiting for the capture thread to start giving pictures or report a failure.
pub(crate) struct CaptureReply {
    item: sp_model::Uuid,
    source: String,
    until: Instant,
    showing: Reply,
    send: Box<dyn FnOnce(Reply)>,
}

/// How a camera or capture card asked for by `media show` answered, as the reply's
/// `data.camera`: one word for each outcome, beside the reply's own words.
fn camera_word(state: &sp_capture::State) -> &'static str {
    use sp_capture::{Problem, State};
    match state {
        State::Receiving => "showing",
        State::Starting | State::Open => "no_picture_yet",
        State::NotConnected | State::Failed(Problem::MissingDevice) => "not_connected",
        State::Failed(Problem::InUse) => "in_use",
        State::Failed(Problem::Refused) => "access_denied",
        State::Failed(Problem::Restricted) => "access_restricted",
        State::Failed(Problem::NotAnswered) => "access_asking",
        State::Failed(Problem::UnsupportedFormat) => "unsupported_format",
        State::Failed(Problem::Unavailable | Problem::NoMediaFoundation) => "not_supported",
        State::Failed(Problem::DetailsNotFound | Problem::Windows(_) | Problem::Other(_)) => "failed",
    }
}

fn capture_show_reply(
    source: &str,
    state: Option<&sp_capture::State>,
    showing: &Reply,
    still_live: bool,
    timed_out: bool,
    visibility: crate::CaptureVisibility,
) -> Option<Reply> {
    let name = sp_model::ndi_short_name(source);
    let mut word = state.map_or("no_picture_yet", camera_word);
    let reply = if !still_live {
        word = "taken_off";
        Some(Reply::failed(format!("{name} was taken off the Media layer before it gave a picture.")))
    } else if let Some(reason) = state.and_then(crate::ndi_in::capture_open_reason) {
        Some(Reply::failed(crate::ndi_in::capture_retry_notice(source, &reason, visibility)))
    } else if state == Some(&sp_capture::State::Receiving) {
        Some(showing.clone())
    } else if timed_out {
        Some(Reply::done(format!("{} {name} hasn't given a picture yet.", showing.text)))
    } else {
        None
    };
    reply.map(|mut reply| {
        reply.put("camera", serde_json::json!(word));
        reply
    })
}

/// The parts of a change token, in its order: what `status` says, the playlists, the library.
const TOKEN_PARTS: [&str; 3] = ["status", "playlists", "library"];

/// Which parts of the state changed between two tokens. A token that isn't one (from an older
/// build, say) has changed in every part.
fn changed_parts(since: &str, now: &str) -> Vec<&'static str> {
    let since: Vec<&str> = since.split('-').collect();
    let now: Vec<&str> = now.split('-').collect();
    if since.len() != TOKEN_PARTS.len() || now.len() != TOKEN_PARTS.len() {
        return TOKEN_PARTS.to_vec();
    }
    TOKEN_PARTS.iter().zip(since.iter().zip(&now)).filter(|(_, (was, is))| was != is).map(|(part, _)| *part).collect()
}

/// A status reply with the parts that changed since a token, as `status --wait` answers.
fn with_changes(mut reply: Reply, since: Option<&str>) -> Reply {
    let token = reply.data["token"].as_str().unwrap_or_default().to_owned();
    reply.data["changed"] = serde_json::json!(since.map_or_else(Vec::new, |since| changed_parts(since, &token)));
    reply
}

/// What `status` says, less the clocks and the token: what a change token's first part is made of.
fn without_clocks(status: &serde_json::Value) -> serde_json::Value {
    let mut said = status.clone();
    if let Some(timers) = said.get_mut("timers").and_then(serde_json::Value::as_array_mut) {
        for timer in timers.iter_mut().filter_map(serde_json::Value::as_object_mut) {
            timer.remove("shows");
        }
    }
    if let Some(audio) = said.get_mut("audio").and_then(serde_json::Value::as_object_mut) {
        audio.remove("seconds");
    }
    // When a value was set is a clock too.
    if let Some(values) = said.get_mut("values").and_then(serde_json::Value::as_array_mut) {
        for value in values.iter_mut().filter_map(serde_json::Value::as_object_mut) {
            value.remove("set_at");
        }
    }
    // A source heard from again, or waiting a little less to try again, is no change.
    if let Some(sources) = said.get_mut("sources").and_then(serde_json::Value::as_array_mut) {
        for source in sources.iter_mut().filter_map(serde_json::Value::as_object_mut) {
            for clock in ["last_update_ms", "last_contact_ms", "retry_in_ms"] {
                source.remove(clock);
            }
        }
    }
    if let Some(said) = said.as_object_mut() {
        said.remove("token");
        said.remove("media_seconds_left");
    }
    said
}

/// The hash of something as text, for a change token.
fn hash_of(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::hash::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// Hands a request to the app and waits for its reply, with its place among those unwritten.
fn ask(
    deliver: &Deliver,
    request: Request,
    within: Duration,
    waits_for_audio: bool,
    keyed: Option<KeyGuard>,
) -> (Reply, Option<Unwritten>, Option<Turn>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let keyed = std::sync::Mutex::new(keyed);
    deliver(Incoming {
        request,
        reply: ReplyTo { to: tx, waits_for_audio, taken_up: None, held: None, keyed, assistant: false },
    });
    match rx.recv_timeout(within) {
        Ok(Handed { reply, turn, _unwritten }) => (reply, Some(_unwritten), Some(turn)),
        Err(_) => (Reply::refused(Code::Timeout, NO_ANSWER), None, None),
    }
}

fn reply_json(mut reply: Reply) -> String {
    // Scripts read the replies: in English whatever language the window speaks, even where a
    // reply repeats what the window said.
    reply.text = crate::i18n::english_of(&reply.text);
    for warning in &mut reply.warnings {
        warning.text = crate::i18n::english_of(&warning.text);
    }
    serde_json::to_string(&reply).unwrap_or_default()
}

fn write_reply(stream: &UnixStream, reply: Reply) {
    // Testing aid: SOFTPRESENTER_SLOW_REPLIES=<ms> waits that long before each reply is written,
    // as when the thread that writes it runs late on a busy computer, to see that the app doesn't
    // end before its reply to `menu Quit` is written. Only for a copy with its own data folder.
    static SLOW: std::sync::OnceLock<Option<Duration>> = std::sync::OnceLock::new();
    let slow = SLOW.get_or_init(|| {
        crate::testing_aids::var("SOFTPRESENTER_SLOW_REPLIES")
            .and_then(|ms| ms.trim().parse::<u64>().ok())
            .map(|ms| Duration::from_millis(ms.min(10_000)))
    });
    if let Some(slow) = slow {
        std::thread::sleep(*slow);
    }
    write_reply_now(stream, reply);
}

fn write_reply_now(stream: &UnixStream, reply: Reply) {
    let mut text = reply_json(reply);
    text.push('\n');
    let mut stream = stream;
    let _ = stream.write_all(text.as_bytes());
}

/// The command line: sends the words to the running app and prints its reply. `--json` prints
/// the reply as JSON. Returns the process's exit code.
/// Prints a reply as println! does, but a reader that stops early (sp … | head) ends the
/// printing quietly rather than with a "broken pipe" panic.
macro_rules! say {
    ($($words:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($words)*);
    }};
}

/// The same, for the error stream.
macro_rules! say_err {
    ($($words:tt)*) => {
        sp_video::say_err(format_args!($($words)*))
    };
}

pub fn run_client(args: Vec<String>) -> std::process::ExitCode {
    let json = args.iter().any(|a| a == "--json");
    // `status --wait SECONDS` is the app's to carry out (wait for a change); after any other
    // command, `--wait` waits here for the job it started.
    let status = args.first().is_some_and(|word| word.eq_ignore_ascii_case("status"));
    let wait = !status && args.iter().any(|a| a == "--wait");
    // `--dry-run`, wherever it is: only told what would happen (`dry`), nothing carried out.
    let dry_run = args.iter().any(|a| a == "--dry-run");
    let args: Vec<String> =
        args.into_iter().filter(|a| a != "--json" && a != "--dry-run" && (status || a != "--wait")).collect();
    // `--if-rev KIND:ID=REV`: what the change depends on, sent beside the words (`revs`).
    let (args, if_rev) = match revs::if_rev_words(args) {
        Ok(taken) => taken,
        Err(usage) => return print_reply(&Reply::refused(Code::Usage, usage), json),
    };
    let args = with_full_paths(by_old_name(args));
    // `voxlive connect`: the key is read from the standard input (piped in, or pasted), never
    // taken as an argument, where it would stay in the shell's history and show in the list of
    // processes.
    let connect = args.len() >= 2 && args[0].eq_ignore_ascii_case("voxlive") && args[1].eq_ignore_ascii_case("connect");
    if connect && args.len() > 2 {
        say_err!("Give the key on the standard input, not as an argument: echo \"$KEY\" | sp voxlive connect");
        return std::process::ExitCode::FAILURE;
    }
    // `canva connect` the same way: the client ID and secret on one line of the standard input.
    let canva = args.len() >= 2 && args[0].eq_ignore_ascii_case("canva") && args[1].eq_ignore_ascii_case("connect");
    if canva && args.len() > 2 {
        say_err!(
            "Give the client ID and secret on the standard input, not as arguments: echo \"$ID $SECRET\" | sp canva connect"
        );
        return std::process::ExitCode::FAILURE;
    }
    // `timelychurch connect` the same way: the pairing code on the standard input.
    let pairing =
        args.len() >= 2 && args[0].eq_ignore_ascii_case("timelychurch") && args[1].eq_ignore_ascii_case("connect");
    if pairing && args.len() > 2 {
        say_err!(
            "Give the pairing code on the standard input, not as an argument: echo \"$CODE\" | sp timelychurch connect"
        );
        return std::process::ExitCode::FAILURE;
    }
    // `remote password` the same way: the new password on one line of the standard input,
    // unshown when typed at a terminal.
    let password =
        args.len() >= 2 && args[0].eq_ignore_ascii_case("remote") && args[1].eq_ignore_ascii_case("password");
    if password && args.len() > 2 {
        say_err!("Give the password on the standard input, not as an argument: sp remote password");
        return std::process::ExitCode::FAILURE;
    }
    let args = if password {
        use std::io::{BufRead, IsTerminal};
        let typed = if std::io::stdin().is_terminal() {
            read_unshown("New Remote Control password (not shown): ")
        } else {
            None
        };
        let line = typed.unwrap_or_else(|| {
            let mut line = String::new();
            let _ = std::io::stdin().lock().read_line(&mut line);
            line
        });
        let mut args = args;
        args.push(line.trim_end_matches(['\r', '\n']).to_owned());
        args
    } else {
        args
    };
    let args = if connect || canva || pairing {
        use std::io::{BufRead, IsTerminal};
        let terminal = std::io::stdin().is_terminal();
        let mut line = String::new();
        if canva && terminal {
            // Typed at a terminal: the ID, then the secret, which isn't shown as it is typed.
            let mut id = String::new();
            eprint!("Client ID: ");
            let _ = std::io::stdin().lock().read_line(&mut id);
            let secret = match read_unshown("Client secret (not shown): ") {
                Some(secret) => secret,
                None => {
                    eprint!("Client secret: ");
                    let mut secret = String::new();
                    let _ = std::io::stdin().lock().read_line(&mut secret);
                    secret
                }
            };
            line = format!("{} {}", id.trim(), secret.trim());
        } else {
            if terminal && pairing {
                eprint!("Type the pairing code from TimelyChurch, then press Return: ");
            } else if terminal {
                eprint!("Paste the VoxLive API key, then press Return: ");
            }
            let _ = std::io::stdin().lock().read_line(&mut line);
        }
        let mut args = args;
        args.push(line.trim().to_owned());
        args
    } else {
        args
    };
    let asked = Instant::now();
    // Help needs no app: it is printed here; `help COMMAND` prints that command's lines.
    let reply = if args.first().is_none_or(|w| w.eq_ignore_ascii_case("help")) {
        match args.get(1) {
            Some(word) => match help_for(word) {
                Some(text) => Reply::done(text),
                None => Reply::refused(Code::UnknownCommand, format!("No command {word}. sp help lists them all.")),
            },
            // `sp help --json`: every command as data too (`commands::render`), and the table
            // of codes (`commands::codes`).
            None if json => {
                let (mut data, table) = (crate::commands::render::json(), crate::commands::codes::json());
                data["codes"] = table["codes"].clone();
                data["warning_codes"] = table["warnings"].clone();
                Reply::with(HELP.trim_end(), data)
            }
            None => Reply::done(HELP.trim_end()),
        }
    } else if if_rev.is_empty() && !dry_run {
        send(&args).unwrap_or_else(unsent)
    } else {
        // Version 3 for `if_rev`, which an app from before it refuses rather than making the
        // change unchecked; version 4 for a dry run, which an app from before it (version 3
        // among them) refuses rather than carrying the command out.
        let if_rev: serde_json::Map<String, serde_json::Value> =
            if_rev.into_iter().map(|(key, rev)| (key, serde_json::Value::String(rev))).collect();
        let request = Request {
            v: if dry_run { DRY_RUN } else { 3 },
            args: args.clone(),
            if_rev: (!if_rev.is_empty()).then_some(serde_json::Value::Object(if_rev)),
            dry_run,
            ..Request::default()
        };
        send_request(socket_path, &request, None).unwrap_or_else(unsent)
    };
    // `--wait`: a job the app does in the background (a song pack with videos) is waited for, and
    // its own reply printed.
    let mut waiting = Waited { asked, said: Some(reply.text.clone()) };
    let waits = wait || reply.data.get("wait").and_then(serde_json::Value::as_bool) == Some(true);
    let jobs = jobs_in(&reply);
    let reply = match reply.data.get("job").and_then(serde_json::Value::as_u64) {
        // Several song packs in one command: every one is waited for.
        _ if waits && !jobs.is_empty() => {
            all_done(&reply, jobs.into_iter().map(|job| (job, all_of_job(job, &mut waiting))).collect())
        }
        // A reply may ask to be waited for without --wait: a Bible file installed from the
        // command line answers with what came in, as it did before it was read in the
        // background. The slides an import leaves being made are waited for only with --wait.
        Some(job) if wait && reply.ok => all_of_job(job, &mut waiting),
        Some(job) if waits && reply.ok => job_done(job, &mut waiting),
        _ => reply,
    };
    // A command that did what it was asked always says so.
    let reply =
        if reply.ok && reply.text.trim().is_empty() { Reply { text: "Done.".to_owned(), ..reply } } else { reply };
    print_reply(&reply, json)
}

/// Prints a reply as `sp` does, and gives the exit code its code has (`commands::codes`): the
/// whole envelope with `--json` (every field, `code` null on success), else its words, on the
/// standard error for a refusal.
pub fn print_reply(reply: &Reply, json: bool) -> std::process::ExitCode {
    if json {
        say!("{}", serde_json::to_string_pretty(&reply.envelope()).unwrap_or_default());
    } else if reply.ok {
        say!("{}", reply.text);
    } else {
        say_err!("{}", reply.text);
    }
    // How long each step of this run took, when a tester asks (`cli_timing`).
    crate::cli_timing::mark("reply printed");
    crate::cli_timing::finish();
    std::process::ExitCode::from(crate::commands::codes::exit_of(reply.ok, reply.code.as_deref()))
}

/// What the command line couldn't send or hear back, as a reply with its code: nothing listening
/// (`not_running`), no answer in time (`timeout`), a command too long (`bad_request`), anything
/// else `failed`.
pub(crate) fn unsent(problem: String) -> Reply {
    let code = if problem == NOT_LISTENING || problem == "Could not find where the control socket is." {
        Code::NotRunning
    } else if problem == NO_ANSWER {
        Code::Timeout
    } else if problem.starts_with("That command is ") {
        Code::BadRequest
    } else {
        Code::Failed
    };
    Reply::refused(code, problem)
}

/// A wait for the app's jobs: since when, and what is said once it takes long.
struct Waited {
    asked: Instant,
    said: Option<String>,
}

impl Waited {
    /// How long `sp` waits before it says what it waits for.
    const SILENT: Duration = Duration::from_secs(12);

    /// How many seconds the app is asked to wait at most: it is said first, once it is time.
    fn next(&mut self) -> f64 {
        let left = Self::SILENT.saturating_sub(self.asked.elapsed()).as_secs_f64();
        if left > 0.0 && self.said.is_some() {
            return left;
        }
        // On the error output, so what a script reads stays the one reply.
        if let Some(said) = self.said.take().filter(|said| !said.trim().is_empty()) {
            say_err!("{said}");
        }
        until::MOST
    }
}

/// Waits until the app's job is done, and gives how it went.
fn job_done(job: u64, waiting: &mut Waited) -> Reply {
    // One request the app answers when the job is done (`until job N`), asked again while it goes
    // on. An app from before `until` answers with no job in its reply, and is asked about the job
    // as before, less and less often.
    loop {
        let until = format!("until job {job} --timeout {}", waiting.next());
        let until: Vec<String> = until.split(' ').map(str::to_owned).collect();
        match send(&until) {
            Ok(now) if now.data.get("job").is_none() => break poll_job(job),
            Ok(now) if now.code.as_deref() == Some(Code::Timeout.word()) => {}
            Ok(now) => break now,
            Err(problem) => break unsent(problem),
        }
    }
}

/// The jobs a reply names as still going (`data.jobs`).
fn jobs_in(reply: &Reply) -> Vec<u64> {
    let jobs = reply.data.get("jobs").and_then(serde_json::Value::as_array);
    jobs.map(|jobs| jobs.iter().filter_map(serde_json::Value::as_u64).collect()).unwrap_or_default()
}

/// Waits until a job is done, and those it left going (an import's slides).
fn all_of_job(job: u64, waiting: &mut Waited) -> Reply {
    let ended = job_done(job, waiting);
    match jobs_in(&ended) {
        left if left.is_empty() => ended,
        left => all_done(&ended, left.into_iter().map(|job| (job, job_done(job, waiting))).collect()),
    }
}

/// One reply for a command that started several jobs, all of them done: what it had done at once
/// (`data.so_far`), then how each went. Done if anything was, as with one that does all at once.
/// Its data is what the command answered at first, with `done`.
fn all_done(asked: &Reply, jobs: Vec<(u64, Reply)>) -> Reply {
    let so_far = asked.data.get("so_far");
    let at_once = so_far.and_then(|said| said.get("text")).and_then(serde_json::Value::as_str).unwrap_or_default();
    let ok = so_far.and_then(|said| said.get("ok")) == Some(&serde_json::Value::Bool(true))
        || jobs.iter().any(|(_, reply)| reply.ok);
    let code = jobs.iter().rev().find_map(|(_, reply)| reply.code.clone()).or_else(|| asked.code.clone());
    let numbers: Vec<u64> = jobs.iter().map(|(job, _)| *job).collect();
    let texts = std::iter::once(at_once).chain(jobs.iter().map(|(_, reply)| reply.text.as_str()));
    let text = texts.filter(|text| !text.is_empty()).collect::<Vec<_>>().join("\n");
    let mut data = match &asked.data {
        serde_json::Value::Object(first) => first.clone(),
        _ => serde_json::Map::new(),
    };
    // Said in the reply's own words and `ok` now.
    data.retain(|key, _| !matches!(key.as_str(), "so_far" | "wait"));
    data.entry("run").or_insert(serde_json::Value::Null);
    data.insert("jobs".to_owned(), serde_json::json!(numbers));
    data.insert("done".to_owned(), serde_json::json!(true));
    let (data, warnings) = (serde_json::Value::Object(data), asked.warnings.clone());
    let code = if ok { None } else { code.or_else(|| Some(Code::Failed.word().into())) };
    Reply { ok, text, code, data, warnings, ..Reply::default() }
}

/// Asks the app about its job until it is done, as `--wait` did before `until`: for an app from
/// before it.
fn poll_job(job: u64) -> Reply {
    let mut asked = 0;
    loop {
        std::thread::sleep(job_asked_after(asked));
        asked += 1;
        match send(&["job".to_owned(), job.to_string()]) {
            Ok(now) if now.data.get("done").and_then(serde_json::Value::as_bool) == Some(false) => {}
            Ok(now) => break now,
            Err(problem) => break unsent(problem),
        }
    }
}

/// How long `--wait` waits before it asks the app about its job again, having asked `asked` times:
/// soon at first, as many jobs are done in a moment (a Bible read from a file, a search of a small
/// folder, an update check), then less and less often, and never more than half a second apart,
/// as every look was before (when the first look, too, came half a second after the reply).
fn job_asked_after(asked: u32) -> Duration {
    Duration::from_millis((25u64 << asked.min(5)).min(500))
}

/// Reads a line typed at the terminal without showing it, through the system's shell: it turns
/// the terminal's echo off for the line and back on afterwards, and on Ctrl-C, Ctrl-Z or a hang-up
/// too (its own trap; nothing needs installing here). The line comes back through a pipe, never
/// as an argument. `None` where there is no such shell (the caller then reads it shown).
fn read_unshown(prompt: &str) -> Option<String> {
    if !cfg!(unix) {
        return None;
    }
    const READ: &str = "trap 'stty echo 2>/dev/null; echo >&2; exit 130' INT TSTP TERM HUP; \
                        stty -echo 2>/dev/null; IFS= read -r line; status=$?; stty echo 2>/dev/null; echo >&2; \
                        printf '%s' \"$line\"; exit $status";
    eprint!("{prompt}");
    let read = std::process::Command::new("/bin/sh")
        .args(["-c", READ])
        .stdin(std::process::Stdio::inherit())
        .stderr(std::process::Stdio::inherit())
        .output()
        .ok()?;
    // Stopped by Ctrl-C: the terminal is as it was, and so is everything else.
    if !read.status.success() {
        std::process::exit(130);
    }
    Some(String::from_utf8_lossy(&read.stdout).into_owned())
}

/// Whether the program was started through a link (`sp`), not by its own path or as an app.
/// Only Unix systems have such links (Windows runs the program by its own name).
#[cfg(unix)]
pub fn started_through_link() -> bool {
    let Some(started_as) = std::env::args_os().next().map(PathBuf::from) else { return false };
    let is_link = |path: &Path| std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink());
    if started_as.components().count() > 1 {
        return is_link(&started_as);
    }
    // Started by name: found on the PATH.
    std::env::var_os("PATH")
        .and_then(|path| std::env::split_paths(&path).map(|dir| dir.join(&started_as)).find(|c| c.exists()))
        .is_some_and(|found| is_link(&found))
}

/// `sp` with nothing after it: what is on screen, when the app answers. Otherwise, with a test
/// socket named (SOFTPRESENTER_CONTROL_SOCKET), it says nothing answers and starts nothing;
/// else it starts the app: the bundle the link points into, when there is one. `None` means
/// the app is to be started in this process (a link to the program itself, outside a bundle).
#[cfg(unix)]
pub fn bare(bundle: Option<&Path>) -> Option<std::process::ExitCode> {
    const MORE: &str = "sp help lists the commands.";
    let answers = socket_path().is_some_and(|path| std::os::unix::net::UnixStream::connect(path).is_ok());
    if answers {
        return Some(match send(&["status".to_owned()]) {
            Ok(reply) if reply.ok => {
                say!("{}\n\n{MORE}", reply.text);
                std::process::ExitCode::SUCCESS
            }
            Ok(reply) => {
                say_err!("{}", reply.text);
                std::process::ExitCode::from(1)
            }
            Err(problem) => {
                say_err!("{problem}");
                std::process::ExitCode::from(1)
            }
        });
    }
    if let Some(own) = std::env::var_os("SOFTPRESENTER_CONTROL_SOCKET").filter(|p| !p.is_empty()) {
        say_err!("Nothing answers at {} (SOFTPRESENTER_CONTROL_SOCKET). {MORE}", Path::new(&own).display());
        return Some(std::process::ExitCode::from(1));
    }
    say!("SoftPresenter isn't running; starting it. {MORE}");
    let bundle = bundle?;
    Some(match std::process::Command::new("/usr/bin/open").arg(bundle).status() {
        Ok(status) if status.success() => std::process::ExitCode::SUCCESS,
        _ => {
            say_err!("Could not start {}.", bundle.display());
            std::process::ExitCode::from(1)
        }
    })
}

/// `groups`: each group name's colour and the letter key that jumps to it, as Settings › Groups
/// shows them (they are fixed, not settings).
fn ctl_groups() -> Reply {
    let mut lines = Vec::new();
    let mut data = Vec::new();
    for (key, names) in sp_model::GROUP_KEYS {
        let name = names.iter().find(|name| name.contains(' ')).or(names.first()).copied().unwrap_or("");
        let color = sp_model::group_color(name);
        let hex = format!("#{:02x}{:02x}{:02x}", color.r, color.g, color.b);
        let mut shown = name.to_owned();
        if let Some(first) = shown.get_mut(0..1) {
            first.make_ascii_uppercase();
        }
        lines.push(format!("{}  {shown}  {hex}", key.to_ascii_uppercase()));
        data.push(serde_json::json!({"key": key.to_ascii_uppercase().to_string(), "group": shown, "names": names, "color": hex}));
    }
    Reply::with(lines.join("\n"), serde_json::json!(data))
}

/// The lines of the help for one command (the lines that begin with it, and those that go on
/// from them), or `None` when no line does.
fn help_for(word: &str) -> Option<String> {
    let word = word.to_lowercase();
    let mut lines = Vec::new();
    let mut taking = false;
    for line in HELP.lines() {
        let trimmed = line.trim_start();
        let indent = line.len() - trimmed.len();
        if indent == 2 {
            let first = trimmed.split(|c: char| c.is_whitespace() || c == '|').next().unwrap_or("").to_lowercase();
            taking =
                first == word || trimmed.to_lowercase().split(" | ").any(|part| part.starts_with(&format!("{word} ")));
            if taking {
                lines.push(line.to_owned());
            }
        } else if taking && indent > 2 {
            lines.push(line.to_owned());
        } else {
            taking = false;
        }
    }
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The words after `playlist` that change something: the second words of the `playlist` rows that
/// don't only read. Any other word names a playlist to list.
pub(crate) static PLAYLIST_CHANGES: std::sync::LazyLock<Vec<&'static str>> = std::sync::LazyLock::new(|| {
    let mut words = Vec::new();
    for spec in crate::commands::catalog::CATALOG {
        if let ["playlist", second, ..] = spec.words
            && spec.access != crate::commands::catalog::Access::Read
            && !words.contains(second)
        {
            words.push(*second);
        }
    }
    words
});

/// Whether a command only reads: it changes nothing, so it isn't written to the log, and a
/// script or page asking every second or two (`status`) doesn't fill it. Its row says so (it only
/// reads, and isn't one the log keeps all the same: `Spec::logged`); any other command, one that
/// is no row included, is logged.
pub fn only_reads(args: &[String]) -> bool {
    if args.first().is_none_or(String::is_empty) {
        return true;
    }
    crate::commands::resolve::resolve(args)
        .is_some_and(|parsed| parsed.spec.access == crate::commands::catalog::Access::Read && !parsed.spec.logged)
}

/// What whoever asks for something is told while the app quits.
pub(crate) fn closing_words() -> &'static str {
    crate::i18n::t("notices.quit.closing", "SoftPresenter is closing.")
}

/// Whether a command asks for the operator's window to be drawn again once it is done: as its row
/// says (`touches` holds `Redraw`). A command that is no row does. Those that don't change nothing
/// the window shows: all that only read (but `songs find`, whose search the window shows), the
/// sound desk and the switcher, the live values and the outputs. A drawing asked for by one of
/// them would show nothing new, at the cost of the window's work each time a script, a page or
/// `sp --wait` asks. A notice given while one is carried out (a song's file found changed) is drawn
/// all the same (`App::control`), as is one the screens give after it
/// (`sync_screens_and_show_notices`).
pub(crate) fn redraws_after(args: &[String]) -> bool {
    if args.first().is_none_or(String::is_empty) {
        return false;
    }
    crate::commands::resolve::resolve(args)
        .is_none_or(|parsed| parsed.spec.touches.contains(&crate::commands::catalog::Part::Redraw))
}

/// Asks for the window to be drawn after a command that has it drawn ([`redraws_after`]), and after
/// any other that gave a notice: `said` is the notices' mark as it began.
fn draw_after(
    window: &crate::repaints::HomeWindow,
    args: &[String],
    said: Option<u64>,
    notices: &crate::notices::Notices,
) {
    if redraws_after(args) || Some(notices.mark()) != said {
        window.request_redraw();
    }
}

/// A command's words as the log shows them. A secret (the key given to `voxlive connect`, the
/// password given to `remote password`) and every word after it are left out; so is what follows
/// the words a row keeps (`Spec::logs`: a source's address and headers, an output's address and
/// settings, what a value is set to, a room's code), and a word of those kept that could be an
/// address or an option. A command that is no row, of a command whose rows keep words out, keeps
/// only its first word, its verb and a name. A VoxLive live display's address anywhere in the
/// words (it can start paid captions) is only its host.
pub fn shown_args(args: &[String]) -> Vec<String> {
    use crate::commands::catalog::{CATALOG, Param};
    let secret = |param: &Param| matches!(param, Param::Secret { .. });
    // A word kept after a row's own that names, never an address, a header or an option.
    let plain = |word: &str| {
        !word.is_empty() && !word.starts_with("--") && !word.contains("://") && !word.contains(['/', '@', '=', '?'])
    };
    let shown = |kept: usize| -> Vec<String> {
        let dropped = args.len() > kept;
        args.iter()
            .take(kept)
            .map(|word| without_voxlive_addresses(word))
            .chain(dropped.then(|| "…".to_owned()))
            .collect()
    };
    if args.is_empty() {
        return Vec::new();
    }
    let words = crate::commands::resolve::carried_out(args);
    match crate::commands::resolve::resolve(args) {
        // `song --library X …` and the short `screen S voxlive on|off` keep all their words.
        Some(parsed) if words.len() == args.len() => {
            let spec = parsed.spec;
            let given = match (spec.logs, spec.params.iter().position(secret)) {
                (Some(kept), _) => kept,
                (None, Some(at)) => at,
                (None, None) => return shown(args.len()),
            };
            let named = args.iter().skip(spec.words.len()).take(given).take_while(|word| plain(word)).count();
            shown(spec.words.len() + named)
        }
        Some(_) => shown(args.len()),
        None => {
            // The handler takes `sources` and `outputs` for `source` and `output`.
            let first = args[0].to_lowercase();
            let first = first.strip_suffix('s').filter(|one| ["source", "output"].contains(one)).unwrap_or(&first);
            let rows = || CATALOG.iter().filter(|spec| spec.words[0] == first);
            if !rows().any(|spec| spec.logs.is_some() || spec.params.iter().any(secret)) {
                return shown(args.len());
            }
            // Mistyped, or a word where the verb goes: the first word, the verb, and a name, but
            // never a word that could be a secret's.
            let verb =
                args.get(1).is_some_and(|word| !word.is_empty() && word.chars().all(|c| c.is_ascii_alphabetic()));
            let name = verb
                && !rows().any(|spec| spec.params.iter().any(secret))
                && args.get(2).is_some_and(|word| plain(word));
            shown(1 + usize::from(verb) + usize::from(name))
        }
    }
}

/// A word with each VoxLive live display address in it only its host. A word that is such an
/// address as `slide web` reads it (`https://` put in front of a bare name) is only the host,
/// whatever else is in it; another is looked at part by part, between spaces, quotes and
/// brackets (the words of a slide, a setting's value), and a part that starts an address that
/// is one, with the rest of the word, is the host in place of them both.
fn without_voxlive_addresses(word: &str) -> String {
    let masked = |part: &str| {
        let address = crate::service_cli::slide_web_address(part);
        crate::voxlive_web_address(&address).then(|| crate::web_host(&address).to_owned())
    };
    if let Some(host) = masked(word) {
        return host;
    }
    let between = |c: char| c.is_whitespace() || "\"'`<>()[]{}".contains(c);
    let mut shown = String::with_capacity(word.len());
    let mut start = 0;
    let ends = word.char_indices().map(|(at, c)| (at, Some(c))).chain([(word.len(), None)]);
    for (at, c) in ends {
        if c.is_none_or(between) {
            let part = &word[start..at];
            if let Some(host) = masked(part) {
                shown.push_str(&host);
            } else if part.contains("://")
                && let Some(host) = masked(&word[start..])
            {
                // An address with a quote, a bracket or a space inside it (`/x'/../listen/…`).
                shown.push_str(&host);
                return shown;
            } else {
                shown.push_str(part);
            }
            if let Some(c) = c {
                shown.push(c);
                start = at + c.len_utf8();
            }
        }
    }
    shown
}

/// The file arguments of `song import` after its presentation mode has been taken out.
pub(crate) fn song_import_paths(words: &[String]) -> (Vec<std::path::PathBuf>, sp_model::SongTextMode) {
    let mode = if words.iter().any(|w| w == "--as-written") {
        sp_model::SongTextMode::AsWritten
    } else {
        sp_model::SongTextMode::PairLanguages
    };
    let paths = words
        .iter()
        .filter(|w| {
            !matches!(
                w.as_str(),
                "--check" | "--skip" | "--replace" | "--keep-both" | "--keep-different" | "--as-written"
            )
        })
        .map(std::path::PathBuf::from)
        .collect();
    (paths, mode)
}

/// Takes `--without TITLE…` out of the words of `song import` and `song export`: the titles after it, up to
/// the next option.
fn take_without(words: &mut Vec<String>) -> Result<Vec<String>, String> {
    let Some(at) = words.iter().position(|word| word == "--without") else { return Ok(Vec::new()) };
    let end = words[at + 1..].iter().position(|word| word.starts_with("--")).map_or(words.len(), |end| at + 1 + end);
    let titles = words.drain(at..end).skip(1).collect::<Vec<_>>();
    if titles.is_empty() { Err("--without TITLE…: which songs stay out?".to_owned()) } else { Ok(titles) }
}

/// Refuses `song import`'s `--check` and `--keep-different` unless every file is a song pack: only a
/// pack can be looked at, or compared, before it comes in, and `--check` promises that nothing does.
fn only_for_packs(words: &[String], paths: &[std::path::PathBuf]) -> Result<(), String> {
    let told = ["--check", "--keep-different"].into_iter().find(|told| words.iter().any(|word| word == told));
    match (told, paths.iter().find(|path| !crate::pack::is_pack(path))) {
        (Some(told), Some(other)) => {
            let name = other.file_name().unwrap_or(other.as_os_str()).to_string_lossy();
            Err(format!("{told} is for song packs (.sppack), and {name} isn't one. Nothing was imported."))
        }
        _ => Ok(()),
    }
}

/// The app doesn't share the terminal's folder, so a file or folder a command's row takes is sent
/// as a full path. Only those: elsewhere a word that happens to match a file in the folder (a song
/// called "notes") is meant as words. A file after an option (`--to FILE`, `--in FOLDER`,
/// `--picture FILE`) is made whole from the terminal's folder whether or not it is there yet; a
/// file given in its place is made whole when it is there, as any word after the row's own may
/// be one, but those after an option that names (`--as`, `--name`, `--playlist P at N`). And a
/// source of kind `file` reads the file it is given.
fn with_full_paths(args: Vec<String>) -> Vec<String> {
    use crate::commands::catalog::Param;
    let Some(parsed) = crate::commands::resolve::resolve(&args) else { return args };
    let spec = parsed.spec;
    let whole = |word: &str| -> Option<String> {
        let here = std::env::current_dir().ok()?;
        Path::new(word).is_relative().then(|| here.join(word).to_string_lossy().into_owned())
    };
    // `source add|test NAME file FILE …`: the file made whole (it may not be there yet).
    if matches!(spec.id, "source.add" | "source.test-address")
        && args.get(3).is_some_and(|kind| kind.eq_ignore_ascii_case("file"))
    {
        let mut args = args;
        if let Some(full) = args.get(4).and_then(|word| whole(word)) {
            args[4] = full;
        }
        return args;
    }
    // The files the row takes: after an option's word, or in their place.
    let files = || spec.params.iter().map(|param| if let Param::Optional(inner) = param { *inner } else { param });
    let mut keyed: Vec<&str> = Vec::new();
    let mut placed = false;
    let mut before: Option<&Param> = None;
    for param in files() {
        if let Param::File { key, .. } = param {
            match before {
                Some(Param::Flag { word }) if word.starts_with("--") => keyed.push(word),
                _ if key.starts_with("--") => keyed.push(key),
                _ => placed = true,
            }
        }
        before = Some(param);
    }
    if keyed.is_empty() && !placed {
        return args;
    }
    let from = spec.words.len().max(2);
    let args_were = args.clone();
    let without = args.iter().position(|word| word == "--without");
    args.into_iter()
        .enumerate()
        .map(|(at, word)| {
            match Path::new(&word) {
                _ if at < from => word,
                _ if at > 0 && keyed.contains(&args_were[at - 1].as_str()) => whole(&word).unwrap_or(word),
                _ if !placed => word,
                _ if word == "--as-written" => word,
                // The titles after `--without`, up to the next option.
                _ if without.is_some_and(|start| {
                    at > start && !args_were[start + 1..=at].iter().any(|word| word.starts_with("--"))
                }) =>
                {
                    word
                }
                // The word after `--as` says how, and is never a file; nor is a name or words given
                // after an option.
                _ if at > 0
                    && matches!(
                        args_were[at - 1].as_str(),
                        "--as" | "--words" | "--theme" | "--template" | "--playlist" | "--name" | "--library"
                    ) =>
                {
                    word
                }
                // `--playlist P at N`: the place is never a file either.
                _ if at > 3
                    && args_were[at - 2] == "--playlist"
                    && word.eq_ignore_ascii_case("at")
                    && args_were.get(at + 1).is_some_and(|n| n.parse::<usize>().is_ok()) =>
                {
                    word
                }
                _ if at > 4 && args_were[at - 3] == "--playlist" && args_were[at - 1].eq_ignore_ascii_case("at") => {
                    word
                }
                // A Bible's name SoftPresenter offers is never a file (a folder called "rob" in the
                // terminal's folder is not the Russian Open Bible).
                _ if spec.words[0] == "bible" && crate::bible::offered_named(&word).is_some() => word,
                path if path.exists() => {
                    // (As the window names it: the same file named two ways is two files in the media bin.)
                    let full = path.canonicalize().map(|full| crate::convert::plain(&full));
                    full.map_or(word.clone(), |full| full.to_string_lossy().into_owned())
                }
                _ => word,
            }
        })
        .collect()
}

fn send(args: &[String]) -> Result<Reply, String> {
    send_to(socket_path, args)
}

/// Sends one request to the app listening at the socket file `at` finds, and reads its reply.
pub(crate) fn send_to(at: impl FnOnce() -> Option<PathBuf>, args: &[String]) -> Result<Reply, String> {
    send_as(at, args, None)
}

/// The same, marked as coming from an AI assistant through `sp mcp` when `mcp` is given.
pub(crate) fn send_as(
    at: impl FnOnce() -> Option<PathBuf>,
    args: &[String],
    mcp: Option<&McpCall>,
) -> Result<Reply, String> {
    send_within(at, args, mcp, None)
}

/// Asks the app running to bring its window to the front, as a start turned away by it does
/// (`one_copy`): `front --start`, waiting at most `within` for the answer, which a copy still
/// starting may be slow to give. True when it answered that it did.
pub(crate) fn ask_front(within: Duration) -> bool {
    let args = ["front".to_owned(), "--start".to_owned()];
    send_within(socket_path, &args, None, Some(within)).is_ok_and(|reply| reply.ok)
}

/// `send_as`, waiting for the reply at most `most` when it is given (else 20 seconds, and the
/// time a wait for a change asks for).
fn send_within(
    at: impl FnOnce() -> Option<PathBuf>,
    args: &[String],
    mcp: Option<&McpCall>,
    most: Option<Duration>,
) -> Result<Reply, String> {
    let request = Request { v: SENT, args: args.to_vec(), mcp: mcp.cloned(), ..Request::default() };
    send_request(at, &request, most)
}

/// Sends an assistant's dry run (`sp mcp`), as version 4: an app from before dry runs refuses it,
/// rather than carrying the command out. (It is marked a check too, which carries nothing out.)
pub(crate) fn send_dry_run(
    at: impl FnOnce() -> Option<PathBuf>,
    args: &[String],
    mcp: &McpCall,
) -> Result<Reply, String> {
    let request =
        Request { v: DRY_RUN, args: args.to_vec(), mcp: Some(mcp.clone()), dry_run: true, ..Request::default() };
    send_request(at, &request, None)
}

/// Sends a whole request (one with more than words: `if_rev`, as version 3) and reads its reply,
/// as [`send_within`] does.
fn send_request(
    at: impl FnOnce() -> Option<PathBuf>,
    request: &Request,
    most: Option<Duration>,
) -> Result<Reply, String> {
    let args = &request.args;
    let probe = serde_json::to_string(request).map_err(|e| e.to_string())?;
    if probe.len() as u64 >= MAX_REQUEST {
        return Err(format!(
            "That command is {} KB; one may be at most {} KB. Give long words in a file (song text SONG FILE).",
            probe.len() / 1024,
            MAX_REQUEST / 1024
        ));
    }
    let path = at().ok_or("Could not find where the control socket is.")?;
    let mut stream = UnixStream::connect(&path).map_err(|_| NOT_LISTENING.to_owned())?;
    crate::cli_timing::mark("connected");
    // A wait for a change is answered when it is up at the latest.
    let waiting = wait_for(args).and_then(Result::ok).map_or(Duration::ZERO, |(wait, _)| wait);
    let waiting = waiting.max(until::wait_of(args).unwrap_or_default());
    let within = most.map_or(Duration::from_secs(20) + waiting, |most| most.max(Duration::from_millis(100)));
    let _ = stream.set_read_timeout(Some(within));
    if most.is_some() {
        let _ = stream.set_write_timeout(Some(within));
    }
    let mut request = probe;
    request.push('\n');
    let sent = stream.write_all(request.as_bytes());
    if sent.is_ok() {
        crate::cli_timing::mark("request sent");
    }
    let mut line = String::new();
    let read = BufReader::new(stream).read_line(&mut line);
    // A busy listener can answer and close before the request is written.
    if let Err(problem) = sent {
        return if read.is_ok() {
            serde_json::from_str(line.trim()).map_err(|_| problem.to_string())
        } else {
            Err(problem.to_string())
        };
    }
    read.map_err(|e| {
        // Waited for as long as it could be: said as the app's own late answer is.
        if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) {
            NO_ANSWER.to_owned()
        } else {
            e.to_string()
        }
    })?;
    crate::cli_timing::mark("reply read");
    serde_json::from_str(line.trim()).map_err(|e| format!("Could not read SoftPresenter's answer: {e}"))
}

/// Whether `word` starts a command, so `softpresenter next` can be typed without `ctl`: a row's
/// first word, or a word its handler takes in its place (`prev`, `back`). Not `mcp` or `agents`,
/// which `sp` answers itself.
pub fn is_command(word: &str) -> bool {
    let word = word.to_lowercase();
    (!ANSWERED_BY_SP.contains(&word.as_str())
        && crate::commands::catalog::CATALOG.iter().any(|spec| spec.words[0] == word))
        || crate::commands::resolve::is_alias(&word)
        || GENERAL_NAMES.iter().any(|(general, _)| *general == word)
}

/// The catalog's commands `sp` answers itself, without the app (`sp mcp …`): the app takes none
/// of them. (`sp agents log` is answered by `sp` too, before the words reach here; the app takes
/// the other `agents` commands.)
const ANSWERED_BY_SP: &[&str] = &["mcp"];

/// The commands' general names and the words the app knows them by: a song is one kind of
/// presentation, so `sp presentation new` is `sp song new` and `sp presentations` is
/// `sp songs`. The command line sends the app's word, so the app, the phone page and the
/// assistants' rules know one name for each command, and `sp song …` works as it always has.
const GENERAL_NAMES: &[(&str, &str)] = &[("presentation", "song"), ("presentations", "songs")];

/// The words typed, with a command's general name turned into the app's word for it.
fn by_old_name(mut args: Vec<String>) -> Vec<String> {
    if let Some(first) = args.first_mut()
        && let Some((_, known)) = GENERAL_NAMES.iter().find(|(general, _)| first.eq_ignore_ascii_case(general))
    {
        *first = (*known).to_owned();
    }
    args
}

/// The app bundle this program is in, when it was started through a link from outside it (the
/// installed `softpresenter` command): opening the bundle names and places the app properly.
#[cfg(target_os = "macos")]
pub fn bundle_opened_through_link() -> Option<PathBuf> {
    let started_as = PathBuf::from(std::env::args_os().next()?);
    let link = std::fs::symlink_metadata(&started_as).ok().filter(|meta| meta.file_type().is_symlink());
    let started_as = match link {
        Some(_) => started_as,
        // Started by name: find it on the PATH.
        None if started_as.components().count() == 1 => {
            let path = std::env::var_os("PATH")?;
            std::env::split_paths(&path).map(|dir| dir.join(&started_as)).find(|candidate| {
                std::fs::symlink_metadata(candidate).is_ok_and(|meta| meta.file_type().is_symlink())
            })?
        }
        None => return None,
    };
    let program = std::fs::canonicalize(&started_as).ok()?;
    let bundle = program.ancestors().find(|dir| dir.extension().is_some_and(|ext| ext == "app"))?;
    Some(bundle.to_path_buf())
}

/// What `ctl help` says.
pub const HELP: &str = "\
sp COMMAND …   (the same as softpresenter COMMAND …; add --json for the reply as JSON)
sp             what is on screen; starts SoftPresenter first if it isn't running

What is going on
  status                       what is on screen, what is next, what is playing
  status --wait SECONDS [--since TOKEN]
                               the same once something changes from TOKEN (status --json gives
                               one; without it, from now), or when SECONDS (up to 30) are up
  until job N | audio|video playing|paused|stopped|at SECONDS
                               | screen SCREEN good|starting|off|trouble
                               | voxlive|timelychurch|canva|remote connected|disconnected
                               [--timeout SECONDS]  answered once it is so, or refused as timeout
                               (exit 7) when SECONDS (30 unless said, up to 60) are up
  songs | slides SONG | playlists | playlist [NAME] | media | themes | screens
  ready [PLAYLIST]             Ready for the service?: checks the screens, the sound, the disk and
                               the playlist's items, files and words, and says what to fix, or All
                               good, and what couldn't be checked. Nothing changes on the screens
  timers | messages | props | macros | audio | menu
  slides item N [in PLAYLIST]  the slides of a playlist's item N: a song, or a saved Bible passage
  slides SONG --full           every slide with its objects and looks (as slide SONG N), in one go
  playlists --rev | themes --rev
                               the same, each with its revision, as songs, screens, stage
                               layouts and song info give theirs (for --if-rev, below)

Running the show
  next | previous (or back) | first | last
  next|previous --aim ITEM [--rev REV]   as if ITEM of the playlist in front were the open item,
                               nothing picked (a remote page's); the window's own stay as they are
  next|previous [--aim ITEM [--rev REV]] --going-on
                               only while a slide is on screen; with none there, nothing starts
  go --aim ITEM [SLIDE] [--rev REV]      a slide of that item on screen (its first without
                               SLIDE), leaving the window's open item alone; REV refuses it if
                               the playlist changed since the page saw it
  words hide | words show      the words off the slide on screen, its background and media
                               kept | back on, or else the slide the last clear took off
  show-all                     the slide on screen as after its last click: all its steps at once
  pick | pick SLIDE | pick next|previous    the slide picked to go on screen next | pick
                               one of the song shown (a verse in the Bible view) | move it
  show-picked                  what Enter puts on screen: the slide picked, else the open
                               item from its first slide
  group NAME|LETTER [in SONG]  a group's first slide on screen (C for the chorus…)
  hotkey KEY                   the slide with that hot key on screen
  playlist go ITEM [SLIDE] [in PLAYLIST]   open a playlist item as a click does (and a slide
                               on screen, a passage's too; 1 shows a picture or video, or
                               plays a media playlist)
  continuous on|off            after a song's last slide, go on to the playlist's next item
  video status | video play|pause|restart | video seek SECONDS | video loop on|off | video mute on|off
  video end stop|clear|loop|next | video starts-at|ends-at here|SECONDS|reset
  video VERB … --layer media|announcements    the Announcements layer's video, or the
                               media layer's (as without it), for each VERB above: status,
                               play, pause, restart, seek, loop, mute, end, starts-at, ends-at
  video level [0-100]          every video's level, on either layer: read, or set (as VOLUME
                               under the preview and Settings › Sound set it)
  media next|previous          the next or previous picture or video behind the words
  media set ITEM scaling=fit|fill|stretch loop=on|off
  stage message TEXT | stage message clear      words for the stage screens only
  stage layouts | stage layout SCREEN LAYOUT    the stage layouts; which one a screen shows
  stage objects LAYOUT         a stage layout's objects, what each shows and where
  stage picture LAYOUT main|SCREEN|off   a picture of what an audience screen shows, live
  stage frame LAYOUT OBJECT x= y= w= h=  where one of a stage layout's objects sits
  stage layout new [NAME] | stage layout duplicate LAYOUT [as NAME]
                               the Stage editor's New (Layout N, as the first built-in one) and
                               Duplicate (a copy after it)
  stage layout delete LAYOUT   at once, as the editor's Delete; undo puts it back
  stage layout rename LAYOUT to NAME | stage layout move LAYOUT up|down|N
  test bars|grid|white|off     a test pattern on the audience screens
  test wall [SCREEN]           the wall test picture on every screen or one: its true edge,
                               middle, size and rate, for lining up an LED wall
  go SONG [SLIDE]              put a slide on screen (SONG by name or number; SLIDE from 1)
  select SONG                  show a song's slides without putting anything on screen
  clear [all|slide|media|props|messages|audio|announcements]
  audience on|off              stage on|off           identify on|off
  view service|bible|edit|themes

Layers and controls
  media show ITEM | media add FILE… | media samples | media delete ITEM --yes
  media --ids | themes --ids | media-playlist --ids   each with its id
  media copy ITEM              its file copied into the library, so it needs no drive
  media move ITEM earlier|later | media move ITEM to N
  inputs                       the video inputs to add: NDI sources, cameras, capture cards
  media input add INPUT        a tile for one, in the media bin (INPUT as inputs lists it)
  media input set ITEM to INPUT    another input for an input tile
  media input rename ITEM [to NAME]    its name (left out: its input's own)
  media input mute ITEM on|off whether its sound is heard when it is up
  backdrop                     the picture the screens show where they would be black
  backdrop set PICTURE-OR-MEDIA-NAME [--fit|--fill] [--keep|--no-keep] | backdrop clear
  media-playlist play NAME | media-playlist stop
  message show NAME | message hide [NAME]
  prop show NAME | prop hide NAME
  timer start|stop|reset NAME
  timer new NAME countdown M:SS | to HH:MM [on DAYS] | up [to M:SS]
                               (30 alone is 30 minutes; DAYS as sunday or sun,wed: on them a
                               countdown to a time of day counts by itself, each week)
  timer set NAME countdown …|to …|up … | days DAYS|off | overrun on|off | name NEW
  timer set NAME clear on|off  on: the message or prop that shows the countdown, or its box on a
                               slide, leaves the screens after zero
  timer rename OLD to NEW
  timer delete NAME
  values | value list
  value add NAME [kind=text|number|picture|record|list] [decimals=N] [grouping=on|off]
                               [prefix=…] [suffix=…] [stale=SECONDS|off] [when_stale=keep|hide|text:…]
                               [pictures=FIELD,…] [every=SECONDS|off]
  value edit NAME key=value…   the same settings, and name=NEW
  value set PATH WORDS…        PATH: NAME, NAME.FIELD, NAME.2, NAME.current.FIELD (a record or list: JSON)
  value set-many JSON          one JSON object, each key a PATH: all of them or none
  value clear PATH
  value next|prev NAME | value current NAME N
  value remove NAME
  sources | source list
  source add NAME fetch|sse|websocket|file ADDRESS [--format json|csv|xml|rss|text] [--every SECONDS]
                               [--header 'Name: value'] [--secret-header 'Name: value'] [--map FROM=TO]
                               [--on EVENT] [--into PATH] [--subscribe TEXT] [--paused] | add --json '{…}'
  source edit NAME [options] | source remove NAME | source pause|resume NAME
  source test NAME | source test NAME KIND ADDRESS [options]   (what it gives now; nothing changes)
  outputs | output list        where what is on screen is sent as it changes: OSC, a folder of
                               text files, webhooks
  output add osc HOST:PORT [--keys KEY,…|all] [--rate N] [--events NAME,…|all|none] [--paused]
  output add files FOLDER [--paused]    (at the computer only)
  output add webhook URL [--events NAME,…|all] [--paused]    (its secret is shown once)
  output set ID key=value… | output remove ID | output pause|resume ID
  output test ID               sends one sample now and says what happened
  message new NAME [WORDS] | message set NAME text=… leaves=SECONDS|never name=…
                               look=band|box|lower_third too, as the Messages tab's Look
  message delete NAME | message show --text WORDS   (words once, as Quick message)
  prop new NAME [PICTURE] | prop delete NAME
  prop rename NAME to NEW | prop duplicate NAME | prop move NAME up|down|N
  prop set NAME name=… clears=SECONDS|on|off picture=ITEM
                               the Props tab's settings: Clears itself, and a picture from
                               the media bin (undo takes a picture back)
  prop link PROP OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off [WHAT]
                               what live values change on one of a prop's objects, as slide
                               link (a prop on screen shows it at once)
  macro new NAME | macro add NAME STEP [then STEP…] | macro remove NAME N | macro delete NAME
                               steps: clear all|slide|media|props|messages|audio|announcements,
                               show|hide message NAME, show|hide prop NAME, start|stop|reset timer
                               NAME, audience on|off, song SONG, media ITEM, announce SONG|media
                               ITEM|media-playlist NAME, canva sync, version NAME [keep]|usual
  macro step NAME N STEP       step N does STEP instead, at the same point
  macro move NAME N to M       step N becomes step M
  macro startup NAME on|off    run it when SoftPresenter opens, or not
  macro run NAME
  announce SONG [--slide N] | announce media ITEM | announce stop
                               goes round by itself until announce stop, or a slide goes on screen
  announce media-playlist NAME [--from ITEM]
                               the same of a media playlist, from its first item or the one named
  audio play TRACK | audio pause [on|off] | audio stop | audio volume 0-100 | audio mute on|off
  audio next|previous | audio shuffle on|off | audio through on|off | audio crossfade SECONDS
  audio loop on|off            after the last track, the first again (Play through off: the same one)
  audio seek TIME              go to 1:23, 83 (seconds), +15 or -15 in the track playing or paused
  audio add FILE… [to PLAYLIST] | audio playlists | audio playlist new NAME | delete NAME
  audio playlist use NAME | audio playlist rename NAME to NEW
                               the playlist the Audio tab shows (where Add puts tracks); its name
  audio track move TRACK to N | audio track rename TRACK to NAME | audio track remove TRACK
                               a track of the playlist the Audio tab shows (removed: the sound file stays)
  media-playlist new NAME | media-playlist add ITEM… to NAME | remove ITEM… from NAME
  media-playlist items NAME    what is in it, what is off and how long each item is shown
  media-playlist off ITEM… in NAME | media-playlist on ITEM… in NAME
                               an item switched off is passed over when the playlist plays
  media-playlist seconds NAME N|usual           how long it shows each picture (usual: 8)
  media-playlist item-seconds ITEM… in NAME N|usual   a picture's or video's own time in it
  media-playlist announce NAME on|off
                               whether it always plays on the Announcements layer
  media-playlist follow NAME FOLDER|off | media-playlist delete NAME --yes
  voxlive                      whether VoxLive is connected, and how many screens it has
  voxlive screens              the church's VoxLive screens
  voxlive connect              connect with an API key read from the standard input
                               (paste it, or pipe it in; never as an argument)
  voxlive show N|NAME          that VoxLive screen's captions on screen, in place of a verse
  voxlive look N|NAME [setting=value …]   a screen's look, or settings of it saved to VoxLive
  voxlive refresh | voxlive disconnect --yes      find the screens again | forget the key
  voxlive retry                read the key kept on this computer again, when it couldn't be
                               read (the computer may ask first)
  canva | canva status         Canva Sync: signed in or not, the presentation and its divider
                               page, a sync under way, the last video made
  canva sync [--wait]          fetch a fresh announcements video from Canva now (a background
                               job: add --wait to wait for it, which takes minutes)
  canva stop                   stop the sign-in or sync under way (the video in the media bin
                               stays as it was)
  canva connect                sign in, with the integration's client ID and secret read from
                               the standard input on one line (Canva's page opens in the browser)
  canva import                 take over the old sync script's sign-in on this computer
  canva presentation LINK | canva pages | canva divider N      the presentation, its pages, and
                               the divider page (the pages above it go in the video)
  canva disconnect --yes       forget the sign-in on this computer
  canva retry                  read the sign-in kept on this computer again, when the computer
                               wouldn't let SoftPresenter read it (it may ask first)
  timelychurch                 whether TimelyChurch is connected, to which church, and when it
                               last checked
  timelychurch connect         connect with a pairing code read from the standard input (made in
                               TimelyChurch under Worship › Setlists › Devices; never as an argument)
  timelychurch check | timelychurch services | timelychurch newer     check for changes now |
                               the playlists made from its services | what is waiting
  timelychurch use-newer SONG|PLAYLIST | timelychurch keep-mine SONG   take TimelyChurch's newer
                               version | keep yours
  timelychurch disconnect --yes    forget the connection on this computer
  mixer | mixer status         the sound desk (an Allen & Heath CQ): who holds its one control
                               connection, and each channel's mute and level as last read
  mixer connect [ADDRESS[:PORT]]   hold the desk's control connection, now and at each start (no
                               other program can hold it meanwhile); every mute and level is read
                               before anything is sent
  mixer disconnect --yes       let the desk's connection go, and stay off (its address is kept)
  mixer mute STRIP… | mixer unmute STRIP…    one channel or several, sent together or not at
                               all (a STRIP: 1–16 or ch1, st1, usb, bt, fx1, main, out1, mg1,
                               dca1, or a name given with mixer name)
  mixer toggle STRIP           the other way round, for a mute that has been read
  mixer level STRIP [main|outN|fxN] DB|up|down|off      a level, never above the ceiling
  mixer pan STRIP main|outN left|right|centre|-100..100
  mixer softkey N [tap|press|release] | mixer scene N --yes
  mixer allow mutes|levels|pan|softkeys|scenes|masters on|off   what may be sent to the desk
                               at all (each is off until turned on)
  mixer ceiling [DB]           the highest level ever sent to the desk (0 dB unless set)
  mixer automation on|off      whether rules may mute and unmute by themselves (kept)
  mixer follow                 the follow rule: which camera opens which mics
  mixer follow INPUT unmute CHANNEL… [mute CHANNEL…]    when the switcher's INPUT goes on
                               program, unmute these channels and mute those
  mixer follow INPUT off | mixer follow clear    take a camera's row away | all of them
  mixer name STRIP [NAME]      a strip's name, as buttons and pages show it
  mixer link | mixer link STRIP [off]    the stereo-linked pairs, set to match the desk
                               (it can't be asked): mixer link 7 for ch7+8, out1 for out1+2
  atem | atem status           the video switcher (a Blackmagic ATEM): what is on program and
                               preview, its keyers, and whether it streams and records
  atem connect ADDRESS         connect to it, now and at each start; it is only read unless a
                               kind of action is allowed
  atem off | atem on           connect to nothing (its address is kept) | connect again
  atem disconnect              disconnect and forget its address
  atem check                   whether its video standard and keyer suit our fill and key
  atem allow SWITCH…|all | atem forbid SWITCH…|all     which kinds of action may be sent
  atem keyer [N] fill INPUT key INPUT [straight]        where our fill and key go
  atem cut | atem auto [me N]  preview to program, at once | with the transition; each
                               action is sent only while its kind is allowed
  atem program|preview INPUT [me N]    an input on program | on preview, by number or name
  atem dsk [N] on|off|auto     a downstream keyer on or off air | with its transition
  atem dsk [N] tie on|off      whether the keyer goes with the next transition
  atem dsk [N] fill|key INPUT  where the keyer's fill | key comes from
  atem dsk [N] premultiplied on|off    whether the keyer's key is premultiplied
  atem usk [N] on|off [me N]   an upstream keyer on or off air
  atem macro run NAME|NUMBER | atem macro stop    run one of its macros | stop it
  atem label INPUT NAME [short ABCD]    an input's name on the switcher, and its short one
  atem stream start|stop | atem record start|stop    start or stop streaming | recording
  atem audio | atem audio INPUT on|off|afv
                               each input's sound in the switcher's mixer | an input's sound
                               on, off or following the video (AFV), by number or name
  deck | deck list             the Stream Decks plugged into this computer (those left alone
                               too), and every page's keys with what each does
  deck page next|previous|NUMBER|NAME    turn the decks' page
  deck set PAGE KEY LABEL… [--color #RRGGBB] [--on prop NAME|item N] [--do COMMAND… [--then COMMAND…]] [--when-on COMMAND…]
                               a key's words, its colour, what lights it and what a press does
                               (and does while it is lit); the first key set makes the pages
                               your own, and a page one past the last is a new page
  deck set PAGE KEY LABEL… --picture PICTURE    a key with a picture (at the computer only)
  deck clear PAGE KEY | deck clear    empty a key | the pages built from the show again
  deck brightness PERCENT      how bright the keys are, 0 to 100
  deck on [SERIAL] | deck off [SERIAL]    use a deck | leave it alone, for another program such
                               as Companion (kept; the serial may be left out with one deck)
  bible REFERENCE [--show]     look a passage up (and put its first verse on screen)
  bible REFERENCE --show --expect MARK
                               the same, only while it is read as bible text --json read it
  bible REFERENCE --add [to PLAYLIST]
                               look it up and put it in a playlist, with the page's rows
                               and options, as Add to does
  bible text REFERENCE         a passage's verses in the page's translations, leaving the page
                               as it is
  bible search WORDS           verses with those words, in the first translation
  bible rows [BIBLE…]          the translations shown (KJV RST …), first to last
  bible options [verses=on|off break=on|off translation=on|off reference=verse|passage|last|none]
  bible history                the passages looked up
  bible view [page|slides]     the chapter as a page to read, or the passage's slides
  bible books [keypad|lists]   the books as a keypad, or as lists
  bible language [auto|en|ru|uk|de|es] the language the operator reads the page in (never the slides)
  bibles | bible install NAME|FILE | bible remove NAME --yes

Presentations (songs among them), libraries and playlists
  presentation … | presentations   every `song …` command and `songs` by the general name: a song
                               is a presentation with words to sing (`song …` works as before)
  song new TITLE [FILE.txt]    a new presentation, its words from a song text file
  song new TITLE --words TEXT  a new presentation, its words given as song text (one word, quoted)
  song new TITLE --blank       a new presentation of one blank slide
  song new TITLE … [--theme THEME] [--blank --template TEMPLATE] [--playlist PLAYLIST [at N]]
                               New Presentation's theme and blank slide's template, and a playlist it goes into
                               (at its end, or at N)
  song import FILE… | FOLDER…  import songs (text, lyric, ChordPro, rich text, Word, .pro,
                               .proBundle, OpenLyrics .xml); a folder becomes a library of its name
                               --as-written keeps the written layout without pairing languages
  song import FILE… [--playlist PLAYLIST [at N]] [--name NAME] [--theme THEME]
                               into a playlist too (at its end, or songs at N); slides made from a
                               presentation file, a PDF or a folder of pictures take New
                               Presentation's name (one file) and theme
  songs report [--from DATE] [--to DATE] [--csv]
                               show song use totals for inclusive dates (YYYY-MM-DD)
  songs find [--in FOLDER]…    look for songbooks, libraries and song files on this computer
                               (Documents, Downloads, Desktop, SoftProjector's folder, and
                               each FOLDER), as Settings › Song files does: lists each,
                               numbered, with its songs new and already here. Nothing comes in
  songs find --import N…|NAME [--library NAME…] [--playlists]
                               bring in the new songs of those numbered (or the one named),
                               each into a library of its name; songs already here stay out;
                               --library takes only the libraries named, of one with several;
                               --playlists brings all their playlists too, as new playlists
  songs find --report [N] [--names]
                               what the last import brought, what to look at in it and what
                               stayed behind, and why (N: 2 for the one before, 5 at most);
                               --names lists the songs too
  songs find --undo [N]        take that import back: its songs nobody changed or used since,
                               never one on the screens; the others stay and are named, and so
                               do pictures and videos. sp redo puts them back
  libraries                    the libraries, with how many songs each has
  library NAME                 list a library's songs
  library open NAME | all      show a library's songs, or all songs
  song delete SONG --yes
  playlist open NAME
  playlist add SONG [at N] [to PLAYLIST]        (VoxLive names the VoxLive item)
  playlist new NAME | playlist rename OLD to NEW | playlist delete NAME
  playlist remove ITEM [from PLAYLIST]          (ITEM by number, title or uid)
  playlist move ITEM to N [in PLAYLIST]         (several: 1,3,5 or 2-4, moved together)
  playlist move NAME|NUMBER PLACE|up|down
  playlist header TEXT [at N] [in PLAYLIST]
  playlist media ITEM [at N] [in PLAYLIST]      a picture or video from the media bin
  playlist media-playlist NAME [at N] [in PLAYLIST]   a media playlist, to play round
  playlist placeholder NAME [at N] [in PLAYLIST]      a place kept for something to come
  playlist passage REFERENCE [at N] [in PLAYLIST]     a Bible passage, as bible --add keeps it,
                               leaving the Bible page as it is
  playlist fill PLACEHOLDER with SONG | with media ITEM [in PLAYLIST]
  library new NAME | library rename OLD to NEW | library delete NAME (songs stay)
  playlist list | library list
  library move NAME|NUMBER PLACE|up|down
  library add SONG… to LIBRARY | library remove SONG… from LIBRARY
  library tidy [--apply] [--keep-numbers] [--titles-from FOLDER]   put songs' titles and words right,
                               as an import does (lists every change; --apply makes them, keeping a
                               copy of each file; FOLDER: where they were imported from, to name
                               them after their files)
  song rename SONG to TITLE | song duplicate SONG [as TITLE] [--playlist P [at N]]
  song theme SONG THEME|main | song transition SONG KIND [DIRECTION] [SECONDS] | none
  song info SONG [artist=… author=… publisher=… year=… ccli=…]
  song words SONG TEXT         Edit Words' Done: the song's words replaced by song text in one word
                               (quoted, line breaks and all; 32 KB at most)
  song loop SONG on|off        Loop to First Slide: Next on its last slide goes back to the first
  song steps SONG as-made|at-once  its slides' parts come one click at a time, as made | all of
                               a slide is there from the start; what leaves at a click still does
  search WORDS [--limit N]     songs with those words in their title or slides; with a limit, the
                               N best, as the find box finds them
  song arrangements SONG | song arrangement SONG use NAME|none
  song arrangement SONG set NAME GROUP… | song arrangement SONG delete NAME
  song arrangement SONG chorus-after   sing the chorus after each verse (made or brought up to
                               date, and used), as the arrangement menu's Chorus After Each Verse

Song catalog (free songs from Worship Leader App, kept apart from the library)
  catalog                      the languages downloaded: songs, sizes, when fetched and checked
  catalog search WORDS [--limit N]   songs of the catalog with those words in their title or
                               first lines (not the ones already in the library), with keys
  catalog list LANG [FROM [COUNT]]   a language's songs in title order
  catalog add KEY [--second LANG]    put a song in the library (the library Worship Leader App),
                               with its version in LANG under its words; KEY may be its start
  catalog newer                songs of the library with a newer version waiting, or dropped
  catalog use-newer SONG | catalog keep-mine SONG   take the newer version (Undo brings yours
                               back), or keep yours and not be offered it again
  catalog download LANG | catalog check | catalog remove LANG --yes
                               fetch a language (a job: --wait waits), ask the source now
                               whether the ones here changed, or take a language off this computer
  catalog sizes [LANG…] [--ask]      songs, download size and room on disk, per language

Free songbooks (shared by churches, downloaded from the page that shares them when installed)
  songbooks                    every one offered: language, songs, size, installed or not
  songbook install NAME        download one and bring its songs into the library, in a library
                               of its own (a job: --wait waits); NAME as songbooks lists it
  songbook remove NAME --yes   take its songs back out (to the Trash), but those you changed
                               and those a playlist or another library uses, which stay as yours

Themes
  themes | theme templates THEME | theme main THEME
  theme duplicate THEME [as NAME] | theme rename THEME to NAME | theme delete THEME --yes
  theme box THEME TEMPLATE BOX key=value…   a template box's look (slide style keys) and place
                               (x= y= w= h=); quote names with spaces
  theme template THEME TEMPLATE for=songs|bible|both|none
  theme template add THEME [after TEMPLATE] [in VERSION] [as NAME]
                               the Theme Editor's Add: a template with the main box of the one
                               it follows (the last if none is named), in a version with in
  theme template duplicate THEME TEMPLATE [in VERSION] [as NAME|to VERSION]
                               a copy after it; to VERSION, a copy of a usual template in that
                               version, as the version's Add a Copy Of
  theme template delete THEME TEMPLATE [in VERSION]
                               at once, as the editor's Delete; undo puts it back (a version's
                               last template takes the version with it)
  theme template rename THEME TEMPLATE [in VERSION] to NAME
  theme template move THEME TEMPLATE [in VERSION] up|down|N
  theme link THEME TEMPLATE OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off [WHAT]
                               what live values change on one of a template's own objects (its
                               shapes, pictures and text, not the boxes for a slide's words), as
                               slide link
  version list                 the theme versions (other templates for a moment in the service,
                               such as the offering), the themes that have each, and the one on
  version add NAME to THEME [from TEMPLATE…]
                               give a theme a version, starting from copies of its templates
                               (its song templates if none are named); the name another theme's
                               version has makes it that version, so the screens switch together
  version rename OLD NEW | version remove NAME from THEME
  version use NAME [--keep] | version off
                               every screen whose theme has it in that version, until the next
                               item goes on screen (with --keep, until switched back); off is
                               the usual look. With nothing on screen it waits for the next item
  version keep on|off          the version on stays after the next item, until switched back
  playlist item N show-with NAME|usual [--keep] [in PLAYLIST]
                               a song or passage of a playlist goes on screen in that version
                               (the song itself doesn't change)
  song text SONG [FILE]        the song as song text, or its words replaced from a file (its
                               slides keep their looks, labels and notes)
  song reload [SONG [--now]]   read songs again from their files, if changed outside the app
                               (all of them, and songs put in the Songs folder, with no SONG);
                               one on screen or being edited waits unless --now
  song keep SONG               save SoftPresenter's version over a file changed outside it
  song export SONG… [--playlist NAME] --to FILE.sppack [--no-videos] [--without SONG…]
                               a song pack of the songs (and the playlist), with the themes
                               they set, their pictures and videos, to open on another computer;
                               --without leaves songs out of it, and out of its playlist
  song import FILE.sppack [--check|--skip|--replace|--keep-both|--keep-different] [--without SONG…]
                               a song pack's songs; ones already here are skipped unless told
                               (--check only says what is new, different and missing here;
                               --keep-different keeps both of those that are different;
                               --without leaves songs out, by title)
                               (a pack with videos goes on in the background: add --wait to
                               wait for it, or ask with job N)
  song import FILE.pptx [--as slides|pictures]
                               a presentation as editable slides (read from the file, the usual
                               way for .pptx), or as pictures of its slides (exact look; needs an
                               app on this computer that opens it)

Changing a slide (each change is saved, can be undone, and shows on screen at once)
  slide SONG N [--json]        the slide's objects: words, place and look (* = the slide's own)
  slide item N SLIDE [in PLAYLIST]   the same for a slide of a playlist's item N
  slide text SONG N [OBJECT] WORDS
                               an object's words (\\n starts a new line); OBJECT is a number,
                               name or role, the main text if left out
  slide style SONG N|all [OBJECT] key=value…
                               an object's look: size=90 font=… weight=bold italic=on
                               color=#ffffff align=center …; key=reset, or reset alone, for the
                               theme's look; `slide style keys` lists them all
  slide frame SONG N|all OBJECT x= y= w= h=
                               where an object sits, in the slide's pixels (reset: the theme's)
  slide add SONG [after N] [group NAME] WORDS   a new slide (at the end unless after N)
  slide add SONG [after N] [group NAME] --blank | --media ITEM
                               a new slide with no words: empty, laid out like the one before it, or showing a
                               media bin item (Add to … as a Slide)
  slide delete SONG N | slide duplicate SONG N | slide move SONG N to M
                               N: one slide, or several (1,3,5, 2-4 or #IDs) as one undo step
  slide group SONG N NAME      slide N starts a group of that name (or renames its group)
  slide label SONG N LABEL|none | slide notes SONG N TEXT|none
  slide enable SONG N | slide disable SONG N     (a disabled slide is passed over)
  slide checked SONG N         take the tag off a slide that came in from a presentation needing a look
  slide hotkey SONG N KEY|none | slide transition SONG N KIND [DIRECTION] [SECONDS] | none
  slide go-next SONG N SECONDS|none   on to the next slide by itself after so long (on the
                               Announcements layer, how long the slide is shown)
  slide template SONG N TEMPLATE|auto | slide media SONG N MEDIA-ITEM|none
  slide macro SONG N MACRO|none | slide timer SONG N TIMER|none
                               a macro the slide runs, or a timer it starts, when it goes on
                               screen (MACRO off, TIMER off: only that one is taken off)
  slide web SONG N URL|off     a live web page on the slide (a box filling it, behind the
                               words, if it has none)
  slide link SONG N|all OBJECT fields | picture PATH | fill PATH [/ PATH] | show-when PATH | off [WHAT]
                               what live values change on an object: a text box's {value.part}
                               fields, a picture's picture, how much of a shape is drawn (a
                               progress bar: raised / goal), whether it shows at all

  Put a song name with spaces in quotes: slide style \"Blessed Assurance\" all size=90

Objects on a slide, a prop, a template or a stage layout (each change is one step for undo)
  object list TARGET           its objects from the bottom up, each with its number, name,
                               kind, box and #ID; TARGET is slide SONG N, prop PROP,
                               template THEME TEMPLATE or stage LAYOUT
  object info TARGET OBJECT    one object and every setting it keeps; OBJECT is its number,
                               name, role or #ID (quoted: \"#3f2a\")
  object keys                  the settings object set and object add take
  object add TARGET KIND [WHAT] [key=value…]
                               an object, as the editor's Add menu makes it: text [WORDS],
                               shape [SHAPE], media ITEM (from the media bin), web URL (at the
                               computer only), ndi [SOURCE], airplay or linked WHAT (Clock…)
  object set TARGET OBJECT key=value…
                               an object's box, words and look, shape, media, web page (url=,
                               at the computer only), NDI source and builds, as the inspector
                               sets them
  object delete TARGET OBJECT | object duplicate TARGET OBJECT
  object order TARGET OBJECT front|forward|backward|bottom|N
                               the editor's Bring to Front, Bring Forward, Send Backward, Send
                               to Back, or number N from the bottom
  object rename TARGET OBJECT NAME
  object hide TARGET OBJECT [on|off] | object lock TARGET OBJECT [on|off]
  object builds TARGET         how each object of a slide or a prop comes on and goes off,
                               and the order clicks of Next set them going
  object build TARGET OBJECT in|out [none|dissolve|fly|zoom] [key=value…]
                               how an object of a slide or a prop comes on or goes off, as the
                               Animation tab sets it: side=left|right|top|bottom seconds=0-10
                               delay=0-30 start=slide|click paragraphs=on|off

Screens and settings
  screens                      each screen and what it is doing
  displays                     the displays connected now (names for screen add … on display)
  decklink                     the DeckLink outputs, their formats and keying (numbered)
  screen add audience|stage NAME [on display NAME|window|ndi NAME|decklink NAME|automatic]
  screen set SCREEN key=value… name= output=display:NAME|window|ndi:NAME|decklink:NAME|
                               automatic|off mode=FORMAT (a DeckLink output's: 1080i59.94…)
                               keyer=off|external|internal (a DeckLink card's keyer: keyed,
                               see-through and premultiplied unless alpha= says; off, solid)
                               kind=audience|stage layers=slides,media,… color=#RRGGBB
                               edges=L,T,R,B theme=THEME|main layout=STAGE-LAYOUT
                               part=WIDE,HIGH,LEFT,TOP|on|off (only that part of its display,
                               in the display's pixels; the rest is black)
                               picture=whole|fill keep=top|middle|bottom|left|right (a screen
                               of another shape: the whole slide, or filled, and what is kept)
                               background=solid|see-through alpha=straight|premultiplied
                               key=SCREEN|none (shows that screen's key: white where solid)
                               sound=on|off (an NDI screen sends what the app plays; on)
                               rate=29.97|30|59.94|60|25|50 (an NDI screen's pictures a second)
                               voxlive=on|off (off: nothing in place of VoxLive's captions)
                               on=on|off (its switch: off, it keeps where it goes)
  screen SCREEN voxlive on|off the same, the short way
  screen delete SCREEN --yes
  settings                     the choices kept between runs
  groups                       each group's colour, and the letter key that jumps to it
  settings set key=value…      transition=KIND[:SECONDS] media_transition=… copyright=never|first|
                               last|every ccli_licence=TEXT continuous=on|off
                               end_mark=on|off (a mark under a song's last slide as sung)
                               end_look_mark=star|dash|degree|bullet|dot|small-square|square
                               end_look_size=40-160 end_look_colour=words|#RRGGBB
                               end_look_place=under|bottom end_look_under=each|last (the main
                               theme's end mark look) church_languages=ru,en (top first)
                               a transition that moves takes a DIRECTION: from-left, from-right,
                               from-top or from-bottom (transition=push:0.6:from-left)
                               view=grid|words|table slide_size=small|medium|large columns=2-7
                               language=auto|en|es|ru|uk|de (the app's own words)
                               interface_size=auto|80|90|100|125|150|175 (how large the windows
                               draw everything, in %)
                               room_name=NAME (on a screens-only copy's waiting screen)
                               keys_on_buttons=on|off (a tag beside each button with its key)
                               live_edit=on|off (the Edit view's Live Edit: a change to a slide
                               on screen shows there at once; off at every start)
                               start_at_login=on|off (the computer opens SoftPresenter when
                               someone signs in; at the computer only)
  keys                         every show key and what it does, the key layout and the click
  keys set KEY ACTION          what a key does: keys set esc clear_slide, stage_layout NAME
                               or run_macro NAME (keys lists the keys and the actions)
  keys add KEY | keys remove KEY    a key into the list, doing nothing until set | a key added,
                               out of it
  keys reset                   every key back to the layout's, and the keys added out
  keys layout standard|alternative    the key layout: every row does what it says
  keys click one|double        what puts a slide on screen with the pointer
  ndi status                   NDI on this computer, as Settings › Integrations says it
  view words [SONG]            Edit Words: a song's words as text to change (view reflow too)
  help COMMAND                 the help for one command

Undo
  undo                         undo the last change to a song, whatever the window shows
  redo                         do it again

Everything on the menu bar
  menu                         list the menu items
  menu ITEM                    choose one, as a click on it does

The window
  front                        bring it to the front, restored if it was minimised, as starting
                               SoftPresenter again while it runs does (a quiet copy's stays behind)

Updates (asked only when told to; closed to remote pages and AI assistants)
  update [status]              what the last check found, and when
  update check                 ask now whether there is a newer version, and wait for the answer:
                               the newest, or the newer version and its download page
  update install               put the version ready in and start again, as Update and Restart
                               does (refused while anything is on the screens)
  update agree [on|off]        say yes to the version ready, so it goes in at quit (Update When
                               I Quit), or take the yes back (off: Don't Update)
  update cancel                stop the download under way and delete what came down
  update daily on|off          check for a newer version once a day by itself, or only when
                               asked (Check once a day; not in a development build)
  update copies                the copies of the songs and settings made before updates, numbered
  update put-back N --yes      put copy N back and start again; everything as it is now is copied
                               first (refused while anything is on the screens)
  update go-back --yes         put the version before this one back in and start again; the songs
                               and settings stay (refused while anything is on the screens)

Notices (the list under the status button)
  notices                      the entries: information, trouble and questions, each with its
                               number, time and, for a question, the answers it takes
  notices answer N ANSWER      answer question N with one of its answers (outside:reload,
                               outside:keep, mirror:allow, mirror:deny, drop:add,
                               drop:library, copies:copy, copies:leave), as its button does;
                               keychain:try-again is the
                               Try Again on the entry about saved sign-ins, camera:settings
                               Open Camera Settings, and agent:allow or agent:deny an AI
                               assistant's question (at the computer)
  notices seen | notices clear mark every entry seen, as closing the list does | Clear All
                               (a question stays until it is answered)

Anonymous reports (Settings › About)
  reports                      whether they are on, and how many have gone this run
  reports show                 the next regular report, as it stands now
  reports on | reports off     switch them (off stops at once and deletes what was waiting)
  reports reset-id             a new random anonymous id

Remote Control (a web page on the church's network that runs the show)
  remote [status]              on or off, the address to open, where it listens, the
                               certificate's fingerprint, a pairing open, the pages connected
                               and the devices remembered (a paired one with its role)
  remote on | remote off       listen, or stop (every page's connection closes)
  remote password              set the password, read from the standard input (unshown when
                               typed); every device remembered is forgotten
  remote port N                the port (1024 up; 4316 unless changed)
  remote listen this-computer  listen on this computer only, for a remote that runs on it: no
                               other device can connect (kept; the pages connected are closed)
  remote listen network        listen on every network this computer is on (as it comes)
  remote forget ID|all         forget a device: it signs in again, and its pages close now
  remote disconnect N          close page N's connection, using the page number listed under
                               Pages connected in sp remote (its device stays remembered)
  remote certificate new       a new certificate with a new key: devices see a new fingerprint,
                               and the browser's warning, again
  remote pair [--editing]      a one-time code, for two minutes, a program types in to run the
                               show without the password (--editing: and edit, as a page may)
  remote pair --read           the same, for a program that only reads (an overlay, a dashboard)
  remote pair --main           at a SoftPresenter Room box: a one-time code and the key check
                               for a main computer to type in sp room attach
  remote pair off              close the pairing open
  remote overlays [status]     where the overlay pages for a streaming program are, on this
                               computer and over Remote Control, and how many read now
  remote overlays on | remote overlays off
                               their own listener: plain HTTP on 127.0.0.1 only, for a program
                               on this computer, with no password (kept; off unless switched on)
  remote overlays port N       the listener's port (1024 up; 4317 unless changed)
  remote overlays pair         a one-time code, for two minutes, for a browser source on
                               another computer to type in its page; it only reads
  remote overlays pair off     close the overlay's pairing
  remote overlays logo FILE    the corner mark's picture: a PNG, JPEG or WebP of 2 MB at most
  remote overlays logo off     take the corner mark's picture away
  remote overlays custom       where your own overlay pages go, and those there, with addresses
  remote overlays custom example
                               write an example page there to start from (never over a file)

Rooms (SoftPresenter Room boxes this computer drives, slides only for now)
  room [list]                  each room attached: connected or not, what it last applied
  room attach ADDRESS:PORT --code NNNNNN --check XXXX-XXXX-XXXX-XXXX
                               attach a box once, with the code and key check it shows; it
                               follows this computer's screens whenever both are on
  room release NAME            let go of a room: it keeps its picture and its phone may run it;
                               no link is made again, even after a restart, until room take
  room take NAME               take control of a room let go: it follows this computer again
  room detach NAME             let a room go; the box forgets this computer if it is connected
  room main [disconnect|connect]
                               at a box: its main computer; the admin disconnects the box from
                               it (it stays paired, and is let in no more) or lets it follow again

AirPlay (an iPhone, iPad or Mac shows its screen in a box on a slide; unofficial)
  mirror [status]              on or off, the name devices see, who is showing a screen, who
                               is waiting for an answer
  mirror on | mirror off       start receiving, or stop (off until switched on)
  mirror name NAME             the name devices see
  mirror ask on|off            ask before each device is let in (on unless changed)
  mirror allow [ID] | mirror deny [ID]   answer a device that is waiting
  mirror stop                  end the screen being shown now

AI assistants (docs/mcp.md; sp answers mcp and agents log itself, without the app)
  mcp                          the MCP server an assistant starts; not for typing
  mcp status                   the two switches, and whether each assistant app found here has
                               SoftPresenter (Claude Desktop, Claude Code, ChatGPT / Codex,
                               Cursor, VS Code / GitHub Copilot, Antigravity, Grok Build)
  mcp connect APP [--replace]  add SoftPresenter to an app, as the card's Add does: desktop, code,
                               chatgpt, cursor, copilot, antigravity or grok (--replace points an
                               entry that starts another program at this copy)
  mcp disconnect APP           take it out again
  agents log [--last N] [--json]
                               what assistants changed, and what they were refused, from
                               agent-actions.jsonl in the data folder (the last 20 unless N)
  agents [status]              the level, Hold, the assistant sessions now, and whose changes
                               the history keeps
  agents hold on|off           refuse assistants' commands that change what people see (go,
                               next, clear, an edit to what is up) or delete, or not
  agents live-lock on|off      ask in the window before each assistant's change that Hold
                               refuses (go, next, clear, delete, an edit to what is up), or not
  agents stop                  what Stop assistants does: full control ends for every assistant
  agents undo SESSION          take back one session's changes (its id, or the start of it),
                               newest first, as far as nobody changed the same things since

Names can be typed in part (\"amazing\" finds \"Amazing Grace\"); a name that fits several
things lists them instead of guessing. Numbers are as the lists show them, from 1. A thing can
also be named by its id, as the JSON replies give it, or by # and its start (\"#3f2a\", put in
quotes in a shell). Items of a playlist, slides and media bin items to remove, delete, move or
duplicate can be several at once: 1,3,5, 2-4 or several #IDs, found before anything changes.

A change sent with --if-rev KIND:ID=REV (KIND song, playlist, theme, screen or layout; a
playlist by its name) is done only while that thing is at the revision REV a list gave; else it
is refused as changed (exit 5), and nothing is done.

sp --dry-run COMMAND only checks a command: the reply says whether it may be sent and whether
what it names is there (refused as the command would be), and nothing is done.
";

/// Takes the oldest jobs that have ended out of `jobs` while there are more than 50, and gives their
/// numbers. One still going stays, however many there are: somebody may be waiting for it.
pub(crate) fn forget_ended<T>(jobs: &mut Vec<(u64, Option<T>)>) -> Vec<u64> {
    const KEPT: usize = 50;
    let mut gone = Vec::new();
    while jobs.len() > KEPT
        && let Some(at) = jobs.iter().position(|(_, how)| how.is_some())
    {
        gone.push(jobs.remove(at).0);
    }
    gone
}

/// An import's reply, with the jobs of the slides still being made: `sp job N` says how each went,
/// and with `--wait` `sp` waits for all of them. `came_in`: whether anything came in at once.
fn with_deck_jobs(mut text: String, mut data: serde_json::Value, jobs: &[u64], came_in: bool, run: &str) -> Reply {
    // (A file named twice has one job.)
    let mut each: Vec<u64> = Vec::new();
    for job in jobs {
        if !each.contains(job) {
            each.push(*job);
        }
    }
    if !each.is_empty() {
        data["jobs"] = serde_json::json!(each);
        data["run"] = serde_json::json!(run);
        data["so_far"] = serde_json::json!({ "ok": came_in, "text": text });
        text.push_str(&match each.as_slice() {
            [job] => format!(" (job {job}; sp job {job} says how it went)"),
            many => {
                let numbers = many.iter().map(u64::to_string).collect::<Vec<_>>().join(", ");
                format!(" (jobs {numbers}; sp job N says how each went)")
            }
        });
    }
    Reply::with(text, data)
}

/// `job N`'s reply: how the job went, that it is still going, or that this run has no such job.
/// Each carries the job's number and the run's word (`run`), so a job of an earlier run, whose
/// number this run has given again, can be told from this run's; `done` is there only when the
/// job is this run's.
fn job_reply(job: u64, kept: Option<&Option<Result<String, String>>>, run: &str) -> Reply {
    let facts = |done: Option<bool>| match done {
        Some(done) => serde_json::json!({"job": job, "run": run, "done": done}),
        None => serde_json::json!({"job": job, "run": run}),
    };
    match kept {
        None => Reply { data: facts(None), ..Reply::refused(Code::NotFound, format!("There is no job {job}.")) },
        Some(None) => Reply::with(format!("Job {job} is still going."), facts(Some(false))),
        Some(Some(Ok(said))) => Reply::with(said.clone(), facts(Some(true))),
        Some(Some(Err(problem))) => Reply { data: facts(Some(true)), ..Reply::failed(problem.clone()) },
    }
}

/// A job's reply for a page or an assistant whose kind of caller didn't start it: whether it is done, and well or
/// not, without its words. Those may name files and folders of the computer (`songs find`, a song
/// pack, a Bible's file), which are never read from outside.
fn without_words(job: u64, reply: Reply) -> Reply {
    if reply.data["done"] != serde_json::json!(true) {
        return reply;
    }
    let text = if reply.ok {
        format!("Job {job} is done.")
    } else {
        format!("Job {job} didn't finish. It was started elsewhere: SoftPresenter's window says why.")
    };
    Reply { text, ..reply }
}

/// The media bin item a command names: by its id (what the remote page sends, since the item's
/// number changes whenever the bin is put in another order, and the page's list can be a moment
/// behind), else by its number or name as [`find`] takes them.
pub(crate) fn find_media(bin: &[sp_model::MediaItem], typed: &str) -> Result<usize, String> {
    let ids: Vec<sp_model::Uuid> = bin.iter().map(|item| item.id).collect();
    // A whole id is one of these, or of one deleted since it was read.
    if let Some(crate::commands::ids::IdTyped::Whole(id)) = crate::commands::ids::id_typed(typed)
        && !ids.contains(&id)
    {
        let gone = "That picture or video is no longer in the media bin.".to_owned();
        note_refusal(&gone, Code::NotFound, serde_json::json!({"param": "media_item"}));
        return Err(gone);
    }
    let names: Vec<String> = bin.iter().map(|item| item.name.clone()).collect();
    find_by_id("media item", &names, &ids, typed)
}

/// The media bin's items the words name: several at once (`1,3,5`, `2-4`, `#ID`s, found whole
/// before anything changes: `commands::ids`), or one by its id, number or name, found as it
/// always was. In the bin's order, each once.
pub(crate) fn find_media_many(bin: &[sp_model::MediaItem], words: &[String]) -> Result<Vec<usize>, String> {
    // One thing is found as it always was (a name before a number).
    match crate::commands::ids::picks(words).filter(|picks| crate::commands::ids::names_several(picks)) {
        Some(picks) => {
            let names: Vec<String> = bin.iter().map(|item| item.name.clone()).collect();
            let ids: Vec<sp_model::Uuid> = bin.iter().map(|item| item.id).collect();
            crate::commands::ids::resolve("media item", &names, &ids, &picks)
        }
        None => find_media(bin, &words.join(" ")).map(|at| vec![at]),
    }
}

/// What `playlist add` and `bible … --add` say once the song or passage (`title`) went into the
/// playlist (`list`), which has it at `places` now (from 0, in order): when it had it already, it
/// went in again, and the reply says so and where each is, so a script run twice is noticed:
/// "Added River Song to Sunday again: it is items 2 and 5 now."
pub(crate) fn added_words(title: &str, list: &str, places: &[usize]) -> String {
    match places {
        [rest @ .., last] if !rest.is_empty() => {
            let rest: Vec<String> = rest.iter().map(|at| (at + 1).to_string()).collect();
            format!("Added {title} to {list} again: it is items {} and {} now.", rest.join(", "), last + 1)
        }
        _ => format!("Added {title} to {list}."),
    }
}

/// A thing found by what was typed: its place in the list.
pub(crate) fn find(kind: &str, names: &[String], typed: &str) -> Result<usize, String> {
    // What a program is told of the name, as data: which parameter it was, and for several that
    // fit, each with its name and number (its id, where the caller knows one).
    let param = kind.replace(' ', "_");
    let refused = |code: Code, text: String, many: &[usize]| {
        let mut data = serde_json::json!({"param": param});
        if !many.is_empty() {
            data["candidates"] = many
                .iter()
                .map(|at| serde_json::json!({"name": names[*at], "kind": param, "number": at + 1}))
                .collect();
        }
        note_refusal(&text, code, data);
        Err(text)
    };
    let wanted = typed.trim().to_lowercase();
    if wanted.is_empty() {
        return refused(Code::Usage, format!("Which {kind}?"), &[]);
    }
    let exact: Vec<usize> = (0..names.len()).filter(|at| names[*at].to_lowercase() == wanted).collect();
    match exact.as_slice() {
        [one] => return Ok(*one),
        [] => {}
        many => {
            return refused(
                Code::Ambiguous,
                format!(
                    "Several {kind}s are called \u{201c}{typed}\u{201d}: {}. Give its number instead.",
                    many.iter().map(|at| format!("{} ({})", names[*at], at + 1)).collect::<Vec<_>>().join(", ")
                ),
                many,
            );
        }
    }
    if let Ok(number) = wanted.parse::<usize>()
        && (1..=names.len()).contains(&number)
    {
        return Ok(number - 1);
    }
    let close: Vec<usize> = (0..names.len()).filter(|at| names[*at].to_lowercase().contains(&wanted)).collect();
    match close.as_slice() {
        [one] => Ok(*one),
        [] => refused(Code::NotFound, format!("No {kind} called \u{201c}{typed}\u{201d}."), &[]),
        many => refused(
            Code::Ambiguous,
            format!(
                "\u{201c}{typed}\u{201d} fits several {kind}s: {}. Type more of the name, or its number.",
                many.iter().map(|at| format!("{} ({})", names[*at], at + 1)).collect::<Vec<_>>().join(", ")
            ),
            many,
        ),
    }
}

/// A revision pins the order, so a number names a place even if a name matches it.
pub(crate) fn find_in_order(kind: &str, names: &[String], typed: &str, pinned: bool) -> Result<usize, String> {
    let typed = typed.trim();
    let number = typed.strip_prefix('+').unwrap_or(typed);
    if pinned && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) {
        return number
            .parse::<usize>()
            .ok()
            .filter(|at| (1..=names.len()).contains(at))
            .map(|at| at - 1)
            .ok_or_else(|| format!("No {kind} at place {typed}."));
    }
    find(kind, names, typed)
}

/// Which slides differ between two versions of a song, as words to follow its name:
/// ", slide 2", ", slides 2 and 5", ", its slides (now 6)", or nothing when only the song's
/// other settings changed.
pub(crate) fn changed_slides(before: &sp_model::Presentation, after: &sp_model::Presentation) -> String {
    use crate::i18n::tf;

    if before.slide_count() != after.slide_count() {
        return tf("control.undo.slide_count", ", its slides (now {n})", &[("n", &after.slide_count().to_string())]);
    }
    let changed: Vec<String> = (0..after.slide_count())
        .filter(|at| before.slide(*at).map(|(_, slide)| slide) != after.slide(*at).map(|(_, slide)| slide))
        .map(|at| (at + 1).to_string())
        .collect();
    match changed.as_slice() {
        [] => String::new(),
        [one] => tf("control.undo.one_slide", ", slide {n}", &[("n", one)]),
        [rest @ .., last] => tf(
            "control.undo.several_slides",
            ", slides {first} and {last}",
            &[("first", &rest.join(", ")), ("last", last)],
        ),
    }
}

/// Lists names, numbered from 1, one to a line.
pub(crate) fn numbered(names: &[String]) -> String {
    if names.is_empty() {
        return "(none)".to_owned();
    }
    names.iter().enumerate().map(|(at, name)| format!("{:>3}. {name}", at + 1)).collect::<Vec<_>>().join("\n")
}

/// What `songs` says of the songs `listed` (each one's place in the show, and its title).
/// `waiting` says whether one is changed outside the app: it asks the disk, so it is asked once
/// for each song.
fn songs_reply(
    listed: &[(usize, String)],
    songs: &[Arc<sp_model::Presentation>],
    waiting: impl FnMut(usize) -> bool,
) -> Reply {
    let waiting: Vec<bool> = listed.iter().map(|(at, _)| *at).map(waiting).collect();
    let names: Vec<String> = listed
        .iter()
        .zip(&waiting)
        .map(
            |((_, title), waiting)| {
                if *waiting { format!("{title} (changed outside SoftPresenter)") } else { title.clone() }
            },
        )
        .collect();
    // As data, each song has its place in this list and its stable id: what `go`, `slides` and
    // `slide` take in place of the title, and what a playlist item's `id` is.
    let data: Vec<serde_json::Value> = listed
        .iter()
        .zip(&waiting)
        .enumerate()
        .map(|(place, ((at, title), waiting))| {
            let song = songs.get(*at);
            serde_json::json!({
                "number": place + 1,
                "title": title,
                "id": song.map(|song| song.id),
                "rev": song.map(revs::song_rev),
                "changed_outside": waiting,
            })
        })
        .collect();
    Reply::with(numbered(&names), serde_json::json!(data))
}

/// Words joined back up, for names with spaces typed without quotes.
fn rest(args: &[String], from: usize) -> String {
    args.get(from..).map(|words| words.join(" ")).unwrap_or_default()
}

/// An item a remote page has open, named in `next|previous|go --aim ITEM [--rev REV]`: the
/// page keeps its own open item, so it says which one each time. ITEM is the item's number in
/// the playlist in front, or its title; REV, when given, is the playlist's `rev` as the page
/// last saw it, so a playlist changed meanwhile is refused rather than the wrong item shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Aim {
    pub item: String,
    pub rev: Option<String>,
}

/// Takes `--aim ITEM` and `--rev REV` out of a command's words: the words left, and the aim.
pub(crate) fn aim_words(words: &[String]) -> Result<(Vec<String>, Option<Aim>), String> {
    let mut left = Vec::new();
    let (mut item, mut rev) = (None, None);
    let mut words = words.iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "--aim" => {
                item = Some(words.next().ok_or("--aim ITEM: the item's number in the playlist in front")?.clone())
            }
            "--rev" => rev = Some(words.next().ok_or("--rev REV: the playlist's rev as last seen")?.clone()),
            _ => left.push(word.clone()),
        }
    }
    match (item, rev) {
        (Some(item), rev) => Ok((left, Some(Aim { item, rev }))),
        (None, Some(_)) => Err("--rev goes with --aim ITEM.".to_owned()),
        (None, None) => Ok((left, None)),
    }
}

pub(crate) fn on_off(word: Option<&String>) -> Result<bool, String> {
    match word.map(|w| w.to_lowercase()).as_deref() {
        Some("on") => Ok(true),
        Some("off") => Ok(false),
        _ => Err("Say on or off.".to_owned()),
    }
}

/// `go SONG [SLIDE]`'s words: the song's, and the slide's, when the last word is a slide's
/// number (or its id, `#3f2a`) and there is a song before it.
pub(crate) fn go_words(args: &[String]) -> (String, Option<String>) {
    let last = args.last().filter(|word| {
        args.len() > 2 && (word.parse::<usize>().is_ok() || crate::commands::ids::id_typed(word).is_some())
    });
    match last {
        Some(word) => (rest(&args[..args.len() - 1], 1), Some(word.clone())),
        None => (rest(args, 1), None),
    }
}

/// What `clear WHAT` takes off the screens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Clearing {
    All,
    Layer(Layer),
    Announcements,
}

/// What `clear WHAT` takes off, as typed in any case; refused when it names no layer.
pub(crate) fn clearing(what: &str) -> Result<Clearing, String> {
    Ok(match what.to_lowercase().as_str() {
        "all" => Clearing::All,
        "slide" | "slides" => Clearing::Layer(Layer::Slides),
        "media" => Clearing::Layer(Layer::Media),
        "props" => Clearing::Layer(Layer::Props),
        "messages" | "message" => Clearing::Layer(Layer::Messages),
        "audio" => Clearing::Layer(Layer::Audio),
        "announcements" | "announcement" => Clearing::Announcements,
        other => return Err(format!("Clear what? \u{201c}{other}\u{201d} isn't a layer.")),
    })
}

/// The window's views, by their numbers (`HomeState::view_request`).
pub(crate) const VIEWS: [&str; 4] = ["Service", "Edit", "Bible", "Themes"];

/// The number of the view `view WHICH` names, as typed in any case.
pub(crate) fn view_numbered(which: &str) -> Result<usize, String> {
    Ok(match which.to_lowercase().as_str() {
        // "show" is the Service view's old name, kept for scripts written with it.
        "service" | "show" => 0,
        "edit" => 1,
        "bible" => 2,
        "themes" => 3,
        _ => return Err("Which view: service, bible, edit or themes?".to_owned()),
    })
}

/// A playlist place can be sent with the order revision as last seen. Item aims use their
/// playlist's own revision instead, in `go`, `next` and `previous`.
pub(crate) fn playlist_order_words(args: &[String]) -> (&[String], Option<&str>) {
    if let [first, words @ .., flag, rev] = args
        && (first.eq_ignore_ascii_case("playlist") || first.eq_ignore_ascii_case("slides"))
        && !words.is_empty()
        && flag == "--rev"
    {
        (&args[..args.len() - 2], Some(rev))
    } else {
        (args, None)
    }
}

/// Whether what was typed names a playlist by its place in the list, as [`find`] reads it: a
/// number that is no playlist's own name.
pub(crate) fn names_a_place(names: &[String], typed: &str) -> bool {
    let typed = typed.trim();
    typed.parse::<usize>().is_ok() && !names.iter().any(|name| name.to_lowercase() == typed.to_lowercase())
}

/// Why an assistant's playlist number is refused when it comes without the order it was read in.
pub(crate) const PLACE_WITHOUT_REV: &str = "A playlist's number changes when the playlists are reordered, so a number alone may be another playlist now. Give the playlist's name, or give the rev that list_playlists gives together with the number (in run_command's words: --rev REV, last).";

/// Why an assistant's item number is refused when it comes without the revision of the playlist it
/// was read in.
pub(crate) const ITEM_PLACE_WITHOUT_REV: &str = "An item's number changes when its playlist does, so a number alone may be another item now. Give the item's uid from read_playlist, or give items_rev, which read_playlist gives too, together with the number.";

/// Why an assistant's change to an item is refused when its playlist is not as it was read.
pub(crate) const ITEMS_MOVED: &str = "The playlist has changed since that items_rev was read, so nothing was done. Read it again with read_playlist, then try once more.";

pub(crate) fn check_playlist_order(given: &str, current: &str) -> Result<(), String> {
    if given == current {
        Ok(())
    } else {
        Err(crate::i18n::t(
            "remote.refused.playlist_order_changed",
            "The playlist order has changed. Look again and try once more.",
        )
        .to_owned())
    }
}

/// The signal and picture counts known to this receiver. NDI gives the total number of
/// receivers to the sender, not to the other receivers of that source.
pub(crate) fn ndi_input_status(source: &str, stream: crate::ndi_in::Stream) -> (String, serde_json::Value) {
    let rate = stream.rate.filter(|(_, d)| *d != 0);
    let size_words = stream.size.map_or_else(|| "size unknown".to_owned(), |(w, h)| format!("{w}x{h}"));
    let rate_words = rate.map_or_else(
        || "frame rate unknown".to_owned(),
        |(n, d)| format!("{} frames a second", crate::video_inputs::rate_words(n, d)),
    );
    let pictures = stream.pictures.map_or_else(
        || "picture counts unknown".to_owned(),
        |(received, dropped)| format!("{received} received, {dropped} dropped since connecting"),
    );
    (
        format!("NDI input {source}: {size_words}, {rate_words}, receivers unknown, {pictures}"),
        serde_json::json!({
            "name": source,
            "width": stream.size.map(|(w, _)| w),
            "height": stream.size.map(|(_, h)| h),
            "rate": rate.map(|(n, d)| f64::from(n) / f64::from(d)),
            "receivers": null,
            "received": stream.pictures.map(|(received, _)| received),
            "dropped": stream.pictures.map(|(_, dropped)| dropped),
        }),
    )
}

pub(crate) fn append_ndi_input_status(reply: &mut Reply, ndi: &crate::ndi_in::Inputs, assistant: bool) {
    let mut inputs = Vec::new();
    for source in ndi.status_sources(assistant) {
        let stream = ndi.stream(source).unwrap_or_default();
        let safe;
        let source = if assistant {
            safe = crate::mcp::plain_line(source, usize::MAX);
            &safe
        } else {
            source
        };
        let (words, data) = ndi_input_status(source, stream);
        reply.text.push('\n');
        reply.text.push_str(&words);
        inputs.push(data);
    }
    reply.data["ndi_inputs"] = serde_json::json!(inputs);
    if assistant && let Some(source) = reply.data["media_ndi_source"].as_str() {
        reply.data["media_ndi_source"] = serde_json::json!(crate::mcp::plain_line(source, usize::MAX));
    }
}

impl crate::App {
    /// A command from outside the window: what it puts on screen is a command's
    /// (`App::commanding`), but for `menu`, the window's own menu.
    pub(crate) fn command_from_outside(&mut self, el: &dyn Host, args: &[String]) -> Reply {
        let menu = args.first().is_some_and(|word| word.eq_ignore_ascii_case("menu"));
        let commanding = std::mem::replace(&mut self.commanding, !menu);
        let reply = self.control(el, args);
        self.commanding = commanding;
        reply
    }

    /// Carries out one command from outside the window, as the window's own controls do, and
    /// says what happened.
    pub(crate) fn control(&mut self, el: &dyn Host, args: &[String]) -> Reply {
        self.refresh_playlist_song_titles();
        let held_before = self.held_songs.clone();
        let said = self.running.as_ref().map(|running| running.home_state.notices.mark());
        self.last_job = None;
        self.packs_asked = PacksAsked::default();
        self.audio_reply_due = None;
        self.capture_reply_due = None;
        self.mixer_reply_due = None;
        self.source_test_due = None;
        self.output_test_due = None;
        self.saves_due.clear();
        self.adding_reply_due = None;
        self.ready_reply_due = None;
        forget_noted();
        self.bringing.reply_due = None;
        let word = args.first().map(|w| w.to_lowercase()).unwrap_or_default();
        // A row carried out by plan and apply goes to `App::perform`, whoever sent it, once the
        // order it was read in is checked below, before any arm here (`commands::perform`).
        let planned = crate::commands::perform::planned(args);
        let (args, order_rev) = playlist_order_words(args);
        if let Some(refused) = self.refused_by_order(order_rev) {
            return refused;
        }
        // The things as they were, to name in the reply what the command changed (not for a
        // read, nor for live values set many times a second).
        let before = (!only_reads(args) && !crate::live_values::is_reading(args)).then(|| self.revs_before());
        let result = match word.as_str() {
            _ if planned.is_some() => Ok(self.perform_planned(planned.as_ref())),
            "" | "help" => Ok(Reply::done(HELP.trim_end())),
            // `status --wait …` comes here only to be answered at once: something changed since
            // its token (or it waits 0 seconds). A wait still to come is held by `hold_wait`.
            "status" => match wait_for(args) {
                None => Ok(self.ctl_status()),
                Some(Err(usage)) => Err(usage),
                Some(Ok((_, since))) => Ok(with_changes(self.ctl_status(), since.as_deref())),
            },
            "songs" => {
                if args.get(1).is_some_and(|w| w.eq_ignore_ascii_case("find")) {
                    self.ctl_songs_find(args)
                } else if args.get(1).is_some_and(|w| w.eq_ignore_ascii_case("report")) {
                    self.ctl_song_report(&args[2..])
                } else {
                    Ok(self.ctl_songs())
                }
            }
            "slides" => self.ctl_slides(args),
            "slide" => self.ctl_slide(args),
            "object" => self.ctl_object(args),
            "playlists" => Ok(self.ctl_playlists(args.get(1).is_some_and(|word| word == "--rev"))),
            "libraries" => Ok(self.ctl_libraries()),
            "library" => self.ctl_library(args),
            "playlist" => self.ctl_playlist(args),
            "media" => self.ctl_media(args),
            "backdrop" => self.ctl_backdrop(args),
            "media-playlist" => self.ctl_media_playlist(args),
            "voxlive" => self.ctl_voxlive(args),
            "canva" => self.ctl_canva(args),
            "timelychurch" => self.ctl_timelychurch(args),
            "mixer" => {
                let outside = self.outside_call();
                let reply = self.gear.mixer_command(args, outside);
                self.mixer_reply_due = self.gear.mixer.sent_mute.take();
                reply
            }
            "atem" => self.gear.atem_command(args),
            // A Stream Deck plugged into this computer: its decks, pages and keys.
            "deck" => self.deck_command(None, args),
            "catalog" => self.ctl_catalog(args),
            "songbooks" => self.ctl_songbooks(),
            "songbook" => self.ctl_songbook(args),
            // `--ids` and `--rev`: each with its id (`#ID` names it) and revision (for `if_rev`),
            // the names as they were beside.
            "themes" => Ok(if args.get(1).is_some_and(|word| word == "--ids" || word == "--rev") {
                self.ctl_themes_with_ids()
            } else {
                self.ctl_named_list("themes", |s| s.theme_names.clone())
            }),
            "screens" => Ok(self.ctl_screens()),
            "ready" => self.ctl_ready(args.get(1..).unwrap_or_default()),
            "timers" => Ok(self.ctl_timers()),
            "messages" => Ok(self.ctl_messages()),
            "values" => Ok(self.ctl_values()),
            "props" => Ok(self.ctl_props()),
            "macros" => Ok(self.ctl_macros()),
            "audio" => self.ctl_audio(args),
            "next" | "previous" | "prev" | "back" | "first" | "last" => (|| {
                // Next and Previous as the keys do them: on the open item, on into the next
                // song or passage, or staying put with a word why. `--aim ITEM` acts on that
                // item of the playlist in front as if it were the open one (a remote page's).
                let (words, aim) = aim_words(args.get(1..).unwrap_or_default())?;
                let stepping = matches!(word.as_str(), "next" | "previous" | "prev" | "back");
                if !words.is_empty() || (aim.is_some() && !stepping) {
                    let more = if stepping { " [--aim ITEM [--rev REV]] [--going-on]" } else { "" };
                    return Err(format!("{word}{more}"));
                }
                let aimed = aim.map(|aim| self.aimed_item(&aim)).transpose()?;
                let (aim, left) = aimed.map_or((None, false), |item| self.aim_as_seen(item));
                let said = match word.as_str() {
                    "next" => self.step_aimed(true, aim, left)?,
                    "first" => {
                        let before = self.show.live();
                        self.go_to_end(false);
                        self.moved_slide_leads(before);
                        None
                    }
                    "last" => {
                        let before = self.show.live();
                        self.go_to_end(true);
                        self.moved_slide_leads(before);
                        None
                    }
                    _ => self.step_aimed(false, aim, left)?,
                };
                Ok(self.step_reply(said))
            })(),
            "go" => match aim_words(args.get(1..).unwrap_or_default()) {
                Ok((words, Some(aim))) => self.aimed_item(&aim).and_then(|item| self.go_aimed(item, &words)),
                Ok((_, None)) => self.ctl_go(args),
                Err(usage) => Err(usage),
            },
            "select" => self.ctl_select(&rest(args, 1)),
            "clear" => self.ctl_clear(args.get(1).map(String::as_str).unwrap_or("all")),
            "audience" => on_off(args.get(1)).map(|on| self.audience_on(on)),
            "stage" if self.ctl_stage_more_applies(args) => self.ctl_stage_more(args).unwrap_or_else(|| {
                Err("stage on|off | stage message TEXT|clear | stage layout SCREEN LAYOUT | stage objects LAYOUT | \
                     stage picture LAYOUT main|SCREEN|off | stage frame LAYOUT OBJECT x= y= w= h= | \
                     stage layout new|duplicate|delete|rename|move …"
                    .to_owned())
            }),
            "stage" => on_off(args.get(1)).map(|on| self.stage_on(on)),
            "identify" => self.ctl_test(args),
            "view" => self.ctl_view(args.get(1).map(String::as_str).unwrap_or("")),
            "message" => self.ctl_message(args),
            "prop" => self.ctl_prop(args),
            "timer" => self.ctl_timer(args),
            "value" => self.ctl_value(args),
            "source" | "sources" => self.ctl_source(args),
            "output" | "outputs" => self.ctl_output(args),
            "macro" => self.ctl_macro(args),
            "announce" => self.ctl_announce(args),
            "bible" => self.ctl_bible(args),
            "song" => self.ctl_song(args),
            "job" => self.ctl_job(args),
            "until" => self.ctl_until(args),
            "search" => self.ctl_search(&rest(args, 1)),
            "group" => self.ctl_group(args),
            "hotkey" => self.ctl_hotkey(args),
            "continuous" => self.ctl_continuous(args),
            "video" => self.ctl_video(args),
            // The window's own show moves, carried out as their keys are.
            "words" => self.ctl_words(args),
            "pick" => self.ctl_pick(args),
            "show-picked" => self.ctl_show_picked(args),
            // Carried out by plan and apply (`commands::show`): only more words come here.
            "show-all" => Err("show-all".to_owned()),
            // Settings › Keys: what each key that runs the show does.
            "keys" => self.ctl_keys(args),
            // The video inputs the window's Add a video input offers, and NDI here.
            "inputs" => self.ctl_inputs(args),
            "ndi" => self.ctl_ndi(args),
            "test" => self.ctl_test(args),
            "bibles" => self.ctl_bibles(),
            "screen" => self.ctl_screen(args),
            "settings" => self.ctl_settings(args),
            "groups" => Ok(ctl_groups()),
            "displays" => self.ctl_displays(),
            "decklink" => self.ctl_decklink(),
            "theme" => self.ctl_theme(args),
            "version" => self.ctl_version(args),
            "undo" => self.ctl_undo(el, false),
            "redo" => self.ctl_undo(el, true),
            // The assistants' own commands, at the computer (`agents_cli`).
            "agents" => self.ctl_agents(args),
            "menu" => self.ctl_menu(el, args),
            "front" => self.ctl_front(args),
            "remote" => self.ctl_remote(args),
            "room" => Ok(self.ctl_room(args)),
            "mirror" => self.ctl_mirror(args),
            "notices" => self.ctl_notices(args),
            "update" => self.ctl_update(args),
            "reports" => crate::reports::ctl(args),
            other => Err(unknown_command(other)),
        };
        self.refresh_playlist_song_titles();
        // A command that changes nothing the window shows doesn't have it drawn again for nothing.
        if let Some(running) = self.running.as_ref() {
            draw_after(&running.home_window, args, said, &running.home_state.notices);
        }
        // A change that couldn't be saved, because the song's file changed outside the app, is
        // said.
        let mut reply = result.unwrap_or_else(|text| refusal_of(text, &word));
        // A song pack job started in the background: its number, for `job N` and `--wait`, and
        // this run's word (job numbers start again with the app).
        if let Some(job) = self.last_job.take() {
            match &mut reply.data {
                serde_json::Value::Object(map) => {
                    map.insert("job".to_owned(), serde_json::json!(job));
                    map.insert("run".to_owned(), serde_json::json!(self.run_word));
                }
                data => *data = serde_json::json!({"job": job, "run": self.run_word}),
            }
            if self.packs_asked.jobs.is_empty() {
                reply.text.push_str(&format!(" (job {job}; sp job {job} says how it went)"));
            }
        }
        std::mem::take(&mut self.packs_asked).add_to(&mut reply);
        for at in self.held_songs.iter().filter(|at| !held_before.contains(at)) {
            let title = self.show.presentations().get(*at).map_or("The song", |song| song.title.as_str());
            let said = format!(
                "Not saved: {title}'s file was changed outside SoftPresenter. sp song reload {title} --now takes the file's version; sp song keep {title} saves this one."
            );
            reply.not_saved(said);
        }
        // What it made, changed or removed, each with its new revision (`revs`).
        if let Some(before) = before.filter(|_| reply.ok) {
            self.name_changes(before, &mut reply);
        }
        reply
    }

    /// The refusal of a command sent with the playlists' order as it was read (`--rev REV`,
    /// [`playlist_order_words`]) when they have moved since: `changed`, naming the part to read
    /// again as an `expect` does. `None` to go on.
    pub(crate) fn refused_by_order(&self, order_rev: Option<&str>) -> Option<Reply> {
        let rev = order_rev?;
        let Some(running) = self.running.as_ref() else {
            return Some(Reply::refused(Code::NotReady, "The app isn't ready.").retry_after(Duration::from_secs(1)));
        };
        let problem = check_playlist_order(rev, &running.home_state.services.order_rev()).err()?;
        let mut reply = Reply::refused(Code::Changed, problem);
        reply.put("moved", serde_json::json!(["playlists"]));
        Some(reply)
    }

    pub(crate) fn with_state(&mut self, change: impl FnOnce(&mut crate::home::HomeState)) {
        if let Some(running) = self.running.as_mut() {
            change(&mut running.home_state);
        }
    }

    /// The songs as `ctl songs` lists them (Bible pages and deleted songs left out): each one's
    /// place in the show, and its title.
    pub(crate) fn listed_songs(&self) -> Vec<(usize, String)> {
        let removed = self.running.as_ref().map(|r| r.home_state.removed_songs.clone()).unwrap_or_default();
        self.show
            .presentations()
            .iter()
            .enumerate()
            .filter(|(at, _)| !self.app_made(*at) && !removed.contains(at))
            .map(|(at, song)| (at, song.title.clone()))
            .collect()
    }

    /// The song a name or number stands for, read again first if its file changed outside the
    /// app (unless it is in use; then the window offers Reload).
    pub(crate) fn find_song(&mut self, typed: &str) -> Result<usize, String> {
        let at = self.find_song_as_is(typed)?;
        self.freshen(at, false);
        Ok(at)
    }

    /// The song a name, number or id stands for, as the app has it. Its id (as `song info` and
    /// the JSON replies give it) tells apart songs that share a title. Noted for a plan being made
    /// (`songs_found`).
    pub(crate) fn find_song_as_is(&self, typed: &str) -> Result<usize, String> {
        let at = self.song_named(typed)?;
        if let Some(found) = self.songs_found.borrow_mut().as_mut() {
            found.push(at);
        }
        Ok(at)
    }

    fn song_named(&self, typed: &str) -> Result<usize, String> {
        if let Ok(id) = sp_model::Uuid::parse_str(typed.trim())
            && let Some(at) = (0..self.show.presentations().len())
                .find(|at| self.show.presentations()[*at].id == id && self.is_listed(*at))
        {
            return Ok(at);
        }
        let songs = self.listed_songs();
        let names: Vec<String> = songs.iter().map(|(_, title)| title.clone()).collect();
        let ids: Vec<sp_model::Uuid> = songs.iter().map(|(at, _)| self.show.presentations()[*at].id).collect();
        find_by_id("song", &names, &ids, typed).map(|at| songs[at].0)
    }

    /// `song export SONG… [--playlist NAME] --to FILE.sppack [--no-videos] [--without SONG…]`.
    fn ctl_song_export(&mut self, args: &[String]) -> Result<Reply, String> {
        const USAGE: &str = "song export SONG… [--playlist NAME] --to FILE.sppack [--no-videos] [--without SONG…]";
        self.only_at_the_computer(crate::remote::policy::AtComputer::ExportPack)?;
        let mut args = args.to_vec();
        let without = take_without(&mut args)?;
        let mut songs = Vec::new();
        let (mut to, mut playlist, mut videos) = (None, None, true);
        let mut words = args.iter();
        while let Some(word) = words.next() {
            match word.as_str() {
                "--to" => to = Some(words.next().ok_or(USAGE)?.clone()),
                "--playlist" => playlist = Some(words.next().ok_or(USAGE)?.clone()),
                "--no-videos" => videos = false,
                song => songs.push(song.to_owned()),
            }
        }
        let to = to.ok_or_else(|| format!("Where should the pack go? {USAGE}"))?;
        let mut to = std::path::PathBuf::from(to);
        if !crate::pack::is_pack(&to) {
            to.set_extension(crate::pack::ENDING);
        }
        if !to.parent().is_some_and(|dir| dir.as_os_str().is_empty() || dir.is_dir()) {
            return Err(format!(
                "There is no folder {}.",
                to.parent().map_or_else(String::new, |d| d.display().to_string())
            ));
        }
        let names: Vec<String> = self
            .running
            .as_ref()
            .map(|r| r.home_state.services.list.iter().map(|p| p.name.clone()).collect())
            .unwrap_or_default();
        let playlist = playlist.map(|typed| find("playlist", &names, &typed)).transpose()?;
        if songs.is_empty() && playlist.is_none() {
            return Err(format!("Which songs? {USAGE}"));
        }
        let mut indices = Vec::new();
        for song in &songs {
            indices.push(self.find_song(song)?);
        }
        let mut export = self.plan_pack(&indices, playlist)?;
        if !without.is_empty() {
            export = self.plan_without(&export, &crate::pack::titled(&export.songs, &without)?)?;
        }
        if !videos {
            export.leave_out_videos();
        }
        // Without videos it is soon written: `sp` waits for it by itself.
        let soon = export.videos.is_empty();
        let said = self.write_pack(export, to);
        Ok(if soon { Reply::with(said, serde_json::json!({ "wait": true })) } else { Reply::done(said) })
    }

    /// `job N`: how a song pack written or opened in the background went, or that it is still
    /// going.
    fn ctl_job(&self, args: &[String]) -> Result<Reply, String> {
        let job: u64 = args
            .get(1)
            .and_then(|w| w.parse().ok())
            .ok_or("job N (the number a background song pack job was given)")?;
        let kept = self.jobs.iter().find(|(have, _)| *have == job).map(|(_, how)| how);
        let mut reply = job_reply(job, kept, &self.run_word);
        // From outside, only a job its own kind started says more than whether it is done.
        let asked = self.asked_by();
        if asked != crate::outputs::Asked::Computer && !self.jobs_from_outside.contains(&(job, asked)) {
            return Ok(without_words(job, reply));
        }
        // An import's slides may still be made when its songs are in.
        if let (Some((_, slides)), serde_json::Value::Object(map)) =
            (self.slides_after.iter().find(|(have, _)| *have == job), &mut reply.data)
        {
            map.extend(slides.clone());
        }
        // A search for songs (`songs find`) gives what it found as data too.
        if let (Some(more), serde_json::Value::Object(map)) = (self.finding.job_data(job), &mut reply.data)
            && let serde_json::Value::Object(more) = more
        {
            map.extend(more.clone());
        }
        Ok(reply)
    }

    /// `song reload [SONG [--now]]`.
    fn ctl_song_reload(&mut self, args: &[String]) -> Result<Reply, String> {
        let now = args.iter().any(|w| w == "--now");
        let typed = args.iter().filter(|w| *w != "--now").cloned().collect::<Vec<_>>().join(" ");
        if typed.trim().is_empty() || typed.trim().eq_ignore_ascii_case("all") {
            let done = self.reload_all();
            let data = serde_json::json!({"read": done.read, "added": done.added, "waiting": done.waiting, "problems": done.problems});
            return Ok(Reply::with(done.summary(), data));
        }
        let at = self.find_song_as_is(&typed)?;
        let title = self.show.presentations().get(at).map(|s| s.title.clone()).unwrap_or_default();
        if now {
            let (title, kept) = self.reload_song(at, true)?;
            crate::applog::event("outside", &format!("read {title} again (sp song reload --now)"));
            let kept = kept.map_or_else(String::new, |file| {
                format!(" SoftPresenter's version, with a change that wasn't in the file, is in Not saved/{file}.")
            });
            return Ok(Reply::done(format!("Read {title} again from its file.{kept}")));
        }
        if self.freshen(at, false) {
            return Ok(Reply::done(format!("Read {title} again from its file.")));
        }
        let waiting =
            self.running.as_ref().is_some_and(|r| r.home_state.notices.asks_about(crate::outside::Waiting::Song(at)));
        if waiting {
            return Err(format!(
                "{title} is on screen, being edited, holds changes not saved, or its file is gone, so it wasn't read again; the window offers Reload. \
                 sp song reload {title} --now takes the file's version; sp song keep {title} saves SoftPresenter's."
            ));
        }
        Ok(Reply::done(format!("{title} is as its file has it.")))
    }

    /// What is on screen, in words: "Sample song, slide 3 of 8 (Chorus)".
    pub(crate) fn live_words(&self) -> String {
        match self.show.live() {
            None => "Nothing is on screen.".to_owned(),
            Some(at) => {
                let song = self.show.presentations().get(at.presentation);
                let title = song.map_or("?", |s| s.title.as_str());
                let count = song.map_or(0, |s| s.slide_count());
                let group = song.and_then(|s| s.slide(at.slide)).map(|(g, _)| g.name.clone()).filter(|n| !n.is_empty());
                let group = group.map(|g| format!(" ({g})")).unwrap_or_default();
                format!("On screen: {title}, slide {} of {count}{group}.", at.slide + 1)
            }
        }
    }

    /// What is on screen after Next or Previous, in words: the slide, as [`Self::live_words`] says
    /// it, or with none, the picture, video or media playlist, or what the Announcements layer plays.
    pub(crate) fn up_words(&self) -> String {
        if self.show.live().is_some() {
            return self.live_words_at_click();
        }
        let live = self.show.live_media();
        let media = live.and_then(|at| self.show.media().get(at)).map(|item| &item.name);
        // One going round until just now, with other media put on since, is stopped at the next tick.
        let playing = self.media_cycle.as_ref().is_some_and(|cycle| Some(cycle.shown) == live);
        let playlist = self.media_playlist_playing().filter(|_| playing);
        match (media, playlist, self.announcing_words()) {
            (Some(shown), Some(playlist), _) => format!("On screen: {shown}, of the media playlist {playlist}."),
            (Some(shown), None, _) => format!("On screen: {shown}."),
            (None, _, Some(announced)) => format!("On the Announcements layer: {announced}."),
            (None, _, None) => self.live_words(),
        }
    }

    /// The reply to Next, Previous, First or Last: what was said instead of a step, if anything was,
    /// and what is on screen, with its click ([`Self::with_click`]). Staying at an end is marked in
    /// the data (`at_end`), so a page can leave it unsaid as the window does.
    pub(crate) fn step_reply(&self, said: Option<crate::running::Said>) -> Reply {
        self.with_click(match said {
            Some(said) if said.at_end => {
                Reply::with(format!("{} {}", said.words, self.up_words()), serde_json::json!({ "at_end": true }))
            }
            Some(said) => Reply::done(format!("{} {}", said.words, self.up_words())),
            None => Reply::done(self.up_words()),
        })
    }

    /// The click the slide on screen is at, and how many it has; none of either with nothing on.
    pub(crate) fn click_now(&self) -> (usize, usize) {
        let clicks = self.show.live_slide().map_or(0, |(_, slide)| slide.clicks().len());
        (self.show.build_step().min(clicks), clicks)
    }

    /// A reply with the click the slide on screen is at (`click`) and how many it has (`clicks`) in
    /// its data, for a slide that has any.
    pub(crate) fn with_click(&self, mut reply: Reply) -> Reply {
        if let (click, clicks @ 1..) = self.click_now() {
            reply.put("click", click.into());
            reply.put("clicks", clicks.into());
        }
        reply
    }

    /// [`Self::live_words`], with the click of a slide that has any: "On screen: Talk, slide 3 of 8,
    /// step 2 of 7."
    pub(crate) fn live_words_at_click(&self) -> String {
        at_click(self.live_words(), self.click_now())
    }

    /// What a presentation is, in replies: a song, a Bible passage (the Bible page's), the
    /// VoxLive item, or a song of the song catalog being looked at (not in the library).
    pub(crate) fn kind_of(&self, at: usize) -> &'static str {
        if self.bible_slots.contains(&at) {
            "passage"
        } else if at == self.voxlive_slot {
            "voxlive"
        } else if self.catalog_slots.contains(&at) {
            "catalog"
        } else {
            "song"
        }
    }

    /// The playlist item what is on screen was opened from: the playlist in front and the
    /// item's number, as the window marks it. A song the playlist has twice is on screen from
    /// one of them: the one it was put on screen from, else the open one, else the first
    /// ([`crate::home::HomeState::item_on_screen`]). Nothing when no item was opened or put on
    /// screen (a song put on screen from the library).
    pub(crate) fn live_item(&self) -> Option<(String, usize)> {
        use crate::service::Item;
        let live = self.show.live()?.presentation;
        let state = &self.running.as_ref()?.home_state;
        state.services.chosen.or(state.live_item)?;
        let list = state.services.front();
        let title = self.show.presentations().get(live).map(|song| song.title.as_str());
        let is_live = |item: &Item| match item {
            Item::Song { key, .. } => crate::studio::playlist_song(&self.show, state, key) == Some(live),
            Item::Passage(saved) => {
                self.bible_slots.contains(&live)
                    && title.is_some_and(|title| state.bible.holds_kept(live, title, &saved.lookup))
            }
            _ => false,
        };
        let reading = state.reading_item(live, state.open_item());
        let holds: Vec<usize> =
            (0..list.items.len()).filter(|at| is_live(&list.items[*at]) || reading == Some(*at)).collect();
        state.item_on_screen(&holds).map(|at| (list.name.clone(), at + 1))
    }

    pub(crate) fn ctl_status(&self) -> Reply {
        let mut reply = self.status_reply(true);
        // At a SoftPresenter Room box, the main desk it follows (`room::follow`).
        reply = crate::room::follow::with_room_status(reply, self.room_follow_status());
        if self.remote_call {
            return reply;
        }
        // A picture count changing does not wake a script waiting for a change to the show.
        let mut outputs = Vec::new();
        if let Some(running) = &self.running {
            for screen in &running.home_state.screens {
                let crate::screens::Output::Ndi(name) = &screen.output else { continue };
                let rate = screen.rate.rate();
                let (receivers, recent) = running
                    .output
                    .as_ref()
                    .map_or((None, None), |output| output.ndi_figures(screen.id, name.trim(), rate));
                let (width, height) = crate::output::NDI_SIZE;
                let receivers_words = match receivers {
                    None => "receivers unknown".to_owned(),
                    Some(1) => "1 receiver".to_owned(),
                    Some(n) => format!("{n} receivers"),
                };
                reply.text.push_str(&format!(
                    "\nNDI output {} ({}): {width}x{height} at {} frames a second, {receivers_words}",
                    screen.name,
                    name,
                    rate.name()
                ));
                if recent.is_none() {
                    reply.text.push_str(", no picture counts yet");
                }
                let report = recent.map(|minute| {
                    let dropped = u64::from(minute.skipped) + u64::from(minute.passed_over);
                    let watched = minute.watched.as_secs_f64();
                    let sent_per_second = (watched > 0.0).then(|| f64::from(minute.sent) / watched);
                    reply.text.push_str(&format!(
                        ", last {:.1}s ({watched:.1}s watched): {} sent, {} repeated, {} late, {dropped} skipped, {} not drawn, {} lost from the GPU",
                        minute.length.as_secs_f64(), minute.sent, minute.repeated, minute.late, minute.not_drawn, minute.lost,
                    ));
                    if let Some(rate) = sent_per_second {
                        reply.text.push_str(&format!(", {rate:.1} new pictures a second while watched"));
                    }
                    serde_json::json!({
                        "seconds": minute.length.as_secs_f64(),
                        "watched_seconds": watched,
                        "sent": minute.sent,
                        "sent_per_second": sent_per_second,
                        "repeated": minute.repeated,
                        "late": minute.late,
                        "skipped": dropped,
                        "not_drawn": minute.not_drawn,
                        "gpu_lost": minute.lost,
                    })
                });
                outputs.push(serde_json::json!({
                    "screen": screen.name,
                    "name": name,
                    "width": width,
                    "height": height,
                    "rate": f64::from(rate.n) / f64::from(rate.d),
                    "receivers": receivers,
                    "recent": report,
                }));
            }
        }
        reply.data["ndi_outputs"] = serde_json::json!(outputs);
        append_ndi_input_status(&mut reply, &self.ndi, self.mcp_call);
        // Testing aid: SOFTPRESENTER_STATUS_WINDOW=1 has `status` say what the operator's window
        // has open and holds unfinished too, to compare it before and after a command.
        if let Some(running) = &self.running
            && crate::testing_aids::var("SOFTPRESENTER_STATUS_WINDOW").is_some()
        {
            reply.data["window"] = running.home_state.window_said(&self.show);
        }
        reply
    }

    /// `status`, with its change `token` or (for Remote Control's pages, which have no use for
    /// it) without: the token writes out every playlist, library and media playlist to hash
    /// them, which a page connected would otherwise pay for each time the state is published.
    pub(crate) fn status_reply(&self, token: bool) -> Reply {
        let live = self.show.live();
        let song = live.and_then(|at| self.show.presentations().get(at.presentation));
        let words = self.show.live_slide().map(|(_, slide)| {
            slide.texts().into_iter().map(|(_, text)| text.replace('\n', " / ")).collect::<Vec<_>>().join(" / ")
        });
        let next = live.and(self.show.upcoming()).map(|at| at.slide + 1);
        let live_media = self.show.live_media().and_then(|at| self.show.media().get(at));
        let media = live_media.map(|item| item.name.clone());
        // An NDI source by its whole network name; a camera or a capture card of this computer
        // by its device's name.
        let ndi_source = live_media
            .and_then(sp_model::MediaItem::ndi_source)
            .map(|source| if crate::ndi_in::needs_ndi(source) { source } else { sp_model::ndi_short_name(source) });
        let now = std::time::Instant::now();
        let media_seconds_left =
            token.then(|| self.media_countdown(now)?.reading(now).map(|(seconds, _)| seconds)).flatten();
        let state = self.running.as_ref().map(|r| &r.home_state);
        let video = state.and_then(|s| Some(s.video_live.as_ref()?.points_json(s.video_level)));
        let message = state.and_then(|s| {
            let (live, _) = s.message_live.as_ref()?;
            s.messages.iter().find(|m| m.id == live.id).map(|m| m.name.clone())
        });
        let stage_message = state.and_then(|s| s.stage_message_live.then_some(s.stage_message.as_str()));
        let props: Vec<String> = state
            .map(|s| {
                s.props_live
                    .iter()
                    .filter_map(|(live, _)| s.props.iter().find(|p| p.id == live.id))
                    .map(|p| p.name.clone())
                    .collect()
            })
            .unwrap_or_default();
        let selected = self.show.presentations().get(self.show.selected()).map(|s| s.title.clone());
        let mut lines = vec![on_screen_line(self.live_words_at_click(), self.show.words_hidden())];
        if let Some(words) = &words {
            lines.push(format!("Words: {words}"));
        }
        // What Next would put on screen, decided as the key decides it: the words of the line
        // under the window's preview.
        if let Some(next_up) = self.next_up().words() {
            lines.push(next_up);
        }
        let mut media_line = format!("Media: {}", media.as_deref().unwrap_or("none"));
        if let Some(seconds) = media_seconds_left {
            media_line.push_str(&format!(" ({} left)", crate::audio::clock(Duration::from_secs(seconds))));
        }
        lines.push(media_line);
        let coming = self.media_coming().map(|item| item.name.clone());
        if let Some(name) = &coming {
            lines.push(format!("Coming on the Media layer: {name}"));
        }
        // The Backdrop is no layer: with only it up, nothing is on screen, and it is named here.
        let backdrop = self.backdrop_status();
        if let Some((name, missing)) = &backdrop {
            let missing = if *missing { " (its picture is missing, so the screens are black)" } else { "" };
            lines.push(format!("Backdrop: {name}{missing}"));
        }
        if let Some(message) = &message {
            lines.push(format!("Message: {message}"));
        }
        if let Some(words) = stage_message {
            lines.push(format!("Stage message: {}", words.replace('\n', " / ")));
        }
        if !props.is_empty() {
            lines.push(format!("Props: {}", props.join(", ")));
        }
        lines.push(format!(
            "Audience screens: {}   Stage screens: {}",
            if self.show.output_enabled() { "on" } else { "off" },
            if state.is_some_and(|s| s.stage_on) { "on" } else { "off" }
        ));
        // Whether the system is asked to keep the display awake (while a screen is on), and how.
        let (kept_awake, kept_how) = self.keep_awake.status();
        lines.push(format!("Display kept awake: {} ({kept_how})", if kept_awake { "yes" } else { "no" }));
        // On a box with no window system: where the sound goes (out of a fill's display, or
        // ALSA's default, and why), and what is open.
        #[cfg(target_os = "linux")]
        let sound_out = self.planes.as_ref().map(|planes| {
            let way = sp_video::sound::sound_way();
            let screen = planes
                .sound_screen()
                .and_then(|id| state?.screens.iter().find(|screen| screen.id == id))
                .map(|screen| screen.name.clone());
            lines.push(format!("Sound: {}", crate::planes::sound_words(&way, screen.as_deref())));
            serde_json::json!({
                "display": way.display,
                "screen": screen,
                "card": way.card,
                "named_by": way.named_by,
                "device": way.device,
                "open": way.open.map(|(device, rate, channels)| serde_json::json!({"device": device, "rate": rate, "channels": channels})),
            })
        });
        if let Some(selected) = &selected {
            lines.push(format!("Song shown in the window: {selected}"));
        }
        // What else is going on: the announcements, a media playlist playing, the timers running,
        // the audio, and the window's own state.
        let announcing = self.announcing_words();
        if let Some(announcing) = &announcing {
            lines.push(format!("Announcements: {announcing}"));
        }
        let media_playlist = self.media_playlist_playing();
        if let Some(name) = &media_playlist {
            lines.push(format!("Media playlist playing: {name}"));
        }
        let timers = self.timer_states();
        let running: Vec<String> = timers
            .iter()
            .filter(|t| t["running"].as_bool() == Some(true))
            .map(|t| format!("{} {}", t["name"].as_str().unwrap_or(""), t["shows"].as_str().unwrap_or("")))
            .collect();
        if !running.is_empty() {
            lines.push(format!("Timers running: {}", running.join(", ")));
        }
        let audio = self.audio_state();
        if let Some(track) = audio["track"].as_str() {
            let how = if audio["paused"].as_bool() == Some(true) { "paused" } else { "playing" };
            let looping = if audio["loop"].as_bool() == Some(true) { ", loop on" } else { "" };
            lines.push(format!("Audio: {track} ({how}), volume {}{looping}", audio["volume"]));
        }
        let open = state.map(|s| {
            let list = s.services.front();
            let item = s.services.chosen.and_then(|at| list.items.get(at)).map(|item| item.title().to_owned());
            let number = s.services.chosen.filter(|at| *at < list.items.len()).map(|at| at + 1);
            (list.name.clone(), item, s.playlist_open, number)
        });
        if let Some((list, item, shown, _)) = &open {
            lines.push(format!(
                "Playlist in front: {list}{}{}",
                if *shown { " (listed in the left column)" } else { "" },
                item.as_ref().map_or_else(String::new, |item| format!("; item last opened from it: {item}"))
            ));
        }
        // The theme version the screens are in, said once any theme has one.
        let version = state.and_then(|s| {
            let on = s.version_switch.on?;
            let name = s.versions.iter().find(|version| version.id == on.version)?.name.clone();
            Some((name, on.keep, on.from.is_none()))
        });
        if let Some((name, kept, waiting)) = &version {
            let how = match (kept, waiting) {
                (_, true) => " (from the next item to go on screen)",
                (true, false) => " (kept until switched back)",
                (false, false) => " (until the next item)",
            };
            lines.push(format!("Theme version: {name}{how}"));
        } else if state.is_some_and(|s| !s.versions.is_empty()) {
            lines.push("Theme version: the usual look".to_owned());
        }
        let theme = self.themes.get(self.songs_theme).map(|t| t.name.clone());
        lines.push(format!(
            "Continuous: {}   Identify screens: {}   Main theme: {}",
            if state.is_some_and(|s| s.continuous) { "on" } else { "off" },
            if state.is_some_and(|s| s.identify) { "on" } else { "off" },
            theme.clone().unwrap_or_default()
        ));
        let data = serde_json::json!({
            "announcements": announcing,
            "media_playlist": media_playlist,
            "timers": timers,
            "audio": audio,
            "playlist": open.as_ref().map(|(list, item, shown, number)| serde_json::json!({"name": list, "item_last_opened": item, "item": number, "listed": shown})),
            "continuous": state.is_some_and(|s| s.continuous),
            "identify": state.is_some_and(|s| s.identify),
            "main_theme": theme,
            "version": version.as_ref().map(|(name, kept, waiting)| serde_json::json!({"name": name, "kept": kept, "waiting": waiting})),
            "live": live.map(|at| {
                // Which song exactly (titles can repeat), and the playlist item it came from.
                let number = self.song_number(at.presentation);
                let from = self.live_item();
                let (click, clicks) = self.click_now();
                serde_json::json!({
                    "song": song.map(|s| s.title.clone()),
                    "slide": at.slide + 1,
                    "slides": song.map(|s| s.slide_count()),
                    // How many of its clicks are done, and how many it has: 0 of 0 with none.
                    "click": click,
                    "clicks": clicks,
                    "words": words,
                    // As the screens show them, when it follows live values.
                    "shown_words": state.zip(self.show.live_slide()).and_then(|(state, (_, slide))| {
                        crate::links::shown_words(slide, &state.live_values.shared())
                    }),
                    "shown_pictures": state.zip(self.show.live_slide()).and_then(|(state, (_, slide))| {
                        crate::links::shown_pictures(slide, &state.live_values.shared())
                    }),
                    "kind": self.kind_of(at.presentation),
                    "id": song.filter(|_| !self.app_made(at.presentation)).map(|s| s.id),
                    "number": number,
                    "playlist": from.as_ref().map(|(list, _)| list),
                    "item": from.as_ref().map(|(_, item)| item),
                })
            }),
            "next_slide": next,
            // The words of the slide on screen hidden (Hide the Words), its background and media kept.
            "words_hidden": self.show.words_hidden(),
            // The slide picked to go on screen next by Enter (`show-picked`).
            "picked": self.picked_json(),
            "media": media,
            "backdrop": backdrop.as_ref().map(|(name, missing)| serde_json::json!({"name": name, "missing": missing})),
            "media_ndi_source": ndi_source,
            "video": video,
            "message": message,
            "props": props,
            "audience_on": self.show.output_enabled(),
            "stage_on": state.is_some_and(|s| s.stage_on),
            "display_kept_awake": {"kept": kept_awake, "how": kept_how},
            "selected_song": selected,
            "values": state.map_or_else(Vec::new, |s| {
                let (now, language) = (crate::live_values::now_ms(), crate::i18n::current());
                s.live_values.entries.iter().map(|entry| entry.status(now, language, false)).collect()
            }),
            "sources": self.live_feed.as_ref().map_or_else(Vec::new, crate::live_feed::LiveFeed::status),
        });
        let mut data = data;
        if let Some(seconds) = media_seconds_left {
            data["media_seconds_left"] = seconds.into();
        }
        #[cfg(target_os = "linux")]
        if let Some(sound_out) = sound_out {
            data["sound_out"] = sound_out;
        }
        if let Some(name) = coming {
            data["media_coming"] = name.into();
        }
        if let Some(words) = stage_message {
            data["stage_message"] = words.into();
        }
        if token {
            let token = self.change_token(&data);
            data["state"] = state_of(&token);
            data["token"] = serde_json::json!(token);
        }
        Reply::with(lines.join("\n"), data)
    }

    /// The state after a change, for its reply's `data.state` (see [`state_of`]).
    pub(crate) fn state_now(&self) -> serde_json::Value {
        self.ctl_status().data.get("state").cloned().unwrap_or_default()
    }

    /// What `status --wait` compares: three parts, each changing when something of its kind
    /// does. What `status` says, leaving out the clocks that change every second; the playlists
    /// and their items; and the library (the
    /// songs and their slides, the libraries, the media bin and the media playlists).
    fn change_token(&self, status: &serde_json::Value) -> String {
        let said = without_clocks(status);
        let state = self.running.as_ref().map(|r| &r.home_state);
        // With how its passages are split now: their slides are counted by it.
        let playlists = state.map_or_else(String::new, |s| {
            let list = serde_json::to_string(&s.services.list).unwrap_or_default();
            format!("{list} {:?}", s.bible.splits.state())
        });
        // The songs change only by being added or replaced, which the show counts.
        let media: Vec<String> = self
            .show
            .media()
            .iter()
            .map(|item| format!("{} {} {:?} {} {:?}", item.id, item.name, item.fit, item.looping, item.video))
            .collect();
        let library = state.map_or_else(String::new, |s| {
            format!(
                "{} {:?} {:?} {} {}",
                self.show.version(),
                s.removed_songs,
                media,
                serde_json::to_string(&s.libraries).unwrap_or_default(),
                serde_json::to_string(&s.media_playlists).unwrap_or_default()
            )
        });
        format!("{:016x}-{:016x}-{:016x}", hash_of(&said.to_string()), hash_of(&playlists), hash_of(&library))
    }

    /// Holds a `status --wait` when nothing has changed since its token (or, with no token,
    /// to wait for the next change), for `answer_waiting` to answer. Anything else is given
    /// back, to be carried out now.
    pub(crate) fn hold_wait(&mut self, incoming: Incoming) -> Option<Incoming> {
        let Some(Ok((wait, since))) = wait_for(&incoming.request.args) else { return Some(incoming) };
        let now = self.ctl_status().data["token"].as_str().unwrap_or_default().to_owned();
        let since = since.unwrap_or_else(|| now.clone());
        if since != now || wait.is_zero() {
            return Some(incoming);
        }
        let until = std::time::Instant::now() + wait;
        self.waiting.push(Waiter { reply: incoming.reply, since, until, seconds: wait.as_secs_f64() });
        None
    }

    /// Answers each `status --wait` held whose token no longer matches, or whose time is up,
    /// and says when the next one's time is up, for the event loop to wake then. Done after
    /// everything else the event loop does, so whatever changed it is seen.
    pub(crate) fn answer_waiting(&mut self) -> Option<std::time::Instant> {
        if self.waiting.is_empty() {
            return None;
        }
        let status = self.ctl_status();
        let token = status.data["token"].as_str().unwrap_or_default().to_owned();
        let now = std::time::Instant::now();
        for waiter in std::mem::take(&mut self.waiting) {
            if waiter.since != token {
                let _ = waiter.reply.send(with_changes(status.clone(), Some(&waiter.since)));
            } else if waiter.until <= now {
                let mut reply = with_changes(status.clone(), Some(&waiter.since));
                reply.text = format!("Nothing changed in {} s.", waiter.seconds);
                let _ = waiter.reply.send(reply);
            } else {
                self.waiting.push(waiter);
            }
        }
        self.waiting.iter().map(|waiter| waiter.until).min()
    }

    /// Answers a track still opening straight away when its connection has no room to wait.
    /// Otherwise `answer_audio` sends the reply when the outcome is known or [`AUDIO_WAIT`] is up.
    pub(crate) fn send_audio_reply(
        &mut self,
        track: sp_model::Uuid,
        reply: Reply,
        wait: bool,
        send: impl FnOnce(Reply) + 'static,
    ) {
        let name = self
            .running
            .as_ref()
            .and_then(|running| running.home_state.audio.track(track))
            .map_or_else(|| "The track".to_owned(), |track| track.name.clone());
        AudioReply::send_or_hold(&mut self.held_audio, track, name, reply, wait, send);
    }

    /// Sends each reply held for a track that is heard, can't be played, is no longer on its way,
    /// or whose wait is up, and says when to look again. With `all`, sends every one now with
    /// what is known (the app is quitting).
    pub(crate) fn answer_audio(&mut self, all: bool) -> Option<std::time::Instant> {
        if self.held_audio.is_empty() {
            return None;
        }
        let now = std::time::Instant::now();
        let mut answered = Vec::new();
        for mut held in std::mem::take(&mut self.held_audio) {
            let outcome = self.player.outcome(held.track);
            let waited = self.player.waited_for_output(held.track);
            let opening =
                match while_waiting(waited, self.player.playing().paused, self.player.waiting_for_a_fill(), all) {
                    Some(opening) => opening,
                    None if self.player.on_its_way(held.track) => AudioOpening::Pending,
                    None => AudioOpening::Gone,
                };
            if held.ready(outcome, opening, now, all) {
                answered.push(held);
            } else {
                self.held_audio.push(held);
            }
        }
        if !answered.is_empty() {
            // What the player did is taken in first (the window tells of a track that can't be
            // played, and `status` has what plays), as when the command waited for it.
            self.tick_audio();
            for held in answered {
                (held.send)(held.reply);
            }
        }
        self.held_audio.iter().map(|held| held.until.min(now + AUDIO_LOOK_EVERY)).min()
    }

    pub(crate) fn hold_capture_reply(
        &mut self,
        (item, source): (sp_model::Uuid, String),
        showing: Reply,
        send: impl FnOnce(Reply) + 'static,
    ) {
        self.held_capture.push(CaptureReply {
            item,
            source,
            until: Instant::now() + Duration::from_secs(5),
            showing,
            send: Box::new(send),
        });
    }

    /// Holds the reply to a mute until the desk's own word (`answer_mixer`).
    pub(crate) fn hold_mixer_reply(
        &mut self,
        sent: crate::mixer::SentMute,
        reply: Reply,
        send: impl FnOnce(Reply) + 'static,
    ) {
        let until = Instant::now() + crate::mixer::MUTE_WAIT;
        self.held_mixer.push(MixerReply { sent, until, reply, send: Box::new(send) });
    }

    /// Sends each reply held for a mute the desk has said it took, or that it hasn't, or whose
    /// wait is up: only the first says that it is done. Says when to look again.
    pub(crate) fn answer_mixer(&mut self, quitting: bool) -> Option<Instant> {
        let now = Instant::now();
        for held in std::mem::take(&mut self.held_mixer) {
            match held.sent.confirmed(&self.gear.mixer) {
                Some(true) => (held.send)(held.sent.done(held.reply)),
                None if !quitting && now < held.until => self.held_mixer.push(held),
                Some(false) | None => (held.send)(held.reply),
            }
        }
        self.held_mixer.iter().map(|held| held.until.min(now + Duration::from_millis(40))).min()
    }

    /// Holds the reply to a change until it is saved (`answer_saving`).
    pub(crate) fn hold_saving_reply(
        &mut self,
        saving: Vec<crate::gear::here::Saving>,
        reply: Reply,
        send: impl FnOnce(Reply) + 'static,
    ) {
        let until = Instant::now() + SAVE_WAIT;
        self.held_saving.push(SavingReply { saving, until, reply, send: Box::new(send) });
    }

    /// Sends each reply held for a save that is done, or whose wait is up, saying so if what was
    /// changed isn't on the disk. Says when to look again: the thread that saves wakes the app
    /// before that, as a rule.
    pub(crate) fn answer_saving(&mut self, quitting: bool) -> Option<Instant> {
        let now = Instant::now();
        for mut held in std::mem::take(&mut self.held_saving) {
            let done: Vec<_> = held.saving.iter().map(crate::gear::here::Saving::done).collect();
            let waits = done.iter().any(Option::is_none);
            if waits && !quitting && now < held.until {
                self.held_saving.push(held);
                continue;
            }
            if waits {
                held.reply.not_saved(crate::i18n::t(
                    "notices.save.not_yet",
                    "The change is made, but it isn't saved yet: the disk is slow to answer.",
                ));
            }
            done.into_iter().flatten().filter_map(Result::err).for_each(|why| held.reply.not_saved(why));
            (held.send)(held.reply);
        }
        self.held_saving.iter().map(|held| held.until).min()
    }

    pub(crate) fn answer_capture(&mut self, quitting: bool) -> Option<Instant> {
        if self.held_capture.is_empty() {
            return None;
        }
        let now = Instant::now();
        let live = self.live_ndi_item().and_then(|item| Some((item.id, item.ndi_source()?.to_owned())));
        let visibility = self.capture_visibility(crate::capture_media_shown);
        for held in std::mem::take(&mut self.held_capture) {
            let state = self.ndi.capture_state(&held.source);
            let still_live =
                !quitting && live.as_ref().is_some_and(|(id, source)| *id == held.item && *source == held.source);
            if let Some(reply) = capture_show_reply(
                &held.source,
                state.as_ref(),
                &held.showing,
                still_live,
                now >= held.until,
                visibility,
            ) {
                (held.send)(reply);
            } else {
                self.held_capture.push(held);
            }
        }
        self.held_capture.iter().map(|held| held.until.min(now + Duration::from_millis(33))).min()
    }

    /// Whether a `stage` command is one of the newer ones (message, layout).
    fn ctl_stage_more_applies(&self, args: &[String]) -> bool {
        let newer = ["message", "layout", "layouts", "objects", "picture", "frame"];
        args.get(1).is_some_and(|w| newer.iter().any(|word| w.eq_ignore_ascii_case(word)))
    }

    /// What a slide or macro action does, in words, in English.
    pub(crate) fn action_words(&self, action: &sp_model::ShowAction) -> String {
        crate::i18n::with_language(crate::i18n::Language::English, || self.action_said(action))
    }

    /// The same in the window's language, as the window says it.
    pub(crate) fn action_said(&self, action: &sp_model::ShowAction) -> String {
        self.action_named(action, str::to_owned)
    }

    /// The same, with the name of what it acts on given as `named` gives it (quoted, say).
    pub(crate) fn action_named(&self, action: &sp_model::ShowAction, named: impl Fn(&str) -> String) -> String {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return String::new() };
        crate::macros::said(
            action,
            |id| state.messages.iter().find(|x| x.id == id).map(|x| named(&x.name)),
            |id| state.props.iter().find(|x| x.id == id).map(|x| named(&x.name)),
            |id| state.timers.iter().find(|x| x.id == id).map(|x| named(&x.name)),
            |_| crate::macros::step_song_title(&self.show, state, action).map(|title| named(&title)),
            |id| self.show.media().iter().find(|x| x.id == id).map(|x| named(&x.name)),
            |id| state.media_playlists.iter().find(|p| p.id == id).map(|p| named(&p.name)),
            |id| state.versions.iter().find(|v| v.id == id).map(|v| named(&v.name)),
        )
    }

    /// The media playlist playing item after item, by name.
    fn media_playlist_playing(&self) -> Option<String> {
        let id = self.media_cycle.as_ref()?.playlist;
        let state = &self.running.as_ref()?.home_state;
        state.media_playlists.iter().find(|p| p.id == id).map(|p| p.name.clone())
    }

    /// Each timer: its name, kind, whether it runs, and what it shows now.
    fn timer_states(&self) -> Vec<serde_json::Value> {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return Vec::new() };
        let (now, day) = (std::time::Instant::now(), crate::timers::seconds_into_day());
        state
            .timers
            .iter()
            .map(|timer| {
                let kind = crate::make_cli::counts_words(&timer.kind, timer.days, state.clock.known());
                serde_json::json!({
                    "id": timer.id,
                    "name": timer.name,
                    "kind": kind,
                    "days": timer.days,
                    "running": timer.running(),
                    "by_itself": timer.by_clock(),
                    "clear_after_zero": timer.clears(),
                    "shows": timer.text(now, day),
                })
            })
            .collect()
    }

    /// The track the audio player has, whether it is paused, and the volume (0 to 100).
    fn audio_state(&self) -> serde_json::Value {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return serde_json::json!({}) };
        let playing = state.audio_playing;
        // The one playing even when it has been taken out of its playlist.
        let track = playing.track.and_then(|id| state.audio.track(id)).map(|t| t.name.clone());
        serde_json::json!({
            "track": track,
            "paused": playing.paused,
            "seconds": playing.position.as_secs(),
            "length": playing.length.map(|l| l.as_secs()),
            "volume": (state.audio_volume * 100.0).round() as u32,
            "through": state.audio.through,
            "shuffle": state.audio.shuffle,
            "loop": state.audio.looping,
            // Asked to play, and waiting for the sound output to start (a Mac's display asleep).
            "waiting_for_sound_output": self.player.waiting_for_output(),
            // That is for a fill: a Room box with only keys on its displays.
            "waiting_for_a_fill": self.player.waiting_for_output() && self.player.waiting_for_a_fill(),
        })
    }

    /// `timers`: each with its kind, whether it runs, and what it shows.
    fn ctl_timers(&self) -> Reply {
        let timers = self.timer_states();
        let lines: Vec<String> = timers
            .iter()
            .map(|t| {
                format!(
                    "{}: {}, {} ({})",
                    t["name"].as_str().unwrap_or(""),
                    t["kind"].as_str().unwrap_or(""),
                    t["shows"].as_str().unwrap_or(""),
                    if t["running"].as_bool() == Some(true) { "running" } else { "stopped" }
                )
            })
            .collect();
        Reply::with(numbered(&lines), serde_json::json!(timers))
    }

    /// `values`: each live value with its kind and what `{NAME}` shows (a list: which item of
    /// how many), when it was set and whether it is stale; as JSON, what each holds (a list whole).
    fn ctl_values(&self) -> Reply {
        use crate::i18n::{current, t, tf};
        use crate::live_values::kind_word;
        let now = crate::live_values::now_ms();
        let entries = self.running.as_ref().map_or(&[][..], |r| r.home_state.live_values.entries.as_slice());
        let mut lines = Vec::new();
        let mut data = Vec::new();
        for entry in entries {
            let mut status = entry.status(now, current(), true);
            status["id"] = serde_json::json!(entry.definition.id);
            let kind = kind_word(entry.definition.kind);
            let shown = match (&status["current"], &status["count"]) {
                (serde_json::Value::Number(at), serde_json::Value::Number(count)) => tf(
                    "live_values.item_of",
                    "item {at} of {count}",
                    &[("at", &at.to_string()), ("count", &count.to_string())],
                ),
                _ => status["shown"].as_str().unwrap_or("").to_owned(),
            };
            let set_at = entry.reading.set_at.map_or_else(
                || t("live_values.never", "never set").to_owned(),
                |at| {
                    i64::try_from(at)
                        .ok()
                        .and_then(|at| jiff::Timestamp::from_millisecond(at).ok())
                        .map_or_else(|| at.to_string(), |time| time.to_string())
                },
            );
            let freshness = if status["stale"].as_bool() == Some(true) {
                t("live_values.stale", "stale")
            } else {
                t("live_values.not_stale", "not stale")
            };
            lines.push(format!("{}: {kind}, {shown} ({set_at}, {freshness})", entry.definition.name));
            data.push(status);
        }
        Reply::with(numbered(&lines), serde_json::json!(data))
    }

    /// `messages`: each with its words (tokens such as {Timer: Sermon} as written), whether it
    /// shows and whether it is the quick message.
    pub(crate) fn ctl_messages(&self) -> Reply {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return Reply::done("(none)") };
        let live = state.message_live.as_ref().map(|(message, _)| message.id);
        let lines: Vec<String> = state
            .messages
            .iter()
            .map(|m| {
                let words = if m.text.trim().is_empty() {
                    "no words".to_owned()
                } else {
                    format!("\u{201c}{}\u{201d}", m.text)
                };
                format!("{}: {words}{}", m.name, if live == Some(m.id) { " (showing)" } else { "" })
            })
            .collect();
        let data: Vec<serde_json::Value> = state
            .messages
            .iter()
            .map(|m| {
                serde_json::json!({
                    "id": m.id,
                    "name": m.name,
                    "text": m.text,
                    "showing": live == Some(m.id),
                    "leaves_after": m.dismiss_after,
                    "look": crate::messages::look_word(m.look),
                    "quick": m.quick,
                })
            })
            .collect();
        Reply::with(numbered(&lines), serde_json::json!(data))
    }

    /// `props`: each, and whether it is on screen.
    pub(crate) fn ctl_props(&self) -> Reply {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return Reply::done("(none)") };
        let on = |id: sp_model::Uuid| state.props_live.iter().any(|(have, _)| have.id == id);
        let lines: Vec<String> =
            state.props.iter().map(|p| format!("{}{}", p.name, if on(p.id) { " (on screen)" } else { "" })).collect();
        // A prop on screen that follows live values: its words and the values' pictures, as the
        // screens show them (as `status` gives the live slide's).
        let live = state.live_values.shared();
        let shown = |id: sp_model::Uuid| {
            let (prop, _) = state.props_live.iter().find(|(have, _)| have.id == id)?;
            Some((crate::links::shown_words(&prop.slide, &live), crate::links::shown_pictures(&prop.slide, &live)))
        };
        let data: Vec<serde_json::Value> = state
            .props
            .iter()
            .map(|p| {
                let mut entry =
                    serde_json::json!({"id": p.id, "name": p.name, "on": on(p.id), "clears_after": p.auto_clear});
                if let Some((words, pictures)) = shown(p.id) {
                    entry["shown_words"] = serde_json::json!(words);
                    entry["shown_pictures"] = serde_json::json!(pictures);
                }
                entry
            })
            .collect();
        Reply::with(numbered(&lines), serde_json::json!(data))
    }

    /// `macros`: each with what it does, step by step.
    pub(crate) fn ctl_macros(&self) -> Reply {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return Reply::done("(none)") };
        let steps = |m: &crate::macros::Macro| -> Vec<String> {
            m.actions.iter().map(|action| self.action_words(action)).collect()
        };
        let lines: Vec<String> = state
            .macros
            .iter()
            .map(|m| {
                let when = if m.on_startup { " (runs when SoftPresenter opens)" } else { "" };
                match steps(m) {
                    steps if steps.is_empty() => format!("{}{when}: no steps", m.name),
                    steps => format!("{}{when}: {}", m.name, steps.join("; ")),
                }
            })
            .collect();
        let data: Vec<serde_json::Value> = state
            .macros
            .iter()
            .map(|m| {
                serde_json::json!({"id": m.id, "name": m.name, "steps": steps(m), "runs_when_opening": m.on_startup})
            })
            .collect();
        Reply::with(numbered(&lines), serde_json::json!(data))
    }

    fn ctl_songs(&self) -> Reply {
        // A song whose file changed outside the app (looked at now), or that waits on Reload or
        // Keep mine, is marked.
        let waiting = |at: usize| {
            let file_changed =
                self.sources.get(at).cloned().flatten().is_some_and(|path| {
                    self.stamps.check(&crate::load::song_file_for(&path)) != crate::outside::Now::Same
                });
            file_changed
                || self
                    .running
                    .as_ref()
                    .is_some_and(|r| r.home_state.notices.asks_about(crate::outside::Waiting::Song(at)))
        };
        songs_reply(&self.listed_songs(), self.show.presentations(), waiting)
    }

    /// `themes --ids` and `themes --rev`: the names, and each theme's number, id and revision
    /// (for `if_rev`), in the order `themes` numbers them.
    fn ctl_themes_with_ids(&self) -> Reply {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else {
            return Reply::with("", serde_json::json!({"names": [], "themes": []}));
        };
        let themes: Vec<serde_json::Value> = state
            .theme_names
            .iter()
            .zip(&state.theme_ids)
            .enumerate()
            .map(|(at, (name, id))| {
                let rev = self.themes.iter().find(|theme| theme.id == *id).map(revs::rev_of);
                serde_json::json!({"number": at + 1, "id": id, "name": name, "rev": rev})
            })
            .collect();
        Reply::with(numbered(&state.theme_names), serde_json::json!({"names": state.theme_names, "themes": themes}))
    }

    fn ctl_named_list(&self, _kind: &str, names: impl Fn(&crate::home::HomeState) -> Vec<String>) -> Reply {
        let names = self.running.as_ref().map(|r| names(&r.home_state)).unwrap_or_default();
        Reply::with(numbered(&names), serde_json::json!(names))
    }

    fn ctl_go(&mut self, args: &[String]) -> Result<Reply, String> {
        let (song_words, slide) = go_words(args);
        let at = self.find_song(&song_words)?;
        let slide = self.go_slide(at, slide.as_deref())?;
        Ok(self.go_song(at, slide))
    }

    /// The slide of the song at `at` that `go SONG [SLIDE]` puts on screen: the one of that
    /// number or id, else its first in the order sung that isn't switched off.
    pub(crate) fn go_slide(&self, at: usize, slide: Option<&str>) -> Result<usize, String> {
        let song = self.show.presentations().get(at).ok_or("That song is gone.")?;
        if song.slide_count() == 0 {
            return Err(format!("{} has no slides.", song.title));
        }
        Ok(match slide {
            Some(word) => match (self.slide_named(song, word)?, word.parse::<usize>()) {
                (Some(index), _) => index,
                (None, Ok(number)) if (1..=song.slide_count()).contains(&number) => number - 1,
                (None, _) => return Err(no_such_slide(&song.title, song.slide_count(), word)),
            },
            None => song.order().into_iter().find(|s| song.slide(*s).is_some_and(|(_, sl)| sl.enabled)).unwrap_or(0),
        })
    }

    /// The place of the slide of a song an id names, wherever it stands in it by now; `None` when
    /// the word isn't an id. A page told that it is gone is told so in the app's language.
    fn slide_named(&self, song: &sp_model::Presentation, word: &str) -> Result<Option<usize>, String> {
        crate::slide_cli::slide_by_id(song, word).map_err(|why| {
            if !self.remote_call {
                return why;
            }
            let text = crate::i18n::tf(
                "control.plan.moved",
                "{what} changed since this was planned, so nothing was done. Look again, then try once more.",
                &[("what", &song.title)],
            );
            not_found_said(why, text)
        })
    }

    /// `go SONG [SLIDE]` carried out, once both are found: the slide on screen. Its reply.
    pub(crate) fn go_song(&mut self, at: usize, slide: usize) -> Reply {
        // The window stays on the song and item it has open.
        self.with_state(|state| {
            state.show_from_item(None);
            state.show_by_command(at);
        });
        self.apply(vec![Command::GoTo(SlideRef { presentation: at, slide })]);
        Reply::done(self.live_words())
    }

    /// `audience on|off` carried out, and its reply.
    pub(crate) fn audience_on(&mut self, on: bool) -> Reply {
        self.apply(vec![Command::SetOutputEnabled(on)]);
        Reply::done(format!("The audience screens are {}.", if on { "on" } else { "off" }))
    }

    /// `stage on|off` carried out, and its reply.
    pub(crate) fn stage_on(&mut self, on: bool) -> Reply {
        self.with_state(|state| state.stage_on = on);
        Reply::done(format!("The stage screens are {}.", if on { "on" } else { "off" }))
    }

    /// The place in the playlist in front of the item an aim names, if the playlist is as the
    /// aim last saw it.
    pub(crate) fn aimed_item(&self, aim: &Aim) -> Result<usize, String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let list = state.services.front();
        // An item's `uid` names it exactly, wherever it has been moved to since: no `--rev` needed.
        if let Ok(uid) = sp_model::Uuid::parse_str(aim.item.trim()) {
            return list.place_of_uid(uid).ok_or_else(|| {
                crate::i18n::tf(
                    "remote.refused.item_gone",
                    "That item is no longer in {playlist}; look again and try once more.",
                    &[("playlist", &list.name)],
                )
            });
        }
        if aim.rev.as_ref().is_some_and(|rev| *rev != list.rev()) {
            return Err(crate::i18n::tf(
                "remote.refused.playlist_changed",
                "{playlist} has changed since it was last looked at; look again and try once more.",
                &[("playlist", &list.name)],
            ));
        }
        let titles: Vec<String> = list.items.iter().map(|item| item.title().to_owned()).collect();
        // The start of its `uid` (`#3f2a`) names it as exactly.
        if crate::commands::ids::id_typed(&aim.item).is_some() {
            return find_by_id("item", &titles, &list.uids(), &aim.item)
                .map_err(|problem| format!("{problem} {} has {} items.", list.name, titles.len()));
        }
        find_in_order("item", &titles, &aim.item, aim.rev.is_some())
            .map_err(|problem| format!("{problem} {} has {} items.", list.name, titles.len()))
    }

    /// The number (from 1) of the slide the words after `go --aim ITEM` name, of the item at that
    /// place of the playlist in front: a number, or the id of a song's slide, which finds it
    /// wherever it stands by now. A passage's slides are made anew each time, ids and all, so no
    /// id can name one.
    pub(crate) fn aimed_slide(&self, item: usize, words: &[String]) -> Result<Option<usize>, String> {
        let usage = || "go --aim ITEM [SLIDE] [--rev REV]".to_owned();
        let word = match words {
            [] => return Ok(None),
            [word] => word,
            _ => return Err(usage()),
        };
        if crate::commands::ids::id_typed(word).is_none() {
            return word.parse().map(Some).map_err(|_| usage());
        }
        let (stops, titles) = self.playlist_stops();
        let song = match stops.get(item) {
            Some(crate::running::Stop::Song { at, .. }) => self.show.presentations().get(*at),
            _ => None,
        };
        let Some(song) = song else {
            let title = titles.get(item).map(String::as_str).unwrap_or_default();
            return Err(format!("Only a song's slides are found by their ids: give {title}'s slide by its number."));
        };
        Ok(self.slide_named(song, word)?.map(|at| at + 1))
    }

    /// `go --aim ITEM [SLIDE]`: a slide of an item of the playlist in front on screen (its first
    /// without SLIDE; a picture, video or media playlist shown, as 1), for a remote page that
    /// keeps its own open item: the window's open item, chosen song and page stay as they are, and
    /// Next at the computer goes on from the slide, as after `go SONG`.
    pub(crate) fn go_aimed(&mut self, item: usize, words: &[String]) -> Result<Reply, String> {
        let slide = self.aimed_slide(item, words)?;
        let (stops, titles) = self.playlist_stops();
        let title = titles.get(item).cloned().unwrap_or_default();
        let before = self.show.live();
        let presentation = match (stops.get(item), slide) {
            (Some(crate::running::Stop::Song { at, .. }), Some(_)) => Some(*at),
            (Some(crate::running::Stop::Passage), Some(number)) => {
                let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
                let Some(crate::service::Item::Passage(saved)) = state.services.front().items.get(item).cloned() else {
                    return Err(format!("Could not open {title}."));
                };
                let at =
                    self.show.beside_songs(|show| crate::item_slide_for_a_command(show, state, &saved, &title, number));
                Some(at?.presentation)
            }
            (Some(crate::running::Stop::Media(Some(_)) | crate::running::Stop::MediaPlaylist(true)), Some(n))
                if n != 1 =>
            {
                return Err(format!("{title} has one thing to show: say 1 to show it."));
            }
            (Some(crate::running::Stop::Nothing) | None, _)
            | (Some(crate::running::Stop::Media(None) | crate::running::Stop::MediaPlaylist(false)), _) => {
                return Err(format!("{title} has nothing to show."));
            }
            _ => None,
        };
        match (presentation, slide) {
            (Some(at), Some(number)) => {
                let count = self.show.presentations().get(at).map_or(0, |song| song.slide_count());
                if !(1..=count).contains(&number) {
                    return Err(no_such_slide(&title, count, &number.to_string()));
                }
                // On screen from this item before it goes up, so the theme version it follows
                // is this item's (of a song the playlist has twice, this copy's).
                self.with_state(|state| state.show_from_item(Some(item)));
                self.apply(vec![Command::GoTo(SlideRef { presentation: at, slide: number - 1 })]);
            }
            _ => self.start_item_as(item, false, false)?,
        }
        // A picture shown leaves the song on screen, and what leads, as they are.
        if let Some(live) = self.show.live()
            && stops.get(item).is_some_and(|stop| stop.went_up(before, Some(live)))
        {
            self.with_state(|state| state.show_by_command(live.presentation));
        }
        Ok(Reply::done(self.live_words()))
    }

    /// `notices`, `notices seen`, `notices clear`, `notices answer N ANSWER`: the list under the
    /// status button, as the window has it (`notices.rs`). An answer is one the question itself
    /// offers, carried out as its button carries it out.
    fn ctl_notices(&mut self, args: &[String]) -> Result<Reply, String> {
        let usage = "notices | notices seen | notices clear | notices answer N ANSWER";
        match args.get(1).map(|w| w.to_lowercase()).as_deref() {
            None => {
                let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
                let mut entries = state.notices.to_vec();
                if self.outside_call() {
                    entries = entries.iter().map(crate::notices::Notice::for_elsewhere).collect();
                }
                let lines: Vec<String> = entries
                    .iter()
                    .map(|notice| {
                        let kind = serde_json::to_value(notice.kind)
                            .ok()
                            .and_then(|k| k.as_str().map(str::to_owned))
                            .unwrap_or_default();
                        let mut answers: Vec<&str> = notice.actions.iter().map(|action| action.id.as_str()).collect();
                        if state.notices.is_keychain(notice.id) {
                            answers.push(crate::notices::keychain::RETRY);
                        }
                        let answers = if answers.is_empty() {
                            String::new()
                        } else {
                            format!("   (answer: {})", answers.join(", "))
                        };
                        format!(
                            "{:>3}. [{kind}] {}{}{answers}",
                            notice.id,
                            notice.text,
                            if notice.seen { "" } else { "  (new)" }
                        )
                    })
                    .collect();
                let text = if lines.is_empty() { "No notices.".to_owned() } else { lines.join("\n") };
                Ok(Reply::with(text, serde_json::to_value(&entries).unwrap_or_default()))
            }
            Some("seen" | "clear") => crate::commands::settings::services::now(self, args),
            Some("answer") => {
                let (Some(id), Some(answer), None) =
                    (args.get(2).and_then(|n| n.parse::<u64>().ok()), args.get(3), args.get(4))
                else {
                    return Err(usage.to_owned());
                };
                if answer.eq_ignore_ascii_case(crate::notices::keychain::RETRY) {
                    return self.notices_keychain_again(id);
                }
                if let Some(act) = crate::camera_access::Act::of(answer) {
                    return self.answer_camera(id, act);
                }
                let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
                let (what, reload) = state
                    .notices
                    .answer(id, answer)
                    .ok_or_else(|| format!("Notice {id} isn't a question that takes the answer {answer}."))?;
                if matches!(
                    what,
                    crate::outside::Waiting::AsWritten(_)
                        | crate::outside::Waiting::AsPictures(_)
                        | crate::outside::Waiting::Pack(_)
                        | crate::outside::Waiting::LookInPack(_)
                        | crate::outside::Waiting::SeeSongs(_)
                        | crate::outside::Waiting::TakeBack(_)
                        | crate::outside::Waiting::SavedFile(_)
                ) {
                    self.only_at_the_computer(crate::remote::policy::AtComputer::ImportSongs)?;
                }
                // An assistant's question is the person's, at the computer: never a page's, nor an
                // assistant's own (the catalog and the never-list keep both out before this).
                if matches!(what, crate::outside::Waiting::Agent(_)) && self.outside_call() {
                    return Err(
                        "An AI assistant's question is answered at the computer, in SoftPresenter's window.".to_owned()
                    );
                }
                let mark = state.notices.mark();
                match what {
                    // Refused when it would take away what is being edited at the computer.
                    crate::outside::Waiting::Song(song) if reload && self.open_in_editor(song) => {
                        let (title, _) = self.reload_song(song, true)?;
                        self.outside_answered(Ok(title), true);
                    }
                    _ => self.choose_outside(what, reload),
                }
                let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
                let said = state.notices.said_since(mark).unwrap_or("Answered.").to_owned();
                Ok(Reply::done(said))
            }
            Some(_) => Err(usage.to_owned()),
        }
    }

    fn ctl_select(&mut self, typed: &str) -> Result<Reply, String> {
        let at = self.find_song(typed)?;
        Ok(self.select_song(at))
    }

    /// `select SONG` carried out, once the song is found: its slides shown in the window, the
    /// playlist's open item and the Bible page left. Its reply.
    pub(crate) fn select_song(&mut self, at: usize) -> Reply {
        self.apply(vec![Command::Select(at)]);
        self.with_state(|state| {
            state.bible_open = false;
            state.services.chosen = None;
        });
        let title = self.show.presentations().get(at).map(|s| s.title.clone()).unwrap_or_default();
        Reply::done(format!("Showing {title}'s slides."))
    }

    fn ctl_clear(&mut self, what: &str) -> Result<Reply, String> {
        let clearing = clearing(what)?;
        Ok(self.clear(clearing, what))
    }

    /// `clear WHAT` carried out, once what it takes off is found; the reply names it `what`, as
    /// typed.
    pub(crate) fn clear(&mut self, clearing: Clearing, what: &str) -> Reply {
        match clearing {
            Clearing::All => self.apply(vec![Command::ClearAll]),
            Clearing::Layer(layer) => self.apply(vec![Command::Clear(layer)]),
            Clearing::Announcements => self.stop_announcements(),
        }
        Reply::done(format!("Cleared {what}."))
    }

    /// The Announcements layer taken off, as its Stop does: for `clear announcements` and
    /// `announce stop`.
    pub(crate) fn stop_announcements(&mut self) {
        self.with_state(|state| state.announcement_request = Some(None));
        self.handle_announcement();
    }

    /// `announce stop` carried out, and its reply.
    pub(crate) fn announce_stop(&mut self) -> Reply {
        self.stop_announcements();
        Reply::done("The Announcements layer is clear.")
    }

    fn ctl_view(&mut self, which: &str) -> Result<Reply, String> {
        let at = view_numbered(which)?;
        self.view_stays(at)?;
        Ok(self.switch_view(at))
    }

    /// Whether `view WHICH` may switch the window: refused to a page, a button, a deck's key and an
    /// assistant while the operator is in the middle of something another view would take away; the
    /// next key pressed there would otherwise be the show's.
    pub(crate) fn view_stays(&self, at: usize) -> Result<(), String> {
        let state = self.running.as_ref().map(|running| &running.home_state).filter(|_| self.outside_call());
        match state.is_some_and(|state| state.view_takes_unfinished(at)) {
            true => Err(crate::home::not_switched(self.remote_call)),
            false => Ok(()),
        }
    }

    /// `view WHICH` carried out, once the view is found by its number (`view_numbered`). Its
    /// reply.
    pub(crate) fn switch_view(&mut self, at: usize) -> Reply {
        self.with_state(|state| state.view_request = Some(at));
        let name = VIEWS[at];
        Reply::done(format!("Switching to the {name} view."))
    }

    /// Each screen, and what it is doing: filling a display, in a window, sending over NDI, or
    /// off and why; and a see-through screen's alpha, or whose key a key screen shows (and
    /// why it shows black, when it can't).
    pub(crate) fn ctl_screens(&self) -> Reply {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else {
            return Reply::with("", serde_json::json!([]));
        };
        let size_of = |at: usize| state.screen_sizes.get(at).copied().flatten();
        let shown: Vec<bool> = state.screen_status.iter().map(|(_, shown)| *shown).collect();
        // Scripts read this: in English whatever the window speaks. What each screen is doing
        // was said in the window's language; the key's trouble is said again in English.
        let statuses: Vec<(String, bool)> = state
            .screen_status
            .iter()
            .map(|(doing, shown)| (crate::screens::status_in_english(doing), *shown))
            .collect();
        let trouble = |at: usize| {
            crate::i18n::with_language(crate::i18n::Language::English, || {
                crate::screens::key_trouble(&state.screens, at, &shown)
            })
        };
        #[cfg(target_os = "linux")]
        let on_planes = |id: sp_model::Uuid| self.planes.as_ref().and_then(|planes| planes.road(id));
        #[cfg(not(target_os = "linux"))]
        let on_planes = |_: sp_model::Uuid| None::<String>;
        // On such a box: whether the screen's display carries the sound (the ALSA device it
        // opens, or "none" for a key), and in words.
        #[cfg(target_os = "linux")]
        let sound_of = |id: sp_model::Uuid| self.planes.as_ref().and_then(|planes| planes.sound_of(id));
        #[cfg(not(target_os = "linux"))]
        let sound_of = |_: sp_model::Uuid| None::<(String, String)>;
        let lines: Vec<String> = state
            .screens
            .iter()
            .enumerate()
            .map(|(at, screen)| {
                let mut line = match statuses.get(at) {
                    Some((doing, _)) => format!("{}: {doing}", screen.name),
                    None => screen.name.clone(),
                };
                if let Some((format, _)) = crate::screens::decklink_format(screen, &state.decklink) {
                    line.push_str(&format!("; format {format}"));
                }
                if let Some(road) = on_planes(screen.id) {
                    line.push_str(&format!("; {road}"));
                }
                if let Some((_, sound)) = sound_of(screen.id) {
                    line.push_str(&format!("; {sound}"));
                }
                if let Some(background) = crate::screens::background_words(&state.screens, at) {
                    line.push_str(&format!("; {background}"));
                }
                if let Some(picture) = screen.picture_words(size_of(at)) {
                    line.push_str(&format!("; {picture}"));
                }
                if screen.kind == crate::screens::Kind::Audience && !screen.look.voxlive {
                    line.push_str("; no VoxLive captions");
                }
                if matches!(screen.output, crate::screens::Output::Ndi(_)) && !screen.sound {
                    line.push_str("; no sound");
                }
                if matches!(screen.output, crate::screens::Output::Ndi(_)) && screen.rate != Default::default() {
                    line.push_str(&format!("; {} pictures a second", screen.rate.name()));
                }
                if let Some(trouble) = trouble(at) {
                    line.push_str(&format!(" ({trouble})"));
                }
                line
            })
            .collect();
        let data: Vec<serde_json::Value> = state
            .screens
            .iter()
            .enumerate()
            .map(|(at, screen)| {
                let (doing, shown_now) = statuses.get(at).cloned().unwrap_or_default();
                let audience = screen.kind == crate::screens::Kind::Audience;
                let key_of = screen.look.key_of.filter(|_| audience).and_then(|fill| {
                    state.screens.iter().find(|other| other.id == fill).map(|other| other.name.clone())
                });
                let see_through = screen.look.see_through.filter(|_| audience && screen.look.key_of.is_none());
                let format = crate::screens::decklink_format(screen, &state.decklink);
                serde_json::json!({
                    "id": screen.id,
                    "name": screen.name,
                    // Its own id, and its revision, for `if_rev`.
                    "id": screen.id,
                    "rev": revs::screen_rev(screen),
                    "kind": if audience { "audience" } else { "stage" },
                    "doing": doing,
                    "shown": shown_now,
                    // The screen's own switch: off, it keeps where it goes.
                    "on": screen.on,
                    "format": match &screen.output {
                        crate::screens::Output::DeckLink(out) => Some(out.mode.clone()),
                        crate::screens::Output::Display(_) | crate::screens::Output::Automatic => screen.format.clone(),
                        _ => None,
                    },
                    // On a box with no window system: the mode its display is driven at, and
                    // how a key leaves beside its fill (or why not in the same commit).
                    "planes": on_planes(screen.id),
                    // On such a box: the ALSA device the sound opens, for the screen it goes out
                    // with ("none" for a key, whose display never carries it).
                    "sound_out": sound_of(screen.id).map(|(device, _)| device),
                    "format_from": format.as_ref().map(|(_, from)| *from),
                    "format_words": format.map(|(words, _)| words),
                    "background": if see_through.is_some() { "see-through" } else { "solid" },
                    "alpha": see_through.map(crate::screens::Alpha::name),
                    "key_of": key_of,
                    // How it shows the slide on its own shape, the part kept where it is filled,
                    // and its size, where that is known.
                    "picture": if screen.picture.is_whole() { "whole" } else { "fill" },
                    "keep": match screen.picture {
                        sp_model::Placing::Whole => None,
                        sp_model::Placing::Fill(keep) => Some(crate::screens::keep_word(keep, screen.picture_size(size_of(at)))),
                    },
                    // The part of its display it uses (null: all of it), as it was given.
                    "part": screen.used_part().map(|part| serde_json::json!({
                        "wide": part.wide, "high": part.high, "left": part.left, "top": part.top,
                    })),
                    "size": size_of(at).map(|(w, h)| [w, h]),
                    // Whether it shows VoxLive's captions while they are on screen (an audience
                    // screen's switch; a stage screen never does).
                    "voxlive": audience.then_some(screen.look.voxlive),
                    "sound": matches!(screen.output, crate::screens::Output::Ndi(_)).then_some(screen.sound),
                    "rate": matches!(screen.output, crate::screens::Output::Ndi(_)).then(|| screen.rate.name()),
                    "key_trouble": trouble(at),
                })
            })
            .collect();
        Reply::with(numbered(&lines), serde_json::json!(data))
    }

    pub(crate) fn ctl_libraries(&self) -> Reply {
        let Some(state) = self.running.as_ref().map(|r| &r.home_state) else { return Reply::done("(none)") };
        // Each library's songs, and how many of them can't be found.
        let finder = crate::studio::SongFinder::new(&self.show, state);
        let counts: Vec<(usize, usize)> = state
            .libraries
            .iter()
            .map(|l| {
                let missing = l.songs.iter().filter(|key| finder.find(key).is_none()).count();
                (l.songs.len(), missing)
            })
            .collect();
        let lines: Vec<String> = state
            .libraries
            .iter()
            .zip(&counts)
            .map(|(l, (songs, missing))| {
                let plural = if *songs == 1 { "" } else { "s" };
                match missing {
                    0 => format!("{} ({songs} song{plural})", l.name),
                    _ => format!("{} ({songs} song{plural}, {missing} missing)", l.name),
                }
            })
            .collect();
        let data: Vec<serde_json::Value> = state
            .libraries
            .iter()
            .zip(&counts)
            .map(|(l, (songs, missing))| serde_json::json!({"id": l.id, "name": l.name, "songs": songs, "missing": missing}))
            .collect();
        Reply::with(numbered(&lines), serde_json::json!(data))
    }

    fn ctl_library(&mut self, args: &[String]) -> Result<Reply, String> {
        if args.len() == 2 && args[1].eq_ignore_ascii_case("list") {
            return Ok(self.ctl_libraries());
        }
        if args.get(1).is_some_and(|word| word.eq_ignore_ascii_case("tidy")) {
            return self.ctl_library_tidy(args.get(2..).unwrap_or_default());
        }
        // `library open|new|rename|delete|move|add|remove` are carried out by plan and apply
        // (`commands::songs`), and never come here.
        let (names, ids): (Vec<String>, Vec<sp_model::Uuid>) = self
            .running
            .as_ref()
            .map(|r| r.home_state.libraries.iter().map(|l| (l.name.clone(), l.id)).unzip())
            .unwrap_or_default();
        match args.get(1).map(|w| w.to_lowercase()).as_deref() {
            Some(_) => {
                // `library NAME`: its songs, one that can't be found marked as missing.
                let at = find_by_id("library", &names, &ids, &rest(args, 1))?;
                let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
                let library = state.libraries.get(at).ok_or("No such library.")?;
                // As data, each song has its place in the library, its title and its stable id
                // (what `go`, `slides` and `slide` take), or none when it can't be found.
                let finder = crate::studio::SongFinder::new(&self.show, state);
                let found: Vec<(String, Option<sp_model::Uuid>)> = library
                    .songs
                    .iter()
                    .map(|key| match finder.find(key) {
                        Some(index) => {
                            let song = &self.show.presentations()[index];
                            (song.title.clone(), Some(song.id))
                        }
                        None => (format!("{} (missing)", key.strip_prefix("title:").unwrap_or("a song")), None),
                    })
                    .collect();
                let songs: Vec<String> = found.iter().map(|(title, _)| title.clone()).collect();
                let data: Vec<serde_json::Value> = found
                    .iter()
                    .enumerate()
                    .map(|(place, (title, id))| {
                        serde_json::json!({"number": place + 1, "title": title, "id": id, "missing": id.is_none()})
                    })
                    .collect();
                Ok(Reply::with(format!("{}\n{}", library.name, numbered(&songs)), serde_json::json!(data)))
            }
            None => Err("library NAME, library open NAME, or library open all".to_owned()),
        }
    }

    fn ctl_playlists(&self, with_rev: bool) -> Reply {
        let state = self.running.as_ref().map(|r| &r.home_state);
        let names: Vec<String> =
            state.map(|s| s.services.list.iter().map(|p| p.name.clone()).collect()).unwrap_or_default();
        let data = if with_rev {
            // Each playlist's own revision too (its items'), for `if_rev`.
            let playlists: Vec<serde_json::Value> = state
                .map(|s| s.services.list.iter().map(|p| serde_json::json!({"name": p.name, "rev": p.rev()})).collect())
                .unwrap_or_default();
            serde_json::json!({"names": names, "rev": state.map(|s| s.services.order_rev()), "playlists": playlists})
        } else {
            serde_json::json!(names)
        };
        Reply::with(numbered(&names), data)
    }

    fn ctl_playlist(&mut self, args: &[String]) -> Result<Reply, String> {
        if args.len() == 2 && args[1].eq_ignore_ascii_case("list") {
            return Ok(self.ctl_playlists(false));
        }
        if let Some(result) = self.ctl_playlist_change(args) {
            return result;
        }
        let names: Vec<String> = self
            .running
            .as_ref()
            .map(|r| r.home_state.services.list.iter().map(|p| p.name.clone()).collect())
            .unwrap_or_default();
        // `playlist [NAME]`: the items of a playlist, or of the one in front. (`playlist open`,
        // `playlist add` and the other changes are carried out by plan and apply, as
        // `control()` hands them over: `commands::playlists`.)
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let at = match rest(args, 1) {
            typed if typed.trim().is_empty() => state.services.front_at(),
            typed => find("playlist", &names, &typed)?,
        };
        let name = state.services.list.get(at).ok_or("No such playlist.")?.name.clone();
        // Each item says what it is; a song, picture, video or media playlist that can't be found
        // is kept, and shown as missing. A remote page has each item's text in the window's
        // language, as the playlist part gives it.
        let (lines, data) = self.playlist_listing(at, self.remote_call);
        Ok(Reply::with(format!("{name}\n{}", numbered(&lines)), serde_json::json!(data)))
    }

    /// `canva [status]`, `canva sync`: Canva Sync. A sync takes minutes, so `canva sync` answers
    /// at once with a job (`sp job N`, or `--wait`). No reply has a secret or token in it.
    fn ctl_canva(&mut self, args: &[String]) -> Result<Reply, String> {
        use crate::canva::Status;
        match args.get(1).map(|w| w.to_lowercase()).as_deref() {
            None | Some("status") => {}
            Some("retry") if args.len() == 2 => return self.canva_retry(),
            Some("stop") if args.len() == 2 => return self.canva_stop(),
            Some("sync") => {
                self.canva.sync_now()?;
                let job = self.start_job();
                self.canva.job = Some(job);
                return Ok(Reply::done("Syncing from Canva: the export takes a few minutes."));
            }
            // The client ID and secret come on the standard input, never as arguments.
            Some("connect") => {
                let given = args.get(2).cloned().unwrap_or_default();
                let mut words = given.split_whitespace();
                let (Some(id), Some(secret), None) = (words.next(), words.next(), words.next()) else {
                    return Err("Give the integration's client ID and secret on the standard input, on one line: \
                                echo \"$CLIENT_ID $CLIENT_SECRET\" | sp canva connect"
                        .to_owned());
                };
                self.canva.sign_in(id, secret)?;
                return Ok(Reply::done(
                    "Canva's sign-in is open in the browser: agree there, then sp canva says how it went.",
                ));
            }
            Some("import") => {
                if !self.canva.old_here {
                    return Err("The old sync script's sign-in isn't on this computer.".to_owned());
                }
                self.canva.import_old()?;
                return Ok(Reply::done(
                    "Bringing in the old sync script's sign-in; then switch the old script off (sp canva says how).",
                ));
            }
            Some("presentation") if args.len() > 2 => {
                self.canva.set_design(&rest(args, 2))?;
                return Ok(Reply::done("Reading the presentation's pages; sp canva pages lists them."));
            }
            Some("pages") => {
                let divider = self.canva.settings.divider.clone();
                let lines: Vec<String> = self
                    .canva
                    .pages
                    .iter()
                    .map(|page| {
                        let mark = if page.id.is_some() && page.id == divider { " (divider)" } else { "" };
                        format!("page {}{mark}", page.number)
                    })
                    .collect();
                if lines.is_empty() {
                    return Err("No pages read yet: sp canva presentation LINK.".to_owned());
                }
                return Ok(Reply::with(lines.join("\n"), serde_json::json!(lines)));
            }
            Some("divider") => return crate::commands::settings::services::now(self, args),
            Some("disconnect") => {
                if !args.iter().any(|w| w == "--yes") {
                    return Err("This forgets Canva Sync's sign-in on this computer. Add --yes to do it.".to_owned());
                }
                self.canva.disconnect()?;
                return Ok(Reply::done("Forgot Canva Sync's sign-in on this computer."));
            }
            _ => {
                return Err(
                    "canva | canva sync [--wait] | canva stop | canva retry | canva connect (ID and secret on \
                            the standard input) | canva import | canva presentation LINK | canva pages | canva \
                            divider N | canva disconnect --yes"
                        .to_owned(),
                );
            }
        }
        let canva = &self.canva;
        let settings = &canva.settings;
        let mut lines = vec![match &canva.status {
            Status::Reading => "Canva Sync: reading its sign-in…".to_owned(),
            Status::NotConnected => "Canva Sync: not signed in (Settings › Integrations › Canva Sync).".to_owned(),
            Status::Connected => {
                // An assistant has no use for the integration's id.
                match canva.client_hint().filter(|_| !self.mcp_call) {
                    Some(hint) => format!("Canva Sync: signed in (integration {hint})."),
                    None => "Canva Sync: signed in.".to_owned(),
                }
            }
            Status::Doubtful(why) | Status::Refused(why) => format!("Canva Sync: {why}"),
        }];
        lines.push(match (&settings.design, settings.divider_number) {
            (Some(design), Some(number)) if settings.divider.is_some() => {
                format!(
                    "Presentation {design}; divider page {number}, so pages 1 to {} are exported.",
                    number.saturating_sub(1)
                )
            }
            (Some(design), _) => format!("Presentation {design}; no divider page chosen yet."),
            (None, _) => "No presentation chosen yet.".to_owned(),
        });
        lines.push(format!("The video goes in Media › {} in the library.", crate::canva::FOLDER));
        if canva.phase.busy() {
            lines.push(format!("Now: {}", canva.phase.words()));
        }
        if let (Some(at), Some(file)) = (&settings.updated_at, &settings.updated_file) {
            lines.push(format!("Last video: {file} ({at})."));
        }
        let problem = canva.said.as_ref().filter(|(_, good, _)| !good).map(|(words, _, _)| words.clone());
        if let Some(problem) = &problem {
            lines.push(format!("Last problem: {problem}"));
        }
        if canva.old_here && canva.status != Status::Connected {
            lines.push("The old sync script's sign-in is on this computer: sp canva import takes it over.".to_owned());
        }
        // The steps name places in the user's home folder: said at the computer only.
        if settings.old_script_warning && !self.outside_call() {
            lines.push(
                "Switch the old sync script off now (whichever refreshes the sign-in next breaks the other's):"
                    .to_owned(),
            );
            lines.extend(
                crate::canva::switch_off_steps(&canva.places, &canva.old_jobs)
                    .into_iter()
                    .map(|step| format!("  {step}")),
            );
        }
        let data = serde_json::json!({
            "signed_in": canva.status == Status::Connected,
            "presentation": settings.design,
            "divider_page": settings.divider_number,
            "busy": canva.phase.busy(),
            "now": canva.phase.words(),
            "last_video": settings.updated_file,
            "updated_at": settings.updated_at,
            "problem": problem,
        });
        Ok(Reply::with(lines.join("\n"), data))
    }

    /// `voxlive [screens | connect KEY | refresh | disconnect --yes]`: the connection to the
    /// church's VoxLive account. The key comes from `sp voxlive connect`'s standard input, and
    /// no reply ever has more of it than its first characters, VoxLive's own handle for it.
    fn ctl_voxlive(&mut self, args: &[String]) -> Result<Reply, String> {
        let usage = "voxlive | voxlive screens | voxlive connect (key on the standard input) | voxlive refresh | voxlive retry | voxlive disconnect --yes";
        match args.get(1).map(|word| word.to_lowercase()).as_deref() {
            None => {
                let connected = self.voxlive.status == crate::voxlive::Status::Connected;
                // A remote page is told only the kind of key, never its characters.
                let hint = self.voxlive.key_hint().map(|hint| {
                    if self.outside_call() { format!("{}…", hint.chars().take(4).collect::<String>()) } else { hint }
                });
                let count = self.voxlive.screens.len();
                // A refusal or a problem is a sentence that names VoxLive already.
                let mut text = match &self.voxlive.status {
                    crate::voxlive::Status::Refused(why) | crate::voxlive::Status::Trouble(why) => {
                        why.trim_end_matches('.').to_owned()
                    }
                    // Read again only when the operator asks, at the computer.
                    status @ crate::voxlive::Status::Unread => {
                        format!("VoxLive: {} (Try Again in Settings › Integrations › VoxLive)", status.words())
                    }
                    status => format!("VoxLive: {}", status.words()),
                };
                if let Some(hint) = &hint {
                    text.push_str(&format!(" (key {hint})"));
                }
                if connected {
                    text.push_str(&format!(", {count} screen{}", if count == 1 { "" } else { "s" }));
                }
                // How the last look saved went, once one has been.
                if let Some(problem) = &self.voxlive.connection_problem {
                    text.push_str(&format!(". {}", problem.trim_end_matches('.')));
                }
                if let Some(said) = &self.voxlive.said {
                    text.push_str(&format!(". {}", said.words.trim_end_matches('.')));
                }
                Ok(Reply::with(
                    format!("{text}."),
                    serde_json::json!({"connected": connected, "status": self.voxlive.status.words(), "key": hint, "screens": count}),
                ))
            }
            Some("screens") => {
                if !self.voxlive.has_key() {
                    return Err(voxlive_not_connected(&self.voxlive));
                }
                let lines: Vec<String> = self
                    .voxlive
                    .screens
                    .iter()
                    .map(|screen| {
                        // A screen whose page isn't at VoxLive's own display can't be shown.
                        let page = if screen.url.is_empty() { ", no page to show" } else { "" };
                        format!("{} ({}{page})", screen.label(), screen.kind())
                    })
                    .collect();
                // A remote page isn't given VoxLive's id for a screen: the screen's live display
                // address (a page that can start a paid translation) may be made of it and the
                // church's name, as the tests' stand-in addresses are. Pages show and look at a
                // screen by its number or name.
                let outside = self.outside_call();
                let data: Vec<serde_json::Value> = self
                    .voxlive
                    .screens
                    .iter()
                    .map(|screen| {
                        let mut data = serde_json::json!({
                            "name": screen.name,
                            "language": screen.language,
                            "mode": screen.mode,
                            "can_show": !screen.url.is_empty(),
                        });
                        if !outside {
                            data["id"] = serde_json::json!(screen.id);
                        }
                        data
                    })
                    .collect();
                let text = if lines.is_empty() { "(none found yet)".to_owned() } else { numbered(&lines) };
                Ok(Reply::with(text, serde_json::json!(data)))
            }
            Some("connect") => {
                let key = args.get(2).map(String::as_str).unwrap_or("");
                self.voxlive.connect(key)?;
                Ok(Reply::done("Checking the key with VoxLive; sp voxlive says how it went."))
            }
            // `voxlive show N|NAME`: that screen's captions on the screens, in place of what is
            // there, as a click in the VoxLive tab does.
            Some("show") => {
                // By its number or name among all the screens `voxlive screens` lists; a screen
                // with no page SoftPresenter can show says so.
                let screens = self.voxlive.screens.clone();
                if screens.is_empty() {
                    return Err("VoxLive has no screens yet (sp voxlive screens).".to_owned());
                }
                let names: Vec<String> = screens.iter().map(crate::voxlive::Screen::label).collect();
                let at = find("VoxLive screen", &names, &rest(args, 2))?;
                if screens[at].url.is_empty() {
                    return Err(format!(
                        "{} has no page SoftPresenter can show: its address isn't at VoxLive's own display.",
                        names[at]
                    ));
                }
                // Its slide: the screens before it that have a page.
                let slide = screens[..at].iter().filter(|screen| !screen.url.is_empty()).count();
                if !self.put_voxlive_on(slide, crate::voxlive::PutOnBy::Sp) {
                    return Err(format!("{} isn't in the VoxLive item yet; try again in a moment.", names[at]));
                }
                Ok(Reply::done(format!("On screen: VoxLive, {}.", names[at])))
            }
            // `voxlive look N|NAME [setting=value …]`: a screen's look, or settings of it saved
            // to VoxLive (checked against VoxLive's own description of each setting first).
            Some("look") => self.voxlive_look(args.get(2..).unwrap_or_default()),
            Some("retry") if args.len() == 2 => self.voxlive_retry(),
            Some("refresh") => crate::commands::settings::services::now(self, args),
            Some("disconnect") => {
                if !args.iter().any(|word| word == "--yes") {
                    return Err("This forgets the VoxLive key on this computer. Add --yes to do it.".to_owned());
                }
                self.voxlive.disconnect()?;
                Ok(Reply::done("Forgot the VoxLive key on this computer (it stays in VoxLive until revoked there)."))
            }
            _ => Err(usage.to_owned()),
        }
    }

    fn voxlive_look(&mut self, words: &[String]) -> Result<Reply, String> {
        let split = words.iter().position(|word| word.contains('=')).unwrap_or(words.len());
        let (name, settings) = words.split_at(split);
        if name.is_empty() {
            return Err(VOXLIVE_LOOK_USAGE.to_owned());
        }
        let screens = self.voxlive.screens.clone();
        let names: Vec<String> = screens.iter().map(crate::voxlive::Screen::label).collect();
        let screen = &screens[find("VoxLive screen", &names, &name.join(" "))?];
        let style = screen.style.as_object().cloned().unwrap_or_default();
        if settings.is_empty() {
            // Every setting VoxLive describes, with the screen's value (or its default).
            let schema = &self.voxlive.schema;
            let lines: Vec<String> = if schema.is_empty() {
                style.iter().map(|(key, value)| format!("{key} = {value}")).collect()
            } else {
                schema
                    .iter()
                    .map(|(key, field)| {
                        let value = style.get(key).or_else(|| field.get("default")).cloned().unwrap_or_default();
                        let mut line = format!("{key} = {value}");
                        if let Some(values) = field.get("values").and_then(serde_json::Value::as_array) {
                            let choices: Vec<String> = values
                                .iter()
                                .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
                                .collect();
                            line.push_str(&format!("   ({})", choices.join(", ")));
                        } else if let (Some(min), Some(max)) = (field.get("min"), field.get("max")) {
                            line.push_str(&format!("   ({min} to {max})"));
                        }
                        line
                    })
                    .collect()
            };
            return Ok(Reply::with(format!("{}\n{}", screen.label(), lines.join("\n")), serde_json::json!(style)));
        }
        crate::commands::settings::services::now(self, &[&["voxlive".to_owned(), "look".to_owned()], words].concat())
    }

    pub(crate) fn media_names(&self) -> Vec<String> {
        self.show.media().iter().map(|item| item.name.clone()).collect()
    }

    /// The NDI sources this computer finds now, as pages get them (the `inputs` part): whether
    /// NDI can look (`ndi`: `found` once it has had time to, `looking` before, `getting_ready`
    /// while the app fetches NDI by itself, `none` without NDI, `failed` when its finder can't
    /// run), and each
    /// source by its page id, its whole name, its short name and its computer. Names only: no
    /// source is received to show its picture. A camera or capture card on this computer isn't
    /// listed: a page adds only what comes over the network, AirPlay with it (its entry says so,
    /// and `airplay` whether it is on, how a screen is shown and whose is, and `at_once` while a
    /// box of its own is on the screens: a device let in then shows there with no click,
    /// and `let_in` at a Room box, whose pages may let one in).
    pub(crate) fn media_inputs(&self) -> serde_json::Value {
        let Some(view) = self.running.as_ref().map(|r| &r.home_state.ndi) else {
            return serde_json::json!({"ndi": "looking", "sources": []});
        };
        let ndi = if view.getting_ready() {
            "getting_ready"
        } else if view.not_installed() {
            "none"
        } else if view.finder_failure.is_some() {
            "failed"
        } else if view.looked {
            "found"
        } else {
            "looking"
        };
        let sources: Vec<serde_json::Value> = view
            .inputs()
            .filter(|source| !crate::ndi_in::is_device(source))
            .map(|source| {
                serde_json::json!({
                    "id": crate::ndi_in::page_id(source),
                    "source": source,
                    "name": sp_model::ndi_short_name(source),
                    "computer": sp_model::ndi_computer(source),
                    "airplay": crate::ndi_in::is_airplay(source),
                })
            })
            .collect();
        let airplay = view.airplay.as_ref().map(|airplay| {
            serde_json::json!({
                "on": airplay.on,
                "how": airplay.how(),
                "device": airplay.device,
                "at_once": self.live_mirror_wanted(),
                "let_in": self.remote.shared().is_some_and(|shared| shared.is_room_box()),
            })
        });
        serde_json::json!({"ndi": ndi, "sources": sources, "airplay": airplay})
    }

    fn ctl_media(&mut self, args: &[String]) -> Result<Reply, String> {
        // Next, previous, set, move, delete, and an input tile renamed or muted: by plan and apply.
        if let Some(done) = self.media_now(args) {
            return done;
        }
        match args.get(1).map(|w| w.to_lowercase()).as_deref() {
            // The bin's video input tiles: made, or given another input.
            Some("input") => self.ctl_media_input(args),
            Some("show") => {
                let at = crate::control::find_media(self.show.media(), &rest(args, 2))?;
                // One missing, or that can't be read, isn't shown: said, and the screens stay.
                let item = &self.show.media()[at];
                let capture = item.ndi_source().filter(|source| crate::ndi_in::is_device(source));
                if let Some(running) = self.running.as_mut()
                    && let Some(why) = running.home_state.media_refusal(item)
                {
                    running.home_state.asked_for_refused(item);
                    if capture.is_some() {
                        running.home_state.notices.refuse(why.clone());
                        note_refusal(&why, Code::Failed, serde_json::json!({"camera": "not_connected"}));
                    }
                    return Err(why);
                }
                // An NDI source asked for while the app makes NDI ready by itself is kept, and
                // shown once NDI is ready, with no second Show (`without_unavailable_media`). The
                // reply says so, in words and as `ndi`.
                if self.running.as_ref().is_some_and(|r| r.home_state.ndi.keeps_show_of(item)) {
                    self.apply(vec![Command::ShowMedia(at)]);
                    let words = crate::ndi_in::getting_ready_words();
                    return Ok(Reply::with(words, serde_json::json!({"ndi": "getting_ready"})));
                }
                // A camera nothing shows now (Audience off, no preview) isn't opened, so not waited for.
                let mut opened = true;
                if let Some(source) = capture {
                    opened = self.capture_media_visible();
                    if opened {
                        self.capture_reply_due = Some((item.id, source.to_owned()));
                    }
                }
                self.apply(vec![Command::ShowMedia(at)]);
                let mut reply = Reply::done(format!("Showing {}.", self.show.media()[at].name));
                if !opened {
                    reply.put("camera", serde_json::json!("not_opened"));
                }
                Ok(reply)
            }
            Some("add") => {
                self.only_at_the_computer(crate::remote::policy::AtComputer::AddMedia)?;
                let files: Vec<PathBuf> = args.get(2..).unwrap_or_default().iter().map(PathBuf::from).collect();
                if files.is_empty() {
                    return Err("Add which files?".to_owned());
                }
                for file in &files {
                    if !file.is_file() {
                        return Err(format!("There is no file {}.", file.display()));
                    }
                }
                // Pictures and videos only: songs are imported with song import. Each file not
                // added says why. A picture is read while the window goes on, and the reply waits
                // for it (`hold_media_add`): only then is it known that it could be.
                let mut done = adding::Added::default();
                let originals = self.originals_among(&files);
                for file in &files {
                    let name = file
                        .file_name()
                        .map_or_else(|| file.display().to_string(), |n| n.to_string_lossy().into_owned());
                    if !crate::media::is_media(file) {
                        done.problem(if crate::audio::is_audio(file) {
                            format!("{name} is a sound: sounds go in an audio playlist (sp audio add {name}).")
                        } else {
                            format!("{name} isn't a picture or video (songs come in with song import).")
                        });
                        continue;
                    }
                    match self.add_media_file(file, &originals) {
                        Ok(true) => done.file(name, self.picture_being_added(file)),
                        Ok(false) => done.problem(format!("{name} is already in the media bin.")),
                        Err(problem) => done.problem(adding::named(&name, &problem)),
                    }
                }
                let reply = done.reply(&[], &[])?;
                self.adding_reply_due = Some(done).filter(adding::Added::being_read);
                Ok(reply)
            }
            Some("samples") => {
                self.only_at_the_computer(crate::remote::policy::AtComputer::Samples)?;
                // As `song import`: the reply waits for them (`bringing`), and when that takes long,
                // `sp` waits for the job.
                let number = self.start_job();
                self.last_job = None;
                let asked = self.add_sample_backgrounds(move |app, job, added| {
                    let result = added.map(|added| app.samples_reply(&added));
                    let said = result.as_ref().map(|reply| reply.text.clone()).map_err(Clone::clone);
                    app.finish_job(Some(number), said);
                    app.answer_brought(job, result);
                });
                let job = match asked {
                    Ok(job) => job,
                    Err(why) => {
                        self.finish_job(Some(number), Err(why.clone()));
                        return Err(why);
                    }
                };
                let late = Reply::with(
                    "The sample backgrounds are still being copied. They go in as soon as they have been.",
                    serde_json::json!({ "job": number, "run": self.run_word, "wait": true }),
                );
                let why = "SoftPresenter is quitting, so the sample backgrounds didn't go in.";
                self.bringing.told_at_quit(job, why);
                let at_quit = Reply::failed(why);
                self.bringing.reply_due =
                    Some(crate::bringing::Due { job, page_waits: true, late: late.clone(), at_quit });
                Ok(late)
            }
            // Copied after its reply, one file after another: `sp` waits for the job.
            Some("copy") => {
                let at = crate::control::find_media(self.show.media(), &rest(args, 2))?;
                let (id, name) = (self.show.media()[at].id, self.show.media()[at].name.clone());
                match self.copy_into_library(id)? {
                    crate::library_copies::Asked::There => Ok(Reply::with(
                        format!("{name} is in the library already."),
                        serde_json::json!({ "in_library": true }),
                    )),
                    crate::library_copies::Asked::ToCome { held } => {
                        // (The reply is given the job's number as every other is.)
                        let number = self.start_job();
                        self.library_copies.tell(id, number);
                        // (`sp` doesn't wait for a video to end.)
                        let said = if held {
                            format!("{name} is copied into the library once no video or live input is on the screens.")
                        } else {
                            format!("Copying {name} into the library; it can be shown meanwhile.")
                        };
                        Ok(Reply::with(said, serde_json::json!({ "in_library": false, "wait": !held })))
                    }
                }
            }
            // `media --ids`: each with its id too (`#ID` names it), whether it is a picture,
            // a video or an input, and whether its file is in the library or being copied there;
            // the names as they were beside.
            Some("--ids") => {
                let names = self.media_names();
                let library = crate::bible_store::data_dir();
                let media: Vec<serde_json::Value> = self
                    .show
                    .media()
                    .iter()
                    .enumerate()
                    .map(|(at, item)| {
                        let kind = if item.ndi_source().is_some() {
                            "input"
                        } else if crate::media::is_video(&item.path) {
                            "video"
                        } else {
                            "picture"
                        };
                        let mut said =
                            serde_json::json!({"number": at + 1, "id": item.id, "name": item.name, "kind": kind});
                        if item.ndi.is_none() {
                            let there = library.as_deref().is_some_and(|l| crate::library_copies::is_in(&item.path, l));
                            said["in_library"] = there.into();
                            said["being_copied"] = self.library_copies.is_to_come(item.id).into();
                        }
                        said
                    })
                    .collect();
                Ok(Reply::with(numbered(&names), serde_json::json!({"names": names, "media": media})))
            }
            _ => {
                let names = self.media_names();
                // Beside a name, what is wrong with that video on this computer.
                let state = self.running.as_ref().map(|running| &running.home_state);
                let said: Vec<String> = names
                    .iter()
                    .zip(self.show.media())
                    .map(|(name, item)| match state.and_then(|state| state.files.wrong_with(&item.path, &item.name)) {
                        Some(wrong) => format!("{name} ({wrong})"),
                        None => name.clone(),
                    })
                    .collect();
                Ok(Reply::with(numbered(&said), serde_json::json!(names)))
            }
        }
    }

    fn ctl_media_playlist(&mut self, args: &[String]) -> Result<Reply, String> {
        // Every change to a media playlist, and stopping one: by plan and apply.
        if let Some(done) = self.media_now(args) {
            return done;
        }
        if let Some(result) = self.ctl_media_playlist_make(args) {
            return result;
        }
        let lists: Vec<(sp_model::Uuid, String)> = self
            .running
            .as_ref()
            .map(|r| r.home_state.media_playlists.iter().map(|p| (p.id, p.name.clone())).collect())
            .unwrap_or_default();
        match args.get(1).map(|w| w.to_lowercase()).as_deref() {
            Some("play") => {
                let (ids, names): (Vec<sp_model::Uuid>, Vec<String>) = lists.iter().cloned().unzip();
                let at = find_by_id("media playlist", &names, &ids, &rest(args, 2))?;
                // Nothing in it, or nothing that is on and can be shown.
                if self.playlist_media(lists[at].0).is_empty() {
                    return Err(format!("The media playlist {} has nothing in it to play.", names[at]));
                }
                let on = match self.play_media_playlist(lists[at].0)? {
                    crate::followed::OnLayer::Media => "",
                    crate::followed::OnLayer::Announcements => " on the Announcements layer",
                };
                Ok(Reply::done(format!("Playing the media playlist {}{on}.", names[at])))
            }
            // `media-playlist --ids`: each with its id too; the names as they were beside.
            Some("--ids") => {
                let names: Vec<String> = lists.iter().map(|(_, name)| name.clone()).collect();
                let playlists: Vec<serde_json::Value> = lists
                    .iter()
                    .enumerate()
                    .map(|(at, (id, name))| serde_json::json!({"number": at + 1, "id": id, "name": name}))
                    .collect();
                Ok(Reply::with(numbered(&names), serde_json::json!({"names": names, "playlists": playlists})))
            }
            _ => {
                let names: Vec<String> = lists.into_iter().map(|(_, name)| name).collect();
                Ok(Reply::with(numbered(&names), serde_json::json!(names)))
            }
        }
    }

    /// `message set …`, and `message …` in words none of its rows fits (`message`, `message
    /// foo`), read and carried out by the same two halves as its other rows
    /// (`commands::messages`).
    fn ctl_message(&mut self, args: &[String]) -> Result<Reply, String> {
        if crate::commands::messages::sets(args) {
            return self.message_set(args.get(2..).unwrap_or_default());
        }
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let planned = crate::commands::messages::read(state, args)?;
        Ok(crate::commands::messages::carry_out(self, planned).unwrap_or_else(|refused| refused.0))
    }

    fn ctl_prop(&mut self, args: &[String]) -> Result<Reply, String> {
        if let Some(result) = self.ctl_prop_make(args) {
            return result;
        }
        self.running.as_ref().ok_or("The app isn't ready.")?;
        Err("prop show NAME, or prop hide NAME".to_owned())
    }

    /// `value list`, and the words of `value` that fit no row of its own (`value add|edit|set|
    /// set-many|clear|next|prev|current|remove …` are carried out by plan and apply:
    /// `commands::values`): refused with what is wrong.
    fn ctl_value(&self, args: &[String]) -> Result<Reply, String> {
        use crate::live_values;
        if args.len() == 2 && args[1].eq_ignore_ascii_case("list") {
            return Ok(self.ctl_values());
        }
        let [_, _, name, ..] = args else { return Err(live_values::usage()) };
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        state.live_values.find(name).ok_or_else(|| live_values::missing(name))?;
        Err(live_values::usage())
    }

    /// `sources`, `source list|test …` (`sources::command`): all but the list at the computer
    /// only, as a source reads any address or file its admin gives (`source add|edit|remove|
    /// pause|resume …` are carried out by plan and apply: `commands::values`).
    /// `test` waits for the network on a thread of its own, its reply held (`run_control`).
    fn ctl_source(&mut self, args: &[String]) -> Result<Reply, String> {
        use crate::i18n::t;
        let words = args.get(1..).unwrap_or_default();
        let verb = words.first().map(|word| word.to_ascii_lowercase()).unwrap_or_default();
        if args[0].eq_ignore_ascii_case("sources") && !words.is_empty() {
            return Err(t(
                "sources.list_usage",
                "sources lists the sources; source add, edit and the rest change them.",
            )
            .to_owned());
        }
        if !matches!(verb.as_str(), "" | "list") {
            self.only_at_the_computer(crate::remote::policy::AtComputer::Sources)?;
        }
        let feed = self.live_feed.as_ref().ok_or("The app isn't ready.")?;
        // A page or an assistant sees how each is doing, never where it reads from.
        if self.remote_call || self.mcp_call {
            return Ok(feed.list_without_addresses());
        }
        if verb == "test" {
            self.source_test_due = Some(words[1..].to_vec());
            return Ok(Reply::done(String::new()));
        }
        Ok(crate::sources::command(&feed.sources, words))
    }

    /// `timer …` in words none of its rows fits (`timer`, `timer foo`), refused with how it is
    /// used; read and carried out by the same two halves as its rows (`commands::timers`).
    fn ctl_timer(&mut self, args: &[String]) -> Result<Reply, String> {
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let planned = crate::commands::timers::read(state, args)?;
        Ok(crate::commands::timers::carry_out(self, planned).unwrap_or_else(|refused| refused.0))
    }

    /// `macro run NAME`, and `macro …` in words none of its rows fits (`macro`, `macro foo`),
    /// read and carried out by the same two halves as its other rows (`commands::macros`).
    fn ctl_macro(&mut self, args: &[String]) -> Result<Reply, String> {
        if !crate::commands::macros::runs(args) {
            let planned = crate::commands::macros::read(self, args);
            let done = planned.and_then(|planned| crate::commands::macros::carry_out(self, planned));
            return Ok(done.unwrap_or_else(|refused| refused.0));
        }
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let names: Vec<String> = state.macros.iter().map(|m| m.name.clone()).collect();
        let ids: Vec<sp_model::Uuid> = state.macros.iter().map(|m| m.id).collect();
        let at = find_by_id("macro", &names, &ids, &rest(args, 2))?;
        let actions = state.macros[at].actions.clone();
        // A step whose thing is gone, or can't be shown now, does nothing: said, not passed over in
        // silence.
        let lost: Vec<(usize, String, Option<String>)> = actions
            .iter()
            .enumerate()
            .filter_map(|(at, action)| {
                let why = self.step_refused(action);
                let lost = why.is_some() || !self.step_finds_its_thing(action);
                lost.then(|| (at + 1, self.action_words(action), why))
            })
            .collect();
        let steps = actions.len();
        self.with_state(|state| state.run_later(actions, true));
        if !self.run_actions() {
            return Err(format!("The macro {} didn't run. {CHAIN_STOPPED}", names[at]));
        }
        let mut text = match lost.len() {
            0 => format!("Ran the macro {}. {}", names[at], self.live_words()),
            gone if gone == steps => format!("The macro {} did nothing. {}", names[at], self.live_words()),
            gone => {
                format!("Ran {} of the {steps} steps of the macro {}. {}", steps - gone, names[at], self.live_words())
            }
        };
        for (step, does, why) in &lost {
            text.push_str(&format!("\nStep {step} did nothing: {does}."));
            if let Some(why) = why {
                text.push_str(&format!(" {why}"));
            }
        }
        let mut reply = Reply::done(text);
        if !lost.is_empty() {
            let steps: Vec<_> = lost
                .iter()
                .map(|(step, does, why)| match why {
                    Some(why) => serde_json::json!({"step": step, "does": does, "why": why}),
                    None => serde_json::json!({"step": step, "does": does}),
                })
                .collect();
            reply.put("did_nothing", serde_json::json!(steps));
        }
        Ok(reply)
    }

    /// Why the picture or video a step shows can't be shown now, if it can't: a file that is
    /// missing or can't be read, or an NDI source that can't be received.
    fn step_refused(&self, step: &sp_model::ShowAction) -> Option<String> {
        use sp_model::{Announced, ShowAction};
        let state = &self.running.as_ref()?.home_state;
        let item = |id: &sp_model::Uuid| self.show.media().iter().find(|item| item.id == *id);
        match step {
            ShowAction::Media { id } => state.media_refusal(item(id)?),
            ShowAction::Announce { what: Announced::Media { id } } => state.announcement_refusal(item(id)?),
            _ => None,
        }
    }

    /// Whether what a step acts on is there: a message, prop, timer, song, picture or video, media
    /// playlist (with something in it to play) or theme version. A step that names nothing always
    /// has it.
    fn step_finds_its_thing(&self, step: &sp_model::ShowAction) -> bool {
        use sp_model::{Announced, ShowAction};
        let Some(state) = self.running.as_ref().map(|running| &running.home_state) else { return false };
        let media = |id: &sp_model::Uuid| self.show.media().iter().any(|item| item.id == *id);
        match step {
            ShowAction::Message { id, .. } => state.messages.iter().any(|message| message.id == *id),
            ShowAction::Prop { id, .. } => state.props.iter().any(|prop| prop.id == *id),
            ShowAction::Timer { id, .. } => state.timers.iter().any(|timer| timer.id == *id),
            ShowAction::Song { .. } | ShowAction::Announce { what: Announced::Song { .. } } => {
                crate::macros::step_song(&self.show, state, step).is_some()
            }
            ShowAction::Media { id } | ShowAction::Announce { what: Announced::Media { id } } => media(id),
            ShowAction::Announce { what: Announced::MediaPlaylist { id } } => {
                !self.announcement_playlist_media(*id, false).is_empty()
            }
            ShowAction::Version { id: Some(id), .. } => state.versions.iter().any(|version| version.id == *id),
            ShowAction::Version { id: None, .. }
            | ShowAction::Clear { .. }
            | ShowAction::Audience { .. }
            | ShowAction::CanvaSync => true,
        }
    }

    /// Does one slide action now, as a slide or a macro does it, or says why it wasn't done.
    pub(crate) fn run_action(&mut self, action: sp_model::ShowAction) -> Result<(), String> {
        self.with_state(|state| state.run_later([action], true));
        if self.run_actions() { Ok(()) } else { Err(format!("Not done. {CHAIN_STOPPED}")) }
    }

    /// `announce SONG [--slide N] | announce media ITEM | announce media-playlist NAME [--from ITEM] |
    /// announce stop`: something going round on the Announcements layer, or nothing.
    fn ctl_announce(&mut self, args: &[String]) -> Result<Reply, String> {
        use crate::announcements::Announce;
        // A song from one of its slides (`--slide N`).
        if let Some(at) = args.iter().position(|word| word.eq_ignore_ascii_case("--slide")) {
            return self.announce_from_slide(&args[1..at], &args[at + 1..]);
        }
        // A media playlist from one of its items (`--from ITEM`), as a click on that item plays it.
        if let Some(at) = args.iter().position(|word| word.eq_ignore_ascii_case("--from")) {
            return self.announce_from_item(&args[1..at], &args[at + 1..]);
        }
        let typed = rest(args, 1);
        if typed.eq_ignore_ascii_case("stop") || typed.trim().is_empty() {
            return Ok(self.announce_stop());
        }
        let (what, name) = match args.get(1).map(|w| w.to_lowercase()).as_deref() {
            Some("media") if args.len() > 2 => {
                let at = crate::control::find_media(self.show.media(), &rest(args, 2))?;
                let item = &self.show.media()[at];
                (Announce::Media(item.id), item.name.clone())
            }
            Some("media-playlist") if args.len() > 2 => {
                let (id, name) = self.media_playlist_named(&rest(args, 2))?;
                if self.announcement_playlist_media(id, false).is_empty() {
                    return Err(format!("The media playlist {name} has nothing in it to play."));
                }
                (Announce::MediaPlaylist(id), format!("the media playlist {name}"))
            }
            _ => {
                let at = self.find_song(&typed)?;
                let title = self.show.presentations().get(at).map(|s| s.title.clone()).unwrap_or_default();
                (Announce::Song(at), title)
            }
        };
        let mark = self.running.as_ref().map_or(0, |r| r.home_state.notices.mark());
        self.with_state(|state| state.announcement_request = Some(Some(what)));
        let started = self.handle_announcement();
        if !started || self.announcing.as_ref().is_none_or(|on| on.what != what) {
            // What the window said why, if it did.
            let why = self.running.as_ref().and_then(|r| r.home_state.notices.said_since(mark).map(str::to_owned));
            return Err(why.unwrap_or_else(|| format!("{name} could not be played on the Announcements layer.")));
        }
        Ok(Reply::done(format!("Playing {name} on the Announcements layer.")))
    }

    /// The media playlist named, by its name, number or id: its id and name.
    fn media_playlist_named(&self, typed: &str) -> Result<(sp_model::Uuid, String), String> {
        let lists = self.running.as_ref().map(|r| r.home_state.media_playlists.as_slice()).unwrap_or_default();
        let (ids, names): (Vec<sp_model::Uuid>, Vec<String>) = lists.iter().map(|p| (p.id, p.name.clone())).unzip();
        let at = find_by_id("media playlist", &names, &ids, typed)?;
        Ok((ids[at], names[at].clone()))
    }

    /// `announce media-playlist NAME --from ITEM`: the media playlist on the Announcements layer from
    /// that item, as a click on it in the media strip plays it: one that is up already is left as it is.
    fn announce_from_item(&mut self, list: &[String], item: &[String]) -> Result<Reply, String> {
        let ([kind, typed @ ..], [item]) = (list, item) else {
            return Err("announce media-playlist NAME --from ITEM".to_owned());
        };
        if typed.is_empty() || !kind.eq_ignore_ascii_case("media-playlist") {
            return Err("announce media-playlist NAME --from ITEM".to_owned());
        }
        let (id, name) = self.media_playlist_named(&typed.join(" "))?;
        let at = crate::control::find_media(self.show.media(), item)?;
        let (from, title) = (self.show.media()[at].id, self.show.media()[at].name.clone());
        if !self.announcement_playlist_media(id, true).contains(&at) {
            return Err(format!("The media playlist {name} has no {title} to play on the Announcements layer."));
        }
        self.announce_clicked(crate::announcements::Announce::MediaPlaylist(id), Some(from))?;
        Ok(Reply::done(format!("Playing the media playlist {name} on the Announcements layer, from {title}.")))
    }

    /// `announce SONG --slide N`: the song on the Announcements layer from that slide, by its number
    /// or its id, going round from there.
    fn announce_from_slide(&mut self, song: &[String], slide: &[String]) -> Result<Reply, String> {
        let ([_, ..], [number]) = (song, slide) else {
            return Err("announce SONG --slide N".to_owned());
        };
        let at = self.find_song(&song.join(" "))?;
        let place = self.go_slide(at, Some(number))?;
        let presentation = &self.show.presentations()[at];
        let title = presentation.title.clone();
        let from = presentation.slide(place).map(|(_, slide)| slide.id);
        self.announce_clicked(crate::announcements::Announce::Song(at), from)?;
        Ok(Reply::done(format!("Playing {title} on the Announcements layer, from slide {}.", place + 1)))
    }

    fn ctl_audio(&mut self, args: &[String]) -> Result<Reply, String> {
        // Pause, stop, seek, mute, volume, the switches, playlists and tracks: by plan and apply.
        if let Some(done) = self.media_now(args) {
            return done;
        }
        if let Some(result) = self.ctl_audio_make(args) {
            return result;
        }
        use crate::home::AudioRequest;
        let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
        let tracks: Vec<(sp_model::Uuid, String)> = state
            .audio
            .playlists
            .iter()
            .flat_map(|playlist| playlist.tracks.iter().map(|track| (track.id, track.name.clone())))
            .collect();
        let (request, done) = match args.get(1).map(|w| w.to_lowercase()).as_deref() {
            Some("play") => {
                let (ids, names): (Vec<sp_model::Uuid>, Vec<String>) = tracks.iter().cloned().unzip();
                let at = find_by_id("track", &names, &ids, &rest(args, 2))?;
                (AudioRequest::Play(tracks[at].0), format!("Playing {}.", names[at]))
            }
            _ => {
                // What the player has and how tracks follow on, then every track, numbered.
                let playing = state.audio_playing;
                let track = playing.track.and_then(|id| state.audio.track(id)).map(|track| track.name.clone());
                let at = |position| {
                    let length = playing.length.map_or_else(String::new, |l| format!(" of {}", crate::audio::clock(l)));
                    format!("{}{length}", crate::audio::clock(position))
                };
                let now = match (track, playing.paused) {
                    (Some(name), false) => format!("Playing: {name}, at {}", at(playing.position)),
                    (Some(name), true) => format!("Paused: {name}, at {}", at(playing.position)),
                    (None, _) => "Nothing playing".to_owned(),
                };
                let on = |on: bool| if on { "on" } else { "off" };
                let fade = state.audio.crossfade;
                let switches = format!(
                    "Play through: {}   Shuffle: {}   Loop: {}   Crossfade: {}   Volume: {}",
                    on(state.audio.through),
                    on(state.audio.shuffle),
                    on(state.audio.looping),
                    if fade > 0.0 { format!("{fade} s") } else { "off".to_owned() },
                    (state.audio_volume * 100.0).round() as u32,
                );
                let names: Vec<String> = tracks.into_iter().map(|(_, name)| name).collect();
                let waiting = match (self.player.waiting_for_output(), self.player.playing().paused) {
                    (false, _) => "",
                    (true, _) if self.player.waiting_for_a_fill() => {
                        "\nWaiting for a fill to be on a display: a key's never carries the sound."
                    }
                    (true, false) => "\nWaiting for the sound output to start. The track plays once it does.",
                    (true, true) => "\nWaiting for the sound output to start.",
                };
                let text = format!("{now}{waiting}\n{switches}\n{}", numbered(&names));
                return Ok(Reply::with(text, serde_json::json!(names)));
            }
        };
        self.with_state(|state| state.audio_request = Some(request));
        self.handle_audio();
        // A track that can't be played says so, rather than "Playing".
        if let AudioRequest::Play(id) = request {
            self.audio_outcome(id)?;
        }
        Ok(Reply::done(done))
    }

    /// A chapter or verse the book doesn't have, said rather than read as the last one (as
    /// typing in Scripture Lookup reads it): counted in the first translation, which numbers the
    /// passage, and named as the Bible in use it is read in names it: the one in the language typed, if
    /// there is one.
    pub(crate) fn bible_reference_problem(&mut self, reference: &str) -> Option<String> {
        let running = self.running.as_mut()?;
        let page = &mut running.home_state.bible;
        let language = page.typed_language(reference);
        // Counted in the numbering it is read in (the language typed's).
        let lead = page.lead().and_then(|lead| page.shelf.get(lead).ok());
        if let (Some((chapters, verses)), Some(lead)) = (page.typed_lengths(reference), lead)
            && let Ok(range) = sp_bible::parse_reference_in(reference, &lead.info.language)
        {
            let book = sp_bible::book_name(range.start.book, &language);
            if chapters > 0 && (range.start.chapter > chapters || range.end.chapter > chapters) {
                return Some(crate::bible::chapter_limit(book, chapters));
            }
            if verses > 0 && range.start.verse != sp_bible::LAST && range.start.verse > verses {
                return Some(crate::bible::verse_limit(book, range.start.chapter, verses));
            }
        }
        None
    }

    fn ctl_bible(&mut self, args: &[String]) -> Result<Reply, String> {
        if let Some(result) = self.ctl_bible_more(args) {
            return result;
        }
        // `--expect MARK` (with `--show`): the mark `bible text` gave when the passage was looked up.
        let mut args = args.to_vec();
        let expected = match args.iter().position(|w| w == "--expect") {
            Some(at) if at + 1 < args.len() => args.drain(at..=at + 1).next_back(),
            Some(_) => return Err(EXPECT_USAGE.to_owned()),
            None => None,
        };
        let args = args.as_slice();
        let show_it = args.iter().any(|w| w == "--show");
        if expected.is_some() && !show_it {
            return Err(EXPECT_USAGE.to_owned());
        }
        // `--add [to PLAYLIST]`: the passage goes into a playlist, as Add to puts it there.
        let (args, add_to) = match args.iter().position(|w| w == "--add") {
            Some(at) => {
                let tail = &args[at + 1..];
                let into = match tail.first() {
                    Some(word) if word.eq_ignore_ascii_case("to") => Some(Some(tail[1..].join(" "))),
                    _ => Some(None),
                };
                let mut kept = args[..at].to_vec();
                if !matches!(into, Some(Some(_))) {
                    kept.extend(tail.iter().cloned());
                }
                (kept, into)
            }
            None => (args.to_vec(), None),
        };
        let args = args.as_slice();
        let reference: String =
            args.get(1..).unwrap_or_default().iter().filter(|w| *w != "--show").cloned().collect::<Vec<_>>().join(" ");
        if reference.trim().is_empty() {
            return Err("Which passage? For example: bible John 3:16-18".to_owned());
        }
        // Asked before anything else, a verse that isn't there included: whatever has come of the
        // words since they were looked up, what was found then is not what they say now.
        if let Some(expected) = expected {
            let remote = self.remote_call;
            let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
            if state.bible.mark(&reference).as_ref() != Ok(&expected) {
                return Ok(Reply::refused(Code::Changed, crate::home::the_passage_reads_otherwise(remote)));
            }
        }
        if let Some(problem) = self.bible_reference_problem(&reference) {
            return Err(problem);
        }
        if !show_it && add_to.is_none() {
            return self.put_on_the_bible_page(&reference);
        }
        // Shown, or kept in a playlist, the passage leaves the window as it is, the Bible page and
        // what is typed there included. A playlist that isn't there is said before anything changes.
        let list = add_to.map(|into| self.playlist_at_for_cli(into.as_deref())).transpose()?;
        let remote = self.remote_call;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        // Said back as the Bible page names it to the operator, in the language typed; the slides
        // are made from the translations chosen there.
        let (_, saved, title) = state.bible.passage_typed(&reference)?;
        // Its first verse goes on screen, among its chapter's slides when they were made.
        let first = if show_it {
            Some(self.show.beside_songs(|show| crate::place_for_a_command(show, state, &reference, remote))?)
        } else {
            None
        };
        let added = match list {
            Some(list) => {
                let name = state.services.list[list].name.clone();
                // The same passage in the same translations goes in again (read again later), and
                // the reply says where both are.
                let item = crate::service::Item::Passage(saved);
                state.services.add_to(list, item.clone()).ok_or("No such playlist.")?;
                Some(added_words(&title, &name, &state.services.places_of(list, &item)))
            }
            None => None,
        };
        if let Some(first) = first {
            self.apply(vec![Command::GoTo(first)]);
        }
        Ok(Reply::done(added.unwrap_or_else(|| format!("{title}: {}", self.live_words()))))
    }

    /// `bible REFERENCE` alone: the passage on the Bible page, as if looked up there. The view the
    /// window is in, its playlist and an editor open stay as they are; with a Bible slide in the
    /// editor it is refused, as the passage would go in its place, and so it is while a reference
    /// is being typed there, which it would take away.
    fn put_on_the_bible_page(&mut self, reference: &str) -> Result<Reply, String> {
        let remote = self.remote_call;
        let state = &mut self.running.as_mut().ok_or("The app isn't ready.")?.home_state;
        if let Some(refused) = state.passage_refused(remote) {
            note_refusal(&refused, Code::EditingAtComputer, serde_json::json!({}));
            return Err(refused);
        }
        if let Some(typed) = state.reference_in_the_way() {
            return Err(crate::home::not_opened(remote, Some(typed)));
        }
        self.show.beside_songs(|show| crate::page_passage_for_a_command(show, state, reference))?;
        // Testing aid: SOFTPRESENTER_REFERENCE_TYPED=<text> leaves this in the page's field, as if
        // the operator had begun to type the next reference there.
        if let Some(typed) = crate::testing_aids::var("SOFTPRESENTER_REFERENCE_TYPED") {
            state.bible.lookup = typed;
            state.bible.begun_at = Some(std::time::Instant::now());
        }
        Ok(Reply::done(format!("Looked up {}; it is on the Bible page.", state.bible.reading)))
    }

    fn ctl_song(&mut self, args: &[String]) -> Result<Reply, String> {
        if !args.iter().any(|w| w == "--library")
            && let Some(result) = self.ctl_song_change(args)
        {
            return result;
        }
        if let Some(result) = self.ctl_song_arrangement(args) {
            return result;
        }
        // `--library NAME` (or `--library none`): the library new and imported songs go into,
        // instead of the one shown in the window.
        if let Some(at) = args.iter().position(|w| w == "--library") {
            let name = args.get(at + 1).cloned().ok_or("--library NAME, or --library none")?;
            let mut rest: Vec<String> = args.to_vec();
            rest.drain(at..=at + 1);
            let state = &self.running.as_ref().ok_or("The app isn't ready.")?.home_state;
            let wanted = if name.eq_ignore_ascii_case("none") {
                None
            } else {
                let names: Vec<String> = state.libraries.iter().map(|l| l.name.clone()).collect();
                let ids: Vec<sp_model::Uuid> = state.libraries.iter().map(|l| l.id).collect();
                Some(state.libraries[find_by_id("library", &names, &ids, &name)?].id)
            };
            // A folder imported then goes into that library (or none), not one named after it.
            // The library listed stays the one the window shows, which says what is opened.
            self.import_library_override = Some(wanted);
            let result = self.ctl_song(&rest);
            self.import_library_override = None;
            return result;
        }
        // Where new songs go, said in the reply.
        let library = self.library_for_new();
        let into = self.running.as_ref().and_then(|r| {
            r.home_state.libraries.iter().find(|have| Some(have.id) == library).map(|have| have.name.clone())
        });
        let into_words = into.as_ref().map_or_else(String::new, |name| format!(" into the library {name}"));
        match args.get(1).map(|w| w.to_lowercase()).as_deref() {
            // `song delete`, `song keep` and `song text SONG FILE` are carried out by plan and apply
            // (`commands::songs`), as is `song new` (`commands::songs_made`).
            Some("text") => self.ctl_song_text(args.get(2..).unwrap_or_default()),
            Some("reload") => self.ctl_song_reload(args.get(2..).unwrap_or_default()),
            Some("export") => self.ctl_song_export(args.get(2..).unwrap_or_default()),
            Some("import") => {
                self.only_at_the_computer(crate::remote::policy::AtComputer::ImportSongs)?;
                // Song packs: what to do with songs the library has already (skip, unless told).
                let has = |word: &str| args.iter().any(|w| w == word);
                let who = if has("--check") {
                    crate::pack_look::Asked::Look
                } else if has("--replace") {
                    crate::pack_look::Asked::All(crate::pack::Same::Replace)
                } else if has("--keep-both") {
                    crate::pack_look::Asked::All(crate::pack::Same::KeepBoth)
                } else if has("--keep-different") {
                    crate::pack_look::Asked::Different
                } else {
                    crate::pack_look::Asked::All(crate::pack::Same::Skip)
                };
                // The songs of a pack to leave out, by title.
                let mut words: Vec<String> = args.get(2..).unwrap_or_default().to_vec();
                let without = take_without(&mut words)?;
                // `--as slides` or `--as pictures`: how presentation files come in (otherwise as
                // each kind was last brought in).
                let mut deck_as = None;
                if let Some(at) = words.iter().position(|w| w == "--as") {
                    let how = words.get(at + 1).and_then(|w| crate::deck::ImportAs::from_name(w));
                    deck_as = Some(how.ok_or("--as slides, or --as pictures")?);
                    words.drain(at..=at + 1);
                }
                // `--playlist P [at N]`, `--name`, `--theme`: New Presentation › Files' name and
                // theme, and a playlist the songs go into too.
                let options = crate::one_step_cli::take_import_options(&mut words)?;
                let (mut paths, text_mode) = song_import_paths(&words);
                if paths.is_empty() {
                    return Err("song import FILE…".to_owned());
                }
                only_for_packs(&words, &paths)?;
                if !without.is_empty() && !(paths.len() == 1 && crate::pack::is_pack(&paths[0])) {
                    return Err("--without is for one song pack (.sppack) at a time. Nothing was imported.".to_owned());
                }
                if options.any() && paths.iter().any(|path| crate::pack::is_pack(path)) {
                    return Err("--playlist, --name and --theme aren't for song packs: import a pack on its own.".to_owned());
                }
                // Packs are opened here, and what came in is said; the rest import as songs.
                let packs: Vec<std::path::PathBuf> = paths.iter().filter(|path| crate::pack::is_pack(path)).cloned().collect();
                paths.retain(|path| !crate::pack::is_pack(path));
                let several = packs.len() + paths.len() > 1;
                let mut asked = PacksAsked::default();
                let mut any_in = false;
                for path in packs {
                    let before = self.last_job.take();
                    let said = self.open_pack(path, who, without.clone(), library).said();
                    let came_in = said.is_ok();
                    any_in |= came_in;
                    let said = said.unwrap_or_else(|problem| problem);
                    // Its copies being made, or a large one being read: nothing is in yet.
                    match self.last_job {
                        Some(job) => {
                            asked.jobs.push(job);
                            asked.going.push(said);
                        }
                        None => {
                            self.last_job = before;
                            asked.ok |= came_in;
                            asked.done.push(said);
                        }
                    }
                }
                if !several && let Some(text) = asked.done.pop().or_else(|| asked.going.pop()) {
                    let going = !asked.jobs.is_empty();
                    let data = if going { serde_json::json!({ "wait": true }) } else { serde_json::Value::Null };
                    return if any_in { Ok(Reply::with(text, data)) } else { Err(text) };
                }
                // Said with the reply (`PacksAsked::add_to`).
                asked.alone = paths.is_empty();
                self.packs_asked = asked;
                if paths.is_empty() {
                    return Ok(Reply::done(""));
                }
                let to = crate::SongsTo { deck_as, text_mode, by_command: true, ..crate::SongsTo::default() };
                self.import_songs_asked(paths, SongImport { options, to, into_words, asked: self.as_asked() })
            }
            _ => Err("song new TITLE [FILE.txt], song import FILE…, song text SONG [FILE], song reload [SONG], song keep SONG, or song delete SONG --yes"
                .to_owned()),
        }
    }

    /// `song import` of files and folders that are no song packs: what each is told by its name, or
    /// by a thread when one may be a folder; then slides start to be made, and the songs are read.
    fn import_songs_asked(&mut self, paths: Vec<std::path::PathBuf>, import: SongImport) -> Result<Reply, String> {
        let ready = match crate::deck::told_by_names(&paths) {
            Some(found) => match self.start_song_import(&found, import)? {
                Started::Done(reply) => return Ok(reply),
                Started::Reading(songs) => Ok(songs),
            },
            None => Err(import),
        };
        // Read on a thread of their own; the reply waits for them (`bringing`), and when that
        // takes long, `sp` waits for the job.
        let mut asked = std::mem::take(&mut self.packs_asked);
        let packs = asked.clone();
        let before = self.last_job.take();
        let number = self.start_job();
        self.last_job = before;
        let job = match ready {
            Ok(songs) => self.read_songs_asked(*songs, number, packs),
            Err(import) => {
                let names = crate::import_ahead::names_of(&paths);
                let look = move |_: &std::sync::atomic::AtomicBool| crate::deck::look_at(paths);
                self.bringing.start_songs(names, look, move |app, job, found| {
                    match found.and_then(|found| app.start_song_import(&found, import)) {
                        Ok(Started::Reading(songs)) => {
                            let next = app.read_songs_asked(*songs, number, packs);
                            app.bringing.goes_on_as(job, next);
                        }
                        Ok(Started::Done(reply)) => app.end_song_import(job, number, packs, Ok(reply)),
                        Err(why) => app.end_song_import(job, number, packs, Err(why)),
                    }
                })
            }
        };
        let reading = "The songs are still being read; they come in when they have been.";
        let run = &self.run_word;
        let late = if asked.is_empty() {
            Reply::with(
                format!("{reading} (job {number}; sp job {number} says how it went)"),
                serde_json::json!({ "job": number, "run": run, "wait": true }),
            )
        } else {
            asked.going.push(reading.to_owned());
            asked.jobs.push(number);
            let mut late = Reply::with("", serde_json::json!({ "run": run }));
            asked.alone = true;
            asked.add_to(&mut late);
            late
        };
        self.last_job = None;
        let at_quit = Reply::failed(crate::bringing::SONGS_AT_QUIT);
        self.bringing.reply_due = Some(crate::bringing::Due { job, page_waits: true, late: late.clone(), at_quit });
        Ok(late)
    }

    /// Starts making slides of what becomes slides. What is left to read, or, with nothing left,
    /// the reply.
    fn start_song_import(&mut self, found: &[crate::deck::Found], import: SongImport) -> Result<Started, String> {
        let SongImport { options, to, into_words, asked } = import;
        let (to, place) = if options.any() { self.import_into(found, &options, to)? } else { (to, None) };
        let library = self.library_for(&to);
        let (paths, mut done) = self.start_decks(found, &to, library);
        if paths.is_empty() {
            self.say_imported(&mut done);
            return self.import_reply(&done, place, &into_words).map(Started::Done);
        }
        Ok(Started::Reading(Box::new(SongsToRead { paths, to, done, place, into_words, asked })))
    }

    /// Reads an import's songs for the job `number`; the reply says what came in. Gives the work's
    /// number.
    fn read_songs_asked(&mut self, songs: SongsToRead, number: u64, packs: PacksAsked) -> u64 {
        let SongsToRead { paths, to, done, place, into_words, asked } = songs;
        self.read_songs(paths, to, done, asked, move |app, job, mut done| {
            let (before, cut_short) = (done.before.take(), done.cut_short.take());
            let mut result = app.import_reply(&done, place, &into_words);
            if let (Ok(reply), Some(before)) = (&mut result, before) {
                app.name_changes(before, reply);
            }
            let result = cut_short.map_or(result, Err);
            app.end_song_import(job, number, packs, result);
        })
    }

    /// Ends the job `number` of a `song import`, and answers the command if its reply still waits
    /// for the work `job`.
    fn end_song_import(&mut self, job: u64, number: u64, packs: PacksAsked, result: Result<Reply, String>) {
        // Its slides are kept first: an `until` held for the job is answered as it ends.
        if let Ok(Reply { data: serde_json::Value::Object(data), .. }) = &result
            && data.contains_key("so_far")
        {
            let slides = data.iter().filter(|(key, _)| matches!(key.as_str(), "jobs" | "so_far"));
            self.slides_after.push((number, slides.map(|(key, value)| (key.clone(), value.clone())).collect()));
        }
        self.finish_job(Some(number), result.as_ref().map(|reply| reply.text.clone()).map_err(Clone::clone));
        // (Not to be said twice: the import has said in the window how it went.)
        if self.bringing.is_waited_for(job) {
            let mut reply = result.unwrap_or_else(|why| refusal_of(why, "song"));
            packs.add_to(&mut reply);
            self.answer_brought(job, Ok(reply));
        }
    }

    /// What `media samples` says of what it added.
    fn samples_reply(&self, added: &crate::samples::Added) -> Reply {
        let names: Vec<&str> = added.items.iter().map(|item| item.name.as_str()).collect();
        let playlist = self
            .running
            .as_ref()
            .and_then(|r| r.home_state.media_playlists.iter().find(|p| p.id == added.playlist))
            .map(|p| p.name.clone())
            .unwrap_or_default();
        let skipped = crate::samples::needing_ffmpeg(self.show.media());
        let mut text = format!(
            "Added {} sample background{} to the media bin, in the playlist {playlist}.",
            names.len(),
            if names.len() == 1 { "" } else { "s" }
        );
        if !skipped.is_empty() {
            text.push_str(&format!(
                "\nNot added: {}. It is a video, and FFmpeg isn't on this computer. {}",
                skipped.join(", "),
                crate::media::ffmpeg_advice()
            ));
        }
        Reply::with(text, serde_json::json!({"added": names, "playlist": playlist, "skipped": skipped}))
    }

    /// What `song import` says of what came in, put in the playlist asked for.
    fn import_reply(
        &mut self,
        done: &crate::Imported,
        place: Option<crate::one_step_cli::ImportPlace>,
        into_words: &str,
    ) -> Result<Reply, String> {
        let placed = place.and_then(|place| self.put_at_place(done, place));
        let (imported, problems, decks) = (&done.titles, &done.problems, &done.decks);
        let mut busy: Vec<String> = Vec::new();
        if !decks.is_empty() {
            busy.push(format!(
                "Making slides from {}; each appears in the song list when it is done.",
                decks.join(", ")
            ));
        }
        let data = serde_json::json!({
            "imported": imported,
            "problems": problems,
            "making": decks,
            "notes": done.notes,
            "pictures": done.pictures,
            "videos": done.videos,
        });
        if imported.is_empty() {
            if !busy.is_empty() {
                let mut text = busy.join("\n");
                for problem in problems.iter().take(10) {
                    text.push_str(&format!("\n{problem}"));
                }
                if let Some(placed) = &placed {
                    text.push_str(&format!("\n{placed}"));
                }
                return Ok(with_deck_jobs(text, data, &done.deck_jobs, !imported.is_empty(), &self.run_word));
            }
            return Err(if problems.is_empty() {
                "Nothing was imported.".to_owned()
            } else {
                // Songs here already, and what a bundle left out.
                problems.iter().chain(&done.notes).cloned().collect::<Vec<_>>().join("\n")
            });
        }
        // The text names the first few; the data lists them all.
        const NAMED: usize = 10;
        let mut text = match imported.as_slice() {
            [one] => format!("Imported {one}{into_words}."),
            many if many.len() <= NAMED => {
                format!("Imported {} songs{into_words}: {}.", many.len(), many.join(", "))
            }
            many => format!(
                "Imported {} songs{into_words}: {}, and {} more.",
                many.len(),
                many[..NAMED].join(", "),
                many.len() - NAMED
            ),
        };
        // A bundle's pictures and videos, and what its songs came without.
        let things: Vec<String> = [(done.pictures, "picture"), (done.videos, "video")]
            .into_iter()
            .filter(|(n, _)| *n > 0)
            .map(|(n, what)| format!("{n} {what}{}", if n == 1 { "" } else { "s" }))
            .collect();
        if !things.is_empty() {
            text.push_str(&format!("\nBrought {} into the media bin.", things.join(" and ")));
        }
        for note in &done.notes {
            text.push_str(&format!("\n{note}"));
        }
        for problem in problems.iter().take(NAMED) {
            text.push_str(&format!("\n{problem}"));
        }
        if problems.len() > NAMED {
            text.push_str(&format!("\n…and {} more not imported (see the log).", problems.len() - NAMED));
        }
        for line in busy {
            text.push_str(&format!("\n{line}"));
        }
        if let Some(placed) = placed {
            text.push_str(&format!("\n{placed}"));
        }
        if let Some(said) = done.first.and_then(|first| self.said_not_opened(first)) {
            text.push_str(&format!("\n{said}"));
        }
        Ok(with_deck_jobs(text, data, &done.deck_jobs, !imported.is_empty(), &self.run_word))
    }

    pub(crate) fn song_editing(&self) -> bool {
        self.running.as_ref().is_some_and(|r| r.home_state.edit_kind() == Some(crate::home::EditKind::Slides))
    }

    /// Why a page's (or a deck key's) Undo or Redo is refused, before anything is taken back; `None`
    /// when it may go on, and for whoever isn't a page.
    pub(crate) fn undo_refused_to_a_page(&self, redo: bool) -> Option<Reply> {
        if !self.remote_call {
            return None;
        }
        if self.song_editing() {
            return Some(Reply::refused(
                Code::EditingAtComputer,
                crate::i18n::t(
                    "remote.refused.undo_editing",
                    "A song is being edited at the computer; Undo there, or once the Edit view is closed.",
                ),
            ));
        }
        let pending = self.pending_removed();
        let next = self.history.next_removed_with_pending(redo, pending);
        if let Some(why) = next.and_then(crate::removed::Removed::at_computer) {
            return Some(Reply::refused(Code::RefusedHere, why.words()));
        }
        // Something deleted, put back by Undo: a Redo deletes it again, so it is refused to
        // whoever may not delete it themselves (a room phone).
        if redo
            && pending.is_empty()
            && let Some((role, via)) = self.remote_from
            && let Some(row) = self.history.redo_deletes(self.show.presentations())
        {
            let at_a_room_box = self.remote.shared().is_some_and(|shared| shared.is_room_box());
            if let Some(refused) = crate::commands::policy::redo_refused(role, via, at_a_room_box, row) {
                return Some(Reply::refused(refused.code, refused.words()));
            }
        }
        if self.remote_from.is_some_and(|(role, _)| role == crate::remote::policy::Role::Room)
            && let Some(why) = self.history.not_a_room_phones(redo, pending)
        {
            return Some(Reply::refused(Code::RefusedRole, why));
        }
        (!self.show_can_step(redo)).then(|| Reply::refused(Code::Failed, nothing_to_undo(redo)))
    }

    /// Undoes (or redoes) the last change, whatever view the window shows, and says
    /// what changed. In a song's Edit view it takes the step Cmd-Z would there, as the editor
    /// keeps its own order of steps (typing in a box, then the song's slides).
    fn ctl_undo(&mut self, el: &dyn Host, redo: bool) -> Result<Reply, String> {
        use crate::i18n::{Language, current, tf, with_language};

        if let Some(refused) = self.undo_refused_to_a_page(redo) {
            return Ok(refused);
        }
        if self.song_editing() {
            let word = if redo { "redo" } else { "undo" };
            self.menu_action(el, if redo { crate::menubar::Action::Redo } else { crate::menubar::Action::Undo });
            return Ok(Reply::done(format!("Took the Edit view's {word} step (as Cmd-Z does there).")));
        }
        self.keep_removed();
        let nothing = || nothing_to_undo(redo).to_owned();
        let (_, by) = self.history.next(redo).ok_or_else(nothing)?;
        let language = if self.remote_call { current() } else { Language::English };
        let by = with_language(language, || by.words());
        // Something deleted, when it was the last change: put back, or deleted again.
        if self.history.removed_next(redo) {
            let done = self.undo_removed(redo, true).ok_or_else(nothing)?;
            if let Some(running) = self.running.as_ref() {
                running.home_window.request_redraw();
            }
            return done.map_err(crate::NotStepped::words).map(|(removed, stayed)| {
                let text = with_language(language, || {
                    let mut change = removed.said(!redo);
                    if !stayed.is_empty() {
                        change = format!("{change} {}", crate::removed::stayed_words(&stayed));
                    }
                    tf(
                        "control.undo.original_change",
                        "{change} The original change was made {by}.",
                        &[("change", &change), ("by", &by)],
                    )
                });
                Reply::with(text, serde_json::json!({"by": by}))
            });
        }
        let index = self.history.peek(redo).ok_or_else(nothing)?;
        let before = self.show.presentations().get(index).cloned().ok_or("That song is gone.")?;
        // A command's step: nothing is picked for the operator.
        if let Some(Err(not)) = self.step_show(redo, true) {
            return Err(not.words());
        }
        let after = self.show.presentations().get(index).cloned().ok_or("That song is gone.")?;
        let text = with_language(language, || {
            let what = changed_slides(&before, &after);
            let args = [("title", after.title.as_str()), ("what", what.as_str()), ("by", by.as_str())];
            if redo {
                tf("control.undo.redid_song", "Redid a change to {title}{what}, made {by}.", &args)
            } else {
                tf("control.undo.undid_song", "Undid a change to {title}{what}, made {by}.", &args)
            }
        });
        Ok(Reply::with(text, serde_json::json!({"song": after.title, "number": index + 1, "by": by})))
    }

    fn ctl_menu(&mut self, el: &dyn Host, args: &[String]) -> Result<Reply, String> {
        let items = crate::menubar::labelled_items();
        if args.len() < 2 {
            let lines: Vec<String> =
                items.iter().map(|(action, label)| format!("{:<24} {label}", crate::menubar::id_of(*action))).collect();
            let data: Vec<serde_json::Value> = items
                .iter()
                .map(|(action, label)| serde_json::json!({"id": crate::menubar::id_of(*action), "label": label}))
                .collect();
            return Ok(Reply::with(lines.join("\n"), serde_json::json!(data)));
        }
        // By its id ("ClearAll") or the words on it ("Clear All").
        let typed = rest(args, 1);
        let action = crate::menubar::chosen(&typed)
            .ok_or_else(|| format!("No menu item called \u{201c}{typed}\u{201d}. sp menu lists them."))?;
        let id = crate::menubar::id_of(action);
        if !self.menu_action(el, action) {
            // Nothing for it to act on: a program is told so, not that it was done.
            return Ok(Reply::refused(
                Code::NothingDone,
                crate::i18n::tf(
                    "control.menu.nothing_done",
                    "Chose {id} from the menu, but there was nothing for it to act on: nothing changed.",
                    &[("id", &id)],
                ),
            ));
        }
        // (`App::quit_asked`; the words are in the notices.)
        if action == crate::menubar::Action::Quit && self.quitting.is_none() {
            return Err("SoftPresenter is still open: changes can't be saved, nor kept in the Not saved folder (sp notices says why). Quit again to close without them.".to_owned());
        }
        Ok(Reply::done(format!("Chose {id} from the menu.")))
    }

    /// `front`: the operator's window asked to come to the front, restored first if it was
    /// minimised. A start of the app turned away by this copy asks for it (`one_copy`) with
    /// `--start`, which isn't offered to people, so the log says it was that. A quiet copy (a
    /// test's) leaves its window behind everything, and says so. A copy that is quitting refuses,
    /// so the start goes on trying and opens the app once this one has gone, rather than ending
    /// with nothing open. Only what the system says is claimed: in front once the window has the
    /// keyboard, asked otherwise.
    fn ctl_front(&mut self, args: &[String]) -> Result<Reply, String> {
        let start = match args.get(1) {
            None => false,
            Some(word) if word == "--start" && args.len() == 2 => true,
            _ => return Err("front takes nothing after it.".to_owned()),
        };
        if self.quitting.is_some() || self.left {
            return Err(closing_words().to_owned());
        }
        let quiet = self.quiet();
        let Some(running) = self.running.as_ref() else {
            return Err("The window isn't open yet.".to_owned());
        };
        // (A screens-only copy has no window to bring to the front.)
        let in_front = !quiet
            && running.home_window.window().is_some_and(|window| {
                // Windows brings a minimised window to the front only once it is restored.
                if window.is_minimized() == Some(true) {
                    window.set_minimized(false);
                }
                window.focus_window();
                window.has_focus()
            });
        if start {
            crate::applog::event(
                "start",
                if quiet {
                    "another start of SoftPresenter asked for this window to come to the front (a quiet copy's stays behind)"
                } else if in_front {
                    "another start of SoftPresenter brought this window to the front"
                } else {
                    "another start of SoftPresenter asked this window to come to the front (the system hasn't said it came)"
                },
            );
        }
        Ok(Reply::done(if quiet {
            "A quiet copy's window stays behind everything."
        } else if in_front {
            "The window is in front."
        } else {
            "Asked the window to come to the front."
        }))
    }
}

/// Why `sp voxlive` has no key to use: none was given (how to give one), or the key kept on
/// this computer couldn't be read (where to read it again: never from here, as reading it
/// may have the computer ask the operator).
pub(crate) fn voxlive_not_connected(voxlive: &crate::voxlive::Client) -> String {
    if voxlive.status == crate::voxlive::Status::Unread {
        "VoxLive isn't connected: the key kept on this computer couldn't be read. Try Again in Settings › \
         Integrations › VoxLive."
            .to_owned()
    } else {
        "VoxLive isn't connected: echo \"$KEY\" | sp voxlive connect".to_owned()
    }
}

/// What `voxlive look` takes.
pub(crate) const VOXLIVE_LOOK_USAGE: &str =
    "voxlive look N|NAME [setting=value …]   (sp voxlive look N lists the settings)";

/// A look setting's value as typed, checked against VoxLive's description of the setting: one of
/// its values, a colour (#RGB to #RRGGBBAA), on or off, or a number in its range.
pub(crate) fn setting_value(field: &serde_json::Value, key: &str, typed: &str) -> Result<serde_json::Value, String> {
    let typed = typed.trim();
    match field.get("type").and_then(serde_json::Value::as_str).unwrap_or("") {
        "enum" => {
            let values = field.get("values").and_then(serde_json::Value::as_array).cloned().unwrap_or_default();
            values
                .iter()
                .find(|value| {
                    value.as_str().map_or_else(|| value.to_string(), str::to_owned).eq_ignore_ascii_case(typed)
                })
                .cloned()
                .ok_or_else(|| {
                    let choices: Vec<String> =
                        values.iter().map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned)).collect();
                    format!("{key} is one of {}.", choices.join(", "))
                })
        }
        "color" => {
            let digits = typed.trim_start_matches('#');
            let ok = matches!(digits.len(), 3 | 4 | 6 | 8) && digits.chars().all(|c| c.is_ascii_hexdigit());
            if ok {
                Ok(serde_json::Value::String(format!("#{}", digits.to_uppercase())))
            } else {
                Err(format!("{key} is a colour such as #FFE14D."))
            }
        }
        "boolean" => match typed.to_lowercase().as_str() {
            "on" | "yes" | "true" => Ok(serde_json::Value::Bool(true)),
            "off" | "no" | "false" => Ok(serde_json::Value::Bool(false)),
            _ => Err(format!("{key} is on or off.")),
        },
        "number" => {
            let number: f64 = typed.parse().map_err(|_| format!("{key} is a number."))?;
            let min = field.get("min").and_then(serde_json::Value::as_f64).unwrap_or(f64::MIN);
            let max = field.get("max").and_then(serde_json::Value::as_f64).unwrap_or(f64::MAX);
            if !(min..=max).contains(&number) {
                return Err(format!("{key} is {min} to {max}."));
            }
            if number.fract() == 0.0 {
                Ok(serde_json::Value::from(number as i64))
            } else {
                serde_json::Number::from_f64(number)
                    .map(serde_json::Value::Number)
                    .ok_or_else(|| format!("{key} is a number."))
            }
        }
        _ => Err(format!("{key} can't be set from here.")),
    }
}

#[cfg(test)]
mod tests {
    /// What an import that makes slides alone answers at first.
    fn making(came_in: bool) -> super::Reply {
        let data = serde_json::json!({ "imported": [], "making": ["Talk.pptx", "Talk.pptx"], "problems": ["Odd"] });
        super::with_deck_jobs("Making slides.".to_owned(), data, &[4, 4], came_in, "run-a")
    }

    #[test]
    fn an_import_waited_for_worked_only_if_something_came_in() {
        let failed = || vec![(4, super::Reply::failed("Talk.pptx is a damaged file."))];
        let exit = |reply: &super::Reply| crate::commands::codes::exit_of(reply.ok, reply.code.as_deref());
        let reply = making(false);
        assert!(reply.ok, "nothing has gone wrong yet");
        assert_eq!(reply.text, "Making slides. (job 4; sp job 4 says how it went)");
        assert_eq!(super::jobs_in(&reply), [4], "the same file named twice is one job");
        let all = super::all_done(&reply, failed());
        assert_eq!((all.ok, exit(&all)), (false, 1));
        assert_eq!(all.text, "Making slides.\nTalk.pptx is a damaged file.");
        // The slides came, or songs beside them did.
        assert!(super::all_done(&reply, vec![(4, super::Reply::done("Made 3 slides from Talk."))]).ok);
        assert!(super::all_done(&making(true), failed()).ok);
        // Beside a song pack that was refused, or that is in.
        for (pack_in, worked) in [(false, false), (true, true)] {
            let mut reply = making(false);
            let done = vec!["The pack.".to_owned()];
            super::PacksAsked { done, ok: pack_in, ..Default::default() }.add_to(&mut reply);
            assert!(reply.ok);
            assert_eq!(reply.text, "The pack.\nMaking slides. (job 4; sp job 4 says how it went)");
            let all = super::all_done(&reply, failed());
            assert_eq!(
                (all.ok, all.text.as_str()),
                (worked, "The pack.\nMaking slides.\nTalk.pptx is a damaged file.")
            );
        }
    }

    #[test]
    fn an_import_waited_for_keeps_what_its_first_reply_told() {
        let all = super::all_done(&making(false), vec![(4, super::Reply::done("Made 3 slides from Talk."))]);
        let told = serde_json::json!({
            "imported": [], "making": ["Talk.pptx", "Talk.pptx"], "problems": ["Odd"],
            "jobs": [4], "run": "run-a", "done": true
        });
        assert_eq!(all.data, told);
    }

    #[test]
    fn a_job_still_going_is_never_forgotten() {
        let mut jobs: Vec<(u64, Option<()>)> = (1..=52).map(|job| (job, None)).collect();
        assert!(super::forget_ended(&mut jobs).is_empty());
        assert_eq!(jobs.len(), 52, "all are going");
        for at in [2, 4, 6] {
            jobs[at].1 = Some(());
        }
        assert_eq!(super::forget_ended(&mut jobs), [3, 5], "the oldest that have ended, down to 50");
        assert!(jobs.len() == 50 && jobs[0].0 == 1);
    }

    /// `song import --check` and `--keep-different` bring in nothing of a file that is no pack, alone
    /// or among packs.
    #[test]
    fn only_a_song_pack_is_looked_at_before_it_comes_in() {
        let refused = |words: &[&str]| {
            let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
            super::only_for_packs(&words, &super::song_import_paths(&words).0).err()
        };
        assert_eq!(
            refused(&["notes.txt", "--check"]).as_deref(),
            Some("--check is for song packs (.sppack), and notes.txt isn't one. Nothing was imported.")
        );
        assert!(
            refused(&["--keep-different", "Sunday.sppack", "songs"]).is_some_and(|why| why.contains("songs isn't"))
        );
        assert_eq!(refused(&["--check", "Sunday.sppack", "Evening.SPPACK"]), None);
        assert_eq!(refused(&["--keep-different", "Sunday.sppack"]), None);
        assert_eq!(refused(&["notes.txt", "--replace"]), None);
    }

    /// `songs` asks the disk about each song's file once, and marks the one that changed in its
    /// words and in its data.
    #[test]
    fn songs_looks_at_each_songs_file_once() {
        use std::sync::Arc;

        let songs: Vec<Arc<sp_model::Presentation>> = ["River", "A passage", "Harbour"]
            .into_iter()
            .map(|title| Arc::new(sp_model::parse_song_text(title, "[Verse 1]\nWords")))
            .collect();
        // The second place holds a passage, which isn't listed.
        let listed = [(0, "River".to_owned()), (2, "Harbour".to_owned())];
        let mut asked = Vec::new();
        let reply = super::songs_reply(&listed, &songs, |at| {
            asked.push(at);
            at == 2
        });
        assert_eq!(asked, [0, 2]);
        assert!(reply.ok);
        assert_eq!(reply.text, "  1. River\n  2. Harbour (changed outside SoftPresenter)");
        let song = |number: usize, at: usize, changed: bool| {
            serde_json::json!({
                "number": number,
                "title": songs[at].title,
                "id": songs[at].id,
                "rev": super::song_rev(&songs[at]),
                "changed_outside": changed,
            })
        };
        assert_eq!(reply.data, serde_json::json!([song(1, 0, false), song(2, 2, true)]));
    }

    #[test]
    fn media_show_reports_a_camera_open_failure() {
        use super::{Reply, capture_show_reply};
        use sp_capture::{Problem, State};

        crate::i18n::with_language(crate::i18n::Language::English, || {
            let source = sp_model::capture_source("usb", "USB Camera", "fake");
            let showing = Reply::done("Showing USB Camera.");
            let reply_for = |state: &State, still_live| {
                capture_show_reply(&source, Some(state), &showing, still_live, false, crate::CaptureVisibility::Screens)
            };
            assert!(reply_for(&State::Starting, true).is_none());
            assert!(reply_for(&State::Open, true).is_none());
            let failure = State::Failed(Problem::DetailsNotFound);
            let reply = reply_for(&failure, true).expect("failure reply");
            assert_eq!(
                serde_json::to_value(reply).unwrap(),
                serde_json::json!({
                    "ok": false,
                    "code": "failed",
                    "data": {"camera": "failed"},
                    "text": "SoftPresenter couldn't open the camera USB Camera: Windows couldn't find the camera's details. Close other apps using the camera, then unplug it and plug it back in. It stays on the screens and SoftPresenter keeps trying."
                }),
            );
            let refused = State::Failed(Problem::Refused);
            let reply = reply_for(&refused, true).expect("refusal reply");
            assert!(!reply.ok && reply.data == serde_json::json!({"camera": "access_denied"}));
            assert!(
                reply.text.starts_with("SoftPresenter couldn't open the camera USB Camera: Camera access was denied.")
            );
            assert!(reply.text.ends_with("It stays on the screens and SoftPresenter keeps trying."));
            let reply = reply_for(&refused, false).expect("reply after taking the camera off");
            assert!(!reply.ok);
            assert_eq!(reply.text, "USB Camera was taken off the Media layer before it gave a picture.");
            assert_eq!(reply.data["camera"], "taken_off");
            let reply = reply_for(&State::Receiving, true).expect("success reply after the first picture");
            assert!(reply.ok);
            assert_eq!(reply.text, showing.text);
            assert_eq!(reply.data["camera"], "showing");
            for (problem, word) in [
                (Problem::InUse, "in_use"),
                (Problem::MissingDevice, "not_connected"),
                (Problem::UnsupportedFormat, "unsupported_format"),
                (Problem::Unavailable, "not_supported"),
                (Problem::NoMediaFoundation, "not_supported"),
                (Problem::Windows("0x80004005".into()), "failed"),
            ] {
                let reply = reply_for(&State::Failed(problem), true).expect("failure reply");
                assert_eq!((reply.ok, &reply.data["camera"]), (false, &serde_json::json!(word)));
            }
        });
    }

    #[test]
    fn camera_failure_names_the_program_preview_when_no_screen_shows_it() {
        use super::{Reply, capture_show_reply};
        use crate::{CaptureVisibility::Preview, i18n::Language};
        use sp_capture::{Problem, State};

        crate::i18n::with_language(Language::English, || {
            let source = sp_model::capture_source("usb", "USB Camera", "fake");
            let showing = Reply::done("Showing USB Camera.");
            let state = State::Failed(Problem::InUse);
            let reply = capture_show_reply(&source, Some(&state), &showing, true, false, Preview)
                .expect("camera opening failure");
            assert!(!reply.ok);
            assert!(
                reply.text.ends_with("It stays selected for the Program preview only and SoftPresenter keeps trying.")
            );
        });
    }

    #[test]
    fn camera_failure_reply_is_in_spanish() {
        check_camera_failure_language(
            crate::i18n::Language::Spanish,
            "SoftPresenter no pudo abrir la cámara USB Camera",
            "La cámara no ofrece imágenes que SoftPresenter pueda leer.",
            "La cámara sigue seleccionada solo para la vista previa y SoftPresenter sigue intentando abrirla.",
            "“Device unavailable (0x80004005)”",
        );
    }

    #[test]
    fn camera_failure_reply_is_in_russian() {
        check_camera_failure_language(
            crate::i18n::Language::Russian,
            "SoftPresenter не смог открыть камеру USB Camera",
            "Камера не выдаёт изображение в формате, который SoftPresenter может прочитать.",
            "Камера остаётся выбранной только для предпросмотра, и SoftPresenter продолжает попытки её открыть.",
            "«Device unavailable (0x80004005)»",
        );
    }

    #[test]
    fn camera_failure_reply_is_in_ukrainian() {
        check_camera_failure_language(
            crate::i18n::Language::Ukrainian,
            "SoftPresenter не зміг відкрити камеру USB Camera",
            "Камера не передає зображення у форматі, який SoftPresenter може прочитати.",
            "Камера залишається вибраною лише для попереднього перегляду, і SoftPresenter продовжує спроби її відкрити.",
            "«Device unavailable (0x80004005)»",
        );
    }

    #[test]
    fn camera_failure_reply_is_in_german() {
        check_camera_failure_language(
            crate::i18n::Language::German,
            "SoftPresenter konnte die Kamera USB Camera nicht öffnen",
            "Die Kamera liefert keine Bilder, die SoftPresenter lesen kann.",
            "Die Kamera bleibt nur für die Vorschau ausgewählt und SoftPresenter versucht weiter, sie zu öffnen.",
            "„Device unavailable (0x80004005)“",
        );
    }

    fn check_camera_failure_language(
        language: crate::i18n::Language,
        opening: &str,
        unsupported_format: &str,
        retry: &str,
        windows_error: &str,
    ) {
        use super::{Reply, capture_show_reply, reply_json};
        use crate::CaptureVisibility::Preview;
        use sp_capture::{Problem, State};

        crate::i18n::with_language(language, || {
            let source = sp_model::capture_source("usb", "USB Camera", "fake");
            let showing = Reply::done("Showing USB Camera.");
            for (problem, reason) in [
                (Problem::UnsupportedFormat, unsupported_format.to_owned()),
                (Problem::Windows("Device unavailable (0x80004005)".into()), format!("{windows_error}.")),
            ] {
                let state = State::Failed(problem);
                let reply = capture_show_reply(&source, Some(&state), &showing, true, false, Preview)
                    .expect("camera opening failure");
                // The window and the phone page say it all in the operator's language...
                assert_eq!(reply.text, format!("{opening}: {reason} {retry}"));
                // ...and a script reads it all in English, Windows' own words kept as they came.
                let wire: serde_json::Value = serde_json::from_str(&reply_json(reply)).expect("a reply");
                let text = wire["text"].as_str().expect("a text");
                assert!(text.starts_with("SoftPresenter couldn't open the camera USB Camera: "), "{text}");
                assert!(
                    text.ends_with(" It stays selected for the Program preview only and SoftPresenter keeps trying."),
                    "{text}"
                );
                if !matches!(state, State::Failed(Problem::Windows(_))) {
                    assert!(text.contains("The camera doesn't offer pictures SoftPresenter can read."), "{text}");
                }
            }
        });
    }

    /// A reply's warnings are read by scripts too: in English whatever the window speaks.
    #[test]
    fn a_replys_warnings_are_in_english_on_the_wire() {
        let german = crate::i18n::Language::German;
        let (said, wire) = crate::i18n::with_language(german, || {
            let full = std::io::Error::other("test 7141");
            let said = crate::whole_file::What::Outputs.not_saved(&full);
            let mut reply = super::Reply::done("Done.");
            reply.not_saved(&said);
            (said, super::reply_json(reply))
        });
        assert!(said.starts_with("Die Ausgaben konnten nicht gespeichert werden"), "{said}");
        let wire: serde_json::Value = serde_json::from_str(&wire).expect("a reply");
        let text = wire["warnings"][0]["text"].as_str().expect("its text");
        assert!(text.starts_with("Could not save the outputs: "), "{text}");
    }

    #[test]
    fn media_show_timeout_reports_success_when_the_camera_stays_live() {
        use super::{Reply, capture_show_reply};
        use crate::CaptureVisibility::Screens;
        use sp_capture::State;

        let source = sp_model::capture_source("usb", "USB Camera", "fake");
        let showing = Reply::done("Showing USB Camera.");
        let reply =
            capture_show_reply(&source, Some(&State::Open), &showing, true, true, Screens).expect("timeout reply");
        assert!(reply.ok);
        assert_eq!(reply.text, "Showing USB Camera. USB Camera hasn't given a picture yet.");
        assert_eq!(reply.data["camera"], "no_picture_yet");

        let reply = capture_show_reply(&source, Some(&State::Open), &showing, false, true, Screens)
            .expect("camera was taken off");
        assert!(!reply.ok);
    }

    /// A reply held for a track says what the command waited to say before: done once the track
    /// is heard, refused with why once it can't be played, and that it is still opening when
    /// nothing is known by the end of the wait; it is held only while the track
    /// is still opening within the wait. A track put aside (another asked for, or Stop) is refused
    /// when no outcome is known. A quit answers at once with what is known.
    #[test]
    fn a_reply_held_for_a_track_says_what_became_of_it_and_waits_no_longer_than_before() {
        use super::{AUDIO_WAIT, AudioAnswer, AudioOpening, audio_answer};
        use AudioOpening::{Gone, Pending};
        let audio_answer = |outcome, opening, until, now, all| audio_answer("Tone", outcome, opening, until, now, all);
        let asked = std::time::Instant::now();
        let until = asked + AUDIO_WAIT;
        let soon = asked + std::time::Duration::from_millis(40);
        let failed = || Some(Err("Tone.wav can't be played".to_owned()));
        let refused = || AudioAnswer::Refused("Tone.wav can't be played".to_owned());
        assert_eq!(audio_answer(None, Pending, until, soon, false), AudioAnswer::Held, "still opening");
        assert_eq!(audio_answer(Some(Ok(())), Pending, until, soon, false), AudioAnswer::AsMade, "heard");
        assert_eq!(audio_answer(Some(Ok(())), Gone, until, soon, false), AudioAnswer::AsMade, "heard, moved on");
        for opening in [Pending, Gone] {
            assert_eq!(audio_answer(failed(), opening, until, soon, false), refused());
        }
        // The wait's end: five seconds, as before, and not a moment longer.
        assert_eq!(AUDIO_WAIT, std::time::Duration::from_secs(5));
        let just_before = until - std::time::Duration::from_millis(1);
        assert_eq!(audio_answer(None, Pending, until, just_before, false), AudioAnswer::Held);
        let AudioAnswer::StillOpening(words) = audio_answer(None, Pending, until, until, false) else {
            panic!("the wait is up, and nothing says it plays")
        };
        assert!(words.contains("Tone"), "{words}");
        assert_eq!(audio_answer(failed(), Pending, until, until, false), refused());
        // Put aside for another track, or stopped: nothing more will be heard of it.
        assert_eq!(audio_answer(None, Gone, until, soon, false), AudioAnswer::PutAside);
        assert_eq!(audio_answer(None, Gone, until, until, false), AudioAnswer::PutAside);
        // Quitting: nothing is held on, and a failure known is still said.
        assert_eq!(audio_answer(None, Pending, until, soon, true), AudioAnswer::AsMade);
        assert_eq!(audio_answer(failed(), Pending, until, soon, true), refused());
        assert_eq!(audio_answer(None, Gone, until, soon, true), AudioAnswer::AsMade);
        assert_eq!(audio_answer(failed(), Gone, until, soon, true), refused());
        assert_eq!(audio_answer(Some(Ok(())), Gone, until, soon, true), AudioAnswer::AsMade);
    }

    #[test]
    fn a_held_audio_reply_is_refused_when_the_track_is_gone_without_an_outcome() {
        use super::{AUDIO_WAIT, AudioOpening, AudioReply, Reply};
        let now = std::time::Instant::now();
        let (send, receive) = std::sync::mpsc::channel();
        let mut held = AudioReply {
            track: sp_model::Uuid::new_v4(),
            name: "Tone".to_owned(),
            until: now + AUDIO_WAIT,
            settled: false,
            reply: Reply::done("Playing Tone."),
            send: Box::new(move |reply| send.send(reply).unwrap()),
        };
        assert!(!held.ready(None, AudioOpening::Pending, now, false));
        assert!(held.ready(None, AudioOpening::Gone, now + std::time::Duration::from_millis(40), false));
        (held.send)(held.reply);
        let reply = receive.try_recv().unwrap();
        assert!(!reply.ok);
        assert_eq!(reply.text, "Tone was put aside before it started. Another track or Stop came first.");
    }

    /// A track waiting for the sound output (a Mac's display asleep, or an output slow to start)
    /// may wait far longer than a reply is held: after half a second the reply is sent, saying
    /// so without guessing why, and still says the request was taken (`audio next` while it
    /// waits answers at once); paused, it doesn't say the track plays. Quitting while it waits,
    /// however short the wait, says it didn't start, not "Playing".
    #[test]
    fn a_held_audio_reply_says_at_once_that_its_track_waits_for_the_sound_output() {
        use super::{AUDIO_WAIT, AudioAnswer, AudioOpening, AudioReply, Reply, audio_answer, while_waiting};
        use crate::i18n::{Language, with_language};
        use std::time::Duration;
        let now = std::time::Instant::now();
        let waiting = "Tone is waiting for the sound output to start. It plays once the output starts.";
        let paused = "Tone is waiting for the sound output to start, and is paused.";
        let quit = "Tone didn't start because SoftPresenter quit while it waited for the sound output to start.";
        // When it is said.
        let half = crate::audio::REPLY_WAITING_AFTER;
        assert_eq!(half, Duration::from_millis(500));
        assert!(while_waiting(None, false, false, false).is_none());
        assert!(while_waiting(None, false, false, true).is_none(), "not waiting: as before");
        assert!(while_waiting(Some(half / 2), false, false, false).is_none(), "held on a moment");
        assert!(matches!(
            while_waiting(Some(half), false, false, false),
            Some(AudioOpening::WaitingForOutput { paused: false, for_a_fill: false })
        ));
        assert!(matches!(
            while_waiting(Some(half), true, false, false),
            Some(AudioOpening::WaitingForOutput { paused: true, for_a_fill: false })
        ));
        for waited in [Duration::ZERO, half / 2, half * 4] {
            assert!(matches!(while_waiting(Some(waited), false, false, true), Some(AudioOpening::QuitWaiting)));
        }
        // In these words.
        with_language(Language::English, || {
            let answer = |opening| audio_answer("Tone", None, opening, now + AUDIO_WAIT, now, false);
            assert_eq!(
                answer(AudioOpening::WaitingForOutput { paused: false, for_a_fill: false }),
                AudioAnswer::Waiting(waiting.to_owned())
            );
            assert_eq!(
                answer(AudioOpening::WaitingForOutput { paused: true, for_a_fill: false }),
                AudioAnswer::Waiting(paused.to_owned())
            );
            // On a Room box with only keys on its displays, what it waits for.
            for paused in [false, true] {
                let AudioAnswer::Waiting(words) = answer(while_waiting(Some(half), paused, true, false).unwrap())
                else {
                    panic!("it waits")
                };
                assert!(words.contains("a key's display never carries the sound"), "{words}");
                assert_eq!(words.contains("is paused"), paused, "{words}");
            }
            assert_eq!(answer(AudioOpening::QuitWaiting), AudioAnswer::Refused(quit.to_owned()));
            // Heard or refused meanwhile, that is said instead.
            let opening = AudioOpening::WaitingForOutput { paused: false, for_a_fill: false };
            let heard = audio_answer("Tone", Some(Ok(())), opening, now + AUDIO_WAIT, now, false);
            assert_eq!(heard, AudioAnswer::AsMade);
            let (send, receive) = std::sync::mpsc::channel();
            let mut held = AudioReply {
                track: sp_model::Uuid::new_v4(),
                name: "Tone".to_owned(),
                until: now + AUDIO_WAIT,
                settled: false,
                reply: Reply::done("Playing Tone."),
                send: Box::new(move |reply| send.send(reply).unwrap()),
            };
            assert!(held.ready(None, opening, now, false), "sent at once");
            (held.send)(held.reply);
            let reply = receive.try_recv().unwrap();
            assert!(reply.ok);
            assert_eq!(reply.text, waiting);
        });
    }

    /// A reply whose wait is up says the track is still opening, in words and in its data, never
    /// that it plays; one whose track is heard says that it does.
    #[test]
    fn a_held_audio_reply_says_that_its_track_is_still_opening_when_the_wait_is_up() {
        use super::{AudioOpening, AudioReply, Reply};
        use crate::i18n::{Language, with_language};
        let now = std::time::Instant::now();
        let held = || AudioReply {
            track: sp_model::Uuid::new_v4(),
            name: "Tone".to_owned(),
            until: now,
            settled: false,
            reply: Reply::done("Playing Tone."),
            send: Box::new(|_| {}),
        };
        with_language(Language::English, || {
            let mut late = held();
            assert!(late.ready(None, AudioOpening::Pending, now, false));
            assert!(late.reply.ok);
            assert!(late.reply.text.starts_with("Tone is still opening."), "{}", late.reply.text);
            assert_eq!(late.reply.data["sound"], "opening");
            let mut heard = held();
            assert!(heard.ready(Some(Ok(())), AudioOpening::Pending, now, false));
            assert_eq!((heard.reply.text.as_str(), &heard.reply.data["sound"]), ("Playing Tone.", &"playing".into()));
        });
    }

    #[test]
    fn a_replacement_track_is_named_in_the_held_audio_refusal() {
        assert_audio_put_aside(
            super::AudioOpening::ReplacedBy("Next Tone"),
            "Tone didn't start because a new request to play Next Tone came while it was opening.",
        );
    }

    #[test]
    fn a_held_audio_reply_is_refused_when_stop_comes_while_it_is_opening() {
        assert_audio_put_aside(
            super::AudioOpening::Stopped,
            "Tone didn't start because Stop was asked for while it was opening.",
        );
    }

    fn assert_audio_put_aside(change: super::AudioOpening<'_>, expected: &str) {
        use super::{AUDIO_WAIT, AudioAnswer, AudioOpening, AudioReply, Reply, audio_answer};
        use crate::i18n::{Language, with_language};
        let now = std::time::Instant::now();
        let until = now + AUDIO_WAIT;
        let (send, receive) = std::sync::mpsc::channel();
        let mut held = AudioReply {
            track: sp_model::Uuid::new_v4(),
            name: "Tone".to_owned(),
            until,
            settled: false,
            reply: Reply::done("Playing Tone."),
            send: Box::new(move |reply| send.send(reply).unwrap()),
        };
        assert!(!held.ready(None, AudioOpening::Pending, now, false));
        with_language(Language::English, || {
            assert_eq!(
                audio_answer("Tone", None, change, until, now, false),
                AudioAnswer::Refused(expected.to_owned())
            );
            AudioReply::settle_before(std::slice::from_mut(&mut held), &crate::audio::Player::default(), change);
        });
        // A later observation (even the same track opening again) keeps the original refusal.
        assert!(held.ready(Some(Ok(())), AudioOpening::Pending, now, false));
        (held.send)(held.reply);
        let reply = receive.try_recv().unwrap();
        assert!(!reply.ok);
        assert_eq!(reply.text, expected);
    }

    /// The commands whose reply may wait for a track are the ones the socket answers on a thread
    /// of their own; every other audio command is answered in its turn, as before.
    #[test]
    fn only_a_command_that_may_wait_for_a_track_is_answered_on_a_thread_of_its_own() {
        let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let waits = [
            "audio play Tone",
            "Audio PLAY tone",
            "audio next",
            "audio previous",
            "audio prev",
            "audio back",
            "mixer mute 1",
            "mixer unmute ch1 st1",
            "mixer toggle 1",
        ];
        for line in waits {
            assert!(super::waits_for_audio(&words(line)), "{line}");
        }
        let in_turn = [
            "mixer",
            "mixer level 1 0",
            "audio",
            "audio stop",
            "audio pause",
            "audio seek 3",
            "audio add x.wav",
            "play audio",
            "status",
            "",
        ];
        for line in in_turn {
            assert!(!super::waits_for_audio(&words(line)), "{line}");
        }
    }

    /// `--wait` asks about its job 25 ms after the reply, then twice as long after each look up
    /// to half a second: a job done at once is told at once, and one of a minute is asked about
    /// about as often as before (every half second, 120 looks).
    #[test]
    fn a_job_waited_for_is_asked_about_soon_then_every_half_second() {
        use std::time::Duration;
        let after: Vec<u128> = (0..8).map(|asked| super::job_asked_after(asked).as_millis()).collect();
        assert_eq!(after, [25, 50, 100, 200, 400, 500, 500, 500]);
        assert_eq!(super::job_asked_after(u32::MAX), Duration::from_millis(500));
        let (mut waited, mut looks) = (Duration::ZERO, 0);
        while waited + super::job_asked_after(looks) <= Duration::from_secs(60) {
            waited += super::job_asked_after(looks);
            looks += 1;
        }
        assert_eq!(looks, 123, "looks at a job in its first minute");
    }

    /// The app's timing line for a command (`cli_timing`): each part in its order, and a request
    /// the main thread never saw (refused at once, or not answered in time) said as such.
    #[test]
    fn a_commands_time_in_the_app_is_said_part_by_part() {
        use std::time::{Duration, Instant};
        let taken = Instant::now();
        let at = |micros: u64| taken + Duration::from_micros(micros);
        let timing = super::Timing { what: r#"["next"]"#.to_owned(), taken, read: at(200) };
        let turn = super::Turn { taken_up: Some(at(600)), held: None, handed: at(1_900) };
        assert_eq!(
            super::timing_words(&timing, Some(turn), at(2_000)),
            r#"timing of ["next"]: read 0.2 ms after its connection was taken; the main thread took it up 0.4 ms later and carried it out in 1.3 ms; the reply was written 0.1 ms after that; 1.8 ms from the request read to the reply written"#
        );
        let turn = super::Turn { taken_up: None, held: None, handed: at(1_900) };
        assert_eq!(
            super::timing_words(&timing, Some(turn), at(2_000)),
            r#"timing of ["next"]: read 0.2 ms after its connection was taken; the main thread answered it 1.7 ms later; the reply was written 0.1 ms after that; 1.8 ms from the request read to the reply written"#
        );
        // A reply held to hear whether a track plays (`audio play`): the hold is said apart from
        // the main thread's own work.
        let play = super::Timing { what: r#"["audio", "play", "tone"]"#.to_owned(), taken, read: at(200) };
        let turn = super::Turn { taken_up: Some(at(600)), held: Some(at(1_900)), handed: at(3_001_900) };
        assert_eq!(
            super::timing_words(&play, Some(turn), at(3_002_000)),
            r#"timing of ["audio", "play", "tone"]: read 0.2 ms after its connection was taken; the main thread took it up 0.4 ms later and carried it out in 1.3 ms; its reply, held to hear whether the track plays, was handed back 3000.0 ms after that; the reply was written 0.1 ms after that; 3001.8 ms from the request read to the reply written"#
        );
        let unread = super::Timing { what: "a request it couldn't read".to_owned(), taken, read: at(300) };
        assert_eq!(
            super::timing_words(&unread, None, at(400)),
            "timing of a request it couldn't read: read 0.3 ms after its connection was taken; answered without the main thread, the reply written 0.1 ms after it was read; 0.1 ms from the request read to the reply written"
        );
    }

    /// A command that names a secret is timed in the log with the secret left out, as its own
    /// line leaves it out (`shown_args`).
    #[test]
    fn a_commands_timing_never_shows_its_secret() {
        let args = ["voxlive", "connect", "sk-live-123"].map(str::to_owned);
        assert_eq!(format!("{:?}", super::shown_args(&args)), r#"["voxlive", "connect", "…"]"#);
    }

    /// An output's address, folder and settings can hold a key: only the verb and the kind or id
    /// are logged.
    #[test]
    fn an_outputs_address_and_settings_stay_out_of_the_log() {
        let shown = |line: &str| super::shown_args(&line.split(' ').map(str::to_owned).collect::<Vec<_>>());
        assert_eq!(
            shown("output add webhook https://hooks.example.org/KEY123 --events all"),
            ["output", "add", "webhook", "…"]
        );
        assert_eq!(
            shown("output set webhook-1 url=https://hooks.example.org/KEY123"),
            ["output", "set", "webhook-1", "…"]
        );
        assert_eq!(shown("output set webhook-1 secret=new"), ["output", "set", "webhook-1", "…"]);
        assert_eq!(shown("output add files /srv/stream"), ["output", "add", "files", "…"]);
        assert_eq!(shown("output add https://hooks.example.org/KEY123"), ["output", "add", "…"]);
        assert_eq!(shown("output https://hooks.example.org/KEY123"), ["output", "…"]);
        assert_eq!(shown("output test osc-1"), ["output", "test", "osc-1"]);
        assert_eq!(shown("output list"), ["output", "list"]);
    }

    #[test]
    fn slide_web_logs_only_the_host_for_voxlive() {
        for (address, logged) in [
            ("https://voxlive.app/listen/grace/screen/abc2345", "voxlive.app"),
            ("  voxlive.app/listen/grace/screen/abc2345?demo=1  ", "voxlive.app"),
            ("https://x@VoxLive.app.:443/listen/grace/screen/abc2345", "VoxLive.app"),
            ("https://example.com/clock", "https://example.com/clock"),
            ("off", "off"),
        ] {
            let args = ["SLIDE", "Web", "River Song", "1", address].map(str::to_owned);
            assert_eq!(super::shown_args(&args), ["SLIDE", "Web", "River Song", "1", logged]);
        }
    }

    /// A title typed without quotes moves the address along (`slide web` then refuses the
    /// command, but the log still has its words); the address may be there twice, or inside a
    /// word with others; and spelled another way it is still the same page.
    #[test]
    fn the_log_never_holds_a_voxlive_address_wherever_it_is_in_the_command() {
        let paid = "https://voxlive.app/listen/grace/screen/abc2345";
        let shown = |words: &[&str]| super::shown_args(&words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>());
        assert_eq!(
            shown(&["slide", "web", "River", "Song", "1", paid]),
            ["slide", "web", "River", "Song", "1", "voxlive.app"]
        );
        assert_eq!(
            shown(&["slide", "web", paid, "1", "voxlive.app/listen/grace/screen/abc2345?demo=1"]),
            ["slide", "web", "voxlive.app", "1", "voxlive.app"]
        );
        // A word that holds one, whatever else is in it, is only the host; words without a
        // scheme are looked at part by part.
        assert_eq!(
            shown(&["slide", "text", "River Song", "1", &format!("Captions: {paid} (on the wall)")]),
            ["slide", "text", "River Song", "1", "voxlive.app"]
        );
        assert_eq!(shown(&["setting", &format!("page=\"{paid}\"")]), ["setting", "voxlive.app"]);
        assert_eq!(
            shown(&["message", "Captions at voxlive.app/listen/grace/screen/abc2345 tonight"]),
            ["message", "Captions at voxlive.app tonight"]
        );
        assert_eq!(
            shown(&["message", "https://example.com/a https://voxlive.app/x'/../listen/grace/screen/abc2345 now"]),
            ["message", "https://example.com/a voxlive.app"]
        );
        for spelled in [
            "https://voxlive.app/./listen/grace/screen/abc2345",
            "https://voxlive.app/x/../listen/grace/screen/abc2345",
            "https://voxlive.app:443/listen/grace/screen/abc2345",
            "https://VOXLIVE.APP/Listen/grace/screen/abc2345",
            r"https://voxlive.app\listen\grace\screen\abc2345",
            // A quote, a bracket, a backtick or a tab inside it is no part to look at alone.
            "https://voxlive.app/x'/../listen/grace/screen/abc2345",
            "https://voxlive.app/x(/../listen/grace/screen/abc2345",
            "https://voxlive.app/x`/../listen/grace/screen/abc2345",
            "https://voxlive.app/lis\tten/grace/screen/abc2345",
            r"https://\voxlive.app/listen/grace/screen/abc2345",
            "https://ｖｏｘｌｉｖｅ．ａｐｐ/listen/grace/screen/abc2345",
        ] {
            assert!(crate::voxlive_web_address(spelled), "{spelled}");
            let logged = shown(&["slide", "web", "River", "Song", "1", spelled]).join(" ");
            assert!(!logged.contains("abc2345"), "{logged}");
        }
        // Other words, and other addresses, are as typed.
        assert_eq!(
            shown(&["slide", "web", "River Song", "1", "https://example.com/listen/clock"]),
            ["slide", "web", "River Song", "1", "https://example.com/listen/clock"]
        );
        assert_eq!(shown(&["song", "new", "Listen (live)"]), ["song", "new", "Listen (live)"]);
    }

    /// A source's address, headers and JSON can hold a token: the log has its name only,
    /// whatever the verb, mistyped or not.
    #[test]
    fn the_log_never_holds_what_a_source_command_says_after_its_name() {
        let shown = |words: &[&str]| super::shown_args(&words.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>());
        let secret = "https://feed.example/give?key=s3cret";
        assert_eq!(shown(&["source", "add", "feed", "web", secret]), ["source", "add", "feed", "…"]);
        assert_eq!(shown(&["sources", "add", "feed", "web", secret]), ["sources", "add", "feed", "…"]);
        assert_eq!(shown(&["source", "test", "--json", secret]), ["source", "test", "…"]);
        assert_eq!(
            shown(&["source", "edit", "feed", "--header", "Authorization: Bearer s3cret"]),
            ["source", "edit", "feed", "…"]
        );
        assert_eq!(shown(&["source", "remove", "feed"]), ["source", "remove", "feed"]);
        assert_eq!(shown(&["sources"]), ["sources"]);
        // An address given where the name or the verb goes is left out too.
        assert_eq!(shown(&["source", "add", secret, "fetch"]), ["source", "add", "…"]);
        assert_eq!(shown(&["source", "test", secret]), ["source", "test", "…"]);
        assert_eq!(shown(&["source", secret]), ["source", "…"]);
        assert_eq!(shown(&["sources", secret, "fetch"]), ["sources", "…"]);
        assert_eq!(shown(&["source", "list"]), ["source", "list"]);
    }

    #[test]
    fn presentation_commands_are_command_line_aliases() {
        for (alias, command) in [("PrEsEnTaTiOn", "song"), ("presentations", "songs")] {
            assert!(super::is_command(alias));
            assert_eq!(super::by_old_name(vec![alias.to_owned(), "River".to_owned()]), [command, "River"]);
        }
    }

    #[test]
    fn a_slide_that_isnt_there_is_said_in_the_windows_language_and_in_english_to_sp() {
        use crate::i18n::{Language, english_of, with_language};
        let english = with_language(Language::English, || super::no_such_slide("River Song", 6, "9"));
        assert_eq!(english, "River Song has 6 slides; there is no slide 9.");
        assert_eq!(
            with_language(Language::English, || super::no_such_slide("Amen", 1, "2")),
            "Amen has 1 slide; there is no slide 2."
        );
        let spanish = with_language(Language::Spanish, || super::no_such_slide("River Song", 6, "9"));
        assert_eq!(spanish, "River Song tiene 6 diapositivas; no hay diapositiva 9.");
        // What `sp` writes (write_reply) is in English again.
        assert_eq!(english_of(&spanish), english);
    }

    #[test]
    fn a_chapter_or_verse_that_isnt_there_is_said_in_the_windows_language_and_in_english_to_sp() {
        use crate::bible::{chapter_limit, verse_limit};
        use crate::i18n::{Language, english_of, with_language};
        let said = |language, book| with_language(language, || (chapter_limit(book, 21), verse_limit(book, 3, 36)));
        let english = said(Language::English, "John");
        assert_eq!(english, ("John has 21 chapters.".to_owned(), "John 3 has 36 verses.".to_owned()));
        for language in [Language::German, Language::Spanish, Language::Russian, Language::Ukrainian] {
            let (chapters, verses) = said(language, "John");
            assert!(chapters != english.0 && chapters.contains("21"), "{language:?}: {chapters}");
            assert!(verses != english.1 && verses.contains("36"), "{language:?}: {verses}");
            assert_eq!((english_of(&chapters), english_of(&verses)), english, "{language:?}");
        }
    }

    #[test]
    fn the_status_says_when_the_words_on_screen_are_hidden() {
        use crate::i18n::{Language, english_of, with_language};
        let on_screen = "On screen: River Song, slide 2 of 3 (Verse 2).";
        assert_eq!(super::on_screen_line(on_screen.to_owned(), false), on_screen);
        let hidden = "On screen: River Song, slide 2 of 3 (Verse 2) (words hidden).";
        assert_eq!(with_language(Language::English, || super::on_screen_line(on_screen.to_owned(), true)), hidden);
        // In the window's language for a page; `sp` gets it in English, as all its replies.
        let spanish = with_language(Language::Spanish, || super::on_screen_line(on_screen.to_owned(), true));
        assert_ne!(spanish, hidden);
        assert_eq!(english_of(&spanish), hidden);
    }

    #[test]
    fn what_is_on_screen_says_the_click_of_a_slide_that_has_any() {
        let on_screen = "On screen: Talk, slide 3 of 8 (Points).";
        assert_eq!(super::at_click(on_screen.to_owned(), (0, 0)), on_screen);
        let said = super::at_click(on_screen.to_owned(), (2, 7));
        assert_eq!(said, "On screen: Talk, slide 3 of 8 (Points), step 2 of 7.");
        assert_eq!(
            super::on_screen_line(said, true),
            "On screen: Talk, slide 3 of 8 (Points), step 2 of 7 (words hidden)."
        );
    }

    /// `job N` always says the run it comes from, and `done` only for a job this run has: so a
    /// job of an earlier run, whose number came round again, is never taken for this run's.
    #[test]
    fn a_jobs_reply_says_its_run_and_done_only_for_a_job_of_this_run() {
        let going = super::job_reply(3, Some(&None), "run-a");
        assert!(going.ok);
        assert_eq!(going.data, serde_json::json!({"job": 3, "run": "run-a", "done": false}));
        let done = super::job_reply(3, Some(&Some(Ok("Installed the Bible.".to_owned()))), "run-a");
        assert_eq!((done.ok, done.text.as_str()), (true, "Installed the Bible."));
        assert_eq!(done.data["done"], true);
        let failed = super::job_reply(3, Some(&Some(Err("It stopped.".to_owned()))), "run-a");
        assert_eq!((failed.ok, failed.data["done"].clone()), (false, serde_json::json!(true)));
        // One it didn't start says no more than that, to a page or an assistant.
        for (reply, said) in [
            (&going, going.text.as_str()),
            (&done, "Job 3 is done."),
            (&failed, "Job 3 didn't finish. It was started elsewhere: SoftPresenter's window says why."),
        ] {
            let told = super::without_words(3, reply.clone());
            assert_eq!((told.ok, told.text.as_str(), &told.data), (reply.ok, said, &reply.data));
        }
        let none = super::job_reply(9, None, "run-a");
        assert_eq!((none.ok, none.text.as_str()), (false, "There is no job 9."));
        assert_eq!(none.data, serde_json::json!({"job": 9, "run": "run-a"}));
    }

    /// Commands, and whether they have the operator's window drawn again once they are done, as
    /// their rows say: all but those that change nothing the window shows. A command that is no
    /// row redraws.
    #[test]
    fn only_a_command_that_changes_nothing_shown_leaves_the_window_as_it_is() {
        let words = |line: &str| line.split(' ').map(str::to_owned).collect::<Vec<_>>();
        let each: &[(&str, bool)] = &[
            ("help", false),
            ("status", false),
            ("songs", false),
            ("slides", false),
            ("slide", true),
            ("object", true),
            ("playlists", false),
            ("libraries", false),
            ("library", false),
            ("playlist", false),
            ("media", false),
            ("backdrop", false),
            ("media-playlist", false),
            ("voxlive", false),
            ("canva", false),
            ("timelychurch", false),
            ("themes", false),
            ("screens", false),
            ("ready", false),
            ("timers", false),
            ("values", false),
            ("sources", false),
            ("messages", false),
            ("props", false),
            ("macros", false),
            ("audio", false),
            ("next", true),
            ("previous", true),
            ("prev", true),
            ("back", true),
            ("first", true),
            ("last", true),
            ("go", true),
            ("select", true),
            ("clear", true),
            ("audience", true),
            ("stage", true),
            ("identify", true),
            ("view", true),
            ("message", true),
            ("prop", true),
            ("timer", true),
            // No command alone (its handler says how to use it): as any words that are no row.
            ("value", true),
            ("source", false),
            ("macro", true),
            ("announce", true),
            ("bible", true),
            ("song", true),
            ("undo", true),
            ("redo", true),
            ("job", false),
            ("until", false),
            ("search", false),
            ("group", true),
            ("hotkey", true),
            ("continuous", true),
            ("video", true),
            ("test", true),
            ("bibles", false),
            ("screen", true),
            ("settings", false),
            ("groups", false),
            ("displays", false),
            ("decklink", false),
            ("theme", true),
            ("version", false),
            ("menu", false),
            ("front", true),
            ("remote", false),
            ("room", false),
            ("mirror", false),
            ("notices", false),
            ("reports", false),
            ("catalog", false),
            ("songbooks", false),
            ("songbook", true),
            ("update", false),
            ("mixer", false),
            ("atem", false),
            ("deck", false),
            ("words", true),
            ("pick", false),
            ("show-picked", true),
            ("show-all", true),
            ("keys", false),
            ("inputs", false),
            ("ndi", true),
            ("outputs", false),
            ("output", false),
        ];
        for (line, redraws) in each {
            assert_eq!(super::redraws_after(&words(line)), *redraws, "{line}");
        }
        // The shapes that tell: with more words, in capitals, and none.
        for (line, redraws) in [
            ("", false),
            ("Status --wait 5 --since abc", false),
            ("job 3", false),
            ("search amazing grace", false),
            ("value list", false),
            ("VALUE SET Score 3", false),
            ("value clear Score", false),
            ("songs find", true),
            ("songs FIND --import 1", true),
            ("songs report 2026-01-01 2026-12-31", false),
            ("next --aim 2", true),
            ("media", false),
            ("words hide", true),
            ("PICK", false),
            ("pick 3", true),
            ("pick next", true),
            ("video status --layer announcements", false),
            ("video level", false),
            ("video level 80", true),
            ("video play --layer announcements", true),
            ("Notices", false),
            ("notices clear", true),
            ("slides item 2 in Sunday --full", false),
            ("bible text John 3:16", false),
            ("bible John 3:16", true),
            ("bible view", false),
            ("bible view slides", true),
            ("library tidy", false),
            ("library tidy --apply", true),
            ("mirror on", true),
            ("KEYS", false),
            ("keys set esc clear_slide", true),
            ("keys reset", true),
            ("Inputs", false),
            ("media input add Camera", true),
            ("ndi status", false),
            ("NDI Status", false),
            ("object list prop Welcome", false),
            ("OBJECT INFO stage Band 2", false),
            ("object keys", false),
            ("object builds prop Welcome", false),
            ("object build prop Welcome Sun in dissolve", true),
            ("object add prop Welcome text Hello", true),
            ("Object Hide prop Welcome Bar off", true),
            ("a-command-not-made-yet", true),
        ] {
            assert_eq!(super::redraws_after(&words(line)), redraws, "{line:?}");
        }
    }

    /// A notice given while a command only reads (a song's file found changed) has the window drawn all
    /// the same; reading alone doesn't.
    #[test]
    fn a_notice_given_while_a_command_reads_has_the_window_drawn() {
        use crate::notices::Notices;
        let mut notices = Notices::default();
        notices.trouble("From before.");
        let drawn = |line: &str, said: Option<u64>, notices: &Notices| {
            let window = crate::repaints::HomeWindow::none();
            super::draw_after(&window, &line.split(' ').map(str::to_owned).collect::<Vec<_>>(), said, notices);
            window.pass_due(std::time::Duration::ZERO).is_some()
        };
        let said = Some(notices.mark());
        assert!(!drawn("slides Harbour", said, &notices));
        assert!(drawn("notices clear", said, &notices));
        notices.trouble("Harbour could not be read again.");
        assert!(drawn("slides Harbour", said, &notices));
        assert!(!drawn("slides Harbour", Some(notices.mark()), &notices));
    }

    /// Every first word the app carries out a command for starts a command when typed after
    /// `sp` (without `ctl`): each is a row's first word, or a word its handler takes in its place.
    #[test]
    fn every_command_the_app_knows_can_be_typed_after_sp() {
        let source = include_str!("control.rs");
        let start = source.find("let result = match word.as_str() {").expect("the commands' match");
        let end = start + source[start..].find("            _ =>").expect("its end");
        let mut words = Vec::new();
        for line in source[start..end].lines() {
            let line = line.trim();
            let Some((pattern, _)) = line.split_once("=>") else { continue };
            if !pattern.trim_start().starts_with('"') {
                continue;
            }
            for word in pattern.split('|') {
                let word = word.trim().trim_matches('"');
                if !word.is_empty() {
                    words.push(word.to_owned());
                }
            }
        }
        assert!(words.len() > 20, "found the commands: {words:?}");
        for word in &words {
            assert!(
                is_command(word),
                "\"{word}\" is carried out but no row's first word, so `sp {word}` would open it as a file"
            );
        }
    }

    use super::*;

    #[test]
    fn a_media_item_is_named_by_its_id_its_number_or_its_name() {
        let bin: Vec<sp_model::MediaItem> = ["Blue.png", "Green.png", "Red.png"]
            .iter()
            .map(|name| sp_model::MediaItem::new((*name).into(), (*name).into()))
            .collect();
        // By id, wherever it is in the bin: the number a page saw a moment ago may be another
        // picture's by now.
        assert_eq!(find_media(&bin, &bin[2].id.to_string()), Ok(2));
        let moved = vec![bin[2].clone(), bin[0].clone(), bin[1].clone()];
        assert_eq!(find_media(&moved, &bin[2].id.to_string()), Ok(0));
        assert_eq!(find_media(&moved, &format!(" {} ", bin[1].id)), Ok(2));
        // An id of something no longer there is refused, never taken for a number or a name.
        let gone = sp_model::Uuid::new_v4().to_string();
        assert_eq!(find_media(&bin, &gone), Err("That picture or video is no longer in the media bin.".to_owned()));
        // By number and by name, as before.
        assert_eq!(find_media(&bin, "2"), Ok(1));
        assert_eq!(find_media(&bin, "red"), Ok(2));
        assert!(find_media(&bin, "purple").is_err());
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    /// On the socket a reply leaves out the fields it has nothing in, so an older reader sees
    /// what it always did; `sp --json` prints every field, `code` null on success.
    #[test]
    fn a_reply_leaves_out_its_empty_fields_and_the_envelope_has_them_all() {
        use super::{Code, Reply, Warning};
        let done = Reply::done("Done.");
        assert_eq!(serde_json::to_value(&done).unwrap(), serde_json::json!({"ok": true, "text": "Done."}));
        assert_eq!(
            done.envelope(),
            serde_json::json!({"ok": true, "code": null, "text": "Done.", "data": null, "warnings": []})
        );
        let refused = Reply::refused(Code::Busy, "Busy.").retry_after(std::time::Duration::from_millis(1500));
        assert_eq!(
            serde_json::to_value(&refused).unwrap(),
            serde_json::json!({"ok": false, "code": "busy", "text": "Busy.", "retry_after_ms": 1500})
        );
        assert_eq!(Reply::failed("No.").code.as_deref(), Some("failed"));
        let mut warned = Reply::with("Changed.", serde_json::json!({"song": "River"}));
        warned.warn(Warning::NotSaved, "Not saved.");
        warned.put("applied", serde_json::json!(true));
        warned.changed(serde_json::json!({"kind": "song", "id": "a"}));
        warned.changed(serde_json::json!({"kind": "song", "id": "b"}));
        assert_eq!(warned.data["applied"], true);
        assert_eq!(warned.data["changed"].as_array().map(Vec::len), Some(2));
        assert_eq!(warned.envelope()["warnings"], serde_json::json!([{"code": "not_saved", "text": "Not saved."}]));
        // A list's data is left as it is: there is nowhere to put more.
        let mut listed = Reply::with("Two.", serde_json::json!([1, 2]));
        listed.put("state", serde_json::json!({}));
        assert_eq!(listed.data, serde_json::json!([1, 2]));
        // An older reply (no code) still reads, and so does a code this build doesn't know.
        let old: Reply = serde_json::from_str(r#"{"ok": false, "text": "No."}"#).unwrap();
        assert_eq!((old.code(), crate::commands::codes::exit_of(old.ok, old.code.as_deref())), (None, 1));
        let newer: Reply = serde_json::from_str(r#"{"ok": false, "code": "from_the_future", "text": "No."}"#).unwrap();
        assert_eq!(crate::commands::codes::exit_of(newer.ok, newer.code.as_deref()), 1);
    }

    /// A refusal's code: what the name it couldn't find was noted for, only while its words are
    /// in the refusal's; else the usage line's `usage`; else `failed`.
    #[test]
    fn a_refusal_is_coded_by_its_note_or_its_usage_line() {
        use super::{find, refusal_of};
        let songs = names(&["River Alpha", "River Beta", "Quiet"]);
        let several = find("song", &songs, "river").unwrap_err();
        let reply = refusal_of(several.clone(), "go");
        assert_eq!(reply.code.as_deref(), Some("ambiguous"), "{several}");
        assert_eq!(reply.data["param"], "song");
        let candidates = reply.data["candidates"].as_array().cloned().unwrap_or_default();
        assert_eq!(candidates.len(), 2);
        assert_eq!(candidates[1], serde_json::json!({"name": "River Beta", "kind": "song", "number": 2}));
        let missing = find("media item", &songs, "nothing").unwrap_err();
        // A suffix after the noted words still carries the note (`item_in` adds the count).
        let reply = refusal_of(format!("{missing} Sunday has 3 items."), "playlist");
        assert_eq!((reply.code.as_deref(), &reply.data["param"]), (Some("not_found"), &"media_item".into()));
        // A note not taken by its refusal never marks another.
        let _ = find("song", &songs, "nothing");
        assert_eq!(refusal_of("Something else went wrong.".to_owned(), "go").code.as_deref(), Some("failed"));
        assert_eq!(refusal_of("timer new NAME countdown M:SS".to_owned(), "timer").code.as_deref(), Some("usage"));
        assert_eq!(refusal_of("timer start|stop NAME".to_owned(), "timer").code.as_deref(), Some("usage"));
        assert_eq!(refusal_of("Timers are kept.".to_owned(), "timer").code.as_deref(), Some("failed"));
    }

    /// A version 3 request: its id given back, of the right shape only; a change with a key done
    /// once, its reply kept and given again with the warning `repeated`, `busy` while the first
    /// goes on, and a refusal not kept; an assistant's key never answered with the computer's.
    #[test]
    fn a_keyed_change_is_done_once_and_its_reply_kept() {
        use super::{PROTOCOL, Reply, Request, begin};
        let key = format!("test-{}", std::process::id());
        let request = |args: &[&str], id: serde_json::Value, key: Option<&str>, mcp: bool| Request {
            v: PROTOCOL,
            args: names(args),
            mcp: mcp.then(super::McpCall::default),
            id: Some(id),
            key: key.map(str::to_owned),
            ..Request::default()
        };
        let mut made = request(&["playlist", "new", "Sunday"], serde_json::json!(7), Some(&key), false);
        let (id, keyed) = begin(&mut made).expect("begun");
        assert_eq!(id, Some(serde_json::json!(7)));
        let keyed = keyed.expect("kept by its key");
        let again = begin(&mut request(&["playlist", "new", "Sunday"], serde_json::json!("r-2"), Some(&key), false));
        let busy = again.err().expect("busy while the first goes on");
        assert_eq!((busy.code.as_deref(), busy.id.as_deref()), (Some("busy"), Some(&serde_json::json!("r-2"))));
        // An assistant's key of the same word is its own.
        let (_, theirs) = begin(&mut request(&["playlist", "new", "Sunday"], serde_json::json!(1), Some(&key), true))
            .expect("an assistant's key is its own");
        drop(theirs);
        keyed.done(&Reply::done("Made the playlist Sunday."));
        let repeated = begin(&mut made).err().expect("the kept reply");
        assert!(repeated.ok && repeated.text == "Made the playlist Sunday.", "{repeated:?}");
        assert_eq!(repeated.warnings[0].code, "repeated");
        // The same key with other words is a mistake, never the first one's reply.
        let other_words = begin(&mut request(&["playlist", "new", "Monday"], serde_json::json!(3), Some(&key), false));
        assert_eq!(other_words.err().and_then(|reply| reply.code).as_deref(), Some("bad_request"));
        // A refusal isn't kept: the same key tries again.
        let other = format!("{key}-refused");
        let (_, keyed) =
            begin(&mut request(&["playlist", "new", "x"], serde_json::json!(1), Some(&other), false)).unwrap();
        keyed.expect("kept").done(&Reply::failed("No."));
        assert!(begin(&mut request(&["playlist", "new", "x"], serde_json::json!(1), Some(&other), false)).is_ok());
        // A read keeps nothing; an id of the wrong shape is refused; version 2 gives no id back.
        let (_, none) = begin(&mut request(&["status"], serde_json::json!(1), Some(&key), false)).unwrap();
        assert!(none.is_none());
        let wrong = begin(&mut request(&["status"], serde_json::json!({"a": 1}), None, false)).err().unwrap();
        assert_eq!(wrong.code.as_deref(), Some("bad_request"));
        let mut two = Request { v: 2, ..request(&["status"], serde_json::json!(1), None, false) };
        assert_eq!(begin(&mut two).unwrap().0, None);
    }

    /// A version 3 request in the structured form is turned into its row's words before anything
    /// else reads it (its key among them); one of the wrong shape is refused with its id, naming
    /// the param. A dry run is never kept by its key, and an older request that carries any of
    /// them is refused, never carried out as if it didn't.
    #[test]
    fn a_structured_request_is_its_rows_words() {
        use super::{PROTOCOL, Request, begin};
        let structured = |cmd: &str, params: serde_json::Value| Request {
            v: PROTOCOL,
            cmd: Some(cmd.to_owned()),
            params: Some(params),
            id: Some(serde_json::json!(9)),
            ..Request::default()
        };
        let mut sent = structured("playlist.go", serde_json::json!({"item": 2, "in": "Sunday"}));
        assert!(begin(&mut sent).is_ok());
        assert_eq!(sent.args, names(&["playlist", "go", "2", "in", "Sunday"]));
        let refused = |mut request: Request| begin(&mut request).err().expect("refused");
        let missing = refused(structured("go", serde_json::json!({})));
        assert_eq!(missing.code.as_deref(), Some("usage"));
        assert_eq!(
            (missing.data["param"].as_str(), missing.id.as_deref()),
            (Some("song"), Some(&serde_json::json!(9)))
        );
        assert_eq!(refused(structured("no.such", serde_json::json!({}))).code.as_deref(), Some("unknown_command"));
        let both = Request { args: names(&["next"]), ..structured("next", serde_json::json!({})) };
        assert_eq!(refused(both).code.as_deref(), Some("bad_request"));
        let params_alone = Request { cmd: None, args: names(&["next"]), ..structured("next", serde_json::json!({})) };
        assert_eq!(refused(params_alone).code.as_deref(), Some("bad_request"));
        // An assistant's request (`sp mcp`'s mark) gives no secret; the computer's own may.
        let secret = structured("remote.password", serde_json::json!({"password": "hunter2"}));
        let theirs = refused(Request { mcp: Some(super::McpCall::default()), ..secret.clone() });
        assert_eq!(theirs.code.as_deref(), Some("refused_assistant"));
        assert!(!theirs.text.contains("hunter2"));
        let mut ours = secret;
        assert!(begin(&mut ours).is_ok());
        // A dry run of a change is never kept by its key: the same key then makes the change.
        let key = format!("dry-{}", std::process::id());
        let dry = |dry_run: bool| Request {
            key: Some(key.clone()),
            dry_run,
            ..structured("playlist.new", serde_json::json!({"title": "Dry"}))
        };
        let (_, kept) = begin(&mut dry(true)).expect("a dry run");
        assert!(kept.is_none(), "a dry run is kept by no key");
        let (_, kept) = begin(&mut dry(false)).expect("the change itself");
        assert!(kept.is_some());
        // Version 2 knows none of them, and version 3 no dry run: an app of either from before
        // would carry it out. An assistant's dry run (its mark's) the same.
        let marked = super::McpCall { check: true, dry_run: true, ..super::McpCall::default() };
        for older in [
            Request { v: 2, ..structured("next", serde_json::json!({})) },
            Request { v: 2, args: names(&["next"]), dry_run: true, ..Request::default() },
            Request { v: 3, args: names(&["next"]), dry_run: true, ..Request::default() },
            Request { v: 3, args: names(&["next"]), mcp: Some(marked.clone()), ..Request::default() },
            Request { v: 3, dry_run: true, ..structured("next", serde_json::json!({})) },
        ] {
            assert_eq!(refused(older).code.as_deref(), Some("bad_request"));
        }
        assert!(
            begin(&mut Request { v: super::DRY_RUN, mcp: Some(marked), ..structured("next", serde_json::json!({})) })
                .is_ok()
        );
    }

    /// The quoted words of a match's arms, from `start` to the next `_ =>` at that indent.
    fn arms(source: &str, start: &str, end: &str) -> Vec<String> {
        let from = source.find(start).unwrap_or_else(|| panic!("found {start}"));
        let to = from + source[from..].find(end).unwrap_or_else(|| panic!("found the end of {start}"));
        let mut words = Vec::new();
        for line in source[from..to].lines() {
            let Some((pattern, _)) = line.trim().split_once("=>") else { continue };
            if !pattern.trim_start().starts_with('"') {
                continue;
            }
            // An arm's guard (`"delete" | "duplicate" if …`) is no word of its own.
            let pattern = pattern.split(" if ").next().unwrap_or(pattern);
            words.extend(pattern.split('|').map(|w| w.trim().trim_matches('"').to_owned()).filter(|w| !w.is_empty()));
        }
        words
    }

    /// The words after `command` of the rows carried out by plan and apply, which `control()`
    /// hands to `App::perform` before any handler's arms.
    fn planned_words(command: &str) -> Vec<String> {
        let rows = crate::commands::catalog::CATALOG.iter().filter(|spec| spec.run.is_some());
        rows.filter_map(|spec| match spec.words {
            [first, second] if *first == command => Some((*second).to_owned()),
            _ => None,
        })
        .collect()
    }

    /// Every change a handler takes after `playlist`, `library` or `slide` is a row of its own,
    /// so no word it takes falls to the shorter row that reads (`playlist NAME`, `library NAME`,
    /// `slide SONG N`) and is given that row's reach.
    #[test]
    fn every_change_after_a_command_that_reads_is_a_row_of_its_own() {
        let service = include_str!("service_cli.rs");
        for (command, start, more) in [
            ("playlist", Some("fn ctl_playlist_change"), &["list"][..]),
            // Every library change is carried out by plan and apply: no handler has an arm for one.
            ("library", None, &["open", "tidy", "list"]),
            // Every slide change but `slide link` is carried out by plan and apply.
            ("slide", None, &["text", "style", "frame", "link", "item"]),
        ] {
            let mut taken = start.map(|start| arms(service, start, "            _ => return None")).unwrap_or_default();
            taken.extend(planned_words(command));
            assert!(taken.len() > 4, "{command}: {taken:?}");
            for word in taken.iter().map(String::as_str).chain(more.iter().copied()) {
                let row = crate::commands::catalog::CATALOG.iter().any(|spec| spec.words == [command, word]);
                assert!(row, "{command} {word} has no row of its own");
            }
        }
    }

    #[test]
    fn an_aim_names_an_item_and_the_playlists_rev_and_leaves_the_other_words() {
        let aim = |item: &str, rev: Option<&str>| Aim { item: item.to_owned(), rev: rev.map(str::to_owned) };
        assert_eq!(aim_words(&names(&[])), Ok((Vec::new(), None)));
        assert_eq!(aim_words(&names(&["--aim", "3"])), Ok((Vec::new(), Some(aim("3", None)))));
        assert_eq!(
            aim_words(&names(&["--aim", "Opening", "2", "--rev", "00ff"])),
            Ok((names(&["2"]), Some(aim("Opening", Some("00ff")))))
        );
        assert!(aim_words(&names(&["--aim"])).is_err());
        assert!(aim_words(&names(&["--rev", "00ff"])).is_err());
        // A playlist's rev changes when its items do, and only then.
        let mut list = crate::service::Service {
            name: "Sunday".to_owned(),
            items: Vec::new(),
            uids: Default::default(),
            origin: None,
        };
        let empty = list.rev();
        list.items.push(crate::service::Item::Header { name: "Worship".to_owned() });
        assert_ne!(list.rev(), empty);
        assert_eq!(list.rev(), list.clone().rev());
    }

    #[test]
    fn a_wait_for_a_change_is_read_and_bounded() {
        let words = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(wait_for(&words("status")), None);
        assert_eq!(wait_for(&words("next --wait 5")), None, "only status waits for a change");
        assert_eq!(wait_for(&words("status --wait 20")), Some(Ok((Duration::from_secs(20), None))));
        assert_eq!(
            wait_for(&words("status --wait 2.5 --since abc")),
            Some(Ok((Duration::from_millis(2500), Some("abc".to_owned()))))
        );
        assert_eq!(wait_for(&words("status --since abc --wait 0")), Some(Ok((Duration::ZERO, Some("abc".to_owned())))));
        assert_eq!(wait_for(&words("status --wait 31")), Some(Err("A wait is 0 to 30 seconds, not 31.".to_owned())));
        assert!(matches!(wait_for(&words("status --wait -1")), Some(Err(_))));
        assert!(matches!(wait_for(&words("status --wait")), Some(Err(_))));
        assert!(matches!(wait_for(&words("status --wait soon")), Some(Err(_))));
        assert!(matches!(wait_for(&words("status --wait 5 --since")), Some(Err(_))));
        assert!(matches!(wait_for(&words("status --wait 5 --since --json")), Some(Err(_))));
    }

    #[test]
    fn a_token_says_which_parts_changed_and_ignores_the_clocks() {
        assert_eq!(changed_parts("a-b-c", "a-b-c"), Vec::<&str>::new());
        assert_eq!(changed_parts("a-b-c", "x-b-c"), ["status"]);
        assert_eq!(changed_parts("a-b-c", "a-y-z"), ["playlists", "library"]);
        assert_eq!(changed_parts("old", "a-b-c"), ["status", "playlists", "library"], "not a token: all changed");

        let status = |shows: &str, seconds: u64, running: bool| {
            serde_json::json!({
                "live": null,
                "timers": [{"name": "Sermon", "kind": "counts down from 30:00", "shows": shows, "running": running}],
                "audio": {"track": "Welcome", "paused": false, "seconds": seconds, "volume": 80},
                "media_seconds_left": 12 - seconds,
                "token": "x-y-z",
            })
        };
        let ticking = without_clocks(&status("00:29:59", 1, true));
        assert_eq!(ticking, without_clocks(&status("00:29:58", 2, true)), "a second passing is no change");
        assert_ne!(ticking, without_clocks(&status("00:29:58", 2, false)), "a timer stopping is one");
        assert!(ticking.get("token").is_none());
        assert_eq!(ticking["audio"]["track"], "Welcome");

        let reply = Reply::with("On screen.", serde_json::json!({"token": "a-b-c"}));
        assert_eq!(with_changes(reply.clone(), Some("a-q-c")).data["changed"], serde_json::json!(["playlists"]));
        assert_eq!(with_changes(reply, None).data["changed"], serde_json::json!([]));
    }

    #[test]
    fn reads_are_kept_out_of_the_log_and_changes_never() {
        let words = |text: &str| text.split(' ').map(str::to_owned).collect::<Vec<_>>();
        for read in [
            "status",
            "status --wait 20 --since abc",
            "songs",
            "slides River",
            "slides item 3 in Friday --full",
            "slide River 2",
            "slide item 3 2 in Friday",
            "playlist",
            "playlist Friday",
            "playlists",
            "media",
            "audio",
            "audio playlists",
            "timers",
            "search river",
            "job 2",
            "settings",
            "menu",
            "voxlive screens",
            "remote overlays",
            "remote overlays custom",
            "help song",
            "bible text John 3:16",
            "bible search valley",
            "atem audio",
        ] {
            assert!(only_reads(&words(read)), "{read} only reads");
        }
        for change in [
            "playlist add River to Friday",
            "playlist open Friday",
            "playlist go 2 1",
            "playlist fill Sermon with River",
            "slide text River 1 words",
            "slide delete River 2",
            "slide media River 2",
            "media show 1",
            "media input add Camera 1",
            "media-playlist play Loop",
            "audio play Welcome",
            "settings set columns=4",
            "menu Quit",
            "voxlive connect",
            "remote overlays on",
            "remote overlays custom example",
            "go River 2",
            "next",
            "bible John 3:16",
            "bible John 3:16 --add",
            "bible install ASV",
            "playlist passage John 3:16 in Friday",
            "song text River words.txt",
            "library add River to Hymns",
            "atem audio 7 on",
            "atem allow audio",
            "something new",
        ] {
            assert!(!only_reads(&words(change)), "{change} is logged");
        }
        // Every word that changes a playlist is known as one, so a new one can't be taken for
        // a playlist's name and left out of the log.
        let service = include_str!("service_cli.rs");
        let mut playlist = arms(service, "fn ctl_playlist_change", "            _ => return None");
        // The rest, `playlist open` and `playlist add` among them, are carried out by plan and
        // apply.
        playlist.extend(planned_words("playlist"));
        assert!(playlist.len() > 8, "{playlist:?}");
        for word in playlist.iter().map(String::as_str) {
            assert!(PLAYLIST_CHANGES.contains(&word), "playlist {word} changes something");
        }
        // A slide is read, and kept out of the log, by its shape: `slide SONG N`, whatever the
        // song is called (a song named Timer, Macro or Text too); every change takes more words.
        for read in ["slide Timer 1", "slide macro 2", "slide Text 1 --json"] {
            assert!(only_reads(&words(read)), "{read} only reads");
        }
        for change in ["slide timer Timer 1 Sermon", "slide macro Alpha 2 none", "slide enable Alpha 2"] {
            assert!(!only_reads(&words(change)), "{change} is logged");
        }
    }

    /// `playlist add` of a song the playlist has already adds it again and says where each copy
    /// is, so a script run twice is noticed.
    #[test]
    fn adding_a_song_again_says_where_each_copy_is() {
        assert_eq!(super::added_words("River Song", "Sunday", &[3]), "Added River Song to Sunday.");
        assert_eq!(
            super::added_words("River Song", "Sunday", &[1, 4]),
            "Added River Song to Sunday again: it is items 2 and 5 now."
        );
        assert_eq!(
            super::added_words("River Song", "Sunday", &[0, 1, 6]),
            "Added River Song to Sunday again: it is items 1, 2 and 7 now."
        );
    }

    #[test]
    fn a_name_is_found_whole_in_part_or_by_number_and_never_guessed() {
        let songs = names(&["Amazing Grace", "How Great Thou Art", "Great Is Thy Faithfulness"]);
        assert_eq!(find("song", &songs, "amazing grace"), Ok(0));
        assert_eq!(find("song", &songs, "amaz"), Ok(0));
        assert_eq!(find("song", &songs, "2"), Ok(1));
        let both = find("song", &songs, "great").unwrap_err();
        assert!(both.contains("How Great Thou Art") && both.contains("Great Is Thy Faithfulness"), "{both}");
        assert!(find("song", &songs, "nothing like it").is_err());
        assert!(find("song", &songs, "9").is_err(), "a number past the end is not a place");
    }

    #[test]
    fn requests_and_replies_round_trip_as_lines_of_json() {
        let request = Request { v: PROTOCOL, args: names(&["go", "Amazing Grace", "3"]), ..Request::default() };
        let text = serde_json::to_string(&request).unwrap();
        assert!(!text.contains('\n'));
        let back: Request = serde_json::from_str(&text).unwrap();
        assert_eq!(back.args, request.args);
        let reply = Reply::done("On screen.");
        let back: Reply = serde_json::from_str(&serde_json::to_string(&reply).unwrap()).unwrap();
        assert!(back.ok && back.text == "On screen.");
    }

    #[test]
    fn look_settings_are_checked_against_voxlives_description() {
        let size = serde_json::json!({"type": "number", "min": 20, "max": 160});
        assert_eq!(setting_value(&size, "size", "72"), Ok(serde_json::json!(72)));
        assert_eq!(setting_value(&size, "size", "1.5e1").unwrap_err(), "size is 20 to 160.");
        assert!(setting_value(&size, "size", "big").is_err());
        let shadow = serde_json::json!({"type": "enum", "values": ["none", "soft"]});
        assert_eq!(setting_value(&shadow, "shadow", "Soft"), Ok(serde_json::json!("soft")));
        assert!(setting_value(&shadow, "shadow", "glow").is_err());
        let colour = serde_json::json!({"type": "color"});
        assert_eq!(setting_value(&colour, "text", "ffe14d"), Ok(serde_json::json!("#FFE14D")));
        assert!(setting_value(&colour, "text", "#ffe14\"").is_err());
        let on = serde_json::json!({"type": "boolean"});
        assert_eq!(setting_value(&on, "transparent", "on"), Ok(serde_json::json!(true)));
        assert!(setting_value(&serde_json::json!({"type": "list"}), "x", "1").is_err());
    }

    /// A folder for one test's socket. Its path is short, as a socket's must be.
    fn socket_folder(name: &str) -> PathBuf {
        let folder = crate::test_folder::folder().join(name);
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    /// Listens at a socket as the app does, answering each request with the words it was sent.
    fn echo_at(path: &Path) -> Result<Listening, String> {
        listen_at(path.to_owned(), |incoming: Incoming| {
            let heard = format!("heard {}", incoming.request.args.join(" "));
            let _ = incoming.reply.send(Reply::with(heard, serde_json::json!(incoming.request.args)));
        })
    }

    /// Sends words to that socket with the code `sp` sends them with.
    fn say_to(path: &Path, words: &[&str]) -> Result<Reply, String> {
        let words: Vec<String> = words.iter().map(|word| (*word).to_owned()).collect();
        send_to(|| Some(path.to_owned()), &words)
    }

    fn request_at(path: &Path, words: &[&str]) -> UnixStream {
        let mut stream = UnixStream::connect(path).expect("connected");
        stream.set_read_timeout(Some(Duration::from_secs(3))).expect("reply timeout");
        serde_json::to_writer(&mut stream, &Request { v: PROTOCOL, args: names(words), ..Request::default() })
            .expect("request");
        stream.write_all(b"\n").expect("end of request");
        stream
    }

    fn read_socket_reply(stream: UnixStream) -> Reply {
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).expect("answered promptly");
        serde_json::from_str(line.trim()).expect("a reply")
    }

    #[test]
    fn status_and_audio_replies_have_separate_limits() {
        let status = &["status", "--wait", "30"][..];
        let audio = &["audio", "play", "Tone"][..];
        for (name, full, limit, other, other_is_audio) in [
            ("wait-full", status, MOST_WAITING, audio, true),
            ("audio-full", audio, MOST_WAITING_FOR_AUDIO, status, false),
        ] {
            let folder = socket_folder(name);
            let path = folder.join("c.sock");
            let (send, received) = std::sync::mpsc::channel();
            let listening = listen_at(path.clone(), move |incoming| send.send(incoming).unwrap()).expect("listening");
            let mut held = Vec::new();
            for _ in 0..limit {
                let stream = request_at(&path, full);
                let request = received.recv_timeout(Duration::from_secs(3)).expect("request admitted");
                assert_eq!(request.reply.waits_for_audio(), !other_is_audio);
                held.push((stream, request));
            }
            if other_is_audio {
                let reply = read_socket_reply(request_at(&path, full));
                assert!(!reply.ok);
                assert!(reply.text.contains("8 connections are already waiting for a change"));
            }
            let stream = request_at(&path, other);
            let request = received.recv_timeout(Duration::from_secs(3)).expect("other kind admitted");
            assert_eq!(request.reply.waits_for_audio(), other_is_audio);
            assert!(request.reply.send(Reply::done("Admitted.")).is_ok());
            assert!(read_socket_reply(stream).ok);
            drop(held);
            drop(listening);
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[test]
    fn audio_past_the_limit_replies_while_the_track_is_still_opening() {
        let folder = socket_folder("audio-overflow");
        let path = folder.join("c.sock");
        let (send, received) = std::sync::mpsc::channel();
        let listening = listen_at(path.clone(), move |incoming| send.send(incoming).unwrap()).expect("listening");
        let words = ["audio", "play", "Tone"];
        let mut held = Vec::new();
        for _ in 0..MOST_WAITING_FOR_AUDIO {
            let stream = request_at(&path, &words);
            let request = received.recv_timeout(Duration::from_secs(3)).expect("request admitted");
            assert!(request.reply.waits_for_audio());
            held.push((stream, request));
        }
        let stream = request_at(&path, &words);
        let Incoming { request, reply } = received.recv_timeout(Duration::from_secs(3)).expect("play still delivered");
        assert_eq!(request.args, names(&words));
        assert!(!reply.waits_for_audio());
        let mut opening = Vec::new();
        AudioReply::send_or_hold(
            &mut opening,
            sp_model::Uuid::new_v4(),
            "Tone".to_owned(),
            Reply::done("Playing Tone."),
            reply.waits_for_audio(),
            move |answer| assert!(reply.send(answer).is_ok()),
        );
        assert!(opening.is_empty());
        let reply = read_socket_reply(stream);
        assert!(reply.ok);
        assert_eq!(
            reply.text,
            "Started opening Tone. With 8 audio replies already waiting, this reply comes before the outcome."
        );
        drop(held);
        drop(listening);
        let _ = std::fs::remove_dir_all(folder);
    }

    const NOT_RUNNING: &str = "SoftPresenter isn't running";

    /// Where the socket is on a system with these variables set, the data folder being `data`.
    fn socket_on(system: &str, set: &[(&str, &str)]) -> Option<PathBuf> {
        let var = |name: &str| set.iter().find(|(set, _)| *set == name).map(|(_, value)| PathBuf::from(value));
        socket_path_on(system, var, || Some(PathBuf::from("data")))
    }

    #[test]
    fn the_socket_is_kept_where_each_system_keeps_what_stays_on_the_computer() {
        let roaming = ("APPDATA", "roaming");
        let local = ("LOCALAPPDATA", "local");
        let home = ("HOME", "home");
        let ends = |path: Option<PathBuf>, with: &[&str]| {
            let path = path.expect("a place for the socket");
            let wanted: PathBuf = with.iter().collect();
            assert!(path.ends_with(&wanted), "{} ends with {}", path.display(), wanted.display());
        };
        // Windows: the local app data folder, never the one that travels with the account.
        ends(socket_on("windows", &[roaming, local, home]), &["local", "SoftPresenter", "control", "ctl.sock"]);
        assert_eq!(socket_on("windows", &[roaming, home]), None, "no local folder, no socket");
        // A Mac: the caches folder, outside the library.
        ends(socket_on("macos", &[home]), &["home", "Library", "Caches", "SoftPresenter", "control", "ctl.sock"]);
        // A data folder of its own (a test copy) keeps its socket with it, on every system.
        for system in ["windows", "macos", "linux"] {
            let own = ("SOFTPRESENTER_DATA", "data");
            ends(socket_on(system, &[own, roaming, local, home]), &["data", "control", "ctl.sock"]);
            // The path named outright is used as it is.
            let named = ("SOFTPRESENTER_CONTROL_SOCKET", "named.sock");
            assert_eq!(socket_on(system, &[named, own, local, home]), Some(PathBuf::from("named.sock")));
        }
        ends(socket_on("linux", &[home]), &["data", "control", "ctl.sock"]);
    }

    #[test]
    fn a_command_reaches_the_listening_app_and_its_reply_comes_back() {
        let folder = socket_folder("round");
        let path = folder.join("c.sock");
        let listening = echo_at(&path).expect("listening");
        for words in [&["go", "River Song", "2"][..], &["status"][..]] {
            let reply = say_to(&path, words).expect("a reply");
            assert!(reply.ok);
            assert_eq!(reply.text, format!("heard {}", words.join(" ")));
            assert_eq!(reply.data, serde_json::json!(words));
        }
        // When the app stops listening the socket file goes, and the command line says so.
        drop(listening);
        assert!(std::fs::symlink_metadata(&path).is_err(), "the socket file is removed");
        let said = say_to(&path, &["status"]).expect_err("nothing listens");
        assert!(said.starts_with(NOT_RUNNING), "{said}");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_command_with_nothing_listening_says_the_app_is_not_running() {
        let folder = socket_folder("nobody");
        let said = say_to(&folder.join("c.sock"), &["status"]).expect_err("nothing listens");
        assert!(said.starts_with(NOT_RUNNING), "{said}");
        assert!(!folder.exists(), "asking makes nothing");
    }

    #[test]
    fn a_request_the_app_does_not_understand_is_told_so() {
        let folder = socket_folder("odd");
        let path = folder.join("c.sock");
        let _listening = echo_at(&path).expect("listening");
        for (request, wanted) in [
            ("{\"v\": 99, \"args\": [\"status\"]}\n", "speaks version 99 of the protocol"),
            ("not a request\n", "Not a request SoftPresenter understands"),
        ] {
            let mut stream = UnixStream::connect(&path).expect("connected");
            stream.write_all(request.as_bytes()).expect("sent");
            let mut line = String::new();
            BufReader::new(stream).read_line(&mut line).expect("answered");
            let reply: Reply = serde_json::from_str(line.trim()).expect("a reply");
            assert!(!reply.ok);
            assert!(reply.text.contains(wanted), "{}", reply.text);
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// `sp mcp` marks its requests as an AI assistant's; the mark reaches the app, and a request
    /// of another protocol version (an app from before the mark, or a command line from
    /// before) is refused rather than carried out without it.
    #[test]
    fn an_assistants_request_carries_its_mark_and_another_version_is_refused() {
        let folder = socket_folder("mcp");
        let path = folder.join("c.sock");
        let heard: std::sync::Arc<std::sync::Mutex<Vec<Option<McpCall>>>> = Default::default();
        let keep = heard.clone();
        let _listening = listen_at(path.clone(), move |incoming: Incoming| {
            keep.lock().unwrap().push(incoming.request.mcp.clone());
            let _ = incoming.reply.send(Reply::done("heard"));
        })
        .expect("listening");
        let call = McpCall {
            tool: "show_song".to_owned(),
            asked: true,
            check: true,
            screen_setup: None,
            ..McpCall::default()
        };
        let reply = send_as(|| Some(path.clone()), &names(&["status"]), Some(&call)).expect("a reply");
        assert!(reply.ok);
        say_to(&path, &["status"]).expect("a reply");
        assert_eq!(*heard.lock().unwrap(), vec![Some(call.clone()), None], "sp's own requests carry no mark");
        // What the server sends is version 2 with the mark: an app that knows only version 1
        // refuses it, as this one refuses version 1.
        let sent = serde_json::to_string(&Request {
            v: SENT,
            args: names(&["status"]),
            mcp: Some(call),
            ..Request::default()
        })
        .unwrap();
        assert!(sent.contains("\"v\":2") && sent.contains("\"mcp\""), "{sent}");
        let mut stream = UnixStream::connect(&path).expect("connected");
        let old = "{\"v\": 1, \"args\": [\"next\"], \"mcp\": {\"tool\": \"next_slide\", \"asked\": true}}\n";
        stream.write_all(old.as_bytes()).expect("sent");
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).expect("answered");
        let reply: Reply = serde_json::from_str(line.trim()).expect("a reply");
        assert!(!reply.ok && reply.text.contains("speaks version 1"), "{}", reply.text);
        assert_eq!(heard.lock().unwrap().len(), 2, "never reached the app");
        // An older command line's own request, with no mark, still works.
        let mut stream = UnixStream::connect(&path).expect("connected");
        stream.write_all(b"{\"v\": 1, \"args\": [\"status\"]}\n").expect("sent");
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).expect("answered");
        let reply: Reply = serde_json::from_str(line.trim()).expect("a reply");
        assert!(reply.ok, "{}", reply.text);
        assert_eq!(*heard.lock().unwrap().last().unwrap(), None, "taken as the computer's own");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_second_copy_leaves_the_first_ones_socket_alone() {
        let folder = socket_folder("second");
        let path = folder.join("c.sock");
        let _first = echo_at(&path).expect("listening");
        let said = echo_at(&path).err().expect("the second is refused");
        assert_eq!(said, "Another SoftPresenter is already listening for commands.");
        assert!(say_to(&path, &["status"]).expect("the first still answers").ok);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_socket_left_by_an_app_that_stopped_is_replaced() {
        let folder = socket_folder("stale");
        let path = folder.join("c.sock");
        std::fs::create_dir_all(&folder).expect("the folder");
        drop(UnixListener::bind(&path).expect("a socket nobody listens on any more"));
        assert!(std::fs::symlink_metadata(&path).is_ok(), "its file is left behind");
        // A process another test starts just then has a copy of the socket until its own program runs.
        let dropped = Instant::now();
        while UnixStream::connect(&path).is_ok() {
            assert!(dropped.elapsed() < Duration::from_secs(5), "something still listens on it");
            std::thread::sleep(Duration::from_millis(5));
        }
        let _listening = echo_at(&path).expect("listening in its place");
        assert!(say_to(&path, &["status"]).expect("a reply").ok);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_file_in_the_sockets_place_is_left_alone() {
        let folder = socket_folder("file");
        let path = folder.join("c.sock");
        std::fs::create_dir_all(&folder).expect("the folder");
        std::fs::write(&path, "kept").expect("a file");
        let said = echo_at(&path).err().expect("refused");
        assert!(said.ends_with("is in the way of the control socket."), "{said}");
        assert_eq!(std::fs::read_to_string(&path).expect("still there"), "kept");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_socket_path_too_long_is_refused_and_nothing_is_made() {
        let folder = socket_folder("long").join("a".repeat(100));
        let said = echo_at(&folder.join("c.sock")).err().expect("refused");
        assert!(said.starts_with("The control socket's path is too long"), "{said}");
        assert!(!folder.exists());
    }

    /// A folder that is really a link to another: on Unix a symbolic link, on Windows a
    /// junction (which needs no special right to make).
    fn link_to_folder(link: &Path, to: &Path) {
        #[cfg(unix)]
        std::os::unix::fs::symlink(to, link).expect("a link");
        #[cfg(windows)]
        run(tool("cmd.exe").expect("cmd").arg("/C").arg("mklink").arg("/J").arg(link).arg(to)).expect("a junction");
    }

    #[test]
    fn a_folder_that_is_a_link_is_refused() {
        let base = socket_folder("link");
        let real = base.join("real");
        let link = base.join("link");
        std::fs::create_dir_all(&real).expect("the folder");
        link_to_folder(&link, &real);
        let said = echo_at(&link.join("c.sock")).err().expect("refused");
        assert!(said.ends_with("is not a folder."), "{said}");
        assert!(std::fs::symlink_metadata(real.join("c.sock")).is_err(), "no socket was made through the link");
        // The link first, so that removing the rest never goes through it.
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_file(&link);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[cfg(unix)]
    #[test]
    fn the_sockets_folder_and_the_socket_are_for_this_user_only() {
        use std::os::unix::fs::PermissionsExt;
        let mode = |path: &Path| std::fs::symlink_metadata(path).expect("there").permissions().mode() & 0o777;
        // A folder made for the socket, and one that was there already and open to others.
        let made = socket_folder("made");
        let open = socket_folder("open");
        std::fs::create_dir_all(&open).expect("the folder");
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o755)).expect("opened");
        for folder in [&made, &open] {
            let path = folder.join("c.sock");
            let _listening = echo_at(&path).expect("listening");
            assert_eq!(mode(folder), 0o700);
            assert_eq!(mode(&path), 0o600);
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// One of Windows' own tools, from its own folder, run without a console window of its own.
    #[cfg(windows)]
    fn tool(name: &str) -> Result<std::process::Command, String> {
        use std::os::windows::process::CommandExt;
        const NO_WINDOW: u32 = 0x0800_0000;
        let root = std::env::var_os("SystemRoot")
            .filter(|root| !root.is_empty())
            .ok_or("could not find Windows' own folder (SystemRoot is not set)")?;
        let mut tool = std::process::Command::new(Path::new(&root).join("System32").join(name));
        tool.creation_flags(NO_WINDOW).stdin(std::process::Stdio::null());
        Ok(tool)
    }

    /// Runs a tool and gives what it printed; an error says what it printed when it failed.
    #[cfg(windows)]
    fn run(tool: &mut std::process::Command) -> Result<String, String> {
        let name = tool.get_program().to_string_lossy().into_owned();
        let output = tool.output().map_err(|e| format!("could not run {name}: {e}"))?;
        let printed = String::from_utf8_lossy(&output.stdout).into_owned();
        if !output.status.success() {
            let problem = String::from_utf8_lossy(&output.stderr);
            return Err(format!("{name} failed: {} {}", printed.trim(), problem.trim()).trim().to_owned());
        }
        Ok(printed)
    }

    /// Changes an access list with Windows' own tool, as somebody at the computer could.
    #[cfg(windows)]
    fn icacls(path: &Path, change: &[&str]) {
        run(tool("icacls.exe").expect("icacls").arg(path).args(change)).expect("the access list changed");
    }

    /// The socket kind itself works on this Windows, before anything is kept private: when the
    /// tests below fail, this says whether the socket or the privacy is at fault.
    #[cfg(windows)]
    #[test]
    fn windows_has_the_socket_kind() {
        let folder = socket_folder("kind");
        let path = folder.join("c.sock");
        std::fs::create_dir_all(&folder).expect("the folder");
        let listener = UnixListener::bind(&path).expect("bound");
        let meta = std::fs::symlink_metadata(&path).expect("the socket file can be looked at");
        assert!(private_folder::is_socket(&meta), "the socket file is known as a socket");
        let client = std::thread::spawn({
            let path = path.clone();
            move || {
                let mut stream = UnixStream::connect(&path).expect("connected");
                stream.write_all(b"hello\n").expect("sent");
            }
        });
        let (stream, _) = listener.accept().expect("accepted");
        let mut line = String::new();
        BufReader::new(stream).read_line(&mut line).expect("read");
        assert_eq!(line, "hello\n");
        client.join().expect("the client");
        drop(listener);
        std::fs::remove_file(&path).expect("the socket file can be removed");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Each step of keeping a folder private, one at a time, so a failure names the step: for a
    /// folder made for the socket, and for one made the ordinary way beforehand, which takes on
    /// the list of the folder above until it is kept private.
    #[cfg(windows)]
    #[test]
    fn windows_keeps_the_sockets_folder_to_this_user() {
        let user = sp_winapi::current_user().expect("which user this is");
        assert!(user.starts_with("S-1-"), "{user}");
        let made = socket_folder("kept");
        let ordinary = socket_folder("plain");
        std::fs::create_dir_all(&ordinary).expect("a folder made the ordinary way");
        for folder in [&made, &ordinary] {
            let kept = private_folder::keep_private(folder).expect("kept private");
            let security = sp_winapi::security_of(folder).expect("its owner and access list");
            assert_eq!(security.owner.as_deref(), Some(user.as_str()), "it belongs to this user");
            let list = security.list;
            assert!(list.starts_with("D:P"), "closed to the folder above: {list}");
            assert!(!list.contains(";WD)") && !list.contains(";BU)") && !list.contains(";AU)"), "{list}");
            // While it is kept private nobody can rename it (and so put another in its place);
            // once it is let go, it can be, which shows the refusal came from holding it.
            let moved = folder.with_extension("moved");
            assert!(std::fs::rename(folder, &moved).is_err(), "a folder being kept private can't be renamed");
            drop(kept);
            std::fs::rename(folder, &moved).expect("renamed once let go");
            std::fs::rename(&moved, folder).expect("renamed back");
            // A file made in it takes the same list.
            let inside = folder.join("inside.txt");
            std::fs::write(&inside, "x").expect("a file inside");
            let list = sp_winapi::security_of(&inside).expect("the file's access list").list;
            assert!(!list.contains(";WD)") && !list.contains(";BU)") && !list.contains(";AU)"), "{list}");
            // Kept private again, as at the next start: nothing is left in the folder but the
            // file made above.
            private_folder::keep_private(folder).expect("kept private again");
            let names: Vec<String> = std::fs::read_dir(folder)
                .expect("the folder")
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect();
            assert_eq!(names, ["inside.txt"], "nothing else is left in the folder");
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_does_not_listen_in_a_folder_others_may_open() {
        let folder = socket_folder("shared");
        let path = folder.join("c.sock");
        std::fs::create_dir_all(&folder).expect("the folder");
        // Everyone (S-1-1-0) is let in by an entry of the folder's own, which stays when what
        // comes from the folder above is taken off.
        icacls(&folder, &["/grant", "*S-1-1-0:(OI)(CI)F"]);
        let said = echo_at(&path).err().expect("refused");
        assert!(said.contains("is not private"), "{said}");
        assert!(said.contains("Delete that folder and start SoftPresenter again"), "it says what to do: {said}");
        assert!(std::fs::symlink_metadata(&path).is_err(), "no socket was made");
        let left: Vec<_> =
            std::fs::read_dir(&folder).expect("the folder").flatten().map(|entry| entry.path()).collect();
        assert!(left.is_empty(), "nothing was left in a folder that is not private: {left:?}");
        // Doing what it says works: the folder made afresh is private.
        std::fs::remove_dir_all(&folder).expect("the folder deleted");
        let _listening = echo_at(&path).expect("listening in the folder made afresh");
        assert!(say_to(&path, &["status"]).expect("a reply").ok);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A socket that was already there keeps its own access list, whatever the folder's is. If
    /// this fails with "Another SoftPresenter is already listening", the socket's list was not
    /// read before the socket was tried, or Windows did not put Everyone on a socket file's
    /// list when asked.
    #[cfg(windows)]
    #[test]
    fn windows_does_not_take_over_a_socket_others_may_open() {
        let folder = socket_folder("openfile");
        let path = folder.join("c.sock");
        let _first = echo_at(&path).expect("listening");
        // Everyone (S-1-1-0) is let in to the socket file itself; the folder stays private.
        icacls(&path, &["/grant", "*S-1-1-0:F", "/L"]);
        let said = echo_at(&path).err().expect("refused");
        assert!(said.contains("is in the way of the control socket: it is not private"), "{said}");
        assert!(std::fs::symlink_metadata(&path).is_ok(), "the socket was left where it was");
        assert!(say_to(&path, &["status"]).expect("the first still answers").ok);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Whether this test program runs with an administrator's full token (high rights), as it
    /// does over ssh to an administrator's account. Windows lets such a program connect to any
    /// socket, whatever the socket file's access list or label say, so a test of what those keep
    /// out must not be run from one: it runs its program through `runas` without those rights.
    #[cfg(windows)]
    fn runs_elevated() -> bool {
        let groups = run(tool("whoami.exe").expect("whoami").args(["/groups", "/fo", "csv"]));
        groups.is_ok_and(|groups| groups.contains("S-1-16-12288"))
    }

    /// Runs a program of this user with the rights an ordinary program has and gives what it
    /// printed, `set` being the environment variables it is given. From a program of an
    /// ordinary user it is run as it is; from an administrator's full token, through `runas
    /// /trustlevel:0x20000` (a basic user: the administrators' group and the privileges taken
    /// away), which prints nothing itself, so the program writes to a file that is read once it
    /// says it has finished. (`runas` opens a console window for the program, which is why this
    /// is done only from a full administrator's token: over ssh, where there is no screen, and
    /// in the automatic checks on GitHub's Windows, whose tests have that token too.) Each run
    /// has a folder of its own for its script and what the program wrote, never used again:
    /// the tests run side by side, and while they shared one, each could read the other's
    /// helper (the low-rights helper's words were taken for the refused user's, and the other
    /// way round), or what the last run wrote, when a helper still running kept the folder
    /// from being emptied.
    #[cfg(windows)]
    fn run_ordinary(program: &Path, args: &[&str], set: &[(&str, &Path)]) -> Result<String, String> {
        static RUNS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if !runs_elevated() {
            let mut run = std::process::Command::new(program);
            run.args(args);
            for (name, value) in set {
                run.env(name, value);
            }
            let ran = run.output().map_err(|e| e.to_string())?;
            return Ok(format!("{}\n{}", String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr)));
        }
        let this_run = RUNS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let scratch = socket_folder(&format!("ordinary{this_run}"));
        std::fs::create_dir_all(&scratch).map_err(|e| e.to_string())?;
        let (script, out) = (scratch.join("run.cmd"), scratch.join("out.txt"));
        let mut text = String::from("@echo off\r\n");
        for (name, value) in set {
            text += &format!("set {name}={}\r\n", value.display());
        }
        text += &format!(
            "\"{}\" {} > \"{}\" 2>&1\r\necho finished>> \"{}\"\r\n",
            program.display(),
            args.join(" "),
            out.display(),
            out.display()
        );
        let result = std::fs::write(&script, text).map_err(|e| e.to_string()).and_then(|()| {
            run(tool("runas.exe")?.arg("/trustlevel:0x20000").arg(&script))?;
            let waiting = std::time::Instant::now();
            loop {
                let said = std::fs::read_to_string(&out).unwrap_or_default();
                if said.contains("finished") {
                    return Ok(said);
                }
                if waiting.elapsed() > Duration::from_secs(60) {
                    return Err(format!("the program run through runas did not finish: {said}"));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        });
        let _ = std::fs::remove_dir_all(&scratch);
        result
    }

    /// Not a test of its own: what a test below runs a copy of this test program to do, to say
    /// whether a program of ordinary rights can connect to the socket named.
    #[cfg(windows)]
    #[test]
    fn windows_connect_helper() {
        let Some(path) = std::env::var_os("SP_TEST_CONNECT") else { return };
        match UnixStream::connect(Path::new(&path)) {
            Ok(_) => println!("helper connect: connected"),
            Err(problem) => println!("helper connect: refused ({problem})"),
        }
    }

    /// Not a test of its own: what the test below runs a copy of this test program to do, with
    /// low rights. It says how it was run and whether it could connect to each socket named.
    #[cfg(windows)]
    #[test]
    fn windows_low_rights_helper() {
        let (Some(private), Some(open)) =
            (std::env::var_os("SP_TEST_LOW_PRIVATE"), std::env::var_os("SP_TEST_LOW_OPEN"))
        else {
            return;
        };
        // S-1-16-4096 is the label Windows gives a program run with low rights.
        let groups = run(tool("whoami.exe").expect("whoami").args(["/groups", "/fo", "csv"]));
        let level = match groups {
            Ok(groups) if groups.contains("S-1-16-4096") => "low".to_owned(),
            Ok(_) => "not low".to_owned(),
            Err(problem) => format!("unknown ({problem})"),
        };
        println!("helper level: {level}");
        for (name, path) in [("private", private), ("open", open)] {
            match UnixStream::connect(Path::new(&path)) {
                Ok(_) => println!("helper {name}: connected"),
                Err(problem) => println!("helper {name}: refused ({problem})"),
            }
        }
    }

    /// Whether a program run by the same user with low rights (low integrity: a browser's
    /// sandboxed part, say) can reach the control socket. The app sets nothing against it;
    /// Windows by itself lets such a program read the user's files but not write to them, and
    /// connecting to a socket is taken here to need writing.
    ///
    /// A copy of this test program, marked to run with low rights (and without an administrator's
    /// rights, if this test program has them: see `run_ordinary`), tries two sockets: the
    /// control socket as the app makes it, and one marked as open to low-rights programs, to
    /// show that such a program can connect at all.
    #[cfg(windows)]
    #[test]
    fn windows_keeps_a_low_rights_program_of_the_same_user_out() {
        let folder = socket_folder("low");
        let private = folder.join("c.sock");
        let _listening = echo_at(&private).expect("listening");
        let open_folder = socket_folder("lowopen");
        let open = open_folder.join("c.sock");
        let _open_listening = echo_at(&open).expect("listening");
        icacls(&open_folder, &["/setintegritylevel", "(OI)(CI)Low"]);
        icacls(&open, &["/setintegritylevel", "Low", "/L"]);
        // The copy sits outside both folders, where a low-rights program may read it.
        let programs = socket_folder("lowexe");
        std::fs::create_dir_all(&programs).expect("a folder for the copy");
        let copy = programs.join("low.exe");
        std::fs::copy(std::env::current_exe().expect("this test program"), &copy).expect("a copy of this test program");
        icacls(&copy, &["/setintegritylevel", "Low"]);
        let helper = ["control::tests::windows_low_rights_helper", "--exact", "--nocapture", "--test-threads=1"];
        let ran = run_ordinary(&copy, &helper, &[("SP_TEST_LOW_PRIVATE", &private), ("SP_TEST_LOW_OPEN", &open)]);
        let _ = std::fs::remove_dir_all(&programs);
        let said = ran.expect("the copy ran");
        println!("{said}");
        assert!(
            said.contains("helper level: low"),
            "NOTHING LEARNT: the copy did not run with low rights, so this says nothing about such programs. It said:\n{said}"
        );
        assert!(
            said.contains("helper open: connected"),
            "NOTHING LEARNT: the low-rights copy could not connect even to a socket marked as open to it, so its \
             being refused at the control socket would prove nothing. It said:\n{said}"
        );
        assert!(
            said.contains("helper private: refused"),
            "LEARNT: a low-rights program of the same user CAN connect to the control socket. Windows does not keep \
             it out by itself, and nothing the app sets does either; keeping it out would need a label on the folder \
             that refuses reading as well as writing from below. It said:\n{said}"
        );
        let _ = std::fs::remove_dir_all(&folder);
        let _ = std::fs::remove_dir_all(&open_folder);
    }

    /// The whole of the privacy rests on this: Windows lets a program connect only if the
    /// socket file's access list lets its user open the file.
    #[cfg(windows)]
    #[test]
    fn windows_refuses_a_user_the_socket_file_does_not_let_in() {
        let folder = socket_folder("deny");
        let path = folder.join("c.sock");
        let _listening = echo_at(&path).expect("listening");
        // Asked by a program of ordinary rights, as `sp` is, and not by this test program, which
        // an administrator's full token would let in whatever the list says.
        let this = std::env::current_exe().expect("this test program");
        let helper = ["control::tests::windows_connect_helper", "--exact", "--nocapture", "--test-threads=1"];
        let asks = |path: &Path| {
            let said = run_ordinary(&this, &helper, &[("SP_TEST_CONNECT", path)]).expect("the helper ran");
            assert!(
                said.contains("helper connect: "),
                "NOTHING LEARNT: what was read back is not the connect helper's, so it says nothing about the \
                 socket. It said:\n{said}"
            );
            said
        };
        let first = asks(&path);
        assert!(first.contains("helper connect: connected"), "let in at first: {first}");
        let user = sp_winapi::current_user().expect("which user this is");
        icacls(&path, &["/deny", &format!("*{user}:F"), "/L"]);
        let said = asks(&path);
        assert!(said.contains("helper connect: refused"), "refused once the file's list refuses this user: {said}");
        icacls(&path, &["/remove:d", &format!("*{user}"), "/L"]);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A connection that opens the socket and says nothing (a plugin that hung, a script stopped
    /// in a debugger) doesn't hold up everyone else's commands: each connection is read on its own.
    #[test]
    fn audit_a6_a_silent_connection_holds_up_no_other_command() {
        let folder = socket_folder("audit-a6");
        let path = folder.join("c.sock");
        let listening = echo_at(&path).expect("listening");
        let silent = UnixStream::connect(&path).expect("connected");
        std::thread::sleep(Duration::from_millis(100));
        let began = Instant::now();
        let reply = say_to(&path, &["status"]).expect("answered");
        let took = began.elapsed();
        assert!(reply.ok);
        assert!(took < Duration::from_secs(1), "waited {took:?} behind a connection that said nothing");
        drop(silent);
        drop(listening);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A caller has so long for its whole request, however it sends it: one that sends a byte now
    /// and then doesn't keep its place.
    #[test]
    fn a_request_that_trickles_in_is_not_waited_for() {
        let (mut caller, stream) = UnixStream::pair().expect("a pair");
        let trickle = std::thread::spawn(move || {
            // Until the other end is closed, or for long enough that the test fails.
            let began = Instant::now();
            while began.elapsed() < Duration::from_secs(10) && caller.write_all(b"x").is_ok() {
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let began = Instant::now();
        let request = ReadUntil { stream: &stream, until: began + Duration::from_millis(300) };
        let mut line = String::new();
        assert!(BufReader::new(request.take(MAX_REQUEST)).read_line(&mut line).is_err());
        assert!(began.elapsed() >= Duration::from_millis(250), "gave up after {:?}", began.elapsed());
        assert!(began.elapsed() < Duration::from_secs(5), "waited {:?}", began.elapsed());
        drop(stream);
        trickle.join().expect("the caller");
    }

    /// A request longer than is read is told so, though it was all sent before the reply is read.
    #[test]
    fn a_request_too_long_is_told_so() {
        let folder = socket_folder("too-long");
        let path = folder.join("c.sock");
        let _listening = echo_at(&path).expect("listening");
        for _ in 0..5 {
            let mut caller = UnixStream::connect(&path).expect("connected");
            caller.set_read_timeout(Some(Duration::from_secs(5))).expect("reply timeout");
            let mut request = "x".repeat(MAX_REQUEST as usize * 3 / 2);
            request.push('\n');
            caller.write_all(request.as_bytes()).expect("the request is taken");
            std::thread::sleep(Duration::from_millis(50));
            let refused = read_socket_reply(caller);
            assert_eq!((refused.ok, refused.text.as_str()), (false, "A command may be at most 64 KB."));
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// The tests below open many connections, both ends of them in this one program, and macOS
    /// gives a program 256 files: they take turns.
    fn many_connections() -> std::sync::MutexGuard<'static, ()> {
        static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
        TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    #[test]
    fn a_full_control_socket_answers_without_waiting() {
        let _turn = many_connections();
        let folder = socket_folder("full");
        let path = folder.join("c.sock");
        let listening = echo_at(&path).expect("listening");
        let silent: Vec<_> = (0..17).map(|_| UnixStream::connect(&path).expect("connected")).collect();
        silent[16].set_read_timeout(Some(Duration::from_secs(1))).expect("reply timeout");
        let mut refused = String::new();
        BufReader::new(&silent[16]).read_line(&mut refused).expect("the seventeenth connection was refused");
        let refused: Reply = serde_json::from_str(&refused).expect("a busy reply");
        assert!(!refused.ok);
        assert_eq!(refused.text, NO_ANSWER);

        let began = Instant::now();
        let status = send_within(|| Some(path.clone()), &names(&["status"]), None, Some(Duration::from_secs(1)))
            .expect("the eighteenth connection was answered");
        assert!(began.elapsed() < Duration::from_secs(1));
        assert!(!status.ok);
        assert_eq!(status.text, NO_ANSWER);
        drop(silent);
        drop(listening);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A caller refused reads the refusal whether its request came before the refusal was
    /// written or after, and however long the request: on Windows a connection closed with the
    /// request unread is reset, and the refusal lost.
    #[test]
    fn a_refused_caller_reads_the_refusal_whenever_its_request_comes() {
        let _turn = many_connections();
        let folder = socket_folder("refused");
        let path = folder.join("c.sock");
        let _listening = echo_at(&path).expect("listening");
        let _silent: Vec<_> = (0..MOST_CONNECTIONS).map(|_| UnixStream::connect(&path).expect("connected")).collect();
        let long = "x".repeat(MAX_REQUEST as usize - 200);
        for wait in [0, 50, 0, 50] {
            for words in ["status", &long] {
                let mut caller = UnixStream::connect(&path).expect("connected");
                caller.set_read_timeout(Some(Duration::from_secs(5))).expect("reply timeout");
                caller.set_write_timeout(Some(Duration::from_secs(5))).expect("request timeout");
                std::thread::sleep(Duration::from_millis(wait));
                let request = Request { v: PROTOCOL, args: names(&[words]), ..Request::default() };
                let mut request = serde_json::to_string(&request).expect("a request");
                request.push('\n');
                caller.write_all(request.as_bytes()).expect("the request is taken");
                // The refusal is there still, however late it is read.
                std::thread::sleep(Duration::from_millis(wait));
                let refused = read_socket_reply(caller);
                assert!(!refused.ok, "{}", refused.text);
                assert_eq!(refused.text, NO_ANSWER);
            }
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Every place taken, and fifty more callers that say nothing: more than are kept and on
    /// their way at once. A caller that asks meanwhile is refused, and told so, and is answered
    /// once a place is free, while every silent caller stays.
    #[test]
    fn fifty_silent_callers_hold_up_nobody() {
        const SILENT: usize = 50;
        const { assert!(SILENT > 2 * MOST_REFUSED) };
        let _turn = many_connections();
        let folder = socket_folder("fifty");
        let path = folder.join("c.sock");
        // `hold` is not answered until its place in `held` is let go (or its 15 seconds are up).
        let held: Arc<std::sync::Mutex<Vec<Incoming>>> = Arc::default();
        let holds = held.clone();
        let _listening = listen_at(path.clone(), move |incoming: Incoming| {
            if incoming.request.args == ["hold"] {
                holds.lock().expect("held").push(incoming);
            } else {
                let _ = incoming.reply.send(Reply::done("heard"));
            }
        })
        .expect("listening");
        let _holding: Vec<_> = (0..MOST_CONNECTIONS).map(|_| request_at(&path, &["hold"])).collect();
        let began = Instant::now();
        while held.lock().expect("held").len() < MOST_CONNECTIONS {
            assert!(began.elapsed() < Duration::from_secs(10), "every place is taken");
            std::thread::sleep(Duration::from_millis(5));
        }
        let silent: Vec<_> = (0..SILENT).map(|_| UnixStream::connect(&path).expect("connected")).collect();
        // Far less than waiting for the silent ones in turn would take.
        let ask = || send_within(|| Some(path.clone()), &names(&["status"]), None, Some(Duration::from_secs(5)));
        for _ in 0..5 {
            let refused = ask().expect("refused, and told so");
            assert_eq!((refused.ok, refused.text.as_str()), (false, NO_ANSWER));
        }
        for caller in &silent {
            // (macOS refuses this for a connection closed at the other end, which never waits.)
            let _ = caller.set_read_timeout(Some(Duration::from_secs(5)));
            let mut line = String::new();
            BufReader::new(caller).read_line(&mut line).expect("refused, and told so");
            let refused: Reply = serde_json::from_str(line.trim()).expect("a busy reply");
            assert_eq!((refused.ok, refused.text.as_str()), (false, NO_ANSWER));
        }
        // One of the sixteen is let go: its place is the next caller's.
        drop(held.lock().expect("held").pop());
        let freed = Instant::now();
        let answered = loop {
            let reply = ask().expect("a reply");
            if reply.ok || freed.elapsed() > Duration::from_secs(5) {
                break reply;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!(answered.text, "heard");
        drop(silent);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// What refused callers can take up has an end: so many kept, for so long, and so many bytes
    /// read from each.
    #[test]
    fn refused_connections_are_kept_within_bounds() {
        let _turn = many_connections();
        let now = Instant::now();
        let refused = |kept: &mut Refusals| {
            let (caller, stream) = UnixStream::pair().expect("a pair");
            stream.set_nonblocking(true).expect("nonblocking");
            caller.set_nonblocking(true).expect("nonblocking");
            kept.keep(stream, now);
            caller
        };
        let closed = |caller: &mut UnixStream| matches!(caller.read(&mut [0; 8]), Ok(0));
        // What one end does may take a moment to show at the other.
        let soon = |what: &str, done: &mut dyn FnMut() -> bool| {
            let began = Instant::now();
            while !done() {
                assert!(began.elapsed() < Duration::from_secs(5), "{what}");
                std::thread::sleep(Duration::from_millis(1));
            }
        };

        // More than there is room for, saying nothing: the latest are kept, the ones kept longest
        // closed.
        const MANY: usize = 2 * MOST_REFUSED;
        let mut kept = Refusals::default();
        let mut silent: Vec<_> = (0..MANY).map(|_| refused(&mut kept)).collect();
        assert_eq!(kept.kept.len(), MOST_REFUSED);
        kept.look(now);
        assert_eq!(kept.kept.len(), MOST_REFUSED, "still in time");
        let (first, latest) = silent.split_at_mut(MANY - MOST_REFUSED);
        soon("the ones kept longest are closed", &mut || first.iter_mut().all(closed));
        assert!(!latest.iter_mut().any(closed), "the latest are kept");
        // They stay, saying nothing, and are closed all the same once their time is up.
        kept.look(now + REFUSED_WITHIN);
        assert!(kept.kept.is_empty());

        // One whose request is in, or that has left, is let go at once.
        let mut asking = refused(&mut kept);
        asking.write_all(b"{\"v\": 2").expect("sent");
        std::thread::sleep(Duration::from_millis(20));
        kept.look(now);
        assert_eq!(kept.kept.len(), 1, "half a request");
        asking.write_all(b"}\n").expect("sent");
        let mut let_go = || {
            kept.look(now);
            kept.kept.is_empty()
        };
        soon("the whole of it is in", &mut let_go);
        drop(refused(&mut kept));
        let mut let_go = || {
            kept.look(now);
            kept.kept.is_empty()
        };
        soon("its caller left", &mut let_go);

        // One that sends without end is read no further than the longest request.
        let mut endless = refused(&mut kept);
        let mut sent = 0;
        soon("closed however much more is sent", &mut || {
            sent += endless.write(&[b'x'; 1024]).unwrap_or(0);
            kept.look(now);
            kept.kept.is_empty()
        });
        assert!(sent >= MAX_REQUEST as usize, "closed after {sent} bytes");
    }
}
