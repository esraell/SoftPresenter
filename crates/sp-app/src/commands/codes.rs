//! What kind of answer a command got, in one word a program can match whatever language the app
//! speaks: the closed set of codes a refusal or failure carries (`code` beside `ok` and `text`),
//! and the warnings a command that went through may carry. Each code has the exit code `sp` ends
//! with, the HTTP status the network API answers with, and how an AI assistant is told, so that
//! the three ways in agree: this table is the one place they come from (`sp help --json` gives
//! it as `codes`; docs/cli.md and docs/remote-api.md list it).
//!
//! Success has no code (`code` is null) and exits 0, warnings or not; reaching an end (`at_end`)
//! is success too.

use serde_json::{Value, json};

/// A refusal's or failure's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Code {
    /// Tried and failed: a file that can't be read, NDI that didn't start, anything else.
    Failed,
    /// The command's words don't parse.
    Usage,
    /// Not a request at all: not JSON, the wrong shape, too long.
    BadRequest,
    /// The first word is no command.
    UnknownCommand,
    /// No song, item, slide, screen… of that name (`data.param` names what was looked for).
    NotFound,
    /// A name that fits several things (`data.candidates`: each `{id, name, kind}`).
    Ambiguous,
    /// The way in can't: a device paired to run the show, or to read.
    RefusedRole,
    /// Done at the computer only.
    RefusedHere,
    /// Assistants are switched off for it, or it needs a yes the person didn't give.
    RefusedAssistant,
    /// The person at the computer has held agents back.
    Held,
    /// Not signed in: the device was forgotten, its sign-in ran out, or a password or pairing
    /// code was wrong.
    SignedOut,
    /// What it acts on changed since it was read (`data.moved`, `data.current`).
    Changed,
    /// It needs a yes first (`data.ask`).
    NeedsConfirmation,
    /// The Edit view is open at the computer on what it would change.
    EditingAtComputer,
    /// It was taken, and there was nothing for it to act on, so nothing happened (`sp menu Bold`
    /// with no slide open in the editor).
    NothingDone,
    /// SoftPresenter isn't running, or isn't listening for commands.
    NotRunning,
    /// SoftPresenter is still starting.
    NotReady,
    /// Too much is waiting already; ask again (`retry_after_ms`).
    Busy,
    /// Too many requests from this device or program; ask again later (`retry_after_ms`).
    RateLimited,
    /// No answer in time; it may still be done (a repeat with the same `key` is safe).
    Timeout,
}

impl Code {
    /// Every code, in the table's order.
    pub const ALL: [Code; 20] = [
        Code::Failed,
        Code::Usage,
        Code::BadRequest,
        Code::UnknownCommand,
        Code::NotFound,
        Code::Ambiguous,
        Code::RefusedRole,
        Code::RefusedHere,
        Code::RefusedAssistant,
        Code::Held,
        Code::SignedOut,
        Code::Changed,
        Code::NeedsConfirmation,
        Code::EditingAtComputer,
        Code::NothingDone,
        Code::NotRunning,
        Code::NotReady,
        Code::Busy,
        Code::RateLimited,
        Code::Timeout,
    ];

    /// The word in a reply's `code`.
    pub const fn word(self) -> &'static str {
        match self {
            Code::Failed => "failed",
            Code::Usage => "usage",
            Code::BadRequest => "bad_request",
            Code::UnknownCommand => "unknown_command",
            Code::NotFound => "not_found",
            Code::Ambiguous => "ambiguous",
            Code::RefusedRole => "refused_role",
            Code::RefusedHere => "refused_here",
            Code::RefusedAssistant => "refused_assistant",
            Code::Held => "held",
            Code::SignedOut => "signed_out",
            Code::Changed => "changed",
            Code::NeedsConfirmation => "needs_confirmation",
            Code::EditingAtComputer => "editing_at_computer",
            Code::NothingDone => "nothing_done",
            Code::NotRunning => "not_running",
            Code::NotReady => "not_ready",
            Code::Busy => "busy",
            Code::RateLimited => "rate_limited",
            Code::Timeout => "timeout",
        }
    }

    /// The code of a reply's word; `None` for one this build doesn't know (from a newer app).
    pub fn of_word(word: &str) -> Option<Code> {
        Code::ALL.into_iter().find(|code| code.word() == word)
    }

    /// What `sp` exits with: 1 failed, 2 the words, 3 the name, 4 refused, 5 the state, 6 not now,
    /// 7 no answer in time.
    pub const fn exit(self) -> u8 {
        match self {
            Code::Failed => 1,
            Code::Usage | Code::BadRequest | Code::UnknownCommand => 2,
            Code::NotFound | Code::Ambiguous => 3,
            Code::RefusedRole | Code::RefusedHere | Code::RefusedAssistant | Code::Held | Code::SignedOut => 4,
            Code::Changed | Code::NeedsConfirmation | Code::EditingAtComputer | Code::NothingDone => 5,
            Code::NotRunning | Code::NotReady | Code::Busy | Code::RateLimited => 6,
            Code::Timeout => 7,
        }
    }

    /// The HTTP status the network API answers it with.
    pub const fn http(self) -> u16 {
        match self {
            Code::Failed => 500,
            Code::Usage | Code::BadRequest => 400,
            Code::SignedOut => 401,
            Code::RefusedRole | Code::RefusedHere | Code::RefusedAssistant | Code::Held => 403,
            Code::UnknownCommand | Code::NotFound => 404,
            Code::Ambiguous | Code::Changed | Code::EditingAtComputer | Code::NothingDone => 409,
            Code::NeedsConfirmation => 428,
            Code::RateLimited => 429,
            Code::NotRunning | Code::NotReady | Code::Busy => 503,
            Code::Timeout => 504,
        }
    }

    /// Whether a program may simply ask again later (`retry_after_ms` says when, if known).
    pub const fn retry(self) -> bool {
        matches!(self, Code::NotReady | Code::Busy | Code::RateLimited | Code::Timeout)
    }

    /// How an AI assistant is told, through `sp mcp`: always a tool result with `isError`, and
    /// `structuredContent: {code, data}`.
    pub const fn mcp(self) -> &'static str {
        if self.retry() { "isError, with retry_after_ms when known" } else { "isError" }
    }
}

/// A command went through, and something about it needs attention: `warnings: [{code, text}]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warning {
    /// Made in the app, but not on the disk: its song's file changed outside the app, so it isn't
    /// saved over the file, or the settings of the mixer, the switcher, the live values' sources or
    /// the outputs couldn't be saved (`data.applied` is true: don't send it again).
    NotSaved,
    /// The same `key` came again within ten minutes: the first reply, kept, without doing it
    /// again.
    Repeated,
    /// The AirPlay tile is made, but AirPlay is off, and whoever made the tile can't switch it on.
    AirplayOff,
}

impl Warning {
    pub const ALL: [Warning; 3] = [Warning::NotSaved, Warning::Repeated, Warning::AirplayOff];

    pub const fn word(self) -> &'static str {
        match self {
            Warning::NotSaved => "not_saved",
            Warning::Repeated => "repeated",
            Warning::AirplayOff => "airplay_off",
        }
    }
}

/// The exit code `sp` ends with for a reply: 0 when it is ok, else its code's (1 for a refusal
/// with no code, or with a code this build doesn't know).
pub fn exit_of(ok: bool, code: Option<&str>) -> u8 {
    if ok {
        return 0;
    }
    code.and_then(Code::of_word).map_or(1, Code::exit)
}

/// The table as data, for `sp help --json`.
pub fn json() -> Value {
    json!({
        "codes": Code::ALL.iter().map(|code| json!({
            "code": code.word(),
            "exit": code.exit(),
            "http": code.http(),
            "mcp": code.mcp(),
            "retry": code.retry(),
        })).collect::<Vec<_>>(),
        "warnings": Warning::ALL.iter().map(|warning| warning.word()).collect::<Vec<_>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_has_one_word_and_reads_back() {
        let mut seen = std::collections::BTreeSet::new();
        for code in Code::ALL {
            assert!(seen.insert(code.word()), "{} twice", code.word());
            assert_eq!(Code::of_word(code.word()), Some(code));
            assert!(code.word().chars().all(|c| c.is_ascii_lowercase() || c == '_'), "{}", code.word());
        }
        assert_eq!(Code::of_word("something_newer"), None);
    }

    /// The exit codes and statuses of the full-control plan's table (§4.7).
    #[test]
    fn exits_and_statuses_follow_the_table() {
        let rows: [(Code, u8, u16); 8] = [
            (Code::Failed, 1, 500),
            (Code::Usage, 2, 400),
            (Code::UnknownCommand, 2, 404),
            (Code::NotFound, 3, 404),
            (Code::Ambiguous, 3, 409),
            (Code::RefusedRole, 4, 403),
            (Code::NeedsConfirmation, 5, 428),
            (Code::Timeout, 7, 504),
        ];
        for (code, exit, http) in rows {
            assert_eq!((code.exit(), code.http()), (exit, http), "{}", code.word());
        }
        assert_eq!(Code::RateLimited.http(), 429);
        assert_eq!(Code::NotRunning.exit(), 6);
        for code in Code::ALL {
            assert!((1..=7).contains(&code.exit()), "{}", code.word());
            assert!((400..=599).contains(&code.http()), "{}", code.word());
        }
    }

    #[test]
    fn success_exits_0_and_an_unknown_code_1() {
        assert_eq!(exit_of(true, None), 0);
        assert_eq!(exit_of(true, Some("not_found")), 0);
        assert_eq!(exit_of(false, None), 1);
        assert_eq!(exit_of(false, Some("not_found")), 3);
        assert_eq!(exit_of(false, Some("from_a_newer_app")), 1);
    }

    #[test]
    fn the_table_as_data_has_every_code() {
        let table = json();
        assert_eq!(table["codes"].as_array().map(Vec::len), Some(Code::ALL.len()));
        assert_eq!(table["warnings"], json!(["not_saved", "repeated", "airplay_off"]));
    }
}
