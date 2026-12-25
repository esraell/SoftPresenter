//! NDI's row on its card (Settings › Integrations › NDI) and the rows under it: one row at one
//! height on every system, saying how NDI stands, with one key that keeps one width. An update
//! runs in the row itself, with a bar along the foot of its words; the first install has the
//! Install NDI window ([`super::window`]). Then Where it's used, Remove NDI, and NDI's
//! trademark line.
//!
//! On Windows NDI's installer resets the computer's network settings, so with anything on
//! screen ([`crate::on_screen`], the one answer the updaters have too) it never opens by
//! itself: a download that ends with something on screen, or that had something on screen as
//! it went, waits for Install. That key, the only one that opens the installer at once, stays
//! live, says what is up, and asks first, in the row: Clear and Install (the window's Clear All,
//! then the installer, once the screens are clear) or Cancel. The keys that only open the
//! Install NDI window or start a download (Install NDI, Install Update, Try Again) never ask
//! and never clear anything.

use std::time::Duration;

use egui::{Rect, pos2, vec2};

use super::sdk::Problem;
use super::{NdiDownload, Note, Place, Stage, way};
use crate::home::settings::parts::{self, Key};
use crate::i18n::{t, tf};
use crate::quick_help::Hint;
use crate::studio::{BUTTON, Flat, TEXT};

/// What the row's key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    /// Opens the Install NDI window (Install NDI, and Show… while it is under way).
    Open,
    Check,
    /// Install Update, and Try Again after an update that failed.
    Update,
    /// Cancel, while an update downloads.
    Cancel,
    /// Install, once an update has been downloaded and waits (Windows).
    Install,
    /// Clear and Install, the yes when Install was pressed with something on screen (Windows):
    /// the window's Clear All, then NDI's installer, once the screens are clear.
    ClearFirst,
    /// Cancel under Clear and Install: the screens stay as they are, and nothing is installed.
    KeepScreens,
}

/// How long the row (or the window) asks before it lets the question go by itself, untouched.
pub(super) const ASK_FOR: Duration = Duration::from_secs(30);

/// How soon after Clear and Install its Clear All is to be done for NDI's installer to follow
/// (in the same pass of the window's loop, as a rule); later, nothing opens, and the operator
/// is told.
pub(super) const AFTER_CLEAR_WITHIN: Duration = Duration::from_secs(3);

/// The row, as it stands now.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub line: String,
    pub under: String,
    pub key: &'static str,
    /// Amber for the key that brings an update in.
    pub amber: bool,
    /// What the key does; none while it is greyed.
    pub act: Option<Act>,
    /// How far an update's download has got, 0 to 1, while it is downloading.
    pub bar: Option<f32>,
}

/// Megabytes, as the row and the window say them.
pub fn megabytes(bytes: u64) -> String {
    crate::i18n::count(bytes.div_ceil(1_000_000))
}

/// Which sentence says a failure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sentence {
    Download,
    Save,
    Install,
}

/// Why it failed, as the words that end "NDI couldn't be downloaded: ….", and which sentence
/// they end.
fn why(problem: &Problem) -> (Sentence, String) {
    match problem {
        Problem::Offline => {
            (Sentence::Download, t("integrations.ndi.why.network", "there is no internet connection").to_owned())
        }
        Problem::Blocked => (
            Sentence::Download,
            t("integrations.ndi.why.blocked", "this network checks secure connections and blocked it").to_owned(),
        ),
        Problem::DiskFull => {
            (Sentence::Save, t("integrations.ndi.why.disk", "this computer\u{2019}s disk is full").to_owned())
        }
        Problem::Disk(why) => (
            Sentence::Save,
            tf("integrations.ndi.why.disk_other", "it couldn\u{2019}t be written ({why})", &[("why", why)]),
        ),
        Problem::NoRuntime(processor) => (
            Sentence::Download,
            tf(
                "integrations.ndi.why.processor",
                "NDI\u{2019}s download has no NDI for this computer\u{2019}s processor ({processor})",
                &[("processor", processor)],
            ),
        ),
        Problem::Network(_) => (
            Sentence::Download,
            t("integrations.ndi.why.server", "NDI\u{2019}s server didn\u{2019}t answer as it should").to_owned(),
        ),
        Problem::Closed => (
            Sentence::Install,
            t("integrations.ndi.why.closed", "NDI\u{2019}s installer was closed before it finished").to_owned(),
        ),
        Problem::Layout(_) | Problem::Damaged(_) | Problem::TooLarge | Problem::Unsigned(_) | Problem::Cancelled => (
            Sentence::Download,
            t("integrations.ndi.why.file", "the download wasn\u{2019}t what NDI usually sends").to_owned(),
        ),
    }
}

/// What the operator is told when an install (or, in the row, an update) failed.
pub fn failed_line(problem: &Problem, update: bool) -> String {
    let (sentence, why) = why(problem);
    let why = [("why", why.as_str())];
    if update {
        return tf("integrations.ndi.fail.update", "NDI couldn\u{2019}t be updated: {why}.", &why);
    }
    match sentence {
        Sentence::Download => tf("integrations.ndi.fail.download", "NDI couldn\u{2019}t be downloaded: {why}.", &why),
        Sentence::Save => tf("integrations.ndi.fail.save", "NDI couldn\u{2019}t be saved: {why}.", &why),
        Sentence::Install => tf("integrations.ndi.fail.install", "NDI wasn\u{2019}t installed: {why}.", &why),
    }
}

/// The line under a failure in the window: what to try, or that nothing changed.
pub fn failed_under(problem: &Problem) -> &'static str {
    match problem {
        Problem::Blocked => {
            t("integrations.ndi.fail.hotspot", "Try another network, such as a phone\u{2019}s hotspot.")
        }
        Problem::Closed => {
            t("integrations.ndi.fail.closed", "Nothing was changed. Try Again opens NDI\u{2019}s installer again.")
        }
        _ => t("integrations.ndi.fail.nothing", "Nothing was installed."),
    }
}

/// "NDI 6.1.1 is installed.", or without the version where nothing says it.
pub fn installed_line(version: Option<&str>) -> String {
    match version {
        Some(version) => tf("integrations.ndi.installed", "NDI {version} is installed.", &[("version", version)]),
        None => t("integrations.ndi.installed.unversioned", "NDI is installed.").to_owned(),
    }
}

/// Every wording the row's key can have, so it keeps one width.
fn key_wordings() -> [&'static str; 8] {
    [
        t("integrations.ndi.key.install", "Install NDI"),
        t("integrations.ndi.key.check", "Check for Updates"),
        t("integrations.ndi.key.update", "Install Update"),
        t("integrations.ndi.key.show", "Show\u{2026}"),
        t("integrations.ndi.key.cancel", "Cancel"),
        t("integrations.ndi.key.again", "Try Again"),
        t("integrations.ndi.key.install_now", "Install"),
        t("integrations.ndi.key.clear_install", "Clear and Install"),
    ]
}

/// The quiet key under Clear and Install (and in the window, beside it).
pub(super) fn keep_screens_words() -> &'static str {
    t("integrations.ndi.key.keep", "Cancel")
}

/// The yes, when Install asks first.
pub(super) fn clear_install_words() -> &'static str {
    key_wordings()[7]
}

/// Under Install, with something on screen (Windows): why it asks first, and what is up.
pub(super) fn held_up_words(up: crate::on_screen::OnScreen) -> String {
    tf(
        "integrations.ndi.held.up",
        "NDI\u{2019}s installer resets this computer\u{2019}s network settings. {up}",
        &[("up", &up.words())],
    )
}

/// What the row (or the window) asks once Install is pressed with something on screen.
pub(super) fn ask_line() -> &'static str {
    t("integrations.ndi.ask", "Clear the screens and install NDI?")
}

/// What Clear and Install's Clear All is for, said when NDI's installer didn't follow it.
pub(super) fn not_opened_words() -> &'static str {
    t("integrations.ndi.said.not_opened", "The screens were cleared, but NDI\u{2019}s installer didn\u{2019}t open.")
}

/// Said when something went on screen again between Clear and Install's Clear All and NDI's
/// installer.
pub(super) fn still_on_screen_words() -> &'static str {
    t(
        "integrations.ndi.said.still_on_screen",
        "Something went on screen again, so NDI\u{2019}s installer didn\u{2019}t open.",
    )
}

/// "NDI is downloaded.", in the window: NDI's installer waits for Install to be pressed.
pub fn downloaded_words() -> &'static str {
    t("integrations.ndi.downloaded", "NDI is downloaded.")
}

/// The same in the card's row, for an update.
fn update_downloaded_words() -> &'static str {
    t("integrations.ndi.downloaded.update", "The NDI update is downloaded.")
}

/// What Install does, said beside it while nothing is on screen.
pub fn install_opens_words() -> &'static str {
    t(
        "integrations.ndi.install_opens",
        "Install opens NDI\u{2019}s installer. It resets this computer\u{2019}s network settings.",
    )
}

/// How the row stands: `found` says whether NDI is on this computer. On Windows, while
/// anything is on screen, Install (an update downloaded, waiting) stays live, and the line
/// under says why it asks first and what is up; pressed, the row asks (Clear and Install)
/// until it is answered, the screens clear, or [`ASK_FOR`] has gone by.
pub fn row(download: &mut NdiDownload, found: bool) -> Row {
    let mut row = standing(download, found);
    let installs = asks_first(download, &row);
    download.asking = download.asking.filter(|at| installs && at.elapsed() < ASK_FOR);
    if installs {
        row.under = held_up_words(download.on_screen);
        if download.asking.is_some() {
            row.line = ask_line().to_owned();
            row.key = clear_install_words();
            row.amber = true;
            row.act = Some(Act::ClearFirst);
        }
    }
    row
}

/// Whether the row's key asks first: on Windows with something on screen, Install, the one key
/// that opens NDI's installer at once; never one that only opens the Install NDI window or
/// starts a download (Install NDI, Install Update, Try Again), nor any other.
fn asks_first(download: &NdiDownload, row: &Row) -> bool {
    download.held() && row.act == Some(Act::Install)
}

/// The row as it would stand with nothing on screen.
fn standing(download: &mut NdiDownload, found: bool) -> Row {
    let [install, check, update_key, show, cancel, again, install_now, _] = key_wordings();
    let version = download.version();
    let plain = |line: String, under: String, key, act| Row { line, under, key, amber: false, act, bar: None };
    let busy = || {
        plain(
            t("integrations.ndi.busy", "NDI is being installed\u{2026}").to_owned(),
            t("integrations.ndi.busy.under", "Its window is open.").to_owned(),
            show,
            Some(Act::Open),
        )
    };
    match &download.stage {
        Stage::Fetching if download.update => {
            let shared = &download.shared;
            if shared.checking.load(std::sync::atomic::Ordering::Relaxed) {
                let line = t("integrations.ndi.installing", "Installing NDI\u{2026}").to_owned();
                return plain(line, String::new(), cancel, None);
            }
            let done = shared.done.load(std::sync::atomic::Ordering::Relaxed);
            let total = shared.total.load(std::sync::atomic::Ordering::Relaxed);
            let part = if total > 0 { (done as f32 / total as f32).clamp(0.0, 1.0) } else { 0.0 };
            let percent = crate::i18n::percent((part * 100.0).floor() as u64);
            let under = if total > 0 {
                tf(
                    "integrations.ndi.of",
                    "{done} of {total} MB",
                    &[("done", &megabytes(done)), ("total", &megabytes(total))],
                )
            } else {
                tf("integrations.ndi.of.unsized", "{done} MB", &[("done", &megabytes(done))])
            };
            Row {
                line: tf("integrations.ndi.updating", "Updating NDI\u{2026} {percent}", &[("percent", &percent)]),
                under,
                key: cancel,
                amber: false,
                act: Some(Act::Cancel),
                bar: Some(part),
            }
        }
        Stage::Installing if download.update => {
            if download.installer() {
                plain(
                    t("integrations.ndi.installer", "NDI\u{2019}s installer is open. Follow its steps.").to_owned(),
                    t("integrations.ndi.installer.row", "Windows asks for an administrator\u{2019}s permission.")
                        .to_owned(),
                    cancel,
                    None,
                )
            } else {
                plain(
                    t("integrations.ndi.installing", "Installing NDI\u{2026}").to_owned(),
                    String::new(),
                    cancel,
                    None,
                )
            }
        }
        Stage::Failed { problem, .. } if download.update => Row {
            line: failed_line(problem, true),
            under: match &version {
                Some(version) => {
                    tf("integrations.ndi.still", "NDI {version} is still installed.", &[("version", version)])
                }
                None => t("integrations.ndi.still.unversioned", "NDI is still installed.").to_owned(),
            },
            key: again,
            amber: true,
            act: Some(Act::Update),
            bar: None,
        },
        // Downloaded, on Windows, with something on screen meanwhile: nothing opens until the
        // operator presses Install (which asks first, by `row`, while anything is on screen).
        Stage::Held(_) if download.update => Row {
            line: update_downloaded_words().to_owned(),
            under: install_opens_words().to_owned(),
            key: install_now,
            amber: true,
            act: Some(Act::Install),
            bar: None,
        },
        Stage::Fetching | Stage::Licence(_) | Stage::Held(_) | Stage::Installing | Stage::Failed { .. } => busy(),
        Stage::Removing => {
            plain(t("integrations.ndi.removing", "Removing NDI\u{2026}").to_owned(), String::new(), check, None)
        }
        Stage::Idle | Stage::About | Stage::Done { .. } => {
            let waiting = download.waiting().is_some();
            if !found && !waiting {
                let under = if download.installer() {
                    t(
                        "integrations.ndi.none.installer",
                        "SoftPresenter downloads NDI\u{2019}s own installer and opens it.",
                    )
                } else {
                    t("integrations.ndi.none.own", "SoftPresenter downloads it and keeps it in its own folder.")
                };
                let line = t("integrations.ndi.none", "NDI isn\u{2019}t installed on this computer.");
                return plain(line.to_owned(), under.to_owned(), install, Some(Act::Open));
            }
            if download.checking {
                return plain(
                    t("integrations.ndi.checking", "Checking\u{2026}").to_owned(),
                    String::new(),
                    check,
                    None,
                );
            }
            let checked = download.checked().cloned();
            if checked.as_ref().is_some_and(|checked| checked.newer) && !waiting {
                let line = match &version {
                    Some(version) => tf(
                        "integrations.ndi.newer",
                        "A newer NDI may be available. You have {version}.",
                        &[("version", version)],
                    ),
                    None => t("integrations.ndi.newer.unversioned", "A newer NDI may be available.").to_owned(),
                };
                return Row {
                    line,
                    under: String::new(),
                    key: update_key,
                    amber: true,
                    act: Some(Act::Update),
                    bar: None,
                };
            }
            let today = |at: i64| {
                crate::when::local_at(at)
                    .filter(|at| at.date() == crate::when::now().date())
                    .map(|at| at.strftime("%-I:%M").to_string())
            };
            let under = if let Some(at) = &download.updated_at {
                tf("integrations.ndi.updated_at", "Updated at {time}.", &[("time", at)])
            } else if waiting {
                t("integrations.ndi.next_start", "Screens sent over NDI use it the next time SoftPresenter starts.")
                    .to_owned()
            } else if let Some(at) = checked.and_then(|checked| today(checked.at)) {
                tf("integrations.ndi.checked_at", "Checked at {time}. No newer NDI was found.", &[("time", &at)])
            } else {
                t("integrations.ndi.not_checked", "Not checked yet").to_owned()
            };
            plain(installed_line(version.as_deref()), under, check, Some(Act::Check))
        }
    }
}

/// Every note the row can show (its line, and the line under it), as long as each gets, for
/// working out the room the row keeps: the row never changes height as its state does.
fn every_note(version: &str) -> Vec<String> {
    let both = |line: &str, under: &str| format!("{line}\n{under}");
    let version_words = [("version", version)];
    let installed = installed_line(Some(version));
    let time = [("time", "12:00")];
    let none = t("integrations.ndi.none", "NDI isn\u{2019}t installed on this computer.");
    let newer = tf("integrations.ndi.newer", "A newer NDI may be available. You have {version}.", &version_words);
    let mut notes = vec![
        newer,
        both(none, t("integrations.ndi.none.own", "SoftPresenter downloads it and keeps it in its own folder.")),
        both(
            none,
            t("integrations.ndi.none.installer", "SoftPresenter downloads NDI\u{2019}s own installer and opens it."),
        ),
        both(&installed, t("integrations.ndi.not_checked", "Not checked yet")),
        both(&installed, &tf("integrations.ndi.checked_at", "Checked at {time}. No newer NDI was found.", &time)),
        both(&installed, &tf("integrations.ndi.updated_at", "Updated at {time}.", &time)),
        both(
            &installed,
            t("integrations.ndi.next_start", "Screens sent over NDI use it the next time SoftPresenter starts."),
        ),
        both(
            t("integrations.ndi.installer", "NDI\u{2019}s installer is open. Follow its steps."),
            t("integrations.ndi.installer.row", "Windows asks for an administrator\u{2019}s permission."),
        ),
        both(update_downloaded_words(), install_opens_words()),
        both(
            t("integrations.ndi.busy", "NDI is being installed\u{2026}"),
            t("integrations.ndi.busy.under", "Its window is open."),
        ),
    ];
    let still = tf("integrations.ndi.still", "NDI {version} is still installed.", &version_words);
    for problem in [
        Problem::Offline,
        Problem::Blocked,
        Problem::DiskFull,
        Problem::Network(String::new()),
        Problem::Closed,
        Problem::Damaged(String::new()),
        Problem::NoRuntime(std::env::consts::ARCH.to_owned()),
    ] {
        notes.push(both(&failed_line(&problem, true), &still));
    }
    notes
}

/// Every line the row can have over Install, which, with something on screen (Windows), has
/// [`held_up_words`] under it.
fn held_lines() -> [&'static str; 2] {
    [update_downloaded_words(), ask_line()]
}

/// How many lines the row's note keeps room for, `room` wide: those of its longest state, in
/// the language set (with something on screen, its longest line over Install over the longest
/// saying of what is up), and never fewer than what it shows now.
fn kept_lines(ui: &egui::Ui, room: f32, version: &str, now: &str) -> usize {
    let rows = |text: &str| parts::note_lines(ui, text, room);
    let held = held_lines().into_iter().map(rows).max().unwrap_or(1)
        + crate::on_screen::OnScreen::every_wording().into_iter().map(|up| rows(&held_up_words(up))).max().unwrap_or(1);
    every_note(version).iter().map(String::as_str).chain([now]).map(rows).fold(held, usize::max)
}

/// What is said once, under the card's rows, after something ended.
fn said(note: &Note) -> (crate::cli_install::Tone, String) {
    use crate::cli_install::Tone;
    match note {
        Note::NotInstalled => (
            Tone::Plain,
            t(
                "integrations.ndi.said.not_installed",
                "NDI wasn\u{2019}t installed. What was downloaded has been deleted.",
            )
            .to_owned(),
        ),
        Note::UpdateCancelled => (
            Tone::Plain,
            t(
                "integrations.ndi.said.update_cancelled",
                "The update was cancelled. What was downloaded has been deleted.",
            )
            .to_owned(),
        ),
        Note::Updated(Some(version)) => (
            Tone::Good,
            tf(
                "integrations.ndi.said.updated",
                "NDI is updated to {version}. Screens sent over NDI use it from the next start.",
                &[("version", version)],
            ),
        ),
        Note::Updated(None) => (
            Tone::Good,
            t(
                "integrations.ndi.said.updated.unversioned",
                "NDI is updated. Screens sent over NDI use it from the next start.",
            )
            .to_owned(),
        ),
        Note::Removed => (Tone::Plain, t("integrations.ndi.said.removed", "NDI was removed.").to_owned()),
        Note::RemovedInUse => (
            Tone::Plain,
            t("integrations.ndi.said.removed_in_use", "NDI was removed. Restart SoftPresenter to stop using it.")
                .to_owned(),
        ),
        Note::NotRemoved(why) => (
            Tone::Care,
            tf("integrations.ndi.said.not_removed", "NDI couldn\u{2019}t all be removed: {why}.", &[("why", why)]),
        ),
        Note::NotChecked => (
            Tone::Care,
            t("integrations.ndi.said.not_checked", "NDI\u{2019}s server couldn\u{2019}t be asked just now.").to_owned(),
        ),
        Note::StillOnScreen => (Tone::Care, still_on_screen_words().to_owned()),
        Note::NotOpened => (Tone::Care, not_opened_words().to_owned()),
    }
}

/// What a key of the row does when pressed. Install, pressed with something on screen
/// ([`asks_first`]), asks instead; Clear and Install asks for the window's Clear All, and NDI's
/// installer follows once it is done (`NdiDownload::after_clear`).
fn press(download: &mut NdiDownload, act: Act, ask_first: bool, wake: impl Fn() + Clone + Send + 'static) {
    match act {
        Act::Install if ask_first => download.ask_install(),
        Act::Open => download.open(Place::Settings),
        Act::Check => download.check(wake),
        Act::Update => download.update(wake),
        Act::Cancel => download.cancel(),
        Act::Install => download.install_downloaded(wake),
        Act::ClearFirst => download.clear_then_install(),
        Act::KeepScreens => download.keep_screens(),
    }
}

/// What Cancel does while Install asks, in Quick Help.
pub(super) fn keep_screens_hint() -> &'static str {
    t("quickhelp.ndi.keep_screens", "Leave the screens as they are. Nothing is installed.")
}

/// The question Remove… asks first.
fn remove_question() -> (&'static str, &'static str, &'static str) {
    let message = if way().installer() {
        t(
            "integrations.ndi.remove.question.installer",
            "This runs NDI\u{2019}s own uninstaller, which takes NDI off this PC for every program. Windows asks for an administrator\u{2019}s permission.",
        )
    } else {
        t(
            "integrations.ndi.remove.question.own",
            "This deletes the NDI that SoftPresenter downloaded. Screens sent over NDI stop the next time SoftPresenter starts.",
        )
    };
    (t("integrations.ndi.remove.question", "Remove NDI?"), message, t("integrations.ndi.remove.confirm", "Remove"))
}

/// The rows of NDI's card: its row, Where it's used, Remove NDI where the app has one to
/// remove, what the last thing done said, and the trademark line. True when Screens was asked
/// for.
pub fn rows(ui: &mut egui::Ui, download: &mut NdiDownload, found: bool) -> bool {
    let wake = crate::repaints::waker(ui.ctx());
    let wake = move || wake.wake();
    download.ask_version(found, wake.clone());
    download.check_if_due(found, wake.clone());
    let now = row(download, found);
    let wordings = key_wordings();
    let key = Key {
        look: if now.amber { Flat::Amber } else { Flat::Plain },
        ..Key::plain(now.key).enabled(now.act.is_some()).as_wide_as(&wordings)
    };
    let width = ui.available_width();
    let beside = parts::room_beside_keys(ui, width, &[key]) >= parts::LABEL_ROOM;
    let note = if now.under.is_empty() { now.line.clone() } else { format!("{}\n{}", now.line, now.under) };
    let room = parts::keys_row_note_room(ui, width, &[key], beside);
    // (A version as long as any, where none is known yet, so the room doesn't change when it is.)
    let version = download.version().unwrap_or_else(|| "6.10.10".to_owned());
    let kept = kept_lines(ui, room, &version, &note);
    let ask_first = asks_first(download, &now);
    let (clicked, words) = parts::keys_row_keeping(ui, "ndi", "NDI", (&note, kept), &[key], beside);
    // A press is taken only on its own ([`crate::studio::press_taken`]): Install's second click
    // never answers the question its first one asked.
    let taken = crate::studio::press_taken(ui, ui.scope_id().with("ndi key"), (now.key, now.act), clicked.is_some());
    let mut pressed = if taken { now.act } else { None };
    // While the row asks, Cancel: quiet words under Clear and Install, or beside it where the
    // key is under the row's words.
    if now.act == Some(Act::ClearFirst) {
        let key_wide = parts::keys_width(ui, &[key]);
        let place = if beside {
            Rect::from_min_size(
                pos2(words.min.x + width - key_wide, words.center().y + 15.0 + 2.0),
                vec2(key_wide, 14.0),
            )
        } else {
            Rect::from_min_size(pos2(words.min.x + key_wide + 8.0, words.max.y + 8.0), vec2(key_wide, 30.0))
        };
        let id = ui.scope_id().with("ndi keep screens");
        let clicked = parts::key(ui, place, id, keep_screens_words(), true).hint(keep_screens_hint()).clicked();
        if crate::studio::press_taken(ui, id, (keep_screens_words(), Act::KeepScreens), clicked) {
            pressed = Some(Act::KeepScreens);
        }
    }
    // An update's bar: a thin line along the foot of the row's words, in room the row has.
    if let Some(part) = now.bar {
        let track = Rect::from_min_size(pos2(words.min.x, words.max.y + 4.0), vec2(words.width(), 4.0));
        ui.painter().rect_filled(track, 2.0, BUTTON);
        ui.painter().rect_filled(Rect::from_min_size(track.min, vec2(track.width() * part, 4.0)), 2.0, TEXT);
    }
    if let Some(act) = pressed {
        press(download, act, ask_first, wake.clone());
        ui.ctx().request_repaint();
    }
    if let Some(at) = download.asking {
        ui.ctx().request_repaint_after(ASK_FOR.saturating_sub(at.elapsed()));
    }
    // Where it's used: a key to Screens.
    let screens = t("integrations.ndi.where.key", "Screens");
    let to_screens = parts::keys_row(
        ui,
        "ndi where",
        t("integrations.ndi.where", "Where it\u{2019}s used"),
        t(
            "integrations.ndi.where.about",
            "A screen\u{2019}s \u{201c}Where does it go?\u{201d} can be NDI. In Edit, an NDI Source box shows a camera or another computer in a slide.",
        ),
        None,
        &[Key::plain(screens)],
    )
    .is_some();
    // Remove NDI: Remove…, with a question first.
    if download.removable() {
        let about = if way().installer() {
            t(
                "integrations.ndi.remove.about.installer",
                "Runs NDI\u{2019}s own uninstaller. Windows asks for an administrator\u{2019}s permission.",
            )
        } else {
            t("integrations.ndi.remove.about.own", "Deletes the NDI that SoftPresenter downloaded")
        };
        let remove = Key::plain(t("integrations.ndi.remove.key", "Remove\u{2026}")).enabled(!download.busy());
        let asking = egui::Id::unique("removing ndi");
        if parts::keys_row(ui, "ndi remove", t("integrations.ndi.remove", "Remove NDI"), about, None, &[remove])
            .is_some()
        {
            ui.data_mut(|data| data.insert_temp(asking, true));
        }
        if ui.data(|data| data.get_temp::<bool>(asking)).unwrap_or(false) {
            let (question, message, confirm) = remove_question();
            if let Some(answer) =
                crate::studio::alert(ui.ctx(), "remove ndi", crate::icons::Icon::Close, question, message, confirm)
            {
                ui.data_mut(|data| data.remove::<bool>(asking));
                if answer {
                    download.remove(wake);
                }
            }
        }
    }
    ui.add_space(12.0);
    let trademark = t("integrations.ndi.trademark", "NDI\u{ae} is a registered trademark of Vizrt NDI AB.");
    let told = download.note.as_ref().map(said);
    parts::said_line(ui, told.as_ref().map(|(tone, words)| (*tone, words.as_str())), trademark);
    if download.busy() || download.checking {
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    to_screens
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::Ordering;
    use std::time::Instant;

    use super::super::check::{Checked, Marks};
    use super::super::{Installed, Step};
    use super::*;
    use crate::repaints::WakeLoop;

    /// A card on a computer with nothing of the app's on disk, in a folder of the test's own.
    fn fresh(name: &str) -> NdiDownload {
        let data = crate::test_folder::folder().join(format!("softpresenter-ndi-row-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data);
        NdiDownload {
            data: Some(data),
            installed: Some(None),
            waiting: Some(None),
            checked: Some(None),
            ..NdiDownload::default()
        }
    }

    fn installed(version: &str) -> Option<Option<Installed>> {
        Some(Some(Installed { version: version.to_owned(), ..Installed::default() }))
    }

    #[test]
    fn not_installed_it_offers_to_install() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut download = fresh("none");
            let row = row(&mut download, false);
            assert_eq!(row.line, "NDI isn\u{2019}t installed on this computer.");
            assert_eq!((row.key, row.act, row.amber, row.bar), ("Install NDI", Some(Act::Open), false, None));
            assert!(row.under.starts_with("SoftPresenter downloads"));
        });
    }

    #[test]
    fn installed_it_says_the_version_and_when_it_was_checked() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut download = fresh("installed");
            download.installed = installed("6.1.1");
            let now = row(&mut download, true);
            assert_eq!((now.line.as_str(), now.under.as_str()), ("NDI 6.1.1 is installed.", "Not checked yet"));
            assert_eq!((now.key, now.act), ("Check for Updates", Some(Act::Check)));
            // Installed some other way, before the runtime has said its version.
            let mut outside = fresh("outside");
            assert_eq!(row(&mut outside, true).line, "NDI is installed.");
            outside.asked_version = Some(Some("6.4.0.2".to_owned()));
            assert_eq!(row(&mut outside, true).line, "NDI 6.4.0.2 is installed.");
            // A runtime in the app's folder with no note of its version (put there by hand, or
            // its note lost) claims none: the runtime itself is asked, as for any other.
            let mut bare = fresh("bare");
            bare.installed = Some(Some(Installed::default()));
            assert_eq!(bare.version(), None);
            assert_eq!(row(&mut bare, true).line, "NDI is installed.");
            // Checked today: when, and that nothing newer was found.
            download.checked =
                Some(Some(Checked { at: crate::when::unix_now(), newer: false, marks: Marks::default() }));
            let now = row(&mut download, true);
            assert!(
                now.under.starts_with("Checked at ") && now.under.ends_with(". No newer NDI was found."),
                "{}",
                now.under
            );
            // Checked on another day, it doesn't give a time as if it were today's.
            download.checked = Some(Some(Checked { at: 1_700_000_000, newer: false, marks: Marks::default() }));
            assert_eq!(row(&mut download, true).under, "Not checked yet");
            // While a check runs the key is greyed.
            download.checking = true;
            let now = row(&mut download, true);
            assert_eq!((now.line.as_str(), now.key, now.act), ("Checking\u{2026}", "Check for Updates", None));
        });
    }

    #[test]
    fn a_newer_ndi_is_only_ever_maybe_and_its_key_is_amber() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut download = fresh("newer");
            download.installed = installed("6.1.1");
            download.checked = Some(Some(Checked { at: 1, newer: true, marks: Marks::default() }));
            let now = row(&mut download, true);
            assert_eq!(now.line, "A newer NDI may be available. You have 6.1.1.");
            assert_eq!(now.under, "", "no version is claimed for the newer one, and nothing is under the line");
            assert_eq!((now.key, now.amber, now.act), ("Install Update", true, Some(Act::Update)));
        });
    }

    #[test]
    fn an_update_runs_in_the_row_with_its_bar_and_cancel() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut download = fresh("updating");
            download.installed = installed("6.1.1");
            download.update = true;
            download.stage = Stage::Fetching;
            download.shared.total.store(68_000_000, Ordering::Relaxed);
            download.shared.done.store(30_600_000, Ordering::Relaxed);
            let now = row(&mut download, true);
            assert_eq!((now.line.as_str(), now.under.as_str()), ("Updating NDI\u{2026} 45%", "31 of 68 MB"));
            assert_eq!((now.key, now.act), ("Cancel", Some(Act::Cancel)));
            assert!((now.bar.unwrap() - 0.45).abs() < 0.001);
            // Read through and unpacked: the key is greyed.
            download.shared.checking.store(true, Ordering::Relaxed);
            let now = row(&mut download, true);
            assert_eq!(
                (now.line.as_str(), now.key, now.act, now.bar),
                ("Installing NDI\u{2026}", "Cancel", None, None)
            );
            download.stage = Stage::Installing;
            assert_eq!(row(&mut download, true).act, None);
            // A failure stays in the row, with what is still installed and an amber Try Again.
            download.stage = Stage::Failed { problem: Problem::Blocked, step: Step::Download };
            let now = row(&mut download, true);
            assert_eq!(
                now.line,
                "NDI couldn\u{2019}t be updated: this network checks secure connections and blocked it."
            );
            assert_eq!(now.under, "NDI 6.1.1 is still installed.");
            assert_eq!((now.key, now.amber, now.act), ("Try Again", true, Some(Act::Update)));
            // Done: the installed row again, saying when.
            download.stage = Stage::Idle;
            download.update = false;
            download.installed = installed("6.2.0");
            download.updated_at = Some("2:07".to_owned());
            let now = row(&mut download, true);
            assert_eq!((now.line.as_str(), now.under.as_str()), ("NDI 6.2.0 is installed.", "Updated at 2:07."));
            assert_eq!(now.key, "Check for Updates");
        });
    }

    #[test]
    fn a_first_install_under_way_shows_its_window_again() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut download = fresh("busy");
            for stage in
                [Stage::Fetching, Stage::Installing, Stage::Failed { problem: Problem::Offline, step: Step::Download }]
            {
                download.stage = stage;
                let now = row(&mut download, false);
                assert_eq!(now.line, "NDI is being installed\u{2026}");
                assert_eq!(
                    (now.under.as_str(), now.key, now.act),
                    ("Its window is open.", "Show\u{2026}", Some(Act::Open))
                );
            }
            // The window's first and last steps are not "being installed".
            download.stage = Stage::About;
            assert_eq!(row(&mut download, false).key, "Install NDI");
        });
    }

    #[test]
    fn a_new_ndi_waiting_for_the_next_start_is_the_one_named() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut download = fresh("waiting");
            download.installed = installed("6.1.1");
            download.waiting = installed("6.2.0");
            download.checked = Some(Some(Checked { at: 1, newer: true, marks: Marks::default() }));
            let now = row(&mut download, true);
            assert_eq!(now.line, "NDI 6.2.0 is installed.");
            assert_eq!(now.under, "Screens sent over NDI use it the next time SoftPresenter starts.");
            assert_eq!(now.key, "Check for Updates", "nothing newer is offered over the one waiting");
        });
    }

    #[test]
    fn each_failure_has_its_own_sentence() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let line = |problem: Problem| failed_line(&problem, false);
            assert_eq!(line(Problem::Offline), "NDI couldn\u{2019}t be downloaded: there is no internet connection.");
            assert_eq!(
                line(Problem::Blocked),
                "NDI couldn\u{2019}t be downloaded: this network checks secure connections and blocked it."
            );
            assert_eq!(line(Problem::DiskFull), "NDI couldn\u{2019}t be saved: this computer\u{2019}s disk is full.");
            for wrong in [
                Problem::Layout(String::new()),
                Problem::Damaged(String::new()),
                Problem::TooLarge,
                Problem::Unsigned(String::new()),
            ] {
                assert_eq!(
                    line(wrong),
                    "NDI couldn\u{2019}t be downloaded: the download wasn\u{2019}t what NDI usually sends."
                );
            }
            assert_eq!(
                line(Problem::Closed),
                "NDI wasn\u{2019}t installed: NDI\u{2019}s installer was closed before it finished."
            );
            // What fits none of the five is said as what it is, never as "no internet".
            assert!(line(Problem::Network("NDI's server answered 503".to_owned())).contains("server"));
            assert!(line(Problem::NoRuntime("riscv64".to_owned())).contains("riscv64"));
            assert!(line(Problem::Disk("read-only".to_owned())).starts_with("NDI couldn\u{2019}t be saved"));
            assert_eq!(failed_under(&Problem::Blocked), "Try another network, such as a phone\u{2019}s hotspot.");
            assert_eq!(failed_under(&Problem::Offline), "Nothing was installed.");
            assert!(failed_under(&Problem::Closed).contains("Try Again opens NDI\u{2019}s installer again"));
        });
    }

    #[test]
    fn the_rows_draw_in_every_state_and_keep_their_height() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ctx = egui::Context::default();
            let mut download = fresh("draw");
            let mut heights = Vec::new();
            let draw = |download: &mut NdiDownload, found: bool| {
                let mut height = 0.0;
                let mut drawn = ctx.run_ui(egui::RawInput::default(), |ui| {
                    ui.set_width(700.0);
                    super::rows(ui, download, found);
                    height = ui.min_rect().height();
                });
                drawn.textures_delta.clear();
                height
            };
            heights.push(draw(&mut download, false));
            download.installed = installed("6.1.1");
            heights.push(draw(&mut download, true));
            download.checked = Some(Some(Checked { at: 1, newer: true, marks: Marks::default() }));
            heights.push(draw(&mut download, true));
            download.update = true;
            download.stage = Stage::Fetching;
            download.shared.total.store(68_000_000, Ordering::Relaxed);
            download.shared.done.store(30_600_000, Ordering::Relaxed);
            heights.push(draw(&mut download, true));
            download.stage = Stage::Installing;
            heights.push(draw(&mut download, true));
            download.stage = Stage::Failed { problem: Problem::Offline, step: Step::Download };
            heights.push(draw(&mut download, true));
            // With NDI in the app's folder every one of these has the same rows under it, so the
            // whole is as tall whenever NDI's own row is: it keeps its height through an update.
            let installed_heights = &heights[1..];
            assert!(installed_heights.iter().all(|height| (height - installed_heights[0]).abs() < 0.5), "{heights:?}");
        });
    }

    #[test]
    fn the_cards_key_opens_the_window_in_settings() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ctx = egui::Context::default();
            let mut download = fresh("open");
            let clicked = super::super::testing::click(&ctx, "Install NDI", &mut |ui| {
                super::rows(ui, &mut download, false);
            });
            assert!(clicked, "the key is drawn");
            assert_eq!(download.shown_in(), Some(Place::Settings));
            assert!(matches!(download.stage, Stage::About), "at its first step: nothing is downloaded yet");
        });
    }

    /// A picture on screen, as the app says it.
    fn picture() -> crate::on_screen::OnScreen {
        crate::on_screen::OnScreen::NOTHING.with(crate::on_screen::Up::Picture)
    }

    /// Presses the row's key, as a click on it does.
    fn press_key(download: &mut NdiDownload, found: bool) {
        let now = row(download, found);
        let ask_first = asks_first(download, &now);
        press(download, now.act.expect("a live key"), ask_first, || {});
    }

    #[test]
    fn show_still_opens_the_window_with_something_on_screen() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            // An install under way in its window (not an update): the row's Show… opens the
            // window again, whatever is on screen; only the keys that would open NDI's
            // installer ask first.
            let mut download = fresh("show");
            download.as_installer = Some(true);
            download.stage = Stage::Fetching;
            download.set_on_screen(picture());
            let now = row(&mut download, false);
            assert_eq!((now.key, now.act), ("Show\u{2026}", Some(Act::Open)));
            assert!(!asks_first(&download, &now));
            press_key(&mut download, false);
            assert_eq!(download.asking, None, "Show\u{2026} never asks");
            assert_eq!(download.shown_in(), Some(Place::Settings), "the window opens");
        });
    }

    const HELD_PICTURE: &str =
        "NDI\u{2019}s installer resets this computer\u{2019}s network settings. A picture is on screen.";

    /// What a download leaves to install, as NDI's own installer.
    fn ready() -> super::super::Ready {
        super::super::Ready {
            download: std::path::PathBuf::from("/nonexistent/NDI 6 Runtime.exe"),
            taken: super::super::Taken::Installer,
            marks: Marks::default(),
        }
    }

    /// On Windows, an update downloaded and waiting for Install, with a picture on screen.
    fn held(name: &str) -> NdiDownload {
        let mut download = fresh(name);
        download.as_installer = Some(true);
        download.installed = installed("6.1.1");
        download.update = true;
        download.stage = Stage::Held(Box::new(ready()));
        download.set_on_screen(picture());
        download
    }

    #[test]
    fn on_windows_only_install_asks_and_the_keys_that_download_never_do() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            // Not installed, a newer one, an update that failed: with a picture on screen they
            // are as they always are, and never ask; each only opens the window or starts a
            // download, which waits for Install at its end.
            let mut download = fresh("held");
            download.as_installer = Some(true);
            download.set_on_screen(picture());
            let now = row(&mut download, false);
            assert_eq!((now.key, now.act), ("Install NDI", Some(Act::Open)));
            assert!(!now.under.contains("on screen") && !asks_first(&download, &now), "{}", now.under);
            press_key(&mut download, false);
            assert_eq!(download.asking, None, "Install NDI never asks");
            assert_eq!(download.shown_in(), Some(Place::Settings), "the window opens at once");
            assert!(!download.take_clear_asked(), "and nothing is cleared");
            let mut download = fresh("held-newer");
            download.as_installer = Some(true);
            download.set_on_screen(picture());
            download.installed = installed("6.1.1");
            download.checked = Some(Some(Checked { at: 1, newer: true, marks: Marks::default() }));
            let now = row(&mut download, true);
            assert_eq!((now.key, now.act, now.under.as_str()), ("Install Update", Some(Act::Update), ""));
            assert!(!asks_first(&download, &now));
            download.update = true;
            download.stage = Stage::Failed { problem: Problem::Offline, step: Step::Download };
            let now = row(&mut download, true);
            assert_eq!((now.key, now.act), ("Try Again", Some(Act::Update)));
            assert!(!now.under.contains("on screen") && !asks_first(&download, &now), "{}", now.under);
            // Install, once an update has come down: live, with why it asks first and what is up.
            let mut download = held("held-install");
            let now = row(&mut download, true);
            assert_eq!((now.key, now.act, now.under.as_str()), ("Install", Some(Act::Install), HELD_PICTURE));
            assert!(asks_first(&download, &now));
            // Two kinds are both named.
            download.set_on_screen(picture().with(crate::on_screen::Up::Song));
            let now = row(&mut download, true);
            assert!(now.under.ends_with("A song and a picture are on screen."), "{}", now.under);
            // Pressed, it asks instead of installing.
            press_key(&mut download, true);
            let now = row(&mut download, true);
            assert_eq!(
                (now.line.as_str(), now.key, now.act),
                ("Clear the screens and install NDI?", "Clear and Install", Some(Act::ClearFirst))
            );
            assert!(now.amber);
            assert!(matches!(download.stage, Stage::Held(_)), "nothing was opened");
            // The screens clearing lets the question go, the card in sight or not.
            download.set_on_screen(crate::on_screen::OnScreen::NOTHING);
            assert_eq!(download.asking, None);
            let now = row(&mut download, true);
            assert_eq!((now.key, now.act), ("Install", Some(Act::Install)));
            assert_eq!(now.under, install_opens_words());
            // On a Mac and Linux, which install into the app's own folder, nothing asks.
            let mut own = fresh("not-held");
            own.as_installer = Some(false);
            own.set_on_screen(picture());
            let now = row(&mut own, false);
            assert_eq!(now.act, Some(Act::Open));
            assert!(!now.under.contains("on screen"), "{}", now.under);
        });
    }

    #[test]
    fn the_ask_goes_by_itself_after_a_while_untouched() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut download = held("ask-expires");
            press_key(&mut download, true);
            assert_eq!(row(&mut download, true).act, Some(Act::ClearFirst));
            download.asking = Instant::now().checked_sub(ASK_FOR + Duration::from_secs(1));
            let now = row(&mut download, true);
            assert_eq!((now.key, now.act), ("Install", Some(Act::Install)));
            assert_eq!(download.asking, None);
            // And with the card out of sight: the next word of what is on screen lets it go.
            press_key(&mut download, true);
            download.asking = Instant::now().checked_sub(ASK_FOR + Duration::from_secs(1));
            download.set_on_screen(picture());
            assert_eq!(download.asking, None);
        });
    }

    #[test]
    fn clear_and_install_clears_the_screens_then_opens_the_installer_only_once_they_are_clear() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ctx = egui::Context::default();
            let click = |download: &mut NdiDownload, words: &str| {
                super::super::testing::click(&ctx, words, &mut |ui| {
                    ui.set_width(824.0);
                    super::rows(ui, download, true);
                })
            };
            // Install with a picture on screen: asks, and Cancel leaves everything as it was.
            let mut download = held("clear-cancel");
            assert!(click(&mut download, "Install"), "Install is drawn");
            assert!(matches!(download.stage, Stage::Held(_)), "nothing opened");
            assert_eq!(row(&mut download, true).act, Some(Act::ClearFirst));
            assert!(click(&mut download, "Cancel"), "Cancel is drawn while it asks");
            assert_eq!(download.asking, None);
            assert!(!download.take_clear_asked(), "the screens are left as they are");
            assert!(matches!(download.stage, Stage::Held(_)));
            // Asked again, and Clear and Install: the window's Clear All is asked for, and
            // nothing opens until the screens are clear.
            assert!(click(&mut download, "Install"));
            assert!(click(&mut download, "Clear and Install"));
            assert!(download.take_clear_asked(), "the window does its Clear All");
            assert!(!download.take_clear_asked(), "once");
            assert!(matches!(download.stage, Stage::Held(_)), "not before the screens are clear");
            // Cleared: in the same pass of the window's loop, told what is on screen just then,
            // NDI's installer opens.
            download.set_on_screen(crate::on_screen::OnScreen::NOTHING);
            assert_eq!(download.after_clear(|| {}), None, "nothing to tell");
            assert!(matches!(download.stage, Stage::Installing | Stage::Failed { .. }), "the installer was opened");
            assert_eq!(download.after_clear(|| {}), None, "once");
            // Something goes on screen again before that: nothing opens, and the card and the
            // notices say so.
            let mut download = held("clear-again");
            assert!(click(&mut download, "Install"));
            assert!(click(&mut download, "Clear and Install"));
            assert!(download.take_clear_asked());
            download.set_on_screen(picture());
            assert_eq!(download.after_clear(|| {}), Some(still_on_screen_words()));
            assert!(matches!(download.stage, Stage::Held(_)), "nothing opened");
            assert_eq!(download.note, Some(Note::StillOnScreen));
            // And the next time the screens clear, nothing opens by itself.
            download.set_on_screen(crate::on_screen::OnScreen::NOTHING);
            assert_eq!(download.after_clear(|| {}), None);
            super::super::testing::drawn(&ctx, Vec::new(), &mut |ui| {
                super::rows(ui, &mut download, true);
            });
            assert!(matches!(download.stage, Stage::Held(_)), "it waits for the operator");
            // Its Clear All not done in time: nothing opens, and that is said too: the screens
            // were cleared for it.
            let mut download = held("clear-late");
            assert!(click(&mut download, "Install"));
            assert!(click(&mut download, "Clear and Install"));
            download.after_clear = Instant::now().checked_sub(AFTER_CLEAR_WITHIN + Duration::from_secs(1));
            download.set_on_screen(crate::on_screen::OnScreen::NOTHING);
            assert_eq!(download.after_clear(|| {}), Some(not_opened_words()));
            assert!(matches!(download.stage, Stage::Held(_)));
            assert_eq!(download.note, Some(Note::NotOpened));
        });
    }

    /// The middle of the words `words` the card's rows draw, at `time`.
    fn place_in_rows(ctx: &egui::Context, download: &mut NdiDownload, time: f64, words: &str) -> egui::Pos2 {
        let found = super::super::testing::drawn_at(ctx, Some(time), Vec::new(), &mut |ui| {
            ui.set_width(824.0);
            super::rows(ui, download, true);
        });
        found.iter().find(|(text, _)| text == words).map(|(_, place)| place.center()).expect("the words are drawn")
    }

    #[test]
    fn a_double_click_on_install_never_answers_its_question() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ctx = egui::Context::default();
            let mut download = held("double");
            let at = place_in_rows(&ctx, &mut download, 0.0, "Install");
            let click = |download: &mut NdiDownload, time: f64| {
                super::super::testing::click_at(&ctx, at, time, &mut |ui| {
                    ui.set_width(824.0);
                    super::rows(ui, download, true);
                });
            };
            // The first click asks; the second of a double-click lands on Clear and Install, and
            // does nothing, nor does one a little slower, past the toolkit's double-click.
            click(&mut download, 1.0);
            assert!(download.asking.is_some(), "it asks");
            click(&mut download, 1.1);
            click(&mut download, 1.45);
            assert!(!download.take_clear_asked(), "the screens are left as they are");
            assert!(download.asking.is_some() && download.after_clear.is_none(), "still asking");
            // A click of its own, later, answers.
            click(&mut download, 3.0);
            assert!(download.take_clear_asked(), "Clear and Install, pressed on its own");
            // Cancel, double-clicked: the second click lands on Install again, and asks nothing.
            let mut download = held("double-cancel");
            let ctx = egui::Context::default();
            place_in_rows(&ctx, &mut download, 0.0, "Install");
            assert!(super::super::testing::click(&ctx, "Install", &mut |ui| {
                ui.set_width(824.0);
                super::rows(ui, &mut download, true);
            }));
            let time = ctx.input(|input| input.time) + 1.0;
            let cancel = place_in_rows(&ctx, &mut download, time, "Cancel");
            let click = |download: &mut NdiDownload, time: f64| {
                super::super::testing::click_at(&ctx, cancel, time, &mut |ui| {
                    ui.set_width(824.0);
                    super::rows(ui, download, true);
                });
            };
            click(&mut download, time + 1.0);
            assert_eq!(download.asking, None, "Cancel");
            click(&mut download, time + 1.1);
            assert_eq!(download.asking, None, "nothing asks again");
        });
    }

    #[test]
    fn an_update_downloaded_with_something_on_screen_waits_for_install_and_never_opens_by_itself() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let ready = || super::super::Ready {
                download: std::path::PathBuf::from("/nonexistent/NDI 6 Runtime.exe"),
                taken: super::super::Taken::Installer,
                marks: Marks::default(),
            };
            let mut download = fresh("waits");
            download.as_installer = Some(true);
            download.installed = installed("6.1.1");
            download.update = true;
            download.stage = Stage::Fetching;
            // Something comes on screen while it downloads, and is gone again before it ends.
            download.set_on_screen(picture());
            download.set_on_screen(crate::on_screen::OnScreen::NOTHING);
            download.fetched(ready(), &WakeLoop::default());
            assert!(matches!(download.stage, Stage::Held(_)), "NDI's installer is not opened");
            // Nothing on screen: Install is live, and says what it does.
            let now = row(&mut download, true);
            assert_eq!(now.line, "The NDI update is downloaded.");
            assert_eq!(
                now.under,
                "Install opens NDI\u{2019}s installer. It resets this computer\u{2019}s network settings."
            );
            assert_eq!((now.key, now.amber, now.act), ("Install", true, Some(Act::Install)));
            // Something on screen: live, with why it asks first and what is up.
            download.set_on_screen(picture());
            let now = row(&mut download, true);
            assert_eq!((now.key, now.act, now.under.as_str()), ("Install", Some(Act::Install), HELD_PICTURE));
            download.install_downloaded(|| {});
            assert!(matches!(download.stage, Stage::Held(_)), "asked all the same, nothing opens");
            // The screens clear, between two songs perhaps: nothing opens by itself, however long.
            for _ in 0..5 {
                download.poll(crate::on_screen::OnScreen::NOTHING, &WakeLoop::default());
            }
            assert!(matches!(download.stage, Stage::Held(_)), "it waits for the operator");
            // The operator presses Install: only now is NDI's installer opened.
            download.install_downloaded(|| {});
            assert!(matches!(download.stage, Stage::Installing));
        });
    }

    /// The screens were empty all the while, and a slide goes up just as the download ends: the
    /// same look tells it of both.
    #[test]
    fn a_download_that_ends_as_something_goes_on_screen_opens_nothing() {
        let mut download = fresh("just-then");
        download.as_installer = Some(true);
        download.installed = installed("6.1.1");
        download.update = true;
        download.stage = Stage::Fetching;
        download.poll(crate::on_screen::OnScreen::NOTHING, &WakeLoop::default());
        download.tx.send(super::super::Finished::Fetched(Ok(ready()))).unwrap();
        download.poll(picture(), &WakeLoop::default());
        assert!(matches!(download.stage, Stage::Held(_)), "NDI's installer isn't opened");
        // Once the screens are empty it is offered, and never opens by itself.
        download.poll(crate::on_screen::OnScreen::NOTHING, &WakeLoop::default());
        assert!(matches!(download.stage, Stage::Held(_)) && !download.held());
        assert_eq!(row(&mut download, true).act, Some(Act::Install));
    }

    #[test]
    fn a_download_that_ends_with_nothing_on_screen_all_the_while_goes_straight_on() {
        let mut download = fresh("straight");
        download.as_installer = Some(true);
        download.installed = installed("6.1.1");
        download.update = true;
        download.stage = Stage::Fetching;
        let (woken, wakes) = std::sync::mpsc::channel();
        let wake = WakeLoop::new(move || {
            let _ = woken.send(());
        });
        download.tx.send(super::super::Finished::Fetched(Ok(ready()))).unwrap();
        download.poll(crate::on_screen::OnScreen::NOTHING, &wake);
        assert!(matches!(download.stage, Stage::Installing), "the operator has only just pressed Install Update");
        // Its end (here at once: there is no such file) has the app look at how it went.
        wakes.recv_timeout(Duration::from_secs(60)).expect("the install's end wakes the loop");
        download.poll(crate::on_screen::OnScreen::NOTHING, &wake);
        assert!(!matches!(download.stage, Stage::Installing));
    }

    #[test]
    fn the_row_is_one_height_in_every_state_in_every_language() {
        use crate::i18n::Language;
        for language in Language::ALL {
            crate::i18n::with_language(language, || {
                for width in [520.0, 700.0, 824.0] {
                    let ctx = egui::Context::default();
                    let height = |download: &mut NdiDownload, found: bool| {
                        let mut tall = 0.0;
                        let mut drawn = ctx.run_ui(egui::RawInput::default(), |ui| {
                            ui.set_width(width);
                            super::rows(ui, download, found);
                            tall = ui.min_rect().height();
                        });
                        drawn.textures_delta.clear();
                        tall
                    };
                    let mut heights = Vec::new();
                    let mut download = fresh("one-height");
                    download.installed = installed("6.1.1");
                    heights.push(("installed", height(&mut download, true)));
                    download.checked = Some(Some(Checked { at: 1, newer: true, marks: Marks::default() }));
                    heights.push(("newer", height(&mut download, true)));
                    download.update = true;
                    download.stage = Stage::Fetching;
                    download.shared.total.store(68_000_000, Ordering::Relaxed);
                    download.shared.done.store(30_600_000, Ordering::Relaxed);
                    heights.push(("updating", height(&mut download, true)));
                    download.stage = Stage::Installing;
                    heights.push(("installing", height(&mut download, true)));
                    for problem in [
                        Problem::Offline,
                        Problem::Blocked,
                        Problem::DiskFull,
                        Problem::Damaged(String::new()),
                        Problem::Network(String::new()),
                        Problem::Closed,
                    ] {
                        download.stage = Stage::Failed { problem, step: Step::Download };
                        heights.push(("failed", height(&mut download, true)));
                    }
                    // Windows, with something on screen: the longest saying of it under Install,
                    // and asking.
                    download.as_installer = Some(true);
                    let longest = crate::on_screen::OnScreen::every_wording()
                        .into_iter()
                        .max_by_key(|up| up.words().chars().count())
                        .expect("a wording");
                    for up in [picture(), longest] {
                        download.set_on_screen(up);
                        download.update = true;
                        download.stage = Stage::Failed { problem: Problem::Blocked, step: Step::Download };
                        heights.push(("failed, held", height(&mut download, true)));
                        download.stage = Stage::Held(Box::new(ready()));
                        heights.push(("downloaded, held", height(&mut download, true)));
                        press_key(&mut download, true);
                        heights.push(("downloaded, asking", height(&mut download, true)));
                        download.asking = None;
                        download.stage = Stage::Idle;
                        download.update = false;
                        heights.push(("newer, held", height(&mut download, true)));
                        heights.push(("not installed, held", height(&mut download, false)));
                    }
                    let first = heights[0].1;
                    assert!(
                        heights.iter().all(|(_, tall)| (tall - first).abs() < 0.5),
                        "{language:?} at {width}: {heights:?}"
                    );
                }
            });
        }
    }
}
