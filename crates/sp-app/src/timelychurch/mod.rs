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

/// Whether what was typed is as long as a pairing code is. One that isn't is never sent: each
/// wrong code sent counts against the computer's few tries an hour.
pub fn code_fits(typed: &str) -> bool {
    CODE_LENGTH.contains(&typed.trim().chars().count())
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
fn fingerprint_of(value: &impl serde::Serialize) -> String {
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
