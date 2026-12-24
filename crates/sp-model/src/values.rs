//! Live values: named data that something outside the app changes while a service runs (a giving
//! total, a speaker's name and photo, the needs being prayed for). Text boxes show them through
//! fields in their words, such as `{fundraiser.raised:money}`.
//!
//! A value has a kind: text, a number, a picture (only a reference to one: fetching it is the
//! picture cache's work), a record of named fields, or a list with a current item. A path names a
//! part of one: `fundraiser.raised`, `testimonial.photo`, `needs.current.text`, `needs.2.name`
//! (items are numbered from 1).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The most parts a path has, the value's name first: `needs.2.name` has three.
pub const MOST_DEPTH: usize = 4;
/// The most items in a list.
pub const MOST_ITEMS: usize = 500;
/// The most fields in a record.
pub const MOST_FIELDS: usize = 50;
/// The most characters in a text, and the most lines.
pub const MOST_CHARS: usize = 500;
pub const MOST_LINES: usize = 10;
/// The most a JSON document setting values may be, in bytes.
pub const MOST_DOCUMENT_BYTES: usize = 256 * 1024;
/// The most one value may hold, all its texts together, in bytes (roughly what it takes to send).
pub const MOST_VALUE_BYTES: usize = 256 * 1024;
/// The most characters in a value's name or a field's name.
pub const MOST_NAME_CHARS: usize = 40;
/// The longest web address a picture may have.
pub const MOST_ADDRESS_CHARS: usize = 2048;

/// A value's definition: its name, kind and how it shows. What it holds now is a [`ValueReading`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveValue {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub kind: ValueKind,
    /// How its numbers show where a field asks for nothing else.
    #[serde(default)]
    pub format: NumberFormat,
    #[serde(default)]
    pub stale_after: Option<u32>,
    #[serde(default)]
    pub when_stale: WhenStale,
    /// The fields of a record, or of a list's items, that hold pictures, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<String>,
    /// A list moves to its next item every this many seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub every: Option<u32>,
}

impl LiveValue {
    pub fn new(name: String) -> Self {
        Self {
            id: Uuid::new_v4(),
            name,
            kind: ValueKind::Text,
            format: NumberFormat::default(),
            stale_after: None,
            when_stale: WhenStale::KeepLast,
            pictures: Vec::new(),
            every: None,
        }
    }

    /// 1 to 40 letters (in any language), digits, spaces, hyphens and underscores.
    pub fn valid_name(name: &str) -> bool {
        !name.is_empty()
            && name.chars().count() <= MOST_NAME_CHARS
            && name.chars().all(|c| c.is_alphabetic() || c.is_ascii_digit() || matches!(c, ' ' | '-' | '_'))
    }

    /// A field's name: as a value's, but not only digits (that is an item's number) and not
    /// `current` (the list's current item).
    pub fn valid_field(name: &str) -> bool {
        Self::valid_name(name) && !name.chars().all(|c| c.is_ascii_digit()) && !name.eq_ignore_ascii_case("current")
    }

    /// Whether a field of this name holds a picture.
    pub fn is_picture_field(&self, field: &str) -> bool {
        self.pictures.iter().any(|name| same_name(name, field))
    }
}

/// Names compare ignoring case, in any language.
pub fn same_name(one: &str, other: &str) -> bool {
    one == other || name_key(one) == name_key(other)
}

/// The form a name is compared in. Upper-case after lower-case gives both forms of Greek sigma
/// the same key.
pub fn name_key(name: &str) -> String {
    name.to_lowercase().to_uppercase()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    #[default]
    Text,
    Number,
    Picture,
    Record,
    List,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NumberFormat {
    pub decimals: u8,
    pub grouping: bool,
    pub prefix: String,
    pub suffix: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WhenStale {
    #[default]
    KeepLast,
    Hide,
    Show(String),
}

/// A picture a value shows: a web address (http or https), or a picture's file name in the
/// Images library. Only the reference: the picture cache fetches, checks and decodes it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PictureRef {
    Web(String),
    Image(String),
}

impl PictureRef {
    /// A web address starting `http://` or `https://`, with no spaces or control characters, or
    /// a bare file name: no folders, no `..`, no `:` (so no other kind of address), not hidden.
    pub fn parse(text: &str) -> Option<PictureRef> {
        let lower = text.chars().take(8).collect::<String>().to_ascii_lowercase();
        if lower.starts_with("http://") || lower.starts_with("https://") {
            let host = text.split_once("://").map_or("", |(_, rest)| rest);
            let fine = text.chars().count() <= MOST_ADDRESS_CHARS
                && !host.is_empty()
                && !host.starts_with('/')
                && text.chars().all(|c| !c.is_whitespace() && !c.is_control());
            return fine.then(|| PictureRef::Web(text.to_owned()));
        }
        let fine = !text.is_empty()
            && text.chars().count() <= 255
            && !text.starts_with('.')
            && text.trim() == text
            && text.chars().all(|c| !c.is_control() && !matches!(c, '/' | '\\' | ':'));
        fine.then(|| PictureRef::Image(text.to_owned()))
    }

    /// The address or file name, as given.
    pub fn as_str(&self) -> &str {
        match self {
            PictureRef::Web(text) | PictureRef::Image(text) => text,
        }
    }
}

/// What a value holds now, or one part of it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Datum {
    Text(String),
    Number(f64),
    Picture(PictureRef),
    Record(BTreeMap<String, Datum>),
    List(DataList),
}

/// A list's items, and which one is current (from 0; 0 for an empty list).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DataList {
    pub items: Vec<Datum>,
    #[serde(default)]
    pub current: usize,
}

impl Datum {
    /// The part a path's parts after the name lead to.
    pub fn get(&self, parts: &[Part<'_>]) -> Option<&Datum> {
        let Some((first, rest)) = parts.split_first() else { return Some(self) };
        let next = match (self, first) {
            (Datum::Record(fields), Part::Field(name)) => field(fields, name),
            (Datum::List(list), Part::Item(at)) => list.items.get(*at),
            (Datum::List(list), Part::Current) => list.items.get(list.current),
            _ => None,
        }?;
        next.get(rest)
    }

    /// Whether it is of this kind.
    pub fn is(&self, kind: ValueKind) -> bool {
        matches!(
            (self, kind),
            (Datum::Text(_), ValueKind::Text)
                | (Datum::Number(_), ValueKind::Number)
                | (Datum::Picture(_), ValueKind::Picture)
                | (Datum::Record(_), ValueKind::Record)
                | (Datum::List(_), ValueKind::List)
        )
    }

    /// Roughly how many bytes it takes to send: its texts, and a little for each part.
    pub fn weight(&self) -> usize {
        8 + match self {
            Datum::Text(text) => text.len(),
            Datum::Number(_) => 8,
            Datum::Picture(picture) => picture.as_str().len(),
            Datum::Record(fields) => fields.iter().map(|(name, datum)| name.len() + datum.weight()).sum(),
            Datum::List(list) => list.items.iter().map(Datum::weight).sum(),
        }
    }

    /// As plain JSON: a text or a picture as a string, a record as an object, a list as an array.
    pub fn to_json(&self) -> serde_json::Value {
        match self {
            Datum::Text(text) => text.clone().into(),
            Datum::Number(number) => serde_json::Number::from_f64(*number).map_or(serde_json::Value::Null, Into::into),
            Datum::Picture(picture) => picture.as_str().into(),
            Datum::Record(fields) => fields.iter().map(|(name, datum)| (name.clone(), datum.to_json())).collect(),
            Datum::List(list) => list.items.iter().map(Datum::to_json).collect(),
        }
    }
}

/// A record's field by its name, ignoring case.
pub fn field<'d>(fields: &'d BTreeMap<String, Datum>, name: &str) -> Option<&'d Datum> {
    fields.get(name).or_else(|| fields.iter().find(|(have, _)| same_name(have, name)).map(|(_, datum)| datum))
}

/// A part of a path after the value's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part<'a> {
    /// A record's field.
    Field(&'a str),
    /// A list's item, from 0 (written from 1).
    Item(usize),
    /// A list's current item.
    Current,
}

/// A path: a value's name, then the parts inside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Path<'a> {
    pub name: &'a str,
    pub parts: Vec<Part<'a>>,
}

/// Why a path can't be used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PathError {
    /// The first part is not a value's name.
    Name,
    /// More than [`MOST_DEPTH`] parts.
    TooDeep,
    /// A part that is neither a field's name, an item's number (1 to 500) nor `current`.
    Part(String),
}

/// Reads a path such as `needs.current.text` or `needs.2.name`.
pub fn parse_path(path: &str) -> Result<Path<'_>, PathError> {
    let mut words = path.split('.');
    let name = words.next().filter(|name| LiveValue::valid_name(name)).ok_or(PathError::Name)?;
    let mut parts = Vec::new();
    for word in words {
        if parts.len() + 1 >= MOST_DEPTH {
            return Err(PathError::TooDeep);
        }
        let part = if word.eq_ignore_ascii_case("current") {
            Part::Current
        } else if !word.is_empty() && word.chars().all(|c| c.is_ascii_digit()) {
            match word.parse::<usize>() {
                Ok(number @ 1..=MOST_ITEMS) => Part::Item(number - 1),
                _ => return Err(PathError::Part(word.to_owned())),
            }
        } else if LiveValue::valid_field(word) {
            Part::Field(word)
        } else {
            return Err(PathError::Part(word.to_owned()));
        };
        parts.push(part);
    }
    Ok(Path { name, parts })
}

/// A value's reading: what it holds now, when that was set and when it was last heard to hold, and
/// when a list's current item last moved (for its timer).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ValueReading {
    pub data: Option<Datum>,
    /// Milliseconds since 1970, so the age of a saved reading survives a restart.
    pub set_at: Option<u64>,
    /// When it was last said to hold still, since it was set: set to the same again, or vouched for
    /// by its source. Never saved.
    #[serde(skip)]
    pub good_at: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub moved_at: Option<u64>,
}

impl ValueReading {
    /// When it goes stale: its time after it was set, or last heard to hold.
    pub fn stale_at(&self, value: &LiveValue) -> Option<u64> {
        self.data.as_ref()?;
        let from = self.set_at?.max(self.good_at.unwrap_or(0));
        value.stale_after.map(|seconds| from.saturating_add(u64::from(seconds) * 1000))
    }

    pub fn stale(&self, value: &LiveValue, now: u64) -> bool {
        self.stale_at(value).is_some_and(|at| at <= now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_name_a_value_and_its_parts() {
        let path = parse_path("needs.current.text").unwrap();
        assert_eq!(path, Path { name: "needs", parts: vec![Part::Current, Part::Field("text")] });
        assert_eq!(parse_path("needs.2.name").unwrap().parts, [Part::Item(1), Part::Field("name")]);
        assert_eq!(parse_path("Fund raiser").unwrap().parts, []);
        assert_eq!(parse_path("a.b.c.d").unwrap().parts.len(), 3);
        assert_eq!(parse_path("a.b.c.d.e"), Err(PathError::TooDeep));
        for bad in ["", ".x", "a/b", "a\nb"] {
            assert_eq!(parse_path(bad), Err(PathError::Name), "{bad:?}");
        }
        for (bad, part) in [("a.0", "0"), ("a.501", "501"), ("a.", ""), ("a.b c!", "b c!")] {
            assert_eq!(parse_path(bad), Err(PathError::Part(part.to_owned())), "{bad:?}");
        }
        assert_eq!(parse_path("a.500").unwrap().parts, [Part::Item(499)]);
    }

    #[test]
    fn a_path_finds_its_part_of_a_record_or_list() {
        let need = |text: &str| Datum::Record([("text".to_owned(), Datum::Text(text.to_owned()))].into());
        let needs = Datum::List(DataList { items: vec![need("one"), need("two")], current: 1 });
        let text = |path: &str| match needs.get(&parse_path(path).unwrap().parts) {
            Some(Datum::Text(text)) => Some(text.clone()),
            _ => None,
        };
        assert_eq!(text("needs.current.text").as_deref(), Some("two"));
        assert_eq!(text("needs.1.TEXT").as_deref(), Some("one"), "fields ignore case");
        assert_eq!(text("needs.3.text"), None);
        assert_eq!(text("needs.text"), None, "a list's fields are its items'");
    }

    #[test]
    fn pictures_are_web_addresses_or_bare_file_names() {
        let web = PictureRef::parse("https://example.org/a.jpg");
        assert_eq!(web, Some(PictureRef::Web("https://example.org/a.jpg".into())));
        assert_eq!(PictureRef::parse("HTTP://example.org/a"), Some(PictureRef::Web("HTTP://example.org/a".into())));
        assert_eq!(PictureRef::parse("Ann Lee.jpg"), Some(PictureRef::Image("Ann Lee.jpg".into())));
        for bad in [
            "",
            "https://",
            "https:///etc/passwd",
            "https://a b",
            "file:///etc/passwd",
            "data:image/png;base64,AAAA",
            "javascript:alert(1)",
            "../secret.jpg",
            "folder/a.jpg",
            "C:\\a.jpg",
            ".hidden",
            " padded.jpg",
        ] {
            assert_eq!(PictureRef::parse(bad), None, "{bad:?}");
        }
        assert!(PictureRef::parse(&format!("https://e.org/{}", "a".repeat(MOST_ADDRESS_CHARS))).is_none());
    }

    #[test]
    fn field_names_leave_room_for_item_numbers_and_current() {
        assert!(LiveValue::valid_field("photo") && LiveValue::valid_field("first name"));
        assert!(LiveValue::valid_field("2nd"));
        assert!(!LiveValue::valid_field("2") && !LiveValue::valid_field("Current") && !LiveValue::valid_field("a.b"));
    }

    #[test]
    fn a_reading_goes_stale_only_with_data() {
        let mut value = LiveValue::new("Score".into());
        value.stale_after = Some(2);
        let mut reading = ValueReading { set_at: Some(1000), ..ValueReading::default() };
        assert!(!reading.stale(&value, 5000));
        reading.data = Some(Datum::Number(3.0));
        assert!(!reading.stale(&value, 2999) && reading.stale(&value, 3000));
        reading.good_at = Some(2500);
        assert!(!reading.stale(&value, 4499) && reading.stale(&value, 4500), "from when it last held");
    }
}
