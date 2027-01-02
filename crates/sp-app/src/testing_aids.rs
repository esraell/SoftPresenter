//! The testing switches (`SOFTPRESENTER_*` environment variables, listed in AGENTS.md) and
//! which copies honour them.
//!
//! A switch that makes the app misbehave on purpose (the screens giving up pictures, NDI losing
//! them, a slow disk), acts by itself (drops files, chooses menu items, puts a slide on screen,
//! quits), hides or fakes hardware, or points the app at a test server, works only in a **test
//! copy**: one started with a data folder of its own (`SOFTPRESENTER_DATA`). Left set on a
//! church's computer (Windows keeps a variable set with `setx` for good), it does nothing there,
//! so it can't quietly drop pictures in a service. The ones that only show a view for a picture
//! work in a test copy or a run that saves a picture (`--capture-home`). A few work in any copy:
//! the switches that make a copy a test copy, what only the tests and the build read, and the
//! tester's switches that only log more or choose between two ways that both work (meant for a
//! tester's own computer, with no new build).
//!
//! Every switch set is named in the log once, as the app starts, with those a copy that isn't a
//! test copy leaves alone (`said_at_start`). A test (`every_switch_is_sorted`) reads the source
//! of every crate and fails on a switch that isn't in one of the lists below, or on one that
//! works only in a test copy and is read without its gate.
//!
//! The other crates can't reach this one: each asks the same of `SOFTPRESENTER_DATA` itself
//! (each crate's own `testing_aid`: sp-render's, sp-video's, sp-ndi's, sp-decklink's and the
//! screen mirroring helper's, a program of its own that has the app's environment).

use std::ffi::OsString;
use std::sync::OnceLock;

/// The switches honoured only in a test copy.
pub const TEST_COPY_ONLY: &[&str] = &[
    // The screens and the graphics, made to fail.
    "SOFTPRESENTER_GPU_TOO_SLOW",
    "SOFTPRESENTER_FADE_IN_SOFTWARE",
    "SOFTPRESENTER_CLOCK_SECONDS",
    "SOFTPRESENTER_NDI_FOUND",
    "SOFTPRESENTER_NDI_LOSE",
    "SOFTPRESENTER_NDI_NEVER_BACK",
    "SOFTPRESENTER_NDI_SAMPLE",
    "SOFTPRESENTER_SLOW_PRESENT",
    "SOFTPRESENTER_SLOW_SET_UP",
    "SOFTPRESENTER_HOLD_WINDOW_PICTURE",
    "SOFTPRESENTER_HOLD_WINDOW_PICTURES_UNTIL",
    "SOFTPRESENTER_FAIL_WINDOW_PICTURES_UNTIL",
    "SOFTPRESENTER_PREVIEW_BUSY",
    "SOFTPRESENTER_WINDOW_NOT_SHOWN",
    "SOFTPRESENTER_WINDOW_UNSYNCED",
    "SOFTPRESENTER_PLANES_REFUSE",
    "SOFTPRESENTER_WINDOW_PICTURE_LATE",
    "SOFTPRESENTER_LATE_FENCE",
    "SOFTPRESENTER_SLOW_WINDOW_PICTURES",
    "SOFTPRESENTER_LONE_PICTURE",
    "SOFTPRESENTER_OUTPUT_ROOM",
    "SOFTPRESENTER_OUTPUT_PANIC",
    "SOFTPRESENTER_LOSE_GPU",
    "SOFTPRESENTER_SURFACE_RACE",
    "SOFTPRESENTER_SHADER_FAILS",
    "SOFTPRESENTER_EARLY_ON_PROCESSOR",
    "SOFTPRESENTER_PAINTERS_TOGETHER",
    // Read by the copy of the graphics library's OpenGL layer (`third_party/wgpu-hal`).
    "SOFTPRESENTER_SLOW_GL_PIPELINES",
    "SOFTPRESENTER_UNCOVER_EVERY",
    // Made slow, or made to go wrong.
    "SOFTPRESENTER_SLOW_PAGES",
    "SOFTPRESENTER_SHORT_PICTURES",
    "SOFTPRESENTER_SLOW_PICTURES",
    "SOFTPRESENTER_SLOW_PICTURES_UNTIL",
    "SOFTPRESENTER_SLOW_FULL_PICTURES",
    "SOFTPRESENTER_PICTURES_TOGETHER",
    "SOFTPRESENTER_SLOW_FILES",
    "SOFTPRESENTER_SONGBOOK_FILE",
    "SOFTPRESENTER_SLOW_SONGS",
    "SOFTPRESENTER_LARGEST_SONG",
    "SOFTPRESENTER_SLOW_REPLIES",
    "SOFTPRESENTER_SLOW_WRITES",
    "SOFTPRESENTER_TRASH_REFUSES",
    "SOFTPRESENTER_STANDS_STILL",
    "SOFTPRESENTER_SLOW_DRAWING",
    "SOFTPRESENTER_END_BADLY",
    "SOFTPRESENTER_LETTING_GO_HANGS",
    "SOFTPRESENTER_LETTING_GO_LATE",
    "SOFTPRESENTER_NO_TASKKILL",
    "SOFTPRESENTER_ROOM_HOLD_GATE",
    "SOFTPRESENTER_VIDEO_OPEN_SLOW",
    "SOFTPRESENTER_VIDEO_WAIT",
    "SOFTPRESENTER_VIDEO_BEHIND",
    "SOFTPRESENTER_SYSTEM_SAYS_PLAYS",
    "SOFTPRESENTER_DECODE_SPEED",
    "SOFTPRESENTER_AUDIO_OPEN_SLOW",
    "SOFTPRESENTER_FIND_SONGS_SLOW",
    "SOFTPRESENTER_SONGBOOK_LOOK_UNTIL",
    "SOFTPRESENTER_LIBRARY_LOOK",
    "SOFTPRESENTER_FIND_SONGS_FAIL",
    "SOFTPRESENTER_FIND_SONGS_CLOUD",
    // Acting by themselves: quitting, resizing, pressing, dropping, choosing, showing.
    "SOFTPRESENTER_TERMINATE_AFTER",
    "SOFTPRESENTER_END_SESSION_WHEN",
    "SOFTPRESENTER_STOP_DRAWING_AFTER",
    "SOFTPRESENTER_RESIZE_AID",
    "SOFTPRESENTER_SCREEN_RESIZE_AID",
    "SOFTPRESENTER_CLOSE_BUTTON_PLAY",
    "SOFTPRESENTER_CLOSE_BUTTON_IN_WINDOWS",
    "SOFTPRESENTER_STRESS",
    "SOFTPRESENTER_GO_LIVE",
    "SOFTPRESENTER_GO_LIVE_MEDIA",
    "SOFTPRESENTER_SETUP",
    "SOFTPRESENTER_OPEN_DIALOG",
    "SOFTPRESENTER_DROP",
    "SOFTPRESENTER_IMPORT_FILES",
    "SOFTPRESENTER_IMPORT_PANIC",
    "SOFTPRESENTER_DROP_AT",
    "SOFTPRESENTER_HOVER",
    "SOFTPRESENTER_MENU",
    "SOFTPRESENTER_EDIT",
    "SOFTPRESENTER_NOTICES",
    "SOFTPRESENTER_FIND_RETURN",
    "SOFTPRESENTER_FIND_DRAG",
    "SOFTPRESENTER_POINTER_DRAG",
    "SOFTPRESENTER_MACRO_STEPS",
    "SOFTPRESENTER_TAB_SCROLL",
    "SOFTPRESENTER_INSPECTOR_SCROLL",
    "SOFTPRESENTER_WINDOW_SIZE",
    "SOFTPRESENTER_HOME_ON_TOP",
    "SOFTPRESENTER_SCREENS_FILL",
    "SOFTPRESENTER_SCREENS_ON_TOP",
    "SOFTPRESENTER_SCREEN_PACE",
    "SOFTPRESENTER_NDI",
    "SOFTPRESENTER_KEEP_AWAKE",
    "SOFTPRESENTER_LOG_KEYS",
    "SOFTPRESENTER_SWEEP",
    "SOFTPRESENTER_WORDS_TYPED",
    "SOFTPRESENTER_TYPING_IN",
    "SOFTPRESENTER_ROOM_ATTACH",
    "SOFTPRESENTER_REFERENCE_TYPED",
    "SOFTPRESENTER_OPEN_ITEM_WHEN",
    "SOFTPRESENTER_CLICK_WHEN",
    "SOFTPRESENTER_PUT_WHEN",
    "SOFTPRESENTER_CHAIN_LIMIT",
    "SOFTPRESENTER_STATUS_WINDOW",
    "SOFTPRESENTER_WORDS_DONE_WHEN",
    "SOFTPRESENTER_MOVE_OFFER",
    "SOFTPRESENTER_READY_SHOW",
    // Hardware hidden or made up.
    "SOFTPRESENTER_OTHER_DRIVE",
    "SOFTPRESENTER_HIDE_NDI",
    "SOFTPRESENTER_HIDE_FFMPEG",
    "SOFTPRESENTER_FFMPEG_KILLED",
    "SOFTPRESENTER_FFMPEG_KILLED_UNTIL",
    "SOFTPRESENTER_NO_AV1",
    "SOFTPRESENTER_PRETEND_NDI",
    "SOFTPRESENTER_HIDE_DECKLINK",
    "SOFTPRESENTER_PRETEND_CAPTURE",
    "SOFTPRESENTER_CAPTURE_ALLOW",
    "SOFTPRESENTER_PRETEND_STREAMDECK",
    "SOFTPRESENTER_STREAMDECK_ALLOW",
    "SOFTPRESENTER_PRETEND_DECKLINK",
    "SOFTPRESENTER_PRETEND_DECKLINK_STALL",
    "SOFTPRESENTER_HIDE_PICTURE_APPS",
    "SOFTPRESENTER_PRETEND_PICTURE_APPS",
    "SOFTPRESENTER_ONLY_PICTURE_APP",
    // Counting what is kept in memory.
    "SOFTPRESENTER_COUNT_PLAYERS",
    "SOFTPRESENTER_COUNT_AUTORELEASED",
    // Test servers and stand-ins for what the computer or a service says.
    "SOFTPRESENTER_BIBLE_URL",
    "SOFTPRESENTER_CATALOG_URL",
    "SOFTPRESENTER_CATALOG_OFFERED",
    "SOFTPRESENTER_SONGBOOK_URL",
    "SOFTPRESENTER_RELEASES_URL",
    "SOFTPRESENTER_VOXLIVE_API",
    "SOFTPRESENTER_TIMELYCHURCH_URL",
    "SOFTPRESENTER_TIMELYCHURCH_SHOW",
    "SOFTPRESENTER_CANVA_API",
    "SOFTPRESENTER_CANVA_BROWSER",
    "SOFTPRESENTER_FFMPEG_FETCH_URL",
    "SOFTPRESENTER_APPLICATIONS",
    "SOFTPRESENTER_FFMPEG_FETCH_EXPECT",
    "SOFTPRESENTER_REPORTS_TEST_URL",
    "SOFTPRESENTER_REQUEST_TEST_URL",
    "SOFTPRESENTER_NDI_SDK_URL",
    "SOFTPRESENTER_WEB_TEST_HOSTS",
    "SOFTPRESENTER_WEB_TEST_CERTIFICATE",
    "SOFTPRESENTER_NDI_FETCH_BY_ITSELF",
    "SOFTPRESENTER_REGION",
    "SOFTPRESENTER_SAFETY_SHOW",
    "SOFTPRESENTER_UPDATES_SHOW",
    "SOFTPRESENTER_UPDATES_AGREE",
    // The question that chooses Full control for AI assistants, answered as the copy starts (in a
    // build with debug assertions only: `mcp::pane`).
    "SOFTPRESENTER_FULL_CONTROL_TEST",
    // How long an AI assistant's question in the window is good for (`mcp::confirm`).
    "SOFTPRESENTER_CONFIRM_SECONDS",
    // The computer a kept choice of Full control is tied to, in place of the system's id for it
    // (`mcp::this_computer`): a second computer, in a test.
    "SOFTPRESENTER_COMPUTER_TEST",
    "SOFTPRESENTER_END_LOOK",
    "SOFTPRESENTER_KEYS_F_ROWS",
    // The screen mirroring helper's (taken out of its environment outside a test copy).
    "SOFTPRESENTER_MIRROR_PORT",
    "SOFTPRESENTER_MIRROR_HELPER",
    "SOFTPRESENTER_MIRROR_MODEL",
    "SOFTPRESENTER_MIRROR_ANNOUNCE",
    "SOFTPRESENTER_MIRROR_H264_ONLY",
];

/// The switches for a picture: honoured in a test copy, or in a run that saves a picture
/// (`--capture-home`). Those not starting `SOFTPRESENTER_CAPTURE` are read only in that run's
/// own steps (`main.rs`).
pub const CAPTURE: &[&str] = &[
    "SOFTPRESENTER_CAPTURE_AFTER",
    "SOFTPRESENTER_CAPTURE_AIRPLAY",
    "SOFTPRESENTER_CAPTURE_BIBLE",
    "SOFTPRESENTER_CAPTURE_BUILD",
    "SOFTPRESENTER_CAPTURE_CHOOSER",
    "SOFTPRESENTER_CAPTURE_EDITOR",
    "SOFTPRESENTER_CAPTURE_FONT_MENU",
    "SOFTPRESENTER_CAPTURE_HIDE_WORDS",
    "SOFTPRESENTER_CAPTURE_KEYS",
    "SOFTPRESENTER_CAPTURE_KIND",
    "SOFTPRESENTER_CAPTURE_MEDIA",
    "SOFTPRESENTER_CAPTURE_MEDIA_ITEM_MENU",
    "SOFTPRESENTER_CAPTURE_MEDIA_MENU",
    "SOFTPRESENTER_CAPTURE_MEDIA_PLAYLIST",
    "SOFTPRESENTER_CAPTURE_NDI",
    "SOFTPRESENTER_CAPTURE_NOTICES",
    "SOFTPRESENTER_CAPTURE_OUTPUT",
    "SOFTPRESENTER_CAPTURE_OUTPUT_AFTER",
    "SOFTPRESENTER_CAPTURE_OUTPUT_STAGE",
    "SOFTPRESENTER_CAPTURE_OUTPUT_WHEN",
    "SOFTPRESENTER_CAPTURE_PICTURE",
    "SOFTPRESENTER_CAPTURE_PREFERENCES",
    "SOFTPRESENTER_CAPTURE_SELECT",
    "SOFTPRESENTER_CAPTURE_SETTINGS",
    "SOFTPRESENTER_CAPTURE_SHAPE",
    "SOFTPRESENTER_CAPTURE_SHAPE_MENU",
    "SOFTPRESENTER_CAPTURE_SIZE",
    "SOFTPRESENTER_CAPTURE_SLIDE",
    "SOFTPRESENTER_CAPTURE_STAGE_LAYOUTS",
    "SOFTPRESENTER_CAPTURE_STEP",
    "SOFTPRESENTER_CAPTURE_THEMES",
    "SOFTPRESENTER_CAPTURE_VIDEO",
    "SOFTPRESENTER_CAPTURE_VIDEO_CONTROLS",
    "SOFTPRESENTER_ANNOUNCE",
    "SOFTPRESENTER_ARRANGE",
    "SOFTPRESENTER_BIBLE_GO_LIVE",
    "SOFTPRESENTER_BIBLE_LOOKUP",
    "SOFTPRESENTER_BIBLE_OPTIONS",
    "SOFTPRESENTER_BIBLE_TYPING",
    "SOFTPRESENTER_EDIT_GRID",
    "SOFTPRESENTER_EDIT_ZOOM",
    "SOFTPRESENTER_FREE_SONGBOOKS",
    "SOFTPRESENTER_INSPECTOR_PANEL",
    "SOFTPRESENTER_INSPECTOR_TAB",
    "SOFTPRESENTER_LIBRARY",
    "SOFTPRESENTER_LIVE_TAB",
    "SOFTPRESENTER_LOOK_AT",
    "SOFTPRESENTER_NDI_DEMO",
    "SOFTPRESENTER_NEW_SONG",
    "SOFTPRESENTER_OPEN_ITEM",
    "SOFTPRESENTER_PICK",
    "SOFTPRESENTER_PLAYLIST",
    "SOFTPRESENTER_PREVIEW",
    "SOFTPRESENTER_REDUCE_MOTION",
    "SOFTPRESENTER_REFLOW",
    "SOFTPRESENTER_RENAME",
    "SOFTPRESENTER_SEARCH",
    "SOFTPRESENTER_SLIDE_VIEW",
    "SOFTPRESENTER_START_TIMER",
];

/// The switches honoured in any copy.
pub const ANY_COPY: &[&str] = &[
    // What makes a copy a test copy, and where it meets `sp`.
    "SOFTPRESENTER_DATA",
    "SOFTPRESENTER_QUIET",
    "SOFTPRESENTER_CONTROL_SOCKET",
    // The start of every capture switch's name, which the checks for a test copy look for.
    "SOFTPRESENTER_CAPTURE",
    // The computer's language, stood in for: nothing but the words change.
    "SOFTPRESENTER_LANGUAGE",
    // Point a test copy away from the owner's folders and apps; read only by a test copy already.
    "SOFTPRESENTER_FIND_SONGS_HOME",
    "SOFTPRESENTER_ASSISTANTS_HOME",
    // Read when the program is built, not when it runs.
    "SOFTPRESENTER_DEV_VERSION",
    "SOFTPRESENTER_RELEASE_VERSION",
    "SOFTPRESENTER_UPDATE_TEST_KEYS",
    "SOFTPRESENTER_GIT_COMMIT",
    // Read only by the tests and the tools, never by the app.
    "SOFTPRESENTER_E2E",
    "SOFTPRESENTER_E2E_APP",
    "SOFTPRESENTER_E2E_CRASH",
    "SOFTPRESENTER_E2E_FOLDER",
    "SOFTPRESENTER_E2E_ONE_WINDOW_SHOWN",
    "SOFTPRESENTER_E2E_REQUIRE_GL",
    "SOFTPRESENTER_JUDGE_SPEED",
    "SOFTPRESENTER_KEEP_SONGBOOK",
    "SOFTPRESENTER_TEST_ROOT",
    "SOFTPRESENTER_TEST_FFMPEG",
    "SOFTPRESENTER_TEST_NO_CLIPBOARD",
    "SOFTPRESENTER_DAMAGED_FILMS",
    "SOFTPRESENTER_REQUEST_LIVE",
    "SOFTPRESENTER_NDI_WATCH",
    "SOFTPRESENTER_SQLITE_FILES",
    "SOFTPRESENTER_SONGBOOK_FILES",
    "SOFTPRESENTER_SONGBOOK_DUMP",
    "SOFTPRESENTER_FADE_PICTURES",
    "SOFTPRESENTER_AUDIO_MATRIX",
    "SOFTPRESENTER_LANGUAGE_LACKS",
    "SOFTPRESENTER_NDI_MAC_PACKAGE",
    "SOFTPRESENTER_NDI_MAC_LIBRARY",
    "SOFTPRESENTER_MIRROR_CLIP",
    "SOFTPRESENTER_MIRROR_CLIP_FPS",
    "SOFTPRESENTER_MIRROR_PICTURES",
    "SOFTPRESENTER_MIRROR_SEND_TO",
    "SOFTPRESENTER_MIRROR_SEND_SECONDS",
    "SOFTPRESENTER_MIRROR_SEND_FPS",
    "SOFTPRESENTER_MIRROR_SEND_SKEW",
    "SOFTPRESENTER_MIRROR_SEND_SOUND",
    "SOFTPRESENTER_MIRROR_SEND_AHEAD",
    "SOFTPRESENTER_FONT_COPIES",
    // Handed by the app to a program it starts (NDI's installer on Windows), never read from
    // the app's own environment.
    "SOFTPRESENTER_NDI_FILE",
    // A tester's, on a computer with no new build: more in the log, or one of two ways that
    // both work, or what is off until it has been tried on real machines (Remote Control's
    // announcement on the network).
    "SOFTPRESENTER_REMOTE_ANNOUNCE",
    "SOFTPRESENTER_LOG_REPAINTS",
    "SOFTPRESENTER_HELD_PASSES",
    "SOFTPRESENTER_FADE_CACHE",
    "SOFTPRESENTER_MEDIA_PASS",
    "SOFTPRESENTER_SONG_PACK",
    "SOFTPRESENTER_WINDOW_WAITS",
    "SOFTPRESENTER_GPU_MEMORY",
    "SOFTPRESENTER_PLANES",
    "SOFTPRESENTER_SLIDE_PAINTER",
    "SOFTPRESENTER_VIDEO_RGBA",
    "SOFTPRESENTER_VIDEO_COPY",
    // `off` here; a decoder it names (which may be made to fail) only in a test copy, asked by
    // sp-video's `linux_decoder::switch_of` itself.
    "SOFTPRESENTER_VIDEO_HWACCEL",
    "SOFTPRESENTER_VIDEO_PLANES",
    "SOFTPRESENTER_DIALOG_OWNED",
    "SOFTPRESENTER_TRACE_CLI",
    "SOFTPRESENTER_TRACE_LIVE",
    "SOFTPRESENTER_TRACE_GPU",
    "SOFTPRESENTER_TRACE_PREVIEW",
    "SOFTPRESENTER_TRACE_SYNC",
    "SOFTPRESENTER_TRACE_WEB",
    "SOFTPRESENTER_TRACE_MIXER",
];

/// Whether a copy with these variables is a test copy: one with a data folder of its own.
pub fn is_test_copy(var: impl Fn(&str) -> Option<OsString>) -> bool {
    var("SOFTPRESENTER_DATA").is_some_and(|data| !data.is_empty())
}

/// Whether this copy is a test copy (`SOFTPRESENTER_DATA` set), asked once.
pub fn test_copy() -> bool {
    static TEST_COPY: OnceLock<bool> = OnceLock::new();
    *TEST_COPY.get_or_init(|| is_test_copy(|name| std::env::var_os(name)))
}

/// Whether this run saves a picture and quits (`--capture-home`), asked once.
fn capture_run() -> bool {
    static CAPTURE_RUN: OnceLock<bool> = OnceLock::new();
    *CAPTURE_RUN.get_or_init(|| std::env::args_os().any(|word| word == "--capture-home"))
}

/// A switch that works only in a test copy, as set; nothing in any other copy.
pub fn var(name: &str) -> Option<String> {
    debug_assert!(TEST_COPY_ONLY.contains(&name), "{name} is not a test copy's switch");
    if test_copy() { std::env::var(name).ok() } else { None }
}

/// The same, as the system has it (a path).
pub fn var_os(name: &str) -> Option<OsString> {
    debug_assert!(TEST_COPY_ONLY.contains(&name), "{name} is not a test copy's switch");
    if test_copy() { std::env::var_os(name) } else { None }
}

/// Whether a switch that works only in a test copy is set there.
pub fn set(name: &str) -> bool {
    var_os(name).is_some()
}

/// A switch for a picture, as set, in a test copy or a run that saves a picture; nothing in any
/// other copy.
pub fn capture_var(name: &str) -> Option<String> {
    debug_assert!(CAPTURE.contains(&name), "{name} is not a capture switch");
    if test_copy() || capture_run() { std::env::var(name).ok() } else { None }
}

/// A switch honoured in any copy, as set.
pub fn any_copy_var(name: &str) -> Option<String> {
    debug_assert!(ANY_COPY.contains(&name), "{name} is not a switch for any copy");
    std::env::var(name).ok()
}

/// Whether a switch for a picture is set, where it is honoured.
pub fn capture_set(name: &str) -> bool {
    debug_assert!(CAPTURE.contains(&name), "{name} is not a capture switch");
    (test_copy() || capture_run()) && std::env::var_os(name).is_some()
}

/// What the log says, as the app starts, of the switches set (`names`, in any order): each by
/// name, in order, with those this copy leaves alone apart, and any name this version doesn't
/// know. Nothing when none is set. Only names:
/// a switch's value may be a path, and the log keeps no more than it must.
pub fn said_at_start(names: &[String], test_copy: bool, capture_run: bool) -> Option<String> {
    let mut names: Vec<&str> =
        names.iter().map(String::as_str).filter(|name| name.starts_with("SOFTPRESENTER_")).collect();
    if names.is_empty() {
        return None;
    }
    names.sort_unstable();
    names.dedup();
    let left_alone = |name: &&str| {
        (!test_copy && TEST_COPY_ONLY.contains(name)) || (!test_copy && !capture_run && CAPTURE.contains(name))
    };
    let known = |name: &&str| [TEST_COPY_ONLY, CAPTURE, ANY_COPY].iter().any(|list| list.contains(name));
    let (known, unknown): (Vec<&str>, Vec<&str>) = names.into_iter().partition(known);
    let (ignored, honoured): (Vec<&str>, Vec<&str>) = known.into_iter().partition(left_alone);
    let honoured = if honoured.is_empty() { "none honoured".to_owned() } else { honoured.join(", ") };
    let mut said = format!("Testing switches set: {honoured}");
    if !ignored.is_empty() {
        said.push_str(&format!(
            "; left alone, as this isn't a test copy (no SOFTPRESENTER_DATA): {}",
            ignored.join(", ")
        ));
    }
    // A name mistyped, or a switch an older or newer version had: it does nothing.
    if !unknown.is_empty() {
        said.push_str(&format!("; not switches this version knows: {}", unknown.join(", ")));
    }
    Some(said)
}

/// Says in the log, once, which switches are set, and which of them this copy leaves alone.
pub fn log_at_start() {
    let names: Vec<String> = std::env::vars_os().map(|(name, _)| name.to_string_lossy().into_owned()).collect();
    if let Some(said) = said_at_start(&names, test_copy(), capture_run()) {
        crate::applog::event("testing", &said);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

    /// The `.rs` files under a folder, at any depth.
    fn rust_files(folder: &Path, found: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                rust_files(&path, found);
            } else if path.extension().is_some_and(|ending| ending == "rs") {
                found.push(path);
            }
        }
    }

    /// Every `SOFTPRESENTER_…` name in a text, as it is written.
    fn names_in(text: &str) -> BTreeSet<String> {
        let mut names = BTreeSet::new();
        let mut rest = text;
        while let Some(at) = rest.find("SOFTPRESENTER_") {
            let tail = &rest[at..];
            let end = tail
                .char_indices()
                .find(|(_, c)| !(c.is_ascii_uppercase() || c.is_ascii_digit() || *c == '_'))
                .map_or(tail.len(), |(end, _)| end);
            // (`SOFTPRESENTER_` alone is the start every switch's name shares.)
            let name = tail[..end].trim_end_matches('_');
            if name != "SOFTPRESENTER" {
                names.insert(name.to_owned());
            }
            rest = &tail[end..];
        }
        names
    }

    /// The source of every crate, read where the tests are built (or `SOFTPRESENTER_TEST_ROOT`).
    fn every_source_file() -> Vec<(PathBuf, String)> {
        let root = std::env::var_os("SOFTPRESENTER_TEST_ROOT")
            .map_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."), PathBuf::from);
        let mut files = Vec::new();
        rust_files(&root.join("crates"), &mut files);
        assert!(files.len() > 100, "the crates' source wasn't found under {}", root.display());
        files.into_iter().map(|path| (path.clone(), std::fs::read_to_string(&path).unwrap_or_default())).collect()
    }

    /// A new switch is sorted into one of the lists, and none is in two.
    #[test]
    fn every_switch_is_sorted() {
        let lists = [TEST_COPY_ONLY, CAPTURE, ANY_COPY];
        let mut seen = BTreeSet::new();
        for name in lists.iter().flat_map(|list| list.iter()) {
            assert!(seen.insert(*name), "{name} is in two lists");
        }
        let mut unsorted = BTreeSet::new();
        // (This file holds the lists, and made-up names for its tests.)
        for (_, text) in every_source_file().iter().filter(|(path, _)| !path.ends_with("testing_aids.rs")) {
            for name in names_in(text) {
                if !seen.contains(name.as_str()) {
                    unsorted.insert(name);
                }
            }
        }
        assert!(unsorted.is_empty(), "switches in no list in testing_aids.rs: {unsorted:?}");
    }

    /// A switch that works only in a test copy is never read straight from the environment
    /// (`env::var("SOFTPRESENTER_…")`): always through its gate (`testing_aids::var`, the other
    /// crates' `testing_aid`), which asks for `SOFTPRESENTER_DATA` first, or through a function
    /// handed the variables that asks for it itself (and has its own test).
    #[test]
    fn a_test_copys_switch_is_read_only_through_its_gate() {
        let mut straight = Vec::new();
        for (path, text) in every_source_file() {
            // The end-to-end and other tests set them for the copies they start.
            if path.components().any(|part| part.as_os_str() == "tests") {
                continue;
            }
            // Spaces and line breaks rustfmt may put inside a call are taken out.
            let flat: String = text.split_whitespace().collect();
            for name in TEST_COPY_ONLY {
                for read in ["env::var(", "env::var_os("] {
                    if flat.contains(&format!("{read}\"{name}\")")) {
                        straight.push(format!("{}: {read}\"{name}\")", path.display()));
                    }
                }
            }
        }
        assert!(straight.is_empty(), "read without the test copy's gate: {straight:#?}");
    }

    /// A test makes its files in `test_folder::folder()`, which goes with it, never in the system's
    /// temporary folder itself: what tests left there once filled a build machine.
    #[test]
    fn no_test_makes_its_files_in_the_temporary_folder_itself() {
        // Who names that folder on purpose, and how often.
        let on_purpose = [
            // The program: where a computer has no data folder, and to tell a copy run from there.
            ("sp-app/src/canva.rs", 2),
            ("sp-app/src/cli_install.rs", 1),
            ("sp-app/src/start_at_login.rs", 1),
            // The program: a PDF's pages, drawn there on Windows and taken away.
            ("sp-video/src/pdf_windows.rs", 1),
            // The tests' own folder is made in it.
            ("sp-app/src/test_folder.rs", 2),
            // On Windows (`/tmp` elsewhere): short, for the copy's socket, and a failed test's stays, as
            // its log says why.
            ("sp-app/tests/e2e.rs", 1),
            ("sp-app/tests/agent_contract.rs", 1),
            // No test: run by hand, and it takes its folder away.
            ("sp-video/examples/zero_copy.rs", 1),
        ];
        let named = concat!("temp", "_dir");
        let mut wrong = Vec::new();
        for (path, text) in every_source_file() {
            let words = text.split(|c: char| !c.is_alphanumeric() && c != '_');
            let times = words.filter(|word| *word == named).count();
            let meant = on_purpose.iter().find(|(file, _)| path.ends_with(file)).map_or(0, |(_, times)| *times);
            if times != meant {
                wrong.push(format!("{}: {times}, not {meant}", path.display()));
            }
        }
        assert!(
            wrong.is_empty(),
            "the temporary folder named itself: a test uses test_folder::folder(), and the program is named in \
             the list here: {wrong:#?}"
        );
    }

    /// A test that names a port itself takes it from `test_ports::free()`: one the system chose and the
    /// test let go again was given to a test beside it in between. (Seen where both are done at once: a
    /// listener with a name of its own, dropped later, isn't.)
    #[test]
    fn no_test_lets_go_a_port_the_system_chose_and_uses_it() {
        let mut wrong = Vec::new();
        for (path, text) in every_source_file() {
            for said in text.split(';') {
                let chosen = said.split_once(concat!("::", "bind(")).map(|(_, after)| after);
                let chosen = chosen.filter(|after| after.split(')').next().is_some_and(|to| to.ends_with(['0', '"'])));
                if chosen.is_some_and(|after| after.contains("local_addr") && after.contains("port()")) {
                    wrong.push(format!("{}: {}", path.display(), said.trim()));
                }
            }
        }
        assert!(wrong.is_empty(), "a port let go and used, not one of test_ports::free(): {wrong:#?}");
    }

    /// Two processes' ports, played by two holders that begin at the same row: none is given twice, each
    /// is free, one that somebody listens on is passed over, and all are where neither a system nor a
    /// service we know of has its own.
    #[test]
    fn the_ports_tests_name_are_each_given_once_and_never_by_the_system() {
        use crate::test_ports::Ports;
        let listen = |port: u16| std::net::TcpListener::bind(("127.0.0.1", port));
        let (mut one, mut other) = (Ports::new(), Ports::new());
        let mut given = BTreeSet::new();
        for _ in 0..40 {
            for port in [one.free(), other.free()] {
                assert!((28_500..32_000).contains(&port), "{port}");
                assert!(given.insert(port), "{port} twice");
                drop(listen(port).expect("it is free"));
            }
        }
        let next = one.free() + 1;
        let taken = listen(next);
        assert_ne!(one.free(), next, "{taken:?}");
    }

    #[test]
    fn a_copy_without_a_data_folder_of_its_own_is_not_a_test_copy() {
        let with = |set: &'static [(&'static str, &'static str)]| {
            move |name: &str| set.iter().find(|(var, _)| *var == name).map(|(_, value)| OsString::from(value))
        };
        assert!(is_test_copy(with(&[("SOFTPRESENTER_DATA", "/tmp/test-copy")])));
        assert!(!is_test_copy(with(&[])));
        assert!(!is_test_copy(with(&[("SOFTPRESENTER_DATA", "")])));
        // Quiet alone, or a capture switch alone, doesn't make one: that copy works on the
        // person's own library.
        assert!(!is_test_copy(with(&[("SOFTPRESENTER_QUIET", "1")])));
        assert!(!is_test_copy(with(&[("SOFTPRESENTER_CAPTURE_OUTPUT", "/tmp/x.png")])));
    }

    #[test]
    fn the_log_names_every_switch_set_and_those_a_real_copy_leaves_alone() {
        let names = |list: &[&str]| list.iter().map(|name| (*name).to_owned()).collect::<Vec<_>>();
        assert_eq!(said_at_start(&names(&["PATH", "HOME"]), false, false), None);
        // A church's computer with switches left set: each named, the faults left alone.
        let left = names(&["SOFTPRESENTER_NDI_LOSE", "SOFTPRESENTER_GPU_TOO_SLOW", "SOFTPRESENTER_LOG_REPAINTS"]);
        assert_eq!(
            said_at_start(&left, false, false).as_deref(),
            Some(
                "Testing switches set: SOFTPRESENTER_LOG_REPAINTS; left alone, as this isn't a test copy \
                 (no SOFTPRESENTER_DATA): SOFTPRESENTER_GPU_TOO_SLOW, SOFTPRESENTER_NDI_LOSE"
            )
        );
        // A test copy honours them all.
        let test = names(&["SOFTPRESENTER_DATA", "SOFTPRESENTER_GPU_TOO_SLOW", "SOFTPRESENTER_CAPTURE_OUTPUT"]);
        assert_eq!(
            said_at_start(&test, true, false).as_deref(),
            Some("Testing switches set: SOFTPRESENTER_CAPTURE_OUTPUT, SOFTPRESENTER_DATA, SOFTPRESENTER_GPU_TOO_SLOW")
        );
        // A run that saves a picture honours the picture's switches, not the faults.
        let capture = names(&["SOFTPRESENTER_CAPTURE_BIBLE", "SOFTPRESENTER_NDI_LOSE"]);
        assert_eq!(
            said_at_start(&capture, false, true).as_deref(),
            Some(
                "Testing switches set: SOFTPRESENTER_CAPTURE_BIBLE; left alone, as this isn't a test copy \
                 (no SOFTPRESENTER_DATA): SOFTPRESENTER_NDI_LOSE"
            )
        );
        // A name mistyped does nothing, and is said to.
        assert_eq!(
            said_at_start(&names(&["SOFTPRESENTER_DATA", "SOFTPRESENTER_GPU_SLOW"]), true, false).as_deref(),
            Some("Testing switches set: SOFTPRESENTER_DATA; not switches this version knows: SOFTPRESENTER_GPU_SLOW")
        );
        // Only faults set, in a real copy.
        assert_eq!(
            said_at_start(&names(&["SOFTPRESENTER_STRESS"]), false, false).as_deref(),
            Some(
                "Testing switches set: none honoured; left alone, as this isn't a test copy (no SOFTPRESENTER_DATA): SOFTPRESENTER_STRESS"
            )
        );
    }
}
