//! Live value storage, formatting, and the clocks that spread out incoming writes and saves.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use sp_model::{LiveValue, Uuid, ValueKind, ValueReading, WhenStale};

use crate::i18n::{Language, t};

const SAVE_EVERY: Duration = Duration::from_secs(2);
const PAGE_SET_EVERY: Duration = Duration::from_nanos(1_000_000_000_u64.div_ceil(30));

pub type Shown = Arc<[(Uuid, String)]>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub definition: LiveValue,
    #[serde(default)]
    pub reading: ValueReading,
}

impl Entry {
    pub fn new(name: String) -> Self {
        Self { definition: LiveValue::new(name), reading: ValueReading::default() }
    }

    pub fn shown(&self, now: u64, language: Language) -> Option<String> {
        let current = self.reading.current.as_deref()?;
        let value = &self.definition;
        if self.reading.stale(value, now) {
            match &value.when_stale {
                WhenStale::KeepLast => {}
                WhenStale::Hide => return None,
                WhenStale::Show(text) => return Some(text.clone()),
            }
        }
        match value.kind {
            ValueKind::Text => Some(current.to_owned()),
            ValueKind::Number => {
                let format = &value.format;
                let number = finite_number(current)?;
                let shown =
                    crate::i18n::formatted_number(number, usize::from(format.decimals), format.grouping, language);
                Some(format!("{}{shown}{}", format.prefix, format.suffix))
            }
        }
    }

    pub fn validate_reading(&self, typed: &str) -> Result<(), String> {
        match self.definition.kind {
            ValueKind::Text if !valid_reading_text(typed) => Err(bad_text().to_owned()),
            ValueKind::Number if finite_number(typed).is_none() => {
                Err(t("live_values.bad_number", "Enter a finite number, such as 1520, -3.5 or 1e3.").to_owned())
            }
            _ => Ok(()),
        }
    }

    pub fn status(&self, now: u64, language: Language) -> serde_json::Value {
        let value = &self.definition;
        serde_json::json!({
            "name": value.name,
            "kind": value.kind,
            "shown": self.shown(now, language),
            "stale": self.reading.stale(value, now),
        })
    }
}

#[derive(Default)]
pub struct Store {
    pub entries: Vec<Entry>,
    shown: Shown,
    language: Option<Language>,
    stale_at: Option<u64>,
    changed: bool,
    save_pending: bool,
    last_save: Option<Instant>,
    page_sets: HashMap<Uuid, PageSet>,
}

struct PageSet {
    next: Instant,
    pending: Option<String>,
}

impl Store {
    pub fn find(&self, name: &str) -> Option<usize> {
        let key = name_key(name);
        self.entries.iter().position(|entry| name_key(&entry.definition.name) == key)
    }

    pub fn changed(&mut self) {
        self.changed = true;
        self.save_pending = true;
    }

    pub fn set(&mut self, at: usize, current: Option<String>, now: u64) -> bool {
        let entry = &mut self.entries[at];
        if entry.reading.current == current {
            return false;
        }
        let set_at = current.as_ref().map(|_| now);
        entry.reading = ValueReading { current, set_at };
        self.changed();
        true
    }

    /// Keep just the newest page reading during each interval, across all connected pages.
    pub fn set_from_page(&mut self, at: usize, current: String, now: Instant, timestamp: u64) {
        let id = self.entries[at].definition.id;
        if let Some(set) = self.page_sets.get_mut(&id)
            && now < set.next
        {
            set.pending = Some(current);
            return;
        }
        self.page_sets.remove(&id);
        if self.set(at, Some(current), timestamp) {
            self.page_sets.insert(id, PageSet { next: now + PAGE_SET_EVERY, pending: None });
        }
    }

    /// A later clear or edit wins over a reading waiting its turn.
    pub fn discard_pending(&mut self, id: Uuid) {
        if let Some(set) = self.page_sets.get_mut(&id) {
            set.pending = None;
        }
    }

    pub fn tick_page_sets(&mut self, now: Instant, timestamp: u64) -> Option<Instant> {
        let ready: Vec<_> = self.page_sets.extract_if(|_, set| set.next <= now).collect();
        for (id, set) in ready {
            if let Some(current) = set.pending
                && let Some(at) = self.entries.iter().position(|entry| entry.definition.id == id)
            {
                self.set_from_page(at, current, now, timestamp);
            }
        }
        self.page_sets.values().filter(|set| set.pending.is_some()).map(|set| set.next).min()
    }

    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// Returns a new screen snapshot only when the displayed text has changed. The separate
    /// status flag also covers renames and a reading becoming stale while keeping its text.
    pub fn refresh(&mut self, now: u64, language: Language) -> (bool, Option<Shown>, Option<Duration>) {
        let refresh = std::mem::take(&mut self.changed)
            || self.language != Some(language)
            || self.stale_at.is_some_and(|at| at <= now);
        let mut changed = None;
        if refresh {
            self.language = Some(language);
            self.stale_at = self
                .entries
                .iter()
                .filter_map(|entry| entry.reading.stale_at(&entry.definition))
                .filter(|at| *at > now)
                .min();
            let shown: Vec<_> = self
                .entries
                .iter()
                .filter_map(|entry| {
                    let text = entry.shown(now, language).filter(|text| !text.is_empty())?;
                    Some((entry.definition.id, text))
                })
                .collect();
            if self.shown.as_ref() != shown.as_slice() {
                self.shown = shown.into();
                changed = Some(self.shown.clone());
            }
        }
        (refresh, changed, self.stale_at.map(|at| Duration::from_millis(at - now)))
    }

    pub fn retry_save(&mut self) {
        self.save_pending = true;
    }

    pub fn finish_page_sets(&mut self, timestamp: u64) {
        for (id, set) in std::mem::take(&mut self.page_sets) {
            if let Some(current) = set.pending
                && let Some(at) = self.entries.iter().position(|entry| entry.definition.id == id)
            {
                self.set(at, Some(current), timestamp);
            }
        }
    }

    /// Sends a snapshot to the writer at most once in two seconds, or immediately at quit.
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

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| now.as_secs().saturating_mul(1000).saturating_add(u64::from(now.subsec_millis())))
}

pub fn is_set(args: &[String]) -> bool {
    matches!(args, [first, second, _, _, ..] if first.eq_ignore_ascii_case("value") && second.eq_ignore_ascii_case("set"))
}

fn name_key(name: &str) -> String {
    // Upper-case after lower-case gives both forms of Greek sigma the same key.
    name.to_lowercase().to_uppercase()
}

fn finite_number(text: &str) -> Option<f64> {
    text.parse::<f64>().ok().filter(|number| number.is_finite())
}

pub fn valid_reading_text(text: &str) -> bool {
    text.chars().count() <= 500 && text.split('\n').count() <= 10 && text.chars().all(|c| c == '\n' || !c.is_control())
}

pub fn bad_text() -> &'static str {
    t("live_values.bad_text", "Use up to 500 characters and 10 lines, with no control characters except line breaks.")
}

/// Apply settings to a copy so a bad setting leaves the entry as it was.
pub fn options(entry: &mut Entry, settings: &[String], rename: bool) -> Result<(), String> {
    let value = &mut entry.definition;
    for setting in settings {
        let bad = |words: &'static str| words.to_owned();
        let (key, typed) = setting
            .split_once('=')
            .ok_or_else(|| bad(t("live_values.bad_option", "Use key=value for each live value setting.")))?;
        match key.to_ascii_lowercase().as_str() {
            "name" if rename => value.name = typed.to_owned(),
            "kind" => {
                value.kind = match typed.to_ascii_lowercase().as_str() {
                    "text" => ValueKind::Text,
                    "number" => ValueKind::Number,
                    _ => return Err(bad(t("live_values.bad_kind", "Use kind=text or kind=number."))),
                }
            }
            "decimals" => {
                value.format.decimals = typed
                    .parse::<u8>()
                    .ok()
                    .filter(|n| *n <= 6)
                    .ok_or_else(|| bad(t("live_values.bad_decimals", "Use 0 to 6 decimal places.")))?
            }
            "grouping" => {
                value.format.grouping = match typed.to_ascii_lowercase().as_str() {
                    "on" => true,
                    "off" => false,
                    _ => return Err(bad(t("live_values.bad_grouping", "Use grouping=on or grouping=off."))),
                }
            }
            "prefix" if typed.chars().count() <= 20 => {
                value.format.prefix = typed.to_owned();
            }
            "suffix" if typed.chars().count() <= 20 => {
                value.format.suffix = typed.to_owned();
            }
            "prefix" | "suffix" => {
                return Err(bad(t("live_values.bad_affix", "Use up to 20 characters for the prefix or suffix.")));
            }
            "stale" => {
                value.stale_after = if typed.eq_ignore_ascii_case("off") {
                    None
                } else {
                    Some(typed.parse().map_err(|_| {
                        bad(t(
                            "live_values.bad_seconds",
                            "Enter the time before a value is stale in seconds, or use stale=off.",
                        ))
                    })?)
                };
            }
            "when_stale" => {
                value.when_stale = match typed {
                    "keep" => WhenStale::KeepLast,
                    "hide" => WhenStale::Hide,
                    _ => {
                        let wrong = || {
                            bad(t(
                                "live_values.bad_stale",
                                "Use when_stale=keep, when_stale=hide or when_stale=text: followed by up to 100 characters.",
                            ))
                        };
                        let words =
                            typed.strip_prefix("text:").filter(|text| text.chars().count() <= 100).ok_or_else(wrong)?;
                        WhenStale::Show(words.to_owned())
                    }
                }
            }
            _ => {
                return Err(crate::i18n::tf(
                    "live_values.unknown_option",
                    "Unknown live value setting: {key}.",
                    &[("key", key)],
                ));
            }
        }
    }
    if !LiveValue::valid_name(&value.name) {
        return Err(t(
            "live_values.bad_name",
            "Use 1 to 40 letters, digits, spaces, hyphens or underscores for the name.",
        )
        .to_owned());
    }
    if let Some(current) = entry.reading.current.as_deref() {
        entry.validate_reading(current)?;
    }
    Ok(())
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
            let format = &value.format;
            if !LiveValue::valid_name(&value.name)
                || !names.insert(name_key(&value.name))
                || value.id.is_nil()
                || !ids.insert(value.id)
                || format.decimals > 6
                || format.prefix.chars().count() > 20
                || format.suffix.chars().count() > 20
                || matches!(&value.when_stale, WhenStale::Show(text) if text.chars().count() > 100)
                || entry.reading.current.as_deref().is_some_and(|text| entry.validate_reading(text).is_err())
                || entry.reading.current.is_some() != entry.reading.set_at.is_some()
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
mod tests {
    use super::*;

    #[test]
    fn format_and_expiry() {
        let mut store = Store { entries: vec![Entry::new("Giving".to_owned())], ..Default::default() };
        let mut settings =
            ["kind=number", "decimals=2", "grouping=on", "prefix=€", "suffix= raised", "stale=2"].map(str::to_owned);
        options(&mut store.entries[0], &settings, false).unwrap();
        store.set(0, Some("13613.456".to_owned()), 1000);
        for (language, expected) in [
            (Language::English, "€13,613.46 raised"),
            (Language::Spanish, "€13.613,46 raised"),
            (Language::German, "€13.613,46 raised"),
            (Language::Russian, "€13\u{a0}613,46 raised"),
            (Language::Ukrainian, "€13\u{a0}613,46 raised"),
        ] {
            assert_eq!(store.entries[0].shown(2999, language).as_deref(), Some(expected));
            assert_eq!(store.entries[0].shown(3000, language).as_deref(), Some(expected), "keep last");
        }
        settings[2] = "grouping=off".to_owned();
        let entry = &mut store.entries[0];
        options(entry, &settings, false).unwrap();
        assert_eq!(entry.shown(2000, Language::Spanish).as_deref(), Some("€13613,46 raised"));
        entry.definition.when_stale = WhenStale::Hide;
        assert_eq!(store.refresh(2000, Language::English).2, Some(Duration::from_secs(1)));
        let (status_changed, shown, next) = store.refresh(3000, Language::English);
        assert!(status_changed && shown.unwrap().is_empty());
        assert_eq!(next, None);
        store.entries[0].definition.when_stale = WhenStale::Show("Waiting".to_owned());
        assert_eq!(store.entries[0].shown(3000, Language::English).as_deref(), Some("Waiting"));
        store.set(0, None, 3001);
        assert_eq!(store.entries[0].shown(3001, Language::English), None);
    }

    #[test]
    fn valid_names_and_readings() {
        for name in ["Giving 2026", "Équipe-A_2", "Приношення", "献金", &"Å".repeat(40)] {
            assert!(LiveValue::valid_name(name), "{name}");
        }
        for name in ["", "Giving/Total", "Giving\nTotal", "½", &"Å".repeat(41)] {
            assert!(!LiveValue::valid_name(name), "{name}");
        }
        let mut store = Store { entries: vec![Entry::new("ПРИНОШЕННЯ".to_owned())], ..Default::default() };
        assert_eq!(store.find("приношення"), Some(0));
        assert_eq!(name_key("Οδυσσεύς"), name_key("ΟΔΥΣΣΕΎΣ"));
        let entry = &mut store.entries[0];
        for text in [&"å".repeat(500), "1\n2\n3\n4\n5\n6\n7\n8\n9\n10"] {
            assert!(entry.validate_reading(text).is_ok(), "{text}");
        }
        for text in [&"å".repeat(501), "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n", "a\tb", "\u{0000}"] {
            assert!(entry.validate_reading(text).is_err(), "{text}");
        }
        entry.definition.kind = ValueKind::Number;
        for text in ["1520", "-3.5", "1e3"] {
            assert!(entry.validate_reading(text).is_ok(), "{text}");
        }
        for text in ["NaN", "inf", "-inf", "1e999", "", "12,000", "1 2"] {
            assert!(entry.validate_reading(text).is_err(), "{text}");
        }
    }

    #[test]
    fn unchanged_and_paced() {
        let mut store = Store { entries: vec![Entry::new("Score".to_owned())], ..Default::default() };
        let start = Instant::now();
        let mut written = Vec::new();
        store.set_from_page(0, "1".to_owned(), start, 100);
        assert!(store.refresh(100, Language::English).1.is_some());
        store.save_due(start, false, |entries| written.push(entries.to_vec()));
        for reading in ["2", "3", "4"] {
            store.set_from_page(0, reading.to_owned(), start + Duration::from_millis(5), 105);
        }
        assert_eq!(store.tick_page_sets(start + Duration::from_millis(5), 105), Some(start + PAGE_SET_EVERY));
        assert_eq!(store.entries[0].reading.current.as_deref(), Some("1"));
        store.tick_page_sets(start + PAGE_SET_EVERY, 134);
        assert_eq!(store.entries[0].reading.current.as_deref(), Some("4"));
        assert!(store.refresh(134, Language::English).1.is_some());
        assert_eq!(store.save_due(start + PAGE_SET_EVERY, false, |_| panic!("too soon")), Some(start + SAVE_EVERY));
        store.save_due(start + SAVE_EVERY, false, |entries| written.push(entries.to_vec()));
        assert!(!store.set(0, Some("4".to_owned()), 3000));
        assert_eq!(store.entries[0].reading.set_at, Some(134));
        assert!(store.refresh(3000, Language::English).1.is_none());
        assert_eq!(store.save_due(start + 2 * SAVE_EVERY, false, |_| panic!("unchanged")), None);
        store.set(0, Some("5".to_owned()), 3100);
        store.save_due(start + SAVE_EVERY + Duration::from_millis(1), true, |entries| written.push(entries.to_vec()));
        assert_eq!(
            written.iter().filter_map(|entries| entries[0].reading.current.as_deref()).collect::<Vec<_>>(),
            ["1", "4", "5"]
        );
    }

    #[test]
    fn values_file_compatibility() {
        let dir = crate::whole_file::tests::TestDir::new("live-values");
        let path = dir.0.join("live-values.json");
        let (empty, unread) = load_from(&path);
        assert!(empty.is_empty() && unread.is_none(), "a data folder from before live values");
        let mut entry = Entry::new("Speaker".to_owned());
        entry.reading = ValueReading { current: Some("Alex".to_owned()), set_at: Some(2468) };
        std::fs::write(&path, serde_json::to_vec(&[&entry]).unwrap()).unwrap();
        let (loaded, unread) = load_from(&path);
        assert_eq!(loaded, [entry]);
        assert!(unread.is_none());
        std::fs::write(&path, b"{broken").unwrap();
        let (empty, unread) = load_from(&path);
        assert!(empty.is_empty() && unread.is_some());
    }
}
