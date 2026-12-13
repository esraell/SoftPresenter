//! TimelyChurch: the church-management app a church may plan its services in. Its worship side
//! keeps the church's songs, setlists (the songs a team sings at a service, in order) and service
//! plans (the whole running order). SoftPresenter connects to it as a device, through its
//! read-only Worship API, turns the church's upcoming services into playlists and their songs
//! into library songs, keeps them in step, and tells it which songs were shown, for the church's
//! song use report. `docs/timelychurch.md` has the whole design.
//!
//! The parts: `wire` (the API's requests and replies), `song` (a song made into the app's song),
//! `plan` (a service made into a playlist), `client` (the requests), `token` (where the device
//! token is kept), `store` (what is kept on disk), `sync` (the connection, and the checks and
//! sends on threads of their own), `app` (putting what a check found into the library and the
//! playlists, and counting songs shown), `view` (the card's state; it is drawn in
//! `integrations`), `show` (a testing aid: the card in a state, for a picture), `cli`
//! (`sp timelychurch`).
//!
//! TimelyChurch's address is built in ([`BUILT_IN`]): a church types only the pairing code.
//! Until a church pairs, nothing is asked of the network or the secure store.
//!
//! A song made from TimelyChurch carries the same mark as a song from the song catalog
//! ([`sp_model::CatalogOrigin`], with the source `timelychurch`), so the catalog's rules decide
//! what an update does: a song nobody has touched is brought up to date, and a song the church
//! changed in SoftPresenter is never overwritten (a newer version is offered).

mod app;
mod cli;
mod client;
#[cfg(test)]
pub(crate) mod mock;
mod plan;
mod show;
mod song;
mod store;
mod sync;
mod token;
mod view;
mod wire;

pub use plan::{PlannedService, distinct_names, from_service, to_follow, to_service};
pub use song::{fresh_source, make_song};
pub use store::Files;
pub use sync::{Connection, Status, disconnected_words};
#[cfg(test)]
pub use view::ServiceRow;
pub use view::{Request, RowState, Unread, View};
pub use wire::{Id, Service};

use sha2::{Digest, Sha256};

/// TimelyChurch's Worship API, version 1, for every church: the requests' paths go after it.
pub const BUILT_IN: &str = "https://app.timelychurch.com/api/v1/worship";

/// Where TimelyChurch is asked: [`BUILT_IN`], or, in a test copy, the testing aid's address in
/// its place. Read once, as the app starts.
pub fn base() -> String {
    // Testing aid: SOFTPRESENTER_TIMELYCHURCH_URL=<base address> asks the stand-in (`mock`) or
    // TimelyChurch's own test servers in place of TimelyChurch: https with a certificate a public
    // authority signed, or plain http to this computer (`client::base` says which it takes).
    base_from(crate::testing_aids::var("SOFTPRESENTER_TIMELYCHURCH_URL").as_deref())
}

/// The base from the testing aid's value, when one is set; [`BUILT_IN`] when none is.
pub fn base_from(aid: Option<&str>) -> String {
    match aid.map(|aid| aid.trim().trim_end_matches('/')).filter(|aid| !aid.is_empty()) {
        Some(aid) => aid.to_owned(),
        None => BUILT_IN.to_owned(),
    }
}

/// How many characters a pairing code has.
pub const CODE_LENGTH: std::ops::RangeInclusive<usize> = wire::PAIRING_CODE;

/// How many letters and figures a pairing code has as TimelyChurch makes them: two fours, with
/// a dash between (`7LQ3-KFN4`).
pub const CODE_MARKS: usize = 8;

/// The letters and figures of what was typed, in capitals, when it holds nothing else but
/// spaces and dashes; `None` when it holds anything else.
fn code_marks(typed: &str) -> Option<String> {
    let apart = |mark: char| mark.is_whitespace() || matches!(mark, '-' | '\u{2010}'..='\u{2015}' | '\u{2212}');
    let mut marks = String::new();
    for mark in typed.chars() {
        if mark.is_ascii_alphanumeric() {
            marks.push(mark.to_ascii_uppercase());
        } else if !apart(mark) {
            return None;
        }
    }
    Some(marks)
}

/// What the card's cells hold for what its field holds: its letters and figures in capitals,
/// while they are a code's eight or fewer and nothing else is with them but spaces and dashes.
/// `None` for anything else (a longer code, which TimelyChurch's file allows, or other marks):
/// the card then shows it in a plain field, as it is.
pub fn code_cells(typed: &str) -> Option<String> {
    code_marks(typed).filter(|marks| marks.chars().count() <= CODE_MARKS)
}

/// What the cells hold after typing made them `typed`: letters and figures only, in capitals,
/// and no more than a code has.
pub fn code_typed(typed: &str) -> String {
    typed.chars().filter(char::is_ascii_alphanumeric).map(|mark| mark.to_ascii_uppercase()).take(CODE_MARKS).collect()
}

/// What the card's field holds after `pasted` was pasted over it: a code's letters and figures
/// for the cells (`7lq3-kfn4`, `7LQ3KFN4` and ` 7LQ3 KFN4 ` all fill them), else what was
/// pasted, for the plain field.
pub fn code_pasted(pasted: &str) -> String {
    code_cells(pasted).unwrap_or_else(|| pasted.trim().to_owned())
}

/// The pairing code to send for what was typed or pasted, in the card or to `sp timelychurch
/// connect`; `None` when it can't be a code, which is then never sent (each wrong code sent
/// counts against the computer's few tries an hour).
///
/// Eight letters and figures, with or without the dash, with spaces, in small letters or
/// capitals, are sent as TimelyChurch writes its codes: `XXXX-XXXX`, in capitals. Anything
/// else of the length TimelyChurch's file allows ([`CODE_LENGTH`]) is sent as it is, less the
/// spaces round it, unless it is only too few letters and figures (a slip of the keyboard).
pub fn code_to_send(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let marks = code_marks(typed);
    match &marks {
        Some(marks) if marks.len() == CODE_MARKS => return Some(format!("{}-{}", &marks[..4], &marks[4..])),
        Some(marks) if marks.len() < CODE_MARKS => return None,
        _ => {}
    }
    (CODE_LENGTH.contains(&typed.chars().count()) && !typed.chars().any(char::is_control)).then(|| typed.to_owned())
}

/// The letters and figures the card's cells hold, when they fill every cell: a code's eight,
/// which connect by themselves once the last is typed or pasted ([`View::sent`]); `None` for
/// fewer, and for what the plain field holds.
pub fn code_filled(typed: &str) -> Option<String> {
    code_cells(typed).filter(|marks| marks.chars().count() == CODE_MARKS)
}

/// What the card keeps of a pairing code it has sent, to know it again without keeping the
/// code ([`View::sent`]): a fingerprint, with a key made afresh each time the app starts.
pub fn code_fingerprint(code: &str) -> u64 {
    use std::hash::BuildHasher;
    static KEY: std::sync::OnceLock<std::hash::RandomState> = std::sync::OnceLock::new();
    KEY.get_or_init(std::hash::RandomState::new).hash_one(code)
}

/// The source's name in a song's mark and in the keys.
pub const SOURCE: &str = "timelychurch";
/// What the app calls it.
pub const SOURCE_NAME: &str = "TimelyChurch";

/// The key a song made from TimelyChurch is known by in its mark: the church (its part of the
/// keys, [`church_part`]), the song's id and, when TimelyChurch names it, the arrangement it was
/// made in. Song and arrangement ids are unique in one church only.
pub fn song_key(church: &str, song: &Id, arrangement: Option<&Id>) -> String {
    match arrangement {
        Some(arrangement) => format!("{church}/song/{song}/arrangement/{arrangement}"),
        None => format!("{church}/song/{song}"),
    }
}

/// The church, song and arrangement a song's key names.
pub fn parse_song_key(key: &str) -> Option<(String, Id, Option<Id>)> {
    let (church, rest) = key.rsplit_once("/song/")?;
    let (song, arrangement) = match rest.split_once("/arrangement/") {
        Some((song, arrangement)) => (Id::new(song), Some(Id::new(arrangement))),
        None => (Id::new(rest), None),
    };
    (song.is_number() && arrangement.as_ref().is_none_or(Id::is_number)).then(|| (church.to_owned(), song, arrangement))
}

/// The song and arrangement a song's key names, when it is a song of this church (`church`, its
/// part of the keys): a song made for another church is never matched to this one's songs.
pub fn song_of(key: &str, church: &str) -> Option<(Id, Option<Id>)> {
    let (made_for, song, arrangement) = parse_song_key(key)?;
    (!church.is_empty() && made_for == church).then_some((song, arrangement))
}

/// What a playlist was made from: a setlist or a service plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Made {
    Setlist(Id),
    Plan(Id),
}

impl Made {
    pub fn of(service: &Service) -> Made {
        if service.is_setlist() { Made::Setlist(service.id.clone()) } else { Made::Plan(service.id.clone()) }
    }
}

/// The key a playlist made from TimelyChurch is known by: the church (its part of the keys,
/// [`church_part`]) and the setlist or plan.
pub fn service_key(church: &str, from: &Made) -> String {
    match from {
        Made::Setlist(id) => format!("{church}/setlist/{id}"),
        Made::Plan(id) => format!("{church}/plan/{id}"),
    }
}

/// The church's part of the keys: the id TimelyChurch gave the church at pairing (`church-7`),
/// unique among all TimelyChurch's churches, so two churches never share a key. Asked at another
/// address than TimelyChurch's own (the testing aid), that address's host comes first
/// (`127.0.0.1:4320/church-7`), so a stand-in's church never shares one with a real church.
/// Empty without an id fit for a key.
pub fn church_part(base: &str, church_id: Option<&Id>) -> String {
    let Some(id) = church_id.filter(|id| id.is_number()) else { return String::new() };
    if base == BUILT_IN {
        return format!("church-{id}");
    }
    let rest = base.split_once("://").map_or(base, |(_, rest)| rest);
    let host = rest.split('/').next().unwrap_or("").to_lowercase();
    format!("{host}/church-{id}")
}

/// 16 hex letters of the SHA-256 of a value's JSON: a fingerprint that changes when the value
/// does, the same on every computer.
pub(crate) fn fingerprint_of(value: &impl serde::Serialize) -> String {
    let json = serde_json::to_string(value).unwrap_or_default();
    Sha256::digest(json.as_bytes())[..8].iter().map(|b| format!("{b:02x}")).collect()
}

/// The most letters of a name or title kept, "…" included.
const LONGEST_NAME: usize = 300;

/// A name or title as TimelyChurch sends it, with the few HTML escapes some of its titles carry
/// (`&amp;` for `&`) turned back into their letters, on one line: control characters (`&#27;`
/// as much as one sent as it is) become spaces, the characters that change how text around them
/// reads are taken out (`mcp::plain_line`), runs of spaces are one, and it is
/// [`LONGEST_NAME`] letters at most. So nothing TimelyChurch names can steer a terminal or the
/// log.
fn plain(text: &str) -> String {
    let start: String = text.chars().take(LONGEST_NAME * 20).collect();
    crate::mcp::plain_line(&unescaped(&start), LONGEST_NAME - 1)
}

/// The text with its HTML escapes turned back into their letters.
fn unescaped(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let decoded = rest.find(';').filter(|end| *end <= 10).and_then(|end| {
            let letter = match &rest[1..end] {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some(' '),
                code => code
                    .strip_prefix("#x")
                    .or_else(|| code.strip_prefix("#X"))
                    .and_then(|hex| u32::from_str_radix(hex, 16).ok())
                    .or_else(|| code.strip_prefix('#').and_then(|dec| dec.parse().ok()))
                    .and_then(char::from_u32),
            }?;
            Some((letter, end))
        });
        match decoded {
            Some((letter, end)) => {
                out.push(letter);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests;
