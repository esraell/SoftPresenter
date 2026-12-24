//! What of the studio's gear is switched on at this computer: whether the desk or the switcher is
//! connected as the app starts, and whether the mixer's rules act.
//!
//! The gear's settings (names, camera rows, addresses) lie in the library's folder, which may be
//! synced to other computers. Nothing touches the gear by itself, so this is kept apart from them,
//! in a file of this computer's own beside them (`mixer-on-HASH.json`, with the hash
//! `mcp::this_computer` gives). On a computer where nobody switched it on it is off; and as no
//! computer writes another's file, one saving its settings late never switches off the gear of the
//! computer that runs the service.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::whole_file::{self, What};

/// What is on at this computer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Here {
    /// Connects as the app starts.
    pub connect: bool,
    /// The mixer's rules, and the steps of macros and slides, may act (the switcher has none).
    pub automations: bool,
}

/// This computer's file, beside the gear's `settings`.
fn file(settings: &Path, computer: &str) -> PathBuf {
    let stem = settings.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    settings.with_file_name(format!("{stem}-on-{computer}.json"))
}

/// What was switched on at `computer`; `None` when nobody has switched it on or off there, or
/// the system has no name for the computer to tell it by.
pub fn load(settings: &Path, computer: Option<&str>) -> Option<Here> {
    let text = std::fs::read_to_string(file(settings, computer?)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Keeps it, if it changed. On a computer that can't be told from others it holds until the app
/// quits. The error is a sentence.
pub fn keep(settings: &Path, what: What, computer: Option<&str>, here: Here) -> Result<(), String> {
    let Some(name) = computer else { return Ok(()) };
    if load(settings, computer) == Some(here) {
        return Ok(());
    }
    let bytes = serde_json::to_vec_pretty(&here).unwrap_or_default();
    whole_file::save_now(&file(settings, name), what, &bytes)
}
