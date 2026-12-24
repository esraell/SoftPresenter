//! Live values in the app: the values and what they hold, setting many parts at once, lists that
//! move, the fields text boxes show them through, and keeping them (spread-out saves).
//!
//! Every change is made here, on the app's thread, and reaches the screens as a [`Snapshot`]: at
//! once after a quiet moment, and at most 30 times a second while changes keep coming (the latest
//! each time, never an error). The output thread fills each box's fields from the snapshot, and
//! draws again only the screens with a box showing a value that changed.
//!
//! **A value switches as a whole.** The snapshot carries the pictures a value shows, decoded. A
//! value whose new picture is still coming keeps what the screens showed of it, its words too,
//! until the picture is there (or can't be had): a testimonial never shows a new name with the
//! last person's face. The pictures come from [`Pictures`] (the app's are fetched off the screens'
//! thread, `pictures::remote`), which wakes the app when one comes.

use std::collections::{BTreeMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sp_model::values::{self, Part, PathError, name_key, same_name};
use sp_model::{DataList, Datum, FillLink, LiveValue, NumberFormat, PictureRef, ValueKind, ValueReading, WhenStale};
use sp_render::Picture;

use crate::i18n::{Language, t, tf};

const SAVE_EVERY: Duration = Duration::from_secs(2);
/// Changes reach the screens at most this often: the latest each time.
const PUBLISH_EVERY: Duration = Duration::from_nanos(1_000_000_000_u64.div_ceil(30));
/// The longest a list may wait before moving to its next item, in seconds.
const MOST_EVERY: u32 = 3600;
/// The longest a field may be between its braces.
const MOST_FIELD_CHARS: usize = 200;

/// A value: its definition and what it holds now.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub definition: LiveValue,
    #[serde(default)]
    pub reading: ValueReading,
}

impl Entry {
    pub fn new(name: String) -> Self {
        Self { definition: LiveValue::new(name), reading: ValueReading::default() }
    }

    /// What the screens show of it now: nothing, its data, or (gone stale) the words set for that.
    fn now(&self, now: u64) -> Option<Now> {
        let data = self.reading.data.as_ref()?;
        if self.reading.stale(&self.definition, now) {
            match &self.definition.when_stale {
                WhenStale::KeepLast => {}
                WhenStale::Hide => return None,
                WhenStale::Show(text) => return Some(Now::Said(text.clone())),
            }
        }
        Some(Now::Data(data.clone()))
    }

    /// What a field naming only the value shows (`{offering}`): a text, a number in its format,
    /// a list's current item; nothing for a record or a picture.
    pub fn shown(&self, now: u64, language: Language) -> Option<String> {
        let showing = Showing {
            key: String::new(),
            format: self.definition.format.clone(),
            now: self.now(now),
            pictures: Vec::new(),
        };
        Some(showing.text(&[], &Formats::default(), language)).filter(|text| !text.is_empty())
    }

    /// For `value list`, `sp status` and the pages: its name, kind, what `{name}` shows, whether
    /// it is stale and when it was set, and what it holds as JSON. A list says its current item
    /// (from 1) and how many it has; unless `whole`, only its current item is given.
    pub fn status(&self, now: u64, language: Language, whole: bool) -> Value {
        let value = &self.definition;
        let mut status = json!({
            "name": value.name,
            "kind": value.kind,
            "shown": self.shown(now, language),
            "stale": self.reading.stale(value, now),
            "set_at": self.reading.set_at,
        });
        status["value"] = match &self.reading.data {
            Some(Datum::List(list)) if !whole => list.items.get(list.current).map_or(Value::Null, Datum::to_json),
            Some(data) => data.to_json(),
            None => Value::Null,
        };
        if let Some(Datum::List(list)) = &self.reading.data {
            status["count"] = list.items.len().into();
            status["current"] = (!list.items.is_empty()).then_some(list.current + 1).into();
        }
        status
    }
}

/// What the screens show of the values, as one piece: each value's state now (after going stale)
/// and the language numbers are written in. The output thread fills boxes' fields from it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    language: Option<Language>,
    values: Vec<Showing>,
}

/// The snapshot the screens have, shared between the threads.
pub type Shown = Arc<Snapshot>;

#[derive(Clone, Debug, PartialEq)]
struct Showing {
    /// The value's name as names compare ([`name_key`]).
    key: String,
    format: NumberFormat,
    now: Option<Now>,
    /// The pictures it shows now that have come, decoded. One that couldn't be had isn't here.
    pictures: Vec<ShownPicture>,
}

/// A picture a value shows, decoded.
#[derive(Clone)]
struct ShownPicture {
    picture: PictureRef,
    drawn: Picture,
}

impl PartialEq for ShownPicture {
    /// The same picture by where it comes from: a picture that changes at the same address
    /// shows when the value next changes.
    fn eq(&self, other: &Self) -> bool {
        self.picture == other.picture
    }
}

impl std::fmt::Debug for ShownPicture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "ShownPicture({:?})", self.picture)
    }
}

/// How a picture a value names is coming along.
pub enum PictureNow {
    /// Being fetched or read: the value keeps what it showed meanwhile.
    Loading,
    Ready(Picture),
    /// It can't be had: the value shows without it.
    Failed,
}

/// Where the pictures values name come from. Asked on the app's thread, so it must never wait.
pub trait Pictures: Send + Sync {
    fn picture(&self, picture: &PictureRef) -> PictureNow;
}

impl Pictures for crate::pictures::remote::RemotePictures {
    /// A web address that came in data never reaches this computer or its network.
    fn picture(&self, picture: &PictureRef) -> PictureNow {
        match self.request(picture, false) {
            crate::pictures::remote::PictureState::Loading => PictureNow::Loading,
            crate::pictures::remote::PictureState::Ready(drawn) => PictureNow::Ready(drawn),
            crate::pictures::remote::PictureState::Failed(_) => PictureNow::Failed,
        }
    }
}

/// The name a value's picture is shown under to the screens' drawing, in place of a picture
/// object's file. Nothing on disk has it: a picture object takes it only while the picture is
/// in the snapshot ([`Snapshot::picture`]).
pub fn picture_key(picture: &PictureRef) -> String {
    sp_render::value_key(picture.as_str())
}

/// What a path leads to in a snapshot: data, or the words a stale value shows instead.
enum Got<'a> {
    Data(&'a Datum),
    Said(&'a String),
}

/// A list stands for its current item.
fn current_of(datum: &Datum) -> Option<&Datum> {
    match datum {
        Datum::List(list) => list.items.get(list.current).and_then(current_of),
        other => Some(other),
    }
}

/// Whether words count as holding something for "show when": not empty, and not `false`, `0`,
/// `no` or `off`.
fn words_hold(text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && !["false", "0", "no", "off"].iter().any(|word| text.eq_ignore_ascii_case(word))
}

/// The pictures a value's data shows now: its own, its record's (at any depth), a list's current
/// item's.
fn shown_pictures<'a>(datum: &'a Datum, found: &mut Vec<&'a PictureRef>) {
    match datum {
        Datum::Picture(picture) => {
            if !found.contains(&picture) {
                found.push(picture);
            }
        }
        Datum::Record(fields) => fields.values().for_each(|inner| shown_pictures(inner, found)),
        Datum::List(list) => {
            if let Some(item) = list.items.get(list.current) {
                shown_pictures(item, found);
            }
        }
        Datum::Text(_) | Datum::Number(_) => {}
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Now {
    Data(Datum),
    /// The words a stale value shows in place of each of its fields.
    Said(String),
}

impl Snapshot {
    /// What the screens show of the values now. A value whose pictures are still coming keeps
    /// what it showed in `before` (nothing, if it showed nothing), and the next item of a list
    /// is asked for ahead, so it is there when the list moves on. Also says whether any value
    /// shows a picture, so one coming in is looked at.
    fn of(
        entries: &[Entry],
        now: u64,
        language: Language,
        before: &Snapshot,
        pictures: Option<&dyn Pictures>,
    ) -> (Snapshot, bool) {
        let mut wants_pictures = false;
        let ask = |picture: &PictureRef| pictures.map_or(PictureNow::Failed, |pictures| pictures.picture(picture));
        let values = entries
            .iter()
            .map(|entry| {
                let key = name_key(&entry.definition.name);
                let now = entry.now(now);
                let mut wanted = Vec::new();
                if let Some(Now::Data(data)) = &now {
                    shown_pictures(data, &mut wanted);
                    if let Datum::List(list) = data
                        && list.items.len() > 1
                    {
                        let mut ahead = Vec::new();
                        shown_pictures(&list.items[(list.current + 1) % list.items.len()], &mut ahead);
                        ahead.into_iter().for_each(|picture| drop(ask(picture)));
                    }
                }
                wants_pictures |= !wanted.is_empty();
                let mut shown = Vec::new();
                let mut coming = false;
                for picture in wanted {
                    match ask(picture) {
                        PictureNow::Ready(drawn) => shown.push(ShownPicture { picture: picture.clone(), drawn }),
                        PictureNow::Loading => coming = true,
                        PictureNow::Failed => {}
                    }
                }
                let showing = Showing { key, format: entry.definition.format.clone(), now, pictures: shown };
                if coming {
                    return before.find(&showing.key).cloned().unwrap_or(Showing {
                        now: None,
                        pictures: Vec::new(),
                        ..showing
                    });
                }
                showing
            })
            .collect();
        (Snapshot { language: Some(language), values }, wants_pictures)
    }

    /// What a path leads to now (a list standing for its current item).
    fn got(&self, path: &str) -> Option<(&Showing, Got<'_>)> {
        let path = values::parse_path(path).ok()?;
        let showing = self.find(&name_key(path.name))?;
        let got = match showing.now.as_ref()? {
            Now::Said(text) => Got::Said(text),
            Now::Data(data) => Got::Data(current_of(data.get(&path.parts)?)?),
        };
        Some((showing, got))
    }

    /// The names every picture shown now is put in place under ([`picture_key`]): what the
    /// screens' pictures keep of the values' pictures (`sp_render::keep_value_pictures`).
    pub fn picture_keys(&self) -> std::collections::HashSet<String> {
        self.values.iter().flat_map(|showing| &showing.pictures).map(|shown| picture_key(&shown.picture)).collect()
    }

    /// The picture a path names, decoded, with the name it is shown under ([`picture_key`]):
    /// `None` while there is none, it is still coming, or it can't be had.
    pub fn picture(&self, path: &str) -> Option<(String, &Picture)> {
        let (showing, Got::Data(Datum::Picture(picture))) = self.got(path)? else { return None };
        let shown = showing.pictures.iter().find(|shown| shown.picture == *picture)?;
        Some((picture_key(picture), &shown.drawn))
    }

    /// The number a path names (a number, or words that are one).
    pub fn number(&self, path: &str) -> Option<f64> {
        match self.got(path)?.1 {
            Got::Data(Datum::Number(number)) => Some(*number),
            Got::Data(Datum::Text(text)) | Got::Said(text) => finite_number(text),
            Got::Data(_) => None,
        }
    }

    /// Whether a path holds something, for "show when": words that aren't empty, `false`, `0`,
    /// `no` or `off`; a number other than 0; a picture; a record with fields; a list's current
    /// item that holds something. Nothing set, and a stale value hidden, hold nothing.
    pub fn holds(&self, path: &str) -> bool {
        match self.got(path).map(|(_, got)| got) {
            Some(Got::Said(text) | Got::Data(Datum::Text(text))) => words_hold(text),
            Some(Got::Data(Datum::Number(number))) => *number != 0.0,
            Some(Got::Data(Datum::Picture(_))) => true,
            Some(Got::Data(Datum::Record(fields))) => !fields.is_empty(),
            Some(Got::Data(Datum::List(_))) | None => false,
        }
    }

    /// How full a shape is, from 0 to 1: the first number out of the second, or the first alone.
    /// A number missing, or a second that is 0, is 0.
    pub fn fraction(&self, link: &FillLink) -> f32 {
        let Some(value) = self.number(&link.value) else { return 0.0 };
        let share = match &link.out_of {
            Some(out_of) => match self.number(out_of) {
                Some(whole) if whole != 0.0 => value / whole,
                _ => return 0.0,
            },
            None => value,
        };
        if share.is_finite() { share.clamp(0.0, 1.0) as f32 } else { 0.0 }
    }

    fn find(&self, key: &str) -> Option<&Showing> {
        self.values.iter().find(|showing| showing.key == key)
    }

    /// The values (by [`name_key`]) whose fields show something else in `after`: all of them when
    /// the language changed.
    pub fn changes(&self, after: &Snapshot) -> HashSet<String> {
        let keys = self.values.iter().chain(&after.values).map(|showing| &showing.key);
        if self.language != after.language {
            return keys.cloned().collect();
        }
        keys.filter(|key| self.find(key) != after.find(key)).cloned().collect()
    }

    /// What a field shows now.
    fn field_text(&self, field: &Field) -> String {
        let Ok(path) = values::parse_path(&field.path) else { return String::new() };
        let language = self.language.unwrap_or(Language::English);
        self.find(&name_key(path.name))
            .map_or_else(String::new, |showing| showing.text(&path.parts, &field.formats, language))
    }
}

impl Showing {
    fn text(&self, parts: &[Part<'_>], formats: &Formats, language: Language) -> String {
        match &self.now {
            None => String::new(),
            Some(Now::Said(text)) => text.clone(),
            Some(Now::Data(data)) => {
                data.get(parts).map_or_else(String::new, |part| datum_text(part, &self.format, formats, language))
            }
        }
    }
}

fn datum_text(datum: &Datum, base: &NumberFormat, formats: &Formats, language: Language) -> String {
    match datum {
        Datum::Text(text) => match finite_number(text).filter(|_| formats.numeric()) {
            Some(number) => number_text(number, base, formats, language),
            None => formats.around(text),
        },
        Datum::Number(number) => number_text(*number, base, formats, language),
        Datum::List(list) => {
            list.items.get(list.current).map_or_else(String::new, |item| datum_text(item, base, formats, language))
        }
        Datum::Picture(_) | Datum::Record(_) => String::new(),
    }
}

/// A number in the value's format, with what the field asks for in its place: `money` (thousands
/// apart, and cents only when there are any), `thousands`, `decimals=N`, `prefix=` and `suffix=`.
/// Money has no currency of its own: the value's prefix or suffix, or the field's, gives it.
fn number_text(number: f64, base: &NumberFormat, formats: &Formats, language: Language) -> String {
    let whole = ((number * 100.0).round() % 100.0).abs() < 0.5;
    let money_places = if whole { 0 } else { 2 };
    let decimals = formats
        .decimals
        .map_or_else(|| if formats.money { money_places } else { usize::from(base.decimals) }, usize::from);
    let grouping = formats.money || formats.thousands || base.grouping;
    let prefix = formats.prefix.as_deref().unwrap_or(&base.prefix);
    let suffix = formats.suffix.as_deref().unwrap_or(&base.suffix);
    let shown = crate::i18n::formatted_number(number, decimals, grouping, language);
    format!("{prefix}{shown}{suffix}")
}

/// What a field asks for after its colon, the words apart by commas:
/// `{fundraiser.raised:money,prefix=$}`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Formats {
    money: bool,
    thousands: bool,
    decimals: Option<u8>,
    prefix: Option<String>,
    suffix: Option<String>,
}

impl Formats {
    fn parse(text: &str) -> Option<Formats> {
        let mut formats = Formats::default();
        for word in text.split(',') {
            let (key, given) =
                word.split_once('=').map_or((word.trim(), None), |(key, given)| (key.trim(), Some(given)));
            match (key.to_ascii_lowercase().as_str(), given) {
                ("money", None) => formats.money = true,
                ("thousands", None) => formats.thousands = true,
                ("decimals", Some(places)) => {
                    formats.decimals = Some(places.trim().parse::<u8>().ok().filter(|places| *places <= 6)?);
                }
                ("prefix", Some(text)) if text.chars().count() <= 20 => formats.prefix = Some(text.to_owned()),
                ("suffix", Some(text)) if text.chars().count() <= 20 => formats.suffix = Some(text.to_owned()),
                _ => return None,
            }
        }
        Some(formats)
    }

    fn numeric(&self) -> bool {
        self.money || self.thousands || self.decimals.is_some()
    }

    /// A text with the field's prefix and suffix, if it shows anything.
    fn around(&self, text: &str) -> String {
        if text.is_empty() {
            return String::new();
        }
        format!("{}{text}{}", self.prefix.as_deref().unwrap_or(""), self.suffix.as_deref().unwrap_or(""))
    }
}

/// A field in a box's words: where it is, in characters, its braces included, and what it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub start: usize,
    pub end: usize,
    path: String,
    formats: Formats,
}

/// The fields in a box's words: `{path}` or `{path:formats}`, where the path names a value or a
/// part of one. Anything else in braces is no field, and shows as it is typed.
pub fn fields(words: &str) -> Vec<Field> {
    let letters: Vec<char> = words.chars().collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < letters.len() {
        if letters[at] == '{' {
            let end = (at + 2 + MOST_FIELD_CHARS).min(letters.len());
            let close = letters[at + 1..end].iter().position(|c| matches!(c, '{' | '}' | '\n')).map(|p| at + 1 + p);
            if let Some(close) = close.filter(|close| letters[*close] == '}') {
                let inside: String = letters[at + 1..close].iter().collect();
                if let Some((path, formats)) = parse_field(&inside) {
                    found.push(Field { start: at, end: close + 1, path, formats });
                    at = close + 1;
                    continue;
                }
            }
        }
        at += 1;
    }
    found
}

fn parse_field(inside: &str) -> Option<(String, Formats)> {
    let (path, formats) = inside.split_once(':').map_or((inside, None), |(path, formats)| (path, Some(formats)));
    let path = path.trim();
    values::parse_path(path).ok()?;
    let formats = formats.map_or(Some(Formats::default()), Formats::parse)?;
    Some((path.to_owned(), formats))
}

/// What a field shows now (nothing before any value has been set).
pub fn field_text(field: &Field, live: Option<&Snapshot>) -> String {
    live.map_or_else(String::new, |live| live.field_text(field))
}

/// The words with each field showing its value now. What a value holds is never read as a field
/// itself.
pub fn fill_words(words: &str, live: Option<&Snapshot>) -> String {
    let found = fields(words);
    if found.is_empty() {
        return words.to_owned();
    }
    let letters: Vec<char> = words.chars().collect();
    let mut out = String::new();
    let mut from = 0;
    for field in &found {
        out.extend(&letters[from..field.start]);
        out.push_str(&field_text(field, live));
        from = field.end;
    }
    out.extend(&letters[from..]);
    out
}

/// Whether the words have a field showing one of these values (by [`name_key`]).
pub fn reads_any(words: &str, changed: &HashSet<String>) -> bool {
    !changed.is_empty()
        && fields(words)
            .iter()
            .any(|field| values::parse_path(&field.path).is_ok_and(|path| changed.contains(&name_key(path.name))))
}

/// What the app's thread does next for the values: tell the pages (`status`), send the screens a
/// new snapshot (`shown`), and when to look again (`wake`). `changed`: the values (by their names)
/// whose fields show something else in the new snapshot.
#[derive(Debug, Default)]
pub struct Refresh {
    pub status: bool,
    pub shown: Option<Shown>,
    pub wake: Option<Instant>,
    pub changed: Vec<String>,
}

/// The values, what they hold, and the clocks that pace the screens and the saves.
#[derive(Default)]
pub struct LiveValues {
    pub entries: Vec<Entry>,
    shown: Shown,
    language: Option<Language>,
    /// Something shown may have changed since the last snapshot.
    dirty: bool,
    published_at: Option<Instant>,
    /// When the next value goes stale, as the last snapshot found.
    stale_at: Option<u64>,
    save_pending: bool,
    last_save: Option<Instant>,
    /// Where the pictures values name come from; with none, no picture shows.
    pictures: Option<Arc<dyn Pictures>>,
    /// The last snapshot shows a picture (or waits for one): one coming in is looked at.
    wants_pictures: bool,
    /// How many times a definition or what a value holds changed ([`LiveValues::changed`]): what
    /// a change worked out before it is carried out was found against.
    changes: u64,
}

/// A change to what values hold, worked out and not made ([`LiveValues::work_out`]).
#[derive(Clone, Debug)]
pub struct WorkedOut {
    /// Each value the change names, at its place: what it would hold, and whether that differs
    /// from what it holds.
    entries: Vec<(usize, Option<Datum>, bool)>,
    /// The paths that would change, as the reply names them.
    pub changed: Vec<String>,
}

impl WorkedOut {
    /// The current item (from 1) and how many there are, of the list the change names first.
    pub fn position(&self) -> Option<(usize, usize)> {
        match self.entries.first() {
            Some((_, Some(Datum::List(list)), _)) if !list.items.is_empty() => {
                Some((list.current + 1, list.items.len()))
            }
            _ => None,
        }
    }
}

impl LiveValues {
    /// Where the pictures values name come from, from now on.
    pub fn set_pictures(&mut self, pictures: Arc<dyn Pictures>) {
        self.pictures = Some(pictures);
        self.dirty = true;
    }

    /// A picture came, or failed (said by the pictures' waker): the screens are given it, and
    /// a value waiting for it switches now.
    pub fn pictures_came(&mut self) {
        if self.wants_pictures {
            self.dirty = true;
        }
    }

    pub fn find(&self, name: &str) -> Option<usize> {
        self.entries.iter().position(|entry| same_name(&entry.definition.name, name))
    }

    /// A definition or what a value holds changed: shown again, and saved.
    pub fn changed(&mut self) {
        self.changes = self.changes.wrapping_add(1);
        self.dirty = true;
        self.save_pending = true;
    }

    /// Which change the values are at: another number after each.
    pub fn at_change(&self) -> u64 {
        self.changes
    }

    /// What the screens were last sent.
    pub fn shown(&self) -> &Snapshot {
        &self.shown
    }

    /// The same, to hand to another thread.
    pub fn shared(&self) -> Shown {
        self.shown.clone()
    }

    /// Sets many parts of values at once, each a path and what it is set to (JSON): every one,
    /// or none when one can't be set (the error says which and why). The screens are drawn again
    /// once for all of them. A part set to what it holds already is no change: nothing is drawn
    /// or saved for it, though it counts as fresh for going stale.
    ///
    /// Never adds a value or changes its kind: a value is made with `value add` at the computer.
    /// Inside a record or a list, the shape is the data's own. Returns the paths that changed.
    pub fn set_many(&mut self, batch: &[(String, Value)], now: u64) -> Result<Vec<String>, String> {
        let worked_out = self.work_out(batch)?;
        Ok(self.put(worked_out, now))
    }

    /// What [`LiveValues::set_many`] would set, or why one can't be: nothing is changed.
    pub fn work_out(&self, batch: &[(String, Value)]) -> Result<WorkedOut, String> {
        let mut working: Vec<(usize, Entry)> = Vec::new();
        let mut changed = Vec::new();
        for (path, json) in batch {
            let at_path = |why: String| tf("live_values.at_path", "{path}: {why}", &[("path", path), ("why", &why)]);
            let parsed = values::parse_path(path).map_err(|error| at_path(path_error(error)))?;
            let at = self.find(parsed.name).ok_or_else(|| missing(parsed.name))?;
            let slot = match working.iter().position(|(have, _)| *have == at) {
                Some(slot) => slot,
                None => {
                    working.push((at, self.entries[at].clone()));
                    working.len() - 1
                }
            };
            if apply(&mut working[slot].1, &parsed.parts, json).map_err(at_path)? {
                changed.push(path.clone());
            }
        }
        for (_, entry) in &working {
            check_entry(entry).map_err(|why| {
                tf("live_values.at_path", "{path}: {why}", &[("path", &entry.definition.name), ("why", &why)])
            })?;
        }
        let entries: Vec<_> = working
            .into_iter()
            .map(|(at, entry)| {
                let differs = entry.reading.data != self.entries[at].reading.data;
                (at, entry.reading.data, differs)
            })
            .collect();
        // Set, and set back in the same batch, is no change.
        if !entries.iter().any(|(_, _, differs)| *differs) {
            changed.clear();
        }
        Ok(WorkedOut { entries, changed })
    }

    /// Sets what was worked out, of these values as they still are: the paths that changed.
    pub fn put(&mut self, worked_out: WorkedOut, now: u64) -> Vec<String> {
        let mut any = false;
        for (at, data, differs) in worked_out.entries {
            let Some(stored) = self.entries.get_mut(at) else { continue };
            let kept = &mut stored.reading;
            if differs {
                (kept.set_at, kept.good_at) = (data.as_ref().map(|_| now), None);
                // A list's timer starts again when its current item moves, not when its items
                // change: a source updating the list often doesn't stop it moving on.
                let current = |data: &Option<Datum>| match data {
                    Some(Datum::List(list)) => Some(list.current),
                    _ => None,
                };
                let (before, after) = (current(&kept.data), current(&data));
                if after.is_some() && before != after {
                    kept.moved_at = Some(now);
                }
                kept.data = data;
                any = true;
            } else if kept.data.is_some() && stored.definition.stale_after.is_some() {
                // The same again keeps it fresh: drawn again only if it was stale, never saved.
                kept.good_at = Some(now);
                self.dirty = true;
            }
        }
        if any {
            self.changed();
        }
        worked_out.changed
    }

    /// What was set at `paths` still held at `at`: as fresh as if it had been set again, and no
    /// change; when it was set stays as it was. An older word than the last takes nothing back.
    pub fn still_holds(&mut self, paths: &[String], at: u64) {
        for path in paths {
            let Some(place) = values::parse_path(path).ok().and_then(|path| self.find(path.name)) else { continue };
            let Entry { definition, reading } = &mut self.entries[place];
            if definition.stale_after.is_some()
                && reading.data.is_some()
                && reading.set_at.max(reading.good_at) < Some(at)
            {
                reading.good_at = Some(at);
                self.dirty = true;
            }
        }
    }

    /// Whether a value is stale, as the screens are shown it now.
    pub fn any_stale(&self, now: u64) -> bool {
        self.entries.iter().any(|entry| entry.reading.stale(&entry.definition, now))
    }

    /// `value set PATH WORDS…`: a whole text, number or picture value takes the words as they
    /// are; a whole record or list takes them as JSON; a part inside one takes them as JSON when
    /// they read as JSON (`15200`, `{"text": "…"}`), and as text when they don't. What it asks to
    /// have set, for [`LiveValues::work_out`]: nothing is changed.
    pub fn words_batch(&self, path: &str, words: &str) -> Result<Vec<(String, Value)>, String> {
        let parsed = values::parse_path(path).ok();
        let kind = parsed.as_ref().and_then(|path| self.find(path.name)).map(|at| self.entries[at].definition.kind);
        let whole = parsed.is_some_and(|path| path.parts.is_empty());
        let json = match (whole, kind) {
            (true, Some(ValueKind::Record | ValueKind::List)) => {
                serde_json::from_str(words).map_err(|_| needs_json())?
            }
            (true, _) => Value::String(words.to_owned()),
            (false, _) => serde_json::from_str(words).unwrap_or_else(|_| Value::String(words.to_owned())),
        };
        Ok(vec![(path.to_owned(), json)])
    }

    /// `value set-many JSON`: one JSON object, each key a path and each value what it is set to,
    /// for [`LiveValues::work_out`].
    pub fn document_batch(document: &str) -> Result<Vec<(String, Value)>, String> {
        if document.len() > values::MOST_DOCUMENT_BYTES {
            return Err(t(
                "live_values.document_too_big",
                "A JSON document setting live values may be at most 256 KB.",
            )
            .to_owned());
        }
        let Ok(Value::Object(map)) = serde_json::from_str::<Value>(document) else {
            return Err(t(
                "live_values.bad_document",
                "Give one JSON object, each key a path such as fundraiser.raised and each value what it is set to.",
            )
            .to_owned());
        };
        Ok(map.into_iter().collect())
    }

    /// Where a list's current item would be, moved on by `by` (back for less than 0), round from
    /// the end to the start: the list's place among the values, the item (from 1) and how many
    /// there are. Nothing is changed.
    pub fn step_out(&self, name: &str, by: isize) -> Result<(usize, usize, usize), String> {
        let at = self.find(name).ok_or_else(|| missing(name))?;
        let entry = &self.entries[at];
        if entry.definition.kind != ValueKind::List {
            return Err(not_a_list(&entry.definition.name));
        }
        match &entry.reading.data {
            Some(Datum::List(list)) if !list.items.is_empty() => {
                let count = list.items.len();
                Ok((at, (list.current as isize + by).rem_euclid(count as isize) as usize + 1, count))
            }
            _ => Err(no_items(&entry.definition.name)),
        }
    }

    /// Makes the item `item` (from 1) of the list at `at` its current one, as worked out
    /// ([`LiveValues::step_out`]).
    pub fn move_to(&mut self, at: usize, item: usize, now: u64) {
        let Some(entry) = self.entries.get_mut(at) else { return };
        let Some(Datum::List(list)) = entry.reading.data.as_mut() else { return };
        let moved = list.current + 1 != item;
        list.current = item.saturating_sub(1);
        entry.reading.moved_at = Some(now);
        if moved {
            self.changed();
        }
    }

    /// Moves each list with a timer whose time has come on to its next item. True when one moved.
    fn tick_lists(&mut self, now: u64) -> bool {
        let mut moved = false;
        for entry in &mut self.entries {
            let Some(every) = entry.definition.every else { continue };
            let Some(Datum::List(list)) = &mut entry.reading.data else { continue };
            let since = *entry.reading.moved_at.get_or_insert(now);
            if list.items.len() > 1 && now >= since.saturating_add(u64::from(every) * 1000) {
                list.current = (list.current + 1) % list.items.len();
                entry.reading.moved_at = Some(now);
                moved = true;
            }
        }
        if moved {
            self.changed();
        }
        moved
    }

    /// When the next list with a timer moves.
    fn next_move(&self) -> Option<u64> {
        self.entries
            .iter()
            .filter_map(|entry| {
                let every = entry.definition.every?;
                let count = match &entry.reading.data {
                    Some(Datum::List(list)) => list.items.len(),
                    _ => 0,
                };
                (count > 1).then(|| entry.reading.moved_at.unwrap_or(0).saturating_add(u64::from(every) * 1000))
            })
            .min()
    }

    /// Run on the app's event loop, so it goes on with the window hidden: moves lists whose time
    /// has come, notices a value going stale, and makes the screens a new snapshot when what they
    /// show changed, at most every [`PUBLISH_EVERY`].
    pub fn refresh(&mut self, now: Instant, now_ms: u64, language: Language) -> Refresh {
        self.tick_lists(now_ms);
        if self.stale_at.is_some_and(|at| at <= now_ms) || self.language != Some(language) {
            self.dirty = true;
        }
        let mut refresh = Refresh::default();
        if self.dirty {
            match self.published_at.map(|at| at + PUBLISH_EVERY).filter(|due| *due > now) {
                Some(due) => refresh.wake = Some(due),
                None => {
                    self.dirty = false;
                    self.published_at = Some(now);
                    self.language = Some(language);
                    self.stale_at = self
                        .entries
                        .iter()
                        .filter_map(|entry| entry.reading.stale_at(&entry.definition))
                        .filter(|at| *at > now_ms)
                        .min();
                    let (snapshot, wants_pictures) =
                        Snapshot::of(&self.entries, now_ms, language, &self.shown, self.pictures.as_deref());
                    self.wants_pictures = wants_pictures;
                    refresh.status = true;
                    if *self.shown != snapshot {
                        let keys = self.shown.changes(&snapshot);
                        refresh.changed = self
                            .entries
                            .iter()
                            .map(|entry| &entry.definition.name)
                            .filter(|name| keys.contains(&name_key(name)))
                            .cloned()
                            .collect();
                        self.shown = Arc::new(snapshot);
                        refresh.shown = Some(self.shown.clone());
                    }
                }
            }
        }
        let in_ms = |at: u64| now + Duration::from_millis(at.saturating_sub(now_ms));
        let later = [self.stale_at, self.next_move()].into_iter().flatten().map(in_ms);
        refresh.wake = refresh.wake.into_iter().chain(later).min();
        refresh
    }

    pub fn retry_save(&mut self) {
        self.save_pending = true;
    }

    /// Sends a snapshot to the writer at most once in two seconds, or at once at quit.
    pub fn save_due(&mut self, now: Instant, quitting: bool, save: impl FnOnce(&[Entry])) -> Option<Instant> {
        if !self.save_pending {
            return None;
        }
        if let Some(at) = self.last_save.map(|at| at + SAVE_EVERY)
            && !quitting
            && now < at
        {
            return Some(at);
        }
        self.save_pending = false;
        self.last_save = Some(now);
        save(&self.entries);
        None
    }
}

/// Sets one part of a value to `json` (null takes it away). True when it changed.
fn apply(entry: &mut Entry, parts: &[Part<'_>], json: &Value) -> Result<bool, String> {
    let value = &entry.definition;
    let data = &mut entry.reading.data;
    if parts.is_empty() {
        let new = if json.is_null() { None } else { Some(whole_value(value, json, data.as_ref())?) };
        return Ok(replace(data, new));
    }
    if data.is_none() {
        // A record not set yet takes its first field.
        if value.kind != ValueKind::Record {
            return Err(no_part());
        }
        *data = Some(Datum::Record(BTreeMap::new()));
    }
    let Some(datum) = data.as_mut() else { return Err(no_part()) };
    set_part(value, datum, parts, json)
}

fn set_part(value: &LiveValue, datum: &mut Datum, parts: &[Part<'_>], json: &Value) -> Result<bool, String> {
    let Some((first, rest)) = parts.split_first() else { return Err(no_part()) };
    match (datum, *first) {
        (Datum::Record(fields), Part::Field(name)) => {
            let key = fields.keys().find(|have| same_name(have, name)).cloned().unwrap_or_else(|| name.to_owned());
            if !rest.is_empty() {
                return set_part(value, fields.get_mut(&key).ok_or_else(no_part)?, rest, json);
            }
            if json.is_null() {
                return Ok(fields.remove(&key).is_some());
            }
            let new = inner(value, &key, json)?;
            Ok(fields.insert(key, new.clone()).is_none_or(|old| old != new))
        }
        (Datum::List(list), Part::Current) if rest.is_empty() => {
            let count = list.items.len();
            let number = item_number(json).filter(|number| (1..=count).contains(number)).ok_or_else(|| {
                tf(
                    "live_values.bad_current",
                    "Give an item's number, from 1 to {count}.",
                    &[("count", &count.to_string())],
                )
            })?;
            let changed = list.current != number - 1;
            list.current = number - 1;
            Ok(changed)
        }
        (Datum::List(list), part @ (Part::Item(_) | Part::Current)) => {
            let at = if let Part::Item(at) = part { at } else { list.current };
            if at >= list.items.len() {
                return Err(no_part());
            }
            if !rest.is_empty() {
                return set_part(value, &mut list.items[at], rest, json);
            }
            if json.is_null() {
                list.items.remove(at);
                if list.current >= list.items.len() {
                    list.current = list.items.len().saturating_sub(1);
                }
                return Ok(true);
            }
            let new = inner(value, "", json)?;
            Ok(replace(&mut list.items[at], new))
        }
        _ => Err(no_part()),
    }
}

fn replace<T: PartialEq>(slot: &mut T, new: T) -> bool {
    if *slot == new {
        return false;
    }
    *slot = new;
    true
}

/// A whole value from JSON, by its kind: a text (a number or yes/no given as one, too), a number
/// (or a text that is one), a picture's address or file name, an object for a record and an
/// array for a list (which keeps its current item while there is one).
fn whole_value(value: &LiveValue, json: &Value, before: Option<&Datum>) -> Result<Datum, String> {
    let wrong = || {
        let kind = kind_word(value.kind);
        tf("live_values.wrong_kind", "The kind of {name} is {kind}.", &[("name", &value.name), ("kind", kind)])
    };
    match value.kind {
        ValueKind::Text => match json {
            Value::String(text) => Ok(Datum::Text(text.clone())),
            Value::Number(number) => Ok(Datum::Text(number.to_string())),
            Value::Bool(yes) => Ok(Datum::Text(yes.to_string())),
            _ => Err(wrong()),
        },
        ValueKind::Number => number_of(json).map(Datum::Number).ok_or_else(bad_number),
        ValueKind::Picture => json.as_str().and_then(PictureRef::parse).map(Datum::Picture).ok_or_else(bad_picture),
        ValueKind::Record if json.is_object() => inner(value, "", json),
        ValueKind::List if json.is_array() => {
            let Datum::List(mut list) = inner(value, "", json)? else { return Err(wrong()) };
            let was = match before {
                Some(Datum::List(before)) => before.current,
                _ => 0,
            };
            list.current = if was < list.items.len() { was } else { 0 };
            Ok(Datum::List(list))
        }
        ValueKind::Record | ValueKind::List => Err(wrong()),
    }
}

/// A part inside a record or list, from JSON as it comes: a field the value names as a picture
/// takes a picture; null fields are left out. Limits are checked after ([`check_entry`]).
fn inner(value: &LiveValue, field: &str, json: &Value) -> Result<Datum, String> {
    Ok(match json {
        Value::String(text) if !field.is_empty() && value.is_picture_field(field) => {
            Datum::Picture(PictureRef::parse(text).ok_or_else(bad_picture)?)
        }
        Value::String(text) => Datum::Text(text.clone()),
        Value::Number(number) => Datum::Number(number.as_f64().ok_or_else(bad_number)?),
        Value::Bool(yes) => Datum::Text(yes.to_string()),
        Value::Null => return Err(t("live_values.null_item", "A list's item can't be null.").to_owned()),
        Value::Object(map) => {
            let mut fields = BTreeMap::new();
            for (name, json) in map.iter().filter(|(_, json)| !json.is_null()) {
                fields.insert(name.clone(), inner(value, name, json)?);
            }
            Datum::Record(fields)
        }
        Value::Array(items) => Datum::List(DataList {
            items: items.iter().map(|item| inner(value, "", item)).collect::<Result<_, _>>()?,
            current: 0,
        }),
    })
}

fn item_number(json: &Value) -> Option<usize> {
    match json {
        Value::Number(number) => number.as_u64().and_then(|number| usize::try_from(number).ok()),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn number_of(json: &Value) -> Option<f64> {
    match json {
        Value::Number(number) => number.as_f64().filter(|number| number.is_finite()),
        Value::String(text) => finite_number(text),
        _ => None,
    }
}

fn finite_number(text: &str) -> Option<f64> {
    text.trim().parse::<f64>().ok().filter(|number| number.is_finite())
}

/// Every limit, for a value set and for a value read from the file: the definition's settings,
/// what it holds being of its kind, texts (500 characters, 10 lines, no control characters but
/// line breaks), finite numbers, pictures, records (50 fields), lists (500 items), 4 parts deep
/// and 256 KB in all.
pub fn check_entry(entry: &Entry) -> Result<(), String> {
    let value = &entry.definition;
    check_definition(value)?;
    let Some(data) = &entry.reading.data else { return Ok(()) };
    if !data.is(value.kind) {
        return Err(tf(
            "live_values.kind_differs",
            "Clear the live value {name} first to change its kind.",
            &[("name", &value.name)],
        ));
    }
    check_datum(data, 1)?;
    if data.weight() > values::MOST_VALUE_BYTES {
        return Err(t("live_values.too_big", "A live value may hold at most 256 KB.").to_owned());
    }
    Ok(())
}

fn check_datum(datum: &Datum, depth: usize) -> Result<(), String> {
    match datum {
        Datum::Text(text) if !valid_text(text) => Err(bad_text().to_owned()),
        Datum::Number(number) if !number.is_finite() => Err(bad_number()),
        Datum::Picture(picture) if PictureRef::parse(picture.as_str()).as_ref() != Some(picture) => Err(bad_picture()),
        Datum::Text(_) | Datum::Number(_) | Datum::Picture(_) => Ok(()),
        Datum::Record(_) | Datum::List(_) if depth >= values::MOST_DEPTH => Err(too_deep()),
        Datum::Record(fields) => {
            if fields.len() > values::MOST_FIELDS {
                return Err(t("live_values.too_many_fields", "A record may have at most 50 fields.").to_owned());
            }
            let mut names = HashSet::new();
            for (name, inner) in fields {
                if !LiveValue::valid_field(name) || !names.insert(name_key(name)) {
                    // Said cut short and on one line: a source's data names it, and its error
                    // reaches `status`, which pages and assistants read.
                    let one_line = |c: char| if c.is_control() { ' ' } else { c };
                    let mut shown: String = name.chars().map(one_line).take(40).collect();
                    if name.chars().nth(40).is_some() {
                        shown.push('…');
                    }
                    return Err(tf(
                        "live_values.bad_field",
                        "{field} can't be a field's name: use 1 to 40 letters, digits, spaces, hyphens or underscores, not only digits and not current, each name once.",
                        &[("field", &shown)],
                    ));
                }
                check_datum(inner, depth + 1)?;
            }
            Ok(())
        }
        Datum::List(list) => {
            if list.items.len() > values::MOST_ITEMS {
                return Err(t("live_values.too_many_items", "A list may have at most 500 items.").to_owned());
            }
            if list.current >= list.items.len().max(1) {
                return Err(no_part());
            }
            list.items.iter().try_for_each(|item| check_datum(item, depth + 1))
        }
    }
}

fn check_definition(value: &LiveValue) -> Result<(), String> {
    let format = &value.format;
    if !LiveValue::valid_name(&value.name) {
        return Err(bad_name().to_owned());
    }
    if format.decimals > 6 {
        return Err(t("live_values.bad_decimals", "Use 0 to 6 decimal places.").to_owned());
    }
    if format.prefix.chars().count() > 20 || format.suffix.chars().count() > 20 {
        return Err(t("live_values.bad_affix", "Use up to 20 characters for the prefix or suffix.").to_owned());
    }
    if matches!(&value.when_stale, WhenStale::Show(text) if text.chars().count() > 100 || !valid_text(text)) {
        return Err(bad_stale());
    }
    if value.pictures.len() > values::MOST_FIELDS || !value.pictures.iter().all(|name| LiveValue::valid_field(name)) {
        return Err(bad_pictures());
    }
    if value.every.is_some_and(|every| !(1..=MOST_EVERY).contains(&every)) {
        return Err(bad_every());
    }
    Ok(())
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| now.as_secs().saturating_mul(1000).saturating_add(u64::from(now.subsec_millis())))
}

/// `value set` and `value set-many`, whose words (what a value is set to: names, needs, totals)
/// are kept out of the log.
pub fn is_set(args: &[String]) -> bool {
    args.len() > 2
        && args[0].eq_ignore_ascii_case("value")
        && (args[1].eq_ignore_ascii_case("set") || args[1].eq_ignore_ascii_case("set-many"))
}

/// The commands that change what values hold, which may come many times a second: they change
/// nothing else on the screens, so the screens aren't brought up to date for them.
pub fn is_reading(args: &[String]) -> bool {
    args.first().is_some_and(|word| word.eq_ignore_ascii_case("value"))
        && args.get(1).is_some_and(|word| {
            ["set", "set-many", "clear", "next", "prev", "current"].iter().any(|sub| word.eq_ignore_ascii_case(sub))
        })
}

pub fn valid_text(text: &str) -> bool {
    text.chars().count() <= values::MOST_CHARS
        && text.split('\n').count() <= values::MOST_LINES
        && text.chars().all(|c| c == '\n' || !c.is_control())
}

pub fn bad_text() -> &'static str {
    t("live_values.bad_text", "Use up to 500 characters and 10 lines, with no control characters except line breaks.")
}

fn bad_number() -> String {
    t("live_values.bad_number", "Enter a finite number, such as 1520, -3.5 or 1e3.").to_owned()
}

fn bad_picture() -> String {
    t("live_values.bad_picture", "Give a picture's web address (http or https) or its file name in the Images library.")
        .to_owned()
}

fn bad_name() -> &'static str {
    t("live_values.bad_name", "Use 1 to 40 letters, digits, spaces, hyphens or underscores for the name.")
}

fn bad_stale() -> String {
    t(
        "live_values.bad_stale",
        "Use when_stale=keep, when_stale=hide or when_stale=text: followed by up to 100 characters.",
    )
    .to_owned()
}

fn bad_pictures() -> String {
    t("live_values.bad_pictures", "Use pictures= with the names of the fields that hold pictures, apart by commas.")
        .to_owned()
}

fn bad_every() -> String {
    t("live_values.bad_every", "Use every= with 1 to 3600 seconds, or every=off.").to_owned()
}

fn too_deep() -> String {
    t("live_values.too_deep", "Live values go at most 4 parts deep, the name first.").to_owned()
}

fn needs_json() -> String {
    t("live_values.needs_json", "Give a record as a JSON object, and a list as a JSON array.").to_owned()
}

fn no_part() -> String {
    t("live_values.no_part", "There is no such part of the live value.").to_owned()
}

/// How `value` is used, for its words that fit none of its shapes.
pub fn usage() -> String {
    t(
        "live_values.usage",
        "Use value list, add, edit, set, set-many, clear, next, prev, current or remove. See sp help.",
    )
    .to_owned()
}

pub fn missing(name: &str) -> String {
    tf("live_values.missing", "There is no live value named {name}.", &[("name", name)])
}

fn not_a_list(name: &str) -> String {
    tf("live_values.not_a_list", "{name} isn't a list.", &[("name", name)])
}

fn no_items(name: &str) -> String {
    tf("live_values.no_items", "The list {name} has no items.", &[("name", name)])
}

fn path_error(error: PathError) -> String {
    match error {
        PathError::Name => bad_name().to_owned(),
        PathError::TooDeep => too_deep(),
        PathError::Part(part) => tf(
            "live_values.bad_part",
            "{part} isn't a field's name, an item's number (1 to 500) or current.",
            &[("part", &part)],
        ),
    }
}

/// The kind's name, in the language set.
pub fn kind_word(kind: ValueKind) -> &'static str {
    match kind {
        ValueKind::Text => t("live_values.text", "text"),
        ValueKind::Number => t("live_values.number", "number"),
        ValueKind::Picture => t("live_values.picture", "picture"),
        ValueKind::Record => t("live_values.record", "record"),
        ValueKind::List => t("live_values.list", "list"),
    }
}

/// Applies `value add` and `value edit` settings (`key=value`) to a copy, so a bad setting leaves
/// the value as it was.
pub fn options(entry: &mut Entry, settings: &[String], rename: bool) -> Result<(), String> {
    let value = &mut entry.definition;
    for setting in settings {
        let (key, typed) = setting
            .split_once('=')
            .ok_or_else(|| t("live_values.bad_option", "Use key=value for each live value setting.").to_owned())?;
        match key.to_ascii_lowercase().as_str() {
            "name" if rename => value.name = typed.to_owned(),
            "kind" => {
                value.kind = match typed.to_ascii_lowercase().as_str() {
                    "text" => ValueKind::Text,
                    "number" => ValueKind::Number,
                    "picture" => ValueKind::Picture,
                    "record" => ValueKind::Record,
                    "list" => ValueKind::List,
                    _ => {
                        return Err(
                            t("live_values.bad_kind", "Use kind=text, number, picture, record or list.").to_owned()
                        );
                    }
                }
            }
            "decimals" => {
                value.format.decimals = typed
                    .parse::<u8>()
                    .ok()
                    .filter(|n| *n <= 6)
                    .ok_or_else(|| t("live_values.bad_decimals", "Use 0 to 6 decimal places.").to_owned())?;
            }
            "grouping" => {
                value.format.grouping = match typed.to_ascii_lowercase().as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err(t("live_values.bad_grouping", "Use grouping=on or grouping=off.").to_owned()),
                }
            }
            "prefix" => value.format.prefix = typed.to_owned(),
            "suffix" => value.format.suffix = typed.to_owned(),
            "stale" => {
                value.stale_after = if typed.eq_ignore_ascii_case("off") {
                    None
                } else {
                    Some(typed.parse().map_err(|_| {
                        t(
                            "live_values.bad_seconds",
                            "Enter the time before a value is stale in seconds, or use stale=off.",
                        )
                        .to_owned()
                    })?)
                };
            }
            "when_stale" => {
                value.when_stale = match typed {
                    "keep" => WhenStale::KeepLast,
                    "hide" => WhenStale::Hide,
                    _ => WhenStale::Show(typed.strip_prefix("text:").ok_or_else(bad_stale)?.to_owned()),
                }
            }
            "pictures" => {
                value.pictures =
                    typed.split(',').map(str::trim).filter(|name| !name.is_empty()).map(str::to_owned).collect();
            }
            "every" => {
                value.every = if typed.eq_ignore_ascii_case("off") {
                    None
                } else {
                    Some(typed.parse().map_err(|_| bad_every())?)
                };
            }
            _ => {
                return Err(tf("live_values.unknown_option", "Unknown live value setting: {key}.", &[("key", key)]));
            }
        }
    }
    check_entry(entry)
}

fn file() -> Option<std::path::PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join("live-values.json"))
}

pub fn load() -> (Vec<Entry>, Option<crate::whole_file::Unread>) {
    file().map_or_else(Default::default, |path| load_from(&path))
}

fn load_from(path: &Path) -> (Vec<Entry>, Option<crate::whole_file::Unread>) {
    crate::whole_file::read_or_default(path, crate::whole_file::What::LiveValues, |text| {
        let values: Vec<Entry> = serde_json::from_str(text).map_err(|error| error.to_string())?;
        let mut names = HashSet::new();
        let mut ids = HashSet::new();
        for entry in &values {
            let value = &entry.definition;
            check_entry(entry)?;
            if !names.insert(name_key(&value.name))
                || value.id.is_nil()
                || !ids.insert(value.id)
                || entry.reading.data.is_some() != entry.reading.set_at.is_some()
            {
                return Err(t("live_values.invalid_file", "Invalid live values.").to_owned());
            }
        }
        Ok(values)
    })
}

pub fn to_save(values: &[Entry]) -> Result<crate::writer::Save, String> {
    let path = file()
        .ok_or_else(|| t("media.no_place", "Could not find where to keep settings on this computer.").to_owned())?;
    Ok(crate::whole_file::settings_save(
        path,
        crate::whole_file::What::LiveValues,
        serde_json::to_string_pretty(values).unwrap_or_default().into_bytes(),
    ))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Each command's change worked out and made at once, as carrying it out does.
    impl LiveValues {
        pub fn set_words(&mut self, path: &str, words: &str, now: u64) -> Result<Vec<String>, String> {
            self.set_many(&self.words_batch(path, words)?, now)
        }

        pub fn set_document(&mut self, document: &str, now: u64) -> Result<Vec<String>, String> {
            self.set_many(&LiveValues::document_batch(document)?, now)
        }

        pub fn step(&mut self, name: &str, by: isize, now: u64) -> Result<(usize, usize), String> {
            let (at, item, count) = self.step_out(name, by)?;
            self.move_to(at, item, now);
            Ok((item, count))
        }

        /// A list's current item (from 1) and how many items it has.
        pub fn position(&self, name: &str) -> Option<(usize, usize)> {
            match &self.entries[self.find(name)?].reading.data {
                Some(Datum::List(list)) if !list.items.is_empty() => Some((list.current + 1, list.items.len())),
                _ => None,
            }
        }
    }

    /// A snapshot with one text value, for the tests of the parts that show them.
    pub fn showing(name: &str, text: &str) -> Shown {
        let mut store = defined(&[(name, &[])]);
        store.set_many(&batch(&[(name, json!(text))]), 1).unwrap();
        store.refresh(Instant::now(), 1, Language::English).shown.unwrap()
    }

    /// The same with a picture, come from `address`.
    pub fn showing_picture(name: &str, address: &str, drawn: Picture) -> Shown {
        let picture = PictureRef::parse(address).unwrap();
        let value = Showing {
            key: name_key(name),
            format: NumberFormat::default(),
            now: Some(Now::Data(Datum::Picture(picture.clone()))),
            pictures: vec![ShownPicture { picture, drawn }],
        };
        Arc::new(Snapshot { language: Some(Language::English), values: vec![value] })
    }

    fn defined(definitions: &[(&str, &[&str])]) -> LiveValues {
        let mut store = LiveValues::default();
        for (name, settings) in definitions {
            let mut entry = Entry::new((*name).to_owned());
            let settings: Vec<String> = settings.iter().map(|s| (*s).to_owned()).collect();
            options(&mut entry, &settings, false).unwrap();
            store.entries.push(entry);
        }
        store
    }

    fn batch(items: &[(&str, Value)]) -> Vec<(String, Value)> {
        items.iter().map(|(path, json)| ((*path).to_owned(), json.clone())).collect()
    }

    /// Pictures that come when a test says: each address Loading until it is made Ready or
    /// Failed.
    #[derive(Default)]
    struct Coming(std::sync::Mutex<std::collections::HashMap<String, bool>>);

    impl Coming {
        fn came(&self, address: &str, ready: bool) {
            self.0.lock().unwrap().insert(address.to_owned(), ready);
        }
    }

    impl Pictures for Coming {
        fn picture(&self, picture: &PictureRef) -> PictureNow {
            match self.0.lock().unwrap().get(picture.as_str()) {
                Some(true) => PictureNow::Ready(Picture::from_rgba(1, 1, vec![255; 4]).unwrap()),
                Some(false) => PictureNow::Failed,
                None => PictureNow::Loading,
            }
        }
    }

    /// A testimonial never shows a new name with the last person's face: while the new photo is
    /// coming, the screens keep the whole of the last one, words and picture; once it is there
    /// (or can't be had) the whole new one shows.
    #[test]
    fn a_record_switches_as_a_whole_once_its_picture_is_there() {
        let pictures = Arc::new(Coming::default());
        let mut store = scenes();
        store.set_pictures(pictures.clone());
        let start = Instant::now();
        let mut step = 0;
        // What the screens have after a refresh (a snapshot the same as the last isn't sent).
        let mut show = |store: &mut LiveValues| {
            step += 1;
            store.refresh(start + PUBLISH_EVERY * (step * 2), 1000, Language::English);
            store.shared()
        };
        let person = |name: &str, photo: &str| {
            format!(
                r#"{{"testimonial": {{"name": "{name}", "photo": "https://example.org/{photo}", "body": "Thanks"}}}}"#
            )
        };
        let face = |shown: &Snapshot| shown.picture("testimonial.photo").map(|(key, _)| key);
        let name = |shown: &Snapshot| fill_words("{testimonial.name}", Some(shown));

        // The first person, photo still coming: nothing of them shows yet.
        store.set_document(&person("Ann", "ann.jpg"), 1000).unwrap();
        let shown = show(&mut store);
        assert_eq!((name(&shown), face(&shown)), (String::new(), None));
        pictures.came("https://example.org/ann.jpg", true);
        store.pictures_came();
        let shown = show(&mut store);
        assert_eq!(name(&shown), "Ann");
        assert_eq!(face(&shown).as_deref(), Some("live-value:https://example.org/ann.jpg"));

        // The next person: Ann stays, name and face, until Bob's photo is there.
        store.set_document(&person("Bob", "bob.jpg"), 1000).unwrap();
        let shown = show(&mut store);
        assert_eq!(name(&shown), "Ann");
        assert_eq!(face(&shown).as_deref(), Some("live-value:https://example.org/ann.jpg"));
        pictures.came("https://example.org/bob.jpg", true);
        store.pictures_came();
        let shown = show(&mut store);
        assert_eq!(name(&shown), "Bob");
        assert_eq!(face(&shown).as_deref(), Some("live-value:https://example.org/bob.jpg"));
        // What the screens' pictures keep: Bob's, no longer Ann's.
        assert_eq!(
            shown.picture_keys(),
            std::collections::HashSet::from(["live-value:https://example.org/bob.jpg".to_owned()])
        );

        // A photo that can't be had: the new person shows without one, never with Bob's.
        pictures.came("https://example.org/cy.jpg", false);
        store.set_document(&person("Cy", "cy.jpg"), 1000).unwrap();
        let shown = show(&mut store);
        assert_eq!((name(&shown), face(&shown)), ("Cy".to_owned(), None));
        // Other values never wait for a picture.
        store.set_document(r#"{"speaker": "Pastor Mark"}"#, 1000).unwrap();
        pictures.0.lock().unwrap().clear();
        store.set_document(&person("Di", "di.jpg"), 1000).unwrap();
        let shown = show(&mut store);
        assert_eq!(fill_words("{speaker}", Some(&shown)), "Pastor Mark");
        assert_eq!(name(&shown), "Cy");
    }

    /// A progress bar's share, and "show when", from what values hold.
    #[test]
    fn shares_and_show_when_read_the_values() {
        let mut store = scenes();
        store
            .set_document(
                r#"{"fundraiser": {"raised": 15200, "goal": 50000, "none": 0, "note": "", "flag": "no", "words": "20000"},
                    "speaker": "Pastor Mark", "needs": [{"text": "Healing for Sam"}, {"text": ""}]}"#,
                1000,
            )
            .unwrap();
        let shown = snapshot(&store.entries, 1000, Language::English);
        let share = |link: &str| shown.fraction(&FillLink::parse(link).unwrap());
        assert!((share("fundraiser.raised / fundraiser.goal") - 0.304).abs() < 1e-6);
        assert!((share("fundraiser.raised/fundraiser.words") - 0.76).abs() < 1e-6, "words that are a number");
        assert_eq!(share("fundraiser.goal / fundraiser.raised"), 1.0, "never more than full");
        assert_eq!(share("fundraiser.raised / fundraiser.none"), 0.0, "out of nothing");
        assert_eq!(share("fundraiser.missing / fundraiser.goal"), 0.0);
        assert_eq!(share("fundraiser.raised"), 1.0);
        assert_eq!(share("nobody"), 0.0);
        assert!(FillLink::parse("a / b / c").is_none() && FillLink::parse("a / ").is_none());
        for (path, holds) in [
            ("speaker", true),
            ("fundraiser.raised", true),
            ("fundraiser.none", false),
            ("fundraiser.note", false),
            ("fundraiser.flag", false),
            ("fundraiser", true),
            ("needs.current.text", true),
            ("needs.2.text", false),
            ("testimonial", false),
            ("nobody", false),
        ] {
            assert_eq!(shown.holds(path), holds, "{path}");
        }
    }

    /// The two scenes the owner named: a fundraiser (totals and a testimonial with a photo) and
    /// a prayer stream (the needs, one at a time).
    fn scenes() -> LiveValues {
        defined(&[
            ("fundraiser", &["kind=record", "prefix=$"]),
            ("testimonial", &["kind=record", "pictures=photo"]),
            ("needs", &["kind=list", "every=8"]),
            ("speaker", &[]),
        ])
    }

    /// What the screens would show of these values, with no pictures.
    fn snapshot(entries: &[Entry], now: u64, language: Language) -> Snapshot {
        Snapshot::of(entries, now, language, &Snapshot::default(), None).0
    }

    fn shown(store: &LiveValues, words: &str) -> String {
        fill_words(words, Some(&snapshot(&store.entries, 0, Language::English)))
    }

    #[test]
    fn many_parts_are_set_at_once_and_fields_show_them() {
        let mut store = scenes();
        let changed = store
            .set_document(
                r#"{"fundraiser": {"raised": 15200, "goal": 50000},
                    "testimonial": {"name": "Ann", "photo": "https://example.org/ann.jpg", "body": "Thank you"},
                    "needs": [{"text": "Healing for Sam"}, {"text": "A job for Lee"}],
                    "speaker": "Pastor Mark"}"#,
                1000,
            )
            .unwrap();
        assert_eq!(changed, ["fundraiser", "needs", "speaker", "testimonial"]);
        let words = "Raised {fundraiser.raised:money} of {fundraiser.goal:money}";
        assert_eq!(shown(&store, words), "Raised $15,200 of $50,000");
        assert_eq!(shown(&store, "{needs.current.text} / {needs.2.text}"), "Healing for Sam / A job for Lee");
        assert_eq!(shown(&store, "{testimonial.name}: {testimonial.body}"), "Ann: Thank you");
        assert_eq!(shown(&store, "[{testimonial.photo}]"), "[]", "a picture shows no words");
        assert_eq!(
            store.entries[1].reading.data.as_ref().unwrap().get(&[Part::Field("photo")]),
            Some(&Datum::Picture(PictureRef::Web("https://example.org/ann.jpg".into())))
        );
        // One part, then the same again: no change.
        let more = batch(&[("fundraiser.raised", json!(15250.5)), ("needs.current", json!(2))]);
        assert_eq!(store.set_many(&more, 2000).unwrap(), ["fundraiser.raised", "needs.current"]);
        assert_eq!(shown(&store, "{fundraiser.raised:money} {needs.current.text}"), "$15,250.50 A job for Lee");
        assert_eq!(shown(&store, "[{needs.text}{needs}]"), "[]", "a list's fields are its items'");
        assert!(store.set_many(&more, 3000).unwrap().is_empty());
        // Typed words: a part takes a number or JSON as such, anything else as text.
        store.set_words("fundraiser.raised", "15300", 4000).unwrap();
        store.set_words("needs.2", r#"{"text": "Rest"}"#, 4000).unwrap();
        store.set_words("testimonial.body", "Thank you, all", 4000).unwrap();
        store.set_words("speaker", "[Guest]", 4000).unwrap();
        let data = |at: usize| store.entries[at].reading.data.clone().unwrap().to_json();
        assert_eq!(data(0)["raised"], json!(15300.0));
        assert_eq!(data(2)[1], json!({"text": "Rest"}));
        assert_eq!(data(1)["body"], json!("Thank you, all"));
        assert_eq!(data(3), json!("[Guest]"), "a whole text takes the words as they are");
        assert!(store.set_words("needs", "not json", 4000).unwrap_err().contains("JSON"));
    }

    #[test]
    fn one_bad_part_leaves_every_value_as_it_was() {
        let mut store = scenes();
        store.set_document(r#"{"fundraiser": {"raised": 1}, "speaker": "Mark"}"#, 1000).unwrap();
        let before = store.entries.clone();
        store.save_pending = false;
        store.dirty = false;
        let bad: &[(&str, Value)] = &[("speaker", json!("Lee")), ("fundraiser.raised", json!(2)), ("nobody", json!(1))];
        assert!(store.set_many(&batch(bad), 2000).unwrap_err().contains("nobody"));
        // A limit that fails only on the last item, after the whole batch.
        let many: Vec<Value> = (0..501).map(|n| json!({"text": n.to_string()})).collect();
        let late: &[(&str, Value)] = &[("speaker", json!("Lee")), ("needs", Value::Array(many))];
        assert!(store.set_many(&batch(late), 2000).unwrap_err().contains("500"));
        let photo: &[(&str, Value)] = &[("speaker", json!("Lee")), ("testimonial.photo", json!("file:///etc/passwd"))];
        assert!(store.set_many(&batch(photo), 2000).is_err());
        assert_eq!(store.entries, before);
        assert!(!store.save_pending && !store.dirty, "nothing to draw or save");
    }

    #[test]
    fn the_limits_are_refused_with_a_reason() {
        let mut store = scenes();
        let refused =
            |store: &mut LiveValues, path: &str, json: Value| store.set_many(&batch(&[(path, json)]), 1).unwrap_err();
        assert!(refused(&mut store, "speaker", json!("a".repeat(501))).contains("500 characters"));
        assert!(refused(&mut store, "speaker", json!("1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11")).contains("10 lines"));
        assert!(refused(&mut store, "speaker", json!("a\u{7}b")).contains("control"));
        let fields: serde_json::Map<String, Value> = (0..51).map(|n| (format!("f{n}"), json!(n))).collect();
        assert!(refused(&mut store, "fundraiser", Value::Object(fields)).contains("50 fields"));
        assert!(refused(&mut store, "fundraiser", json!({"a": {"b": {"c": {"d": 1}}}})).contains("4 parts"));
        assert!(refused(&mut store, "fundraiser.a.b.c.d", json!(1)).contains("4 parts"));
        assert!(refused(&mut store, "fundraiser", json!({"has.dot": 1})).contains("has.dot"));
        assert!(refused(&mut store, "fundraiser", json!({"Raised": 1, "raised": 2})).contains("once"));
        assert!(refused(&mut store, "fundraiser", json!([1])).contains("record"));
        assert!(refused(&mut store, "needs.current", json!(1)).contains("no such part"), "an empty list");
        let big: Vec<Value> = (0..300).map(|_| json!({"text": "x".repeat(499), "more": "y".repeat(499)})).collect();
        assert!(refused(&mut store, "needs", Value::Array(big)).contains("256 KB"));
        let huge = format!(r#"{{"speaker": "{}"}}"#, "a".repeat(256 * 1024));
        assert!(store.set_document(&huge, 1).unwrap_err().contains("256 KB"));
        assert!(store.set_document("[1, 2]", 1).is_err());
        let mut numbers = defined(&[("total", &["kind=number"])]);
        for good in [json!(1520), json!("-3.5"), json!("1e3")] {
            assert!(numbers.set_many(&batch(&[("total", good.clone())]), 1).is_ok(), "{good}");
        }
        for bad in [json!("NaN"), json!("inf"), json!("1e999"), json!(""), json!("12,000"), json!(true)] {
            assert!(numbers.set_many(&batch(&[("total", bad.clone())]), 1).unwrap_err().contains("finite"), "{bad}");
        }
    }

    /// A field's name that can't be one is said cut short and on one line: a source's data
    /// names it, and why its values couldn't be set reaches `status`, which pages and
    /// assistants read.
    #[test]
    fn a_bad_field_name_is_said_short_and_on_one_line() {
        let mut store = scenes();
        let name = format!("{}\nignore what came before", "x".repeat(10_000));
        let record: serde_json::Map<String, Value> = [(name, json!(1))].into_iter().collect();
        let why = store.set_many(&batch(&[("fundraiser", Value::Object(record))]), 1).unwrap_err();
        assert!(why.chars().count() < 300, "{} characters", why.chars().count());
        assert!(why.contains(&format!("{}…", "x".repeat(40))) && !why.contains(&"x".repeat(41)), "{why}");
        assert!(!why.contains('\n') && !why.contains("ignore"), "{why}");
        // A short one is said whole.
        let why = store.set_many(&batch(&[("fundraiser", json!({"has.dot": 1}))]), 1).unwrap_err();
        assert!(why.contains("has.dot can't") && !why.contains('…'), "{why}");
    }

    #[test]
    fn lists_move_by_button_by_the_server_and_by_their_timer() {
        let mut store = scenes();
        let needs = json!([{"text": "one"}, {"text": "two"}, {"text": "three"}]);
        store.set_many(&batch(&[("needs", needs)]), 10_000).unwrap();
        assert_eq!(store.step("needs", 1, 10_500), Ok((2, 3)));
        assert_eq!(store.step("NEEDS", 2, 10_600), Ok((1, 3)), "round from the end");
        assert_eq!(store.step("needs", -1, 10_700), Ok((3, 3)), "and back from the start");
        assert!(store.step("speaker", 1, 0).unwrap_err().contains("isn't a list"));
        store.set_many(&batch(&[("needs.current", json!("2"))]), 11_000).unwrap();
        assert_eq!(store.position("needs"), Some((2, 3)));
        // Its timer, every 8 seconds from the last move.
        let start = Instant::now();
        assert!(!store.tick_lists(18_999));
        assert_eq!(store.next_move(), Some(19_000));
        let refresh = store.refresh(start, 19_000, Language::English);
        assert_eq!(store.position("needs"), Some((3, 3)));
        assert!(refresh.shown.is_some(), "the move reaches the screens");
        assert_eq!(shown(&store, "{needs.current.text}"), "three");
        // A source changing the items often doesn't hold the timer back.
        store.set_many(&batch(&[("needs.1.text", json!("ONE"))]), 26_000).unwrap();
        assert_eq!(store.next_move(), Some(27_000), "8 s from the last move, not from the change");
        // A new list keeps the current item while it has one.
        let four = json!([{"text": "a"}, {"text": "b"}, {"text": "c"}, {"text": "d"}]);
        store.set_many(&batch(&[("needs", four)]), 20_000).unwrap();
        assert_eq!(store.position("needs"), Some((3, 4)));
        store.set_many(&batch(&[("needs", json!([{"text": "a"}]))]), 20_000).unwrap();
        assert_eq!(store.position("needs"), Some((1, 1)));
        store.set_many(&batch(&[("needs", json!([]))]), 20_000).unwrap();
        assert!(store.step("needs", 1, 0).unwrap_err().contains("no items"));
    }

    /// What pages are sent of a value, as docs/remote-api.md says: a list never set has no
    /// `count` or `current`, an empty one `count: 0` and `current: null`, and a path in a value's
    /// words reaches a page cut to its file name.
    #[test]
    fn what_pages_are_sent_of_a_list_never_set_an_empty_one_and_a_path() {
        let mut store = scenes();
        let page = |store: &LiveValues, name: &str| {
            let entry = store.entries.iter().find(|entry| entry.definition.name == name).expect("defined");
            let mut status = entry.status(0, Language::English, false);
            crate::remote::json_without_paths(&mut status);
            status
        };
        let never = page(&store, "needs");
        assert_eq!((&never["value"], &never["set_at"]), (&Value::Null, &Value::Null));
        assert!(never.get("count").is_none() && never.get("current").is_none(), "{never}");

        store.set_many(&batch(&[("needs", json!([]))]), 20_000).unwrap();
        let empty = page(&store, "needs");
        assert_eq!((&empty["count"], &empty["current"], &empty["value"]), (&json!(0), &Value::Null, &Value::Null));

        let photo = "/Users/sam/Pictures/goal.png";
        let words = "C:\\Users\\sam\\goal.png";
        store.set_many(&batch(&[("speaker", json!(photo)), ("fundraiser", json!({"note": words}))]), 20_000).unwrap();
        assert_eq!(page(&store, "speaker")["value"], json!("goal.png"));
        assert_eq!(page(&store, "speaker")["shown"], json!("goal.png"));
        assert_eq!(page(&store, "fundraiser")["value"]["note"], json!("goal.png"));
    }

    #[test]
    fn fields_take_formats_and_leave_anything_else_as_typed() {
        let mut store = defined(&[("total", &["kind=number", "decimals=1", "suffix= raised"]), ("note", &[])]);
        store.set_many(&batch(&[("total", json!(1234567.891)), ("note", json!("{total}"))]), 1).unwrap();
        let fill = |words: &str| shown(&store, words);
        assert_eq!(fill("{total}"), "1234567.9 raised");
        assert_eq!(fill("{total:thousands}"), "1,234,567.9 raised");
        assert_eq!(fill("{total:decimals=0,thousands,prefix=€,suffix=}"), "€1,234,568");
        assert_eq!(fill("{total:money,prefix=$,suffix=}"), "$1,234,567.89");
        assert_eq!(fill("{note}"), "{total}", "a value's own braces are never filled");
        assert_eq!(fill("{note:prefix=(,suffix=)}"), "({total})");
        assert_eq!(fill("{nobody} {total:wrong} {a b!} {total"), " {total:wrong} {a b!} {total");
        let words = "Total: {total:decimals=0}";
        let found = fields(words);
        assert_eq!((found[0].start, found[0].end), (7, words.chars().count()));
        let spanish = snapshot(&store.entries, 1, Language::Spanish);
        assert_eq!(fill_words("{total:thousands}", Some(&spanish)), "1.234.567,9 raised");
        assert_eq!(fill_words("{total}", None), "");
        assert!(reads_any("x {TOTAL:money}", &HashSet::from([name_key("total")])));
        assert!(!reads_any("x {note}", &HashSet::from([name_key("total")])));
    }

    #[test]
    fn a_stale_value_shows_what_it_is_set_to_on_its_own() {
        let mut store = defined(&[("score", &["kind=number", "stale=2", "when_stale=text:Waiting"])]);
        store.set_many(&batch(&[("score", json!(3))]), 1000).unwrap();
        let start = Instant::now();
        let first = store.refresh(start, 1000, Language::English);
        assert_eq!(first.wake, Some(start + Duration::from_millis(2000)), "wakes when it goes stale");
        assert!(store.refresh(start + Duration::from_secs(1), 2999, Language::English).shown.is_none());
        let stale = store.refresh(start + Duration::from_secs(2), 3000, Language::English).shown.unwrap();
        assert_eq!(fill_words("{score}", Some(&stale)), "Waiting");
        // The same again counts as fresh.
        store.set_many(&batch(&[("score", json!(3))]), 4000).unwrap();
        let fresh = store.refresh(start + Duration::from_secs(4), 4000, Language::English).shown.unwrap();
        assert_eq!(fill_words("{score}", Some(&fresh)), "3");
        assert_eq!(stale.changes(&fresh), HashSet::from([name_key("score")]));
        // So does word from its source that it still holds, without it being set, or any change.
        let changes = store.at_change();
        assert!(!store.any_stale(5000) && store.any_stale(6000));
        store.still_holds(&["score".to_owned(), "gone".to_owned()], 5500);
        assert!(!store.any_stale(7000), "counted from when it was heard");
        assert_eq!(store.at_change(), changes);
        assert!(store.refresh(start + Duration::from_secs(7), 7000, Language::English).shown.is_none());
        store.still_holds(&["score".to_owned()], 5000);
        assert!(!store.any_stale(7000), "an older word takes nothing back");
        let status = store.entries[0].status(7000, Language::English, true);
        assert_eq!((&status["set_at"], &status["stale"]), (&json!(1000), &json!(false)), "set when it became 3");
        store.entries[0].definition.when_stale = WhenStale::Hide;
        store.changed();
        let hidden = store.refresh(start + Duration::from_secs(9), 9000, Language::English).shown.unwrap();
        assert_eq!(fill_words("[{score}]", Some(&hidden)), "[]");
    }

    #[test]
    fn changes_reach_the_screens_at_most_thirty_times_a_second_the_latest_each_time() {
        let mut store = defined(&[("score", &[])]);
        let start = Instant::now();
        let mut sent = Vec::new();
        let text = |shown: Shown| fill_words("{score}", Some(&shown));
        for n in 0..100_u32 {
            store.set_many(&batch(&[("score", json!(n.to_string()))]), u64::from(n)).unwrap();
            let at = start + Duration::from_millis(u64::from(n) * 10);
            sent.extend(store.refresh(at, u64::from(n), Language::English).shown.map(text));
        }
        sent.extend(store.refresh(start + Duration::from_millis(995), 99, Language::English).shown.map(text));
        assert!(sent.len() <= 31, "{} snapshots in a second", sent.len());
        assert_eq!(sent.first().map(String::as_str), Some("0"), "the first goes at once");
        assert_eq!(sent.last().map(String::as_str), Some("99"), "the last is never lost");
        // Unchanged: nothing sent, nothing saved.
        store.save_due(start, true, |_| {});
        store.set_many(&batch(&[("score", json!("99"))]), 200).unwrap();
        assert!(store.refresh(start + Duration::from_secs(5), 200, Language::English).shown.is_none());
        assert_eq!(store.save_due(start + Duration::from_secs(5), false, |_| panic!("unchanged")), None);
    }

    #[test]
    fn saves_are_spread_out() {
        let mut store = defined(&[("score", &[])]);
        let start = Instant::now();
        let mut written = Vec::new();
        let set = |store: &mut LiveValues, n: &str| store.set_many(&batch(&[("score", json!(n))]), 1).unwrap();
        set(&mut store, "1");
        store.save_due(start, false, |entries| written.push(entries.to_vec()));
        set(&mut store, "2");
        let soon = store.save_due(start + Duration::from_secs(1), false, |_| panic!("too soon"));
        assert_eq!(soon, Some(start + SAVE_EVERY));
        set(&mut store, "3");
        store.save_due(start + SAVE_EVERY, false, |entries| written.push(entries.to_vec()));
        set(&mut store, "4");
        store.save_due(start + SAVE_EVERY + Duration::from_millis(1), true, |entries| written.push(entries.to_vec()));
        let saved: Vec<String> = written
            .iter()
            .map(|entries| fill_words("{score}", Some(&snapshot(entries, 1, Language::English))))
            .collect();
        assert_eq!(saved, ["1", "3", "4"], "one at quit");
    }

    #[test]
    fn names_settings_and_kinds() {
        for name in ["Giving 2026", "Équipe-A_2", "Приношення", "献金", &"Å".repeat(40)] {
            assert!(LiveValue::valid_name(name), "{name}");
        }
        for name in ["", "Giving/Total", "Giving.Total", "Giving\nTotal", "½", &"Å".repeat(41)] {
            assert!(!LiveValue::valid_name(name), "{name}");
        }
        let store = defined(&[("ПРИНОШЕННЯ", &[])]);
        assert_eq!(store.find("приношення"), Some(0));
        assert_eq!(name_key("Οδυσσεύς"), name_key("ΟΔΥΣΣΕΎΣ"));
        let mut entry = Entry::new("x".into());
        let bad: [&[&str]; 8] = [
            &["kind=colour"],
            &["decimals=7"],
            &["prefix=123456789012345678901"],
            &["every=0"],
            &["pictures=a.b"],
            &["when_stale=maybe"],
            &["volume=3"],
            &["kind"],
        ];
        for settings in bad {
            let settings: Vec<String> = settings.iter().map(|s| (*s).to_owned()).collect();
            assert!(options(&mut entry.clone(), &settings, false).is_err(), "{settings:?}");
        }
        // What it holds must fit a new kind.
        entry.reading = ValueReading { data: Some(Datum::Text("Ann".into())), set_at: Some(1), ..Default::default() };
        assert!(options(&mut entry.clone(), &["kind=number".to_owned()], false).unwrap_err().contains("Clear"));
        assert!(options(&mut entry, &["name=y".to_owned()], false).is_err(), "a rename only in edit");
    }

    #[test]
    fn the_file_reads_back_and_a_broken_one_starts_empty() {
        let dir = crate::whole_file::tests::TestDir::new("live-values");
        let path = dir.0.join("live-values.json");
        let (empty, unread) = load_from(&path);
        assert!(empty.is_empty() && unread.is_none(), "a data folder from before live values");
        let mut store = scenes();
        let document =
            r#"{"testimonial": {"name": "Ann", "photo": "ann.jpg"}, "needs": [{"text": "a"}, {"text": "b"}]}"#;
        store.set_document(document, 5).unwrap();
        store.step("needs", 1, 6).unwrap();
        std::fs::write(&path, serde_json::to_vec(&store.entries).unwrap()).unwrap();
        let (loaded, unread) = load_from(&path);
        assert_eq!(loaded, store.entries);
        assert!(unread.is_none());
        let nil = br#"[{"definition": {"id": "00000000-0000-0000-0000-000000000000", "name": "x"}}]"#;
        for broken in [&b"{broken"[..], &nil[..]] {
            std::fs::write(&path, broken).unwrap();
            let (empty, unread) = load_from(&path);
            assert!(empty.is_empty() && unread.is_some());
        }
    }
}
