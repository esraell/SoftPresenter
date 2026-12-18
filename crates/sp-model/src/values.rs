//! Definitions and readings for text supplied while a show runs.

use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveValue {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub kind: ValueKind,
    #[serde(default)]
    pub format: NumberFormat,
    #[serde(default)]
    pub stale_after: Option<u32>,
    #[serde(default)]
    pub when_stale: WhenStale,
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
        }
    }

    pub fn valid_name(name: &str) -> bool {
        !name.is_empty()
            && name.chars().count() <= 40
            && name.chars().all(|c| c.is_alphabetic() || c.is_ascii_digit() || matches!(c, ' ' | '-' | '_'))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    #[default]
    Text,
    Number,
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

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ValueReading {
    pub current: Option<String>,
    /// Milliseconds since 1970, so the age of a saved reading survives a restart.
    pub set_at: Option<u64>,
}

impl ValueReading {
    pub fn stale_at(&self, value: &LiveValue) -> Option<u64> {
        self.set_at.zip(value.stale_after).map(|(set_at, seconds)| set_at.saturating_add(u64::from(seconds) * 1000))
    }

    pub fn stale(&self, value: &LiveValue, now: u64) -> bool {
        self.current.is_some() && self.stale_at(value).is_some_and(|at| at <= now)
    }
}
