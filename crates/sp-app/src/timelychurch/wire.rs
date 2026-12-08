//! TimelyChurch's Worship API, version 1: the requests and replies, with the names its OpenAPI
//! 3.1 file gives them (`TimelyChurch Worship API` 1.0.0, December 2026; `docs/timelychurch.md`
//! lists what SoftPresenter reads of it).
//!
//! Every field may be missing or `null` without losing the rest: an empty name, no items, no
//! translations. Ids may come as numbers or as strings.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

// The paths go after the address TimelyChurch is asked at (`super::BUILT_IN`, which names
// version 1 of the Worship API: a version 2 would be a new set of shapes beside these).

/// `POST`: a pairing code for a device token.
pub fn pair_path() -> String {
    "/devices/pair".to_owned()
}

/// How many services a page of the list may hold: TimelyChurch's most (100 unless asked), and
/// the most the dates asked for may hold at all (more is a 422 `range_too_large`), so the list
/// is always one page.
pub const PER_PAGE: u32 = 200;

/// `GET`: the services between two dates, `YYYY-MM-DD`, both days included, on one page.
pub fn services_path(from: &str, to: &str) -> String {
    format!("/services?from={from}&to={to}&per_page={PER_PAGE}")
}

/// `GET`: a song, in an arrangement (`arrangement`, its id) or, left out, its default.
pub fn song_path(song: &Id, arrangement: Option<&Id>) -> String {
    match arrangement {
        Some(arrangement) => format!("/songs/{song}?arrangement={arrangement}"),
        None => format!("/songs/{song}"),
    }
}

/// `POST`: a song shown, with an `Idempotency-Key` header.
pub fn song_uses_path() -> String {
    "/song-uses".to_owned()
}

/// A field's value, or its empty value when it is `null`.
fn or_empty<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(from: D) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(from)?.unwrap_or_default())
}

/// An id, as TimelyChurch sends it: a number (a song, an arrangement, a church) or a string (a
/// service: `setlist-18`, `plan-41`). Only an id of the shape TimelyChurch's file gives it ever
/// goes into an address, a key or a file name ([`Id::is_number`], [`Id::is_service`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub struct Id(pub String);

impl Id {
    pub fn new(id: impl Into<String>) -> Id {
        Id(id.into())
    }

    #[cfg(test)]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// A song's, an arrangement's or a church's id as TimelyChurch's file gives it, an integer:
    /// figures only (at most 18), so it goes into an address, a key and a file name as it is.
    pub fn is_number(&self) -> bool {
        (1..=18).contains(&self.0.len()) && self.0.bytes().all(|b| b.is_ascii_digit())
    }

    /// A service's id as TimelyChurch's file gives it: `setlist-N` or `plan-N`
    /// (`^(setlist|plan)-[0-9]+$`).
    pub fn is_service(&self) -> bool {
        let number = self.0.strip_prefix("setlist-").or_else(|| self.0.strip_prefix("plan-"));
        number.is_some_and(|number| Id::new(number).is_number())
    }

    /// The id as a whole number, when it is one as written: figures only, no sign and no 0 in
    /// front ("007" is not 7), and no more than [`LARGEST_EXACT`], so a server that reads JSON
    /// numbers as JavaScript does gets it exactly. Anything else is only a string.
    pub fn as_number(&self) -> Option<i64> {
        let number: i64 = self.0.parse().ok()?;
        ((0..=LARGEST_EXACT).contains(&number) && number.to_string() == self.0).then_some(number)
    }
}

/// The largest whole number a JSON reader working in JavaScript's numbers keeps exactly:
/// 2^53 − 1.
pub const LARGEST_EXACT: i64 = (1 << 53) - 1;

/// An id as a song use sends it: a JSON number when it is a whole number ([`Id::as_number`]),
/// as TimelyChurch's ids are and as it prefers them (strings are taken too), else a string.
fn id_as_number<S: Serializer>(id: &Id, to: S) -> Result<S::Ok, S::Error> {
    match id.as_number() {
        Some(number) => to.serialize_i64(number),
        None => to.serialize_str(&id.0),
    }
}

/// The same for an id that may be missing (`null`).
fn optional_id_as_number<S: Serializer>(id: &Option<Id>, to: S) -> Result<S::Ok, S::Error> {
    match id {
        Some(id) => id_as_number(id, to),
        None => to.serialize_none(),
    }
}

impl std::fmt::Display for Id {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Id, D::Error> {
        Ok(match serde_json::Value::deserialize(from)? {
            serde_json::Value::String(text) => Id(text.trim().to_owned()),
            serde_json::Value::Number(number) => Id(number.to_string()),
            _ => Id::default(),
        })
    }
}

/// Names, from a list of them or one line of them separated by commas.
fn names<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<String>, D::Error> {
    Ok(match Option::<serde_json::Value>::deserialize(from)? {
        Some(serde_json::Value::String(line)) => {
            line.split([',', ';']).map(str::trim).filter(|name| !name.is_empty()).map(str::to_owned).collect()
        }
        Some(serde_json::Value::Array(list)) => list.iter().filter_map(name_in).collect(),
        _ => Vec::new(),
    })
}

/// A name, from a string or an object that names something (`{"name": …}`).
fn name_in(value: &serde_json::Value) -> Option<String> {
    let text = match value {
        serde_json::Value::String(text) => text.as_str(),
        serde_json::Value::Object(fields) => ["name", "section", "label", "title"]
            .iter()
            .find_map(|field| fields.get(*field).and_then(serde_json::Value::as_str))?,
        _ => return None,
    };
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_owned())
}

/// Lines, where a line may be `null` (a translation's untranslated line) or missing.
fn lines<'de, D: Deserializer<'de>>(from: D) -> Result<Vec<Option<String>>, D::Error> {
    Ok(Option::<Vec<Option<serde_json::Value>>>::deserialize(from)?
        .unwrap_or_default()
        .into_iter()
        .map(|line| match line {
            Some(serde_json::Value::String(text)) => Some(text),
            _ => None,
        })
        .collect())
}

/// What a device sends to pair: the code an administrator made in TimelyChurch (Worship ›
/// Setlists › Devices, the Presentation apps card: 8 to 12 characters, once, within 15
/// minutes), the computer's name (TimelyChurch keeps 60 letters of it) and the app's name and
/// version.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PairRequest {
    /// [`PAIRING_CODE`] letters long.
    pub pairing_code: String,
    pub device_name: String,
    pub app_name: String,
    pub app_version: String,
}

/// How many characters a pairing code has (its `minLength` and `maxLength`): TimelyChurch
/// answers any other with a 422.
pub const PAIRING_CODE: std::ops::RangeInclusive<usize> = 8..=12;

/// What pairing gives back (201): the device's token (`tcw_…`, shown once), the church, and
/// what the token may do. Its `token_type` (`Bearer`), `device` and `expires_after_idle_days`
/// (90) aren't needed.
#[derive(Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct PairReply {
    #[serde(deserialize_with = "or_empty")]
    pub token: String,
    #[serde(deserialize_with = "or_empty")]
    pub church: Church,
    /// `worship:read`, and `song-use:write` when the device may tell TimelyChurch which songs
    /// were shown. `None` when the reply doesn't say.
    pub scopes: Option<Vec<String>>,
}

/// The scope a device needs to tell TimelyChurch which songs were shown.
pub const SONG_USE_SCOPE: &str = "song-use:write";

/// Never shows the token, wherever a reply is printed.
impl std::fmt::Debug for PairReply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PairReply").field("church", &self.church).field("scopes", &self.scopes).finish()
    }
}

impl PairReply {
    /// The church's name as the window shows it: plain text on one line, without control or
    /// format characters, 100 letters at most (see `shown`).
    pub fn church_name(&self) -> String {
        let start: String = self.church.name.chars().take(MOST_SAID * 20).collect();
        crate::mcp::plain_line(&super::plain(&start), 99)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Church {
    pub id: Option<Id>,
    #[serde(deserialize_with = "or_empty")]
    pub name: String,
}

/// The most services read from a list: TimelyChurch's most for one page and for the dates asked.
pub const MOST_SERVICES: usize = 200;
/// The most items a service may have to be read.
pub const MOST_ITEMS: usize = 200;
/// The most items, all services together, read from a list.
pub const MOST_ITEMS_IN_ALL: usize = 5000;

/// The services list: an object with `services` (and the dates asked for, and `next_cursor`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServicesReply {
    pub services: Vec<Service>,
    /// How many entries of the list couldn't be read, and were left out.
    pub dropped: usize,
    /// The list goes on on another page (its `next_cursor` isn't `null`). It never should, as
    /// one page is asked for ([`PER_PAGE`]); should it, nothing missing from this page is taken
    /// for removed.
    pub more: bool,
}

impl ServicesReply {
    /// Reads the reply's body. A service that doesn't read is left out, not the whole list.
    /// A service whose id isn't of the file's shape, or with more than [`MOST_ITEMS`] items, is
    /// left out too, as are the services after [`MOST_SERVICES`] or once the items of those
    /// taken reach [`MOST_ITEMS_IN_ALL`]: what is made of the list on the window's thread stays
    /// small, whatever an answer holds.
    pub fn read(body: &str) -> Option<ServicesReply> {
        let value: serde_json::Value = serde_json::from_str(body).ok()?;
        let list = value.get("services")?.as_array()?;
        let mut services: Vec<Service> = Vec::new();
        let mut items = 0;
        for service in list.iter().take(MOST_SERVICES) {
            let Ok(service) = Service::deserialize(service) else { continue };
            if !service.id.is_service() || service.items.len() > MOST_ITEMS {
                continue;
            }
            if items + service.items.len() > MOST_ITEMS_IN_ALL {
                break;
            }
            items += service.items.len();
            services.push(service);
        }
        let more = value.get("next_cursor").and_then(serde_json::Value::as_str).is_some_and(|next| !next.is_empty());
        Some(ServicesReply { dropped: list.len() - services.len(), services, more })
    }

    /// Every service in it could be read, and it is the whole list: services missing from it
    /// are gone from TimelyChurch.
    pub fn whole(&self) -> bool {
        self.dropped == 0 && !self.more
    }
}

/// One service: a setlist (the songs a team sings) or a service plan (the whole running
/// order), with its items in order.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Service {
    /// `setlist-18` or `plan-41`.
    pub id: Id,
    /// `setlist` or `plan`.
    #[serde(rename = "type", deserialize_with = "or_empty")]
    pub kind: String,
    #[serde(deserialize_with = "or_empty")]
    pub name: String,
    /// `YYYY-MM-DD`, in the church's own time.
    pub date: Option<String>,
    /// `HH:MM`.
    pub time: Option<String>,
    /// The calendar event it is for, which a setlist and a plan can share.
    pub event_id: Option<Id>,
    /// When it last changed, an RFC 3339 time.
    pub updated_at: Option<String>,
    #[serde(deserialize_with = "or_empty")]
    pub items: Vec<Item>,
}

impl Service {
    pub fn is_setlist(&self) -> bool {
        self.kind.to_lowercase().contains("setlist")
    }
}

/// One item of a service: a song, a reading, the sermon, or another place in the order. Its
/// `arrangement` (the arrangement's name) and `capo` aren't used.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Item {
    /// Its place, from 1 (`order`). Items come in order anyway.
    #[serde(rename = "order", deserialize_with = "or_empty")]
    pub position: u32,
    /// `song`, `worship` (a place for a setlist's songs), `section` (a heading), `scripture`,
    /// `prayer`, `sermon`, `offering`, `announcement`, or another type of the church's plan,
    /// passed through.
    #[serde(rename = "type", deserialize_with = "or_empty")]
    pub kind: String,
    #[serde(deserialize_with = "or_empty")]
    pub title: String,
    pub song_id: Option<Id>,
    /// `null` for the song's default.
    pub arrangement_id: Option<Id>,
    /// The key it is sung in (`G`, `Ebm`).
    pub key: Option<String>,
    pub notes: Option<String>,
    /// The part of the service it belongs to ("Worship").
    pub worship_spot: Option<String>,
    /// A reading's passage ("John 3:16").
    pub reference: Option<String>,
    /// When the song last changed; `null` for an item that isn't a song (songs are then fetched
    /// by other signs: see `sync`).
    pub song_updated_at: Option<String>,
}

impl Item {
    /// True for an item that is a song (or names one).
    pub fn is_song(&self) -> bool {
        self.kind.eq_ignore_ascii_case("song") || (self.kind.is_empty() && self.song_id.is_some())
    }
}

/// A song in one arrangement: its sections once each, the order they are sung in, and the
/// church's published translations, lined up with the sections. Its `artist` and `composer`
/// (in `authors` too), `default_key`, `bpm` and `arrangements` aren't used.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Song {
    pub id: Id,
    #[serde(deserialize_with = "or_empty")]
    pub title: String,
    /// A list (one line separated by commas is taken too).
    #[serde(deserialize_with = "names")]
    pub authors: Vec<String>,
    /// Text, or a number.
    pub ccli_number: Option<serde_json::Value>,
    /// The copyright line.
    pub copyright_info: Option<String>,
    pub key: Option<String>,
    /// The arrangement these sections and this order are.
    pub arrangement: Option<Arrangement>,
    #[serde(deserialize_with = "or_empty")]
    pub sections: Vec<Section>,
    /// The sections' names in the order sung; a repeat is the name again.
    #[serde(deserialize_with = "names")]
    pub sequence: Vec<String>,
    /// The church's published translations.
    #[serde(deserialize_with = "or_empty")]
    pub translations: Vec<Translation>,
    pub updated_at: Option<String>,
}

impl Song {
    /// The CCLI number's digits; empty when it has none.
    pub fn ccli(&self) -> String {
        match &self.ccli_number {
            Some(serde_json::Value::String(text)) => text.chars().filter(char::is_ascii_digit).collect(),
            Some(serde_json::Value::Number(number)) => number.to_string(),
            _ => String::new(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Arrangement {
    pub id: Id,
    #[serde(deserialize_with = "or_empty")]
    pub name: String,
    pub key: Option<String>,
    /// When it isn't sent, the arrangement is taken for the default.
    pub is_default: Option<bool>,
}

/// One section, once: its name ("Verse 1", "Chorus") and its lines. A blank line ends a part
/// of it, which is a slide of its own.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Section {
    #[serde(deserialize_with = "or_empty")]
    pub name: String,
    #[serde(deserialize_with = "lines")]
    pub lines: Vec<Option<String>>,
}

/// A published translation (its `status` is always `published`): its language and its
/// sections, each lined up with the song's own section of the same place, line for line; an
/// untranslated line is `null`.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Translation {
    /// A code such as `ru`, `uk`, `es`.
    #[serde(deserialize_with = "or_empty")]
    pub language: String,
    pub title: Option<String>,
    #[serde(deserialize_with = "or_empty")]
    pub sections: Vec<TranslationSection>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct TranslationSection {
    pub name: Option<String>,
    #[serde(deserialize_with = "lines")]
    pub lines: Vec<Option<String>>,
}

/// A song shown in a service, sent once with its own `Idempotency-Key`. Kept on disk until
/// TimelyChurch has it, so it is read back as well as written.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SongUse {
    /// "song_id": a number when the id is a whole number (TimelyChurch, November 2026: numbers
    /// or strings are taken), else a string.
    #[serde(serialize_with = "id_as_number")]
    pub song_id: Id,
    /// "arrangement_id", the same; `null` for the song's default.
    #[serde(serialize_with = "optional_id_as_number")]
    pub arrangement_id: Option<Id>,
    /// When it was shown, RFC 3339 with the computer's offset.
    pub used_at: String,
    /// The service it was shown in (`setlist-18`), and its type (`setlist`), as the services
    /// list gives them.
    pub service_id: Option<Id>,
    pub service_type: Option<String>,
    /// The key it was sung in, as the service gave it; left out when longer than TimelyChurch
    /// takes ([`LONGEST_KEY`]).
    pub key: Option<String>,
}

/// The most letters a song use's key may have.
pub const LONGEST_KEY: usize = 8;

/// What a refusal says: TimelyChurch's `Error` is a code in "error" and words for a person in
/// "message". A code in "error" as an object with "code" and "message", or in "code", is read
/// too, so a refusal from something else at the address is still understood.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Refusal {
    pub error: Option<serde_json::Value>,
    pub code: Option<serde_json::Value>,
    pub message: Option<serde_json::Value>,
    /// A 429's wait, in whole seconds (its `Retry-After` header says the same).
    pub retry_after: Option<serde_json::Value>,
}

/// The most letters of a refusal's words shown, "…" included.
const MOST_SAID: usize = 200;

impl Refusal {
    /// The refusal in a reply's body; an empty one when the body isn't one.
    pub fn read(body: &str) -> Refusal {
        serde_json::from_str(body).unwrap_or_default()
    }

    /// Its code (`subscription_inactive`), when it gives one that is a code: the first of
    /// [`Refusal::codes`].
    pub fn code(&self) -> Option<String> {
        self.codes().into_iter().next()
    }

    /// Every code it gives, wherever it gives one ("error", "error.code", "code"), that is a
    /// code: letters, figures and `_`, `-` or `.`, at most 64 of them, in lower case. Nothing
    /// else from it is ever matched or logged as a code.
    pub fn codes(&self) -> Vec<String> {
        fn text(value: Option<&serde_json::Value>) -> Option<&str> {
            value.and_then(serde_json::Value::as_str).map(str::trim)
        }
        let in_error = match &self.error {
            Some(serde_json::Value::Object(fields)) => text(fields.get("code")),
            error => text(error.as_ref()),
        };
        let fit = |code: &&str| {
            !code.is_empty()
                && code.len() <= 64
                && code.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'))
        };
        [in_error, text(self.code.as_ref())].into_iter().flatten().filter(fit).map(str::to_ascii_lowercase).collect()
    }

    /// The wait a 429 asked for in its body (`retry_after`), in seconds, when it is a whole
    /// number.
    pub fn retry_after(&self) -> Option<u64> {
        self.retry_after.as_ref().and_then(serde_json::Value::as_u64)
    }

    /// The device was revoked: `device_revoked` in any of the places a code may be, whatever
    /// the others say. Then the computer was disconnected, and the token is forgotten.
    pub fn revoked(&self) -> bool {
        self.codes().iter().any(|code| code == "device_revoked")
    }

    /// Its own words for a person ("message", or "message" in an "error" object), as the
    /// window may show them: see [`shown`].
    pub fn message(&self) -> Option<String> {
        let message = match (&self.message, &self.error) {
            (Some(serde_json::Value::String(text)), _) => Some(text.as_str()),
            (_, Some(serde_json::Value::Object(fields))) => fields.get("message").and_then(serde_json::Value::as_str),
            _ => None,
        };
        shown(message?)
    }

    /// The refusal's own words, short and on one line, if it has any: its message, else what
    /// "error" says.
    pub fn words(body: &str) -> Option<String> {
        let refusal = Refusal::read(body);
        refusal.message().or_else(|| match &refusal.error {
            Some(serde_json::Value::String(text)) => shown(text),
            _ => None,
        })
    }
}

/// Words a server sent, as the window shows them: plain text on one line, without control
/// characters or the characters that change how text around them reads (right-to-left
/// overrides, zero-width letters), at most 200 letters with "…" at a cut; `None` when nothing
/// is left. Nothing in them is ever made a link.
pub fn shown(words: &str) -> Option<String> {
    // Only the start of a long answer is looked at, whatever it holds.
    let start: String = words.chars().take(MOST_SAID * 20).collect();
    let line = crate::mcp::plain_line(&start, MOST_SAID - 1);
    (!line.is_empty()).then_some(line)
}
