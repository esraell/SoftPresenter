//! A library a newer SoftPresenter used last.
//!
//! An older version may open a library a newer one used: going back a version is a church's
//! way out when a new one lets it down. But an older version knows fewer settings, and when it
//! saves a settings file it leaves out the ones it doesn't know (the newer one's video level,
//! its picture behind the slides, a camera in the media bin), so going forward again finds them
//! gone. So the first start of an older version on such a library copies the settings files
//! first, as they are, into a folder in the library ("Settings from SoftPresenter 0.9.0-dev.37",
//! then "… 2" for a later time), and the window says so once. Then it opens as usual. Nothing is
//! put back by itself.
//!
//! The version that used the library last is kept in it, in `.last-used-by`. Only a build with
//! a version of its own (a development build or a pre-release) reads or writes it: a build from
//! the source calls itself 0.9.0, which comes after every 0.9.0-dev.N, and would take every
//! development build for an older one. Not copied: songs and themes (saved only when they are
//! changed, and as many as the church has), and `remote/` (its password's hash, in a folder of
//! its own). A version from before this module neither writes the file nor copies anything.

use std::path::Path;
use std::sync::Mutex;

use crate::i18n::tf;
use crate::updates::{self, Version};

/// The file in the library that names the version that used it last.
pub const LAST_USED_BY: &str = ".last-used-by";

/// The start of the name of the folder the settings are copied to, before the newer version.
pub const COPIED_TO: &str = "Settings from SoftPresenter";

/// The settings files copied: the preferences, those read whole (`whole_file.rs`), and the
/// AI assistants', AirPlay's and Canva Sync's (none of them holds a secret).
const SETTINGS: [&str; 17] = [
    "preferences.json",
    "screens.json",
    "services.json",
    "libraries.json",
    "media.json",
    "media-scaling.json",
    "audio.json",
    "macros.json",
    "timers.json",
    "messages.json",
    "props.json",
    "stage-layouts.json",
    "bible-page.json",
    "bible-history.json",
    "ai-assistants.json",
    "mirror.json",
    "canva-sync.json",
];

/// What the window says once it opens: a warning when the settings were copied, trouble when
/// they couldn't be.
static NOTICE: Mutex<Option<Result<String, String>>> = Mutex::new(None);

/// What the window should say about going back a version, once.
pub fn take_notice() -> Option<Result<String, String>> {
    NOTICE.lock().ok()?.take()
}

/// At the start, before anything reads or saves the library: copies its settings aside when a
/// newer version used it last, and notes this version as the last. What was done, for the log.
pub fn at_start() -> Vec<String> {
    let Some(this) = updates::DEV_VERSION.or(updates::RELEASE_VERSION) else { return Vec::new() };
    let Some(folder) = crate::bible_store::data_dir() else { return Vec::new() };
    let (said, done) = check(&folder, this);
    if let Some(said) = said
        && let Ok(mut notice) = NOTICE.lock()
    {
        *notice = Some(said);
    }
    done
}

/// What a start of version `this` does in `folder`: what the window says, and what the log says.
fn check(folder: &Path, this: &str) -> (Option<Result<String, String>>, Vec<String>) {
    let (mut said, mut done) = (None, Vec::new());
    let Some(this_version) = Version::parse(this) else { return (said, done) };
    let note = folder.join(LAST_USED_BY);
    let last = std::fs::read_to_string(&note).unwrap_or_default();
    let last = last.trim();
    if last == this {
        return (said, done);
    }
    // A note that isn't a plain version (damaged, or not ours) is written again, and nothing
    // is copied.
    let plain = !last.is_empty()
        && last.len() <= 64
        && last.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-');
    if plain && Version::parse(last).is_some_and(|last| last > this_version) {
        said = Some(match copy_settings(folder, last) {
            Ok(copied) => {
                done.push(format!("SoftPresenter {last} used this library last; its settings were copied to {copied}"));
                Ok(tf(
                    "notices.went_back.copied",
                    "SoftPresenter {newer}, a newer version, used this library last. Its settings are copied to {folder} in the library, because this version leaves out settings it doesn't know when it saves.",
                    &[("newer", last), ("folder", copied.as_str())],
                ))
            }
            Err(error) => {
                done.push(format!(
                    "SoftPresenter {last} used this library last; its settings could not be copied: {error}"
                ));
                Err(tf(
                    "notices.went_back.not_copied",
                    "SoftPresenter {newer}, a newer version, used this library last, and its settings couldn't be copied ({error}). This version leaves out settings it doesn't know when it saves.",
                    &[("newer", last), ("error", error.as_str())],
                ))
            }
        });
    }
    // Through a file of its own renamed into place: a link put at the note is replaced, never
    // written through.
    let noted = std::fs::create_dir_all(folder)
        .and_then(|()| crate::whole_file::replace_note(&note, format!("{this}\n").as_bytes()));
    if let Err(e) = noted {
        done.push(format!("could not note {this} as the version that used this library last: {e}"));
    }
    (said, done)
}

/// Copies the settings files there are into a new folder in `folder` named for `newer`; the
/// folder's name.
fn copy_settings(folder: &Path, newer: &str) -> Result<String, String> {
    let name = format!("{COPIED_TO} {newer}");
    let copied = std::iter::once(name.clone())
        .chain((2..1000).map(|n| format!("{name} {n}")))
        .find(|name| std::fs::symlink_metadata(folder.join(name)).is_err())
        .ok_or_else(|| format!("{name} 999 is there already"))?;
    let to = folder.join(&copied);
    std::fs::create_dir(&to).map_err(|e| e.to_string())?;
    for file in SETTINGS {
        let from = folder.join(file);
        if std::fs::symlink_metadata(&from).is_ok_and(|meta| meta.is_file()) {
            std::fs::copy(&from, to.join(file)).map_err(|e| format!("{file}: {e}"))?;
        }
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = crate::test_folder::folder().join(format!("sp-went-back-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn noted(folder: &Path) -> String {
        std::fs::read_to_string(folder.join(LAST_USED_BY)).unwrap()
    }

    /// The names in `folder`, sorted.
    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(folder)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn a_first_start_or_a_newer_version_only_notes_itself() {
        let folder = temp("forward");
        std::fs::write(folder.join("preferences.json"), "{}").unwrap();
        assert_eq!(check(&folder, "0.9.0-dev.36"), (None, Vec::new()));
        assert_eq!(noted(&folder), "0.9.0-dev.36\n");
        assert_eq!(check(&folder, "0.9.0-dev.37"), (None, Vec::new()), "going forward copies nothing");
        assert_eq!(noted(&folder), "0.9.0-dev.37\n");
        assert_eq!(check(&folder, "0.9.0-dev.37"), (None, Vec::new()), "the same version again");
        assert_eq!(names(&folder), [LAST_USED_BY, "preferences.json"]);
        // A library not made yet is made, to hold the note.
        let fresh = temp("fresh").join("SoftPresenter");
        assert_eq!(check(&fresh, "0.9.0-dev.36"), (None, Vec::new()));
        assert_eq!(noted(&fresh), "0.9.0-dev.36\n");
    }

    #[test]
    fn an_older_version_copies_the_settings_before_it_opens_them() {
        let folder = temp("back");
        for file in ["preferences.json", "media.json", "stage-layouts.json", "mirror.json", "canva-test-sign-in.json"] {
            std::fs::write(folder.join(file), format!("{{\"file\":\"{file}\"}}")).unwrap();
        }
        std::fs::create_dir_all(folder.join("remote")).unwrap();
        std::fs::write(folder.join("remote/settings.json"), "{\"password\":\"hash\"}").unwrap();
        std::fs::create_dir_all(folder.join("Songs")).unwrap();
        std::fs::write(folder.join("Songs/a.sppres"), "{}").unwrap();
        std::fs::write(folder.join(LAST_USED_BY), "0.9.0-dev.37\n").unwrap();

        let (said, done) = check(&folder, "0.9.0-dev.36");
        let copied = folder.join("Settings from SoftPresenter 0.9.0-dev.37");
        let said = said.expect("the window says so").expect("copied");
        assert!(said.contains("0.9.0-dev.37") && said.contains("Settings from SoftPresenter 0.9.0-dev.37"), "{said}");
        assert_eq!(done.len(), 1, "{done:?}");
        // The settings files, as they were; not a test copy's sign-in, nor Remote Control's
        // folder, nor the songs.
        assert_eq!(names(&copied), ["media.json", "mirror.json", "preferences.json", "stage-layouts.json"]);
        for file in names(&copied) {
            assert_eq!(std::fs::read(copied.join(&file)).unwrap(), std::fs::read(folder.join(&file)).unwrap());
        }
        assert_eq!(noted(&folder), "0.9.0-dev.36\n");

        // Started again, the older version copies nothing more and says nothing.
        assert_eq!(check(&folder, "0.9.0-dev.36"), (None, Vec::new()));
        // Forward, then back again: copied again, beside the first copy.
        assert_eq!(check(&folder, "0.9.0-dev.37"), (None, Vec::new()));
        let (said, _) = check(&folder, "0.9.0-dev.36");
        assert!(said.is_some_and(|said| said.is_ok_and(|said| said.contains("0.9.0-dev.37 2"))));
        assert!(folder.join("Settings from SoftPresenter 0.9.0-dev.37 2/media.json").is_file());
        // A pre-release after the release it leads to is older too.
        std::fs::write(folder.join(LAST_USED_BY), "0.9.0\n").unwrap();
        assert!(check(&folder, "0.9.0-dev.40").0.is_some());
    }

    #[test]
    fn a_note_that_is_not_a_plain_version_is_written_again() {
        let folder = temp("damaged");
        std::fs::write(folder.join("preferences.json"), "{}").unwrap();
        for note in ["", "\0\0\0", "not a version", "9.9.9+/../../x", "99.0.0-dev.1/x"] {
            std::fs::write(folder.join(LAST_USED_BY), note).unwrap();
            assert_eq!(check(&folder, "0.9.0-dev.36"), (None, Vec::new()), "{note:?}");
            assert_eq!(noted(&folder), "0.9.0-dev.36\n");
        }
        assert_eq!(names(&folder), [LAST_USED_BY, "preferences.json"], "nothing copied");
    }

    #[test]
    fn settings_that_cannot_be_copied_are_told_as_trouble() {
        let folder = temp("not-copied");
        std::fs::write(folder.join("preferences.json"), "{}").unwrap();
        std::fs::write(folder.join(LAST_USED_BY), "0.9.0-dev.37").unwrap();
        // Every name the copy could take is taken.
        std::fs::write(folder.join("Settings from SoftPresenter 0.9.0-dev.37"), "").unwrap();
        for n in 2..1000 {
            std::fs::write(folder.join(format!("Settings from SoftPresenter 0.9.0-dev.37 {n}")), "").unwrap();
        }
        let (said, done) = check(&folder, "0.9.0-dev.36");
        let said = said.expect("the window says so").expect_err("not copied");
        assert!(said.contains("0.9.0-dev.37") && said.contains("999"), "{said}");
        assert!(done[0].contains("could not be copied"), "{done:?}");
        assert_eq!(noted(&folder), "0.9.0-dev.36\n", "told once: the next start says nothing");
    }
}
