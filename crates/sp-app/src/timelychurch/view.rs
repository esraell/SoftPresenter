//! What Settings › Integrations › TimelyChurch shows (a copy of the connection's state, made
//! again only when it changes) and asks for. The pairing code typed is never kept here once
//! it is sent: Connect takes it, and so does leaving the page; only a fingerprint of each code
//! sent is kept ([`View::sent`]). One that can't be a code (too short or too long) is never
//! sent, and stays in its field to be put right.

use super::sync::Status;

/// The card's state and what it asks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    /// TimelyChurch's page is open (otherwise the list of services).
    pub open: bool,
    pub typed_code: String,
    pub status: Status,
    pub church: String,
    /// The address TimelyChurch is asked at, when it isn't TimelyChurch's own (the testing
    /// aid's); empty otherwise.
    pub address: String,
    /// When TimelyChurch last answered a check (seconds since 1970).
    pub last_checked: Option<i64>,
    /// A check is under way.
    pub checking: bool,
    /// The last problem, in a sentence.
    pub trouble: Option<String>,
    /// The kept connection couldn't be read (while `status` is `Reading`).
    pub unread: Option<Unread>,
    /// TimelyChurch asked to wait before another pairing code is tried, and the wait isn't over:
    /// the sentence that says until when.
    pub pair_wait: Option<String>,
    /// Why the last Connect wasn't started (no code, a testing address that can't be used).
    pub problem: Option<String>,
    /// The pairing codes the card has sent since the app started, as fingerprints
    /// ([`super::code_fingerprint`]), kept when the page is left: filling the last cell connects
    /// by itself only with a code not sent before, so one refused and typed again waits for
    /// Connect (TimelyChurch takes five wrong codes an hour from a computer).
    pub sent: Vec<u64>,
    /// The playlists made from TimelyChurch's services, soonest first.
    pub services: Vec<ServiceRow>,
    /// Songs shown in services that TimelyChurch hasn't been told of yet.
    pub uses_waiting: usize,
    /// The playlists TimelyChurch changed that wait until their song is off screen.
    pub held: Vec<String>,
    pub request: Option<Request>,
}

/// Why the kept connection couldn't be read, and what reads it again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unread {
    /// Why, in a sentence.
    pub why: String,
    /// SoftPresenter reads it again by itself in a while; otherwise only Check Now or the next
    /// start does.
    pub by_itself: bool,
    /// The person turned the system's question down (a Mac's Deny or Cancel): Check Now asks it
    /// again.
    pub denied: bool,
}

/// A playlist made from a TimelyChurch service, as the card lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceRow {
    pub name: String,
    pub date: Option<String>,
    pub songs: usize,
    pub state: RowState,
}

/// How a playlist stands against its service in TimelyChurch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RowState {
    /// As TimelyChurch has it.
    InStep,
    /// Changed here, and TimelyChurch has nothing newer.
    ChangedHere,
    /// Changed here, and TimelyChurch has changed it too: its version is offered, not forced.
    NewerWaiting,
    /// TimelyChurch no longer has the service; the playlist stays.
    Removed,
}

/// What the card asks of the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Pair with this pairing code.
    Connect {
        code: String,
    },
    CheckNow,
    /// Forget the token here; the songs and playlists made stay.
    Disconnect,
}
