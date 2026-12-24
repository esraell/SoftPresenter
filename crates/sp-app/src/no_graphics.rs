//! What a start that fails says: when this computer's graphics can't run SoftPresenter (no
//! graphics device could be made, or the graphics refused a part the app needs to draw, a
//! shader's pipeline), and when anything else stops it (the window system, the home window). The
//! graphics' words are the design's, in the app's language: what happened, what may fix it on
//! this system, and where to tell us. They go to the standard error and the log, into a message
//! window of the system's own with Quit and Report… in a run that isn't a test's or a capture's
//! (rfd's: a Windows message box, a Mac alert, zenity on Linux where it is installed, and the
//! standard error alone where it isn't), and into an anonymous report where reports are on
//! ([`start_failed`]).

use crate::i18n::{t, tf};

/// Where problems are told.
pub(crate) const ISSUES: &str = "github.com/esraell/SoftPresenter/issues";

/// Why nothing here can draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// No graphics device could be made.
    NoDevice,
    /// A device was made, and it refused this part the app needs to draw.
    Refused(String),
    /// Something else stopped the start: what was said of it, in English (the system's own
    /// words, which may name a library or an error).
    Other(String),
}

/// The system the advice is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    /// A Mac, with macOS' first number (11, 12, 13…) when it could be read: System Preferences
    /// became System Settings, with Software Update under General, in macOS 13.
    Mac(Option<u32>),
    Windows,
    Linux,
}

impl System {
    /// The system this program runs on. On a Mac its version is asked of `sw_vers`.
    pub fn here() -> System {
        if cfg!(target_os = "macos") {
            let said = std::process::Command::new("sw_vers").arg("-productVersion").output().ok();
            System::Mac(said.and_then(|out| macos_major(&String::from_utf8_lossy(&out.stdout))))
        } else if cfg!(windows) {
            System::Windows
        } else {
            System::Linux
        }
    }
}

/// The system whose advice is given where the graphics that draw work everything out on the
/// processor (`software`), for Settings › Screens and the check before a service; `None` where
/// they don't, and on a Mac, whose graphics never do (Metal offers no such device).
pub fn software_drawing(software: bool) -> Option<System> {
    let system = if cfg!(windows) { System::Windows } else { System::Linux };
    (software && !cfg!(target_os = "macos")).then_some(system)
}

/// What the operator is told there: what it means for the show, and what to do.
pub fn software_drawing_words(system: System) -> &'static str {
    match system {
        System::Windows => t(
            "ready.software_windows",
            "SoftPresenter isn't using this computer's graphics, so the screens are slow: videos stutter, clearing one can take seconds, and slides change without a fade. Install the graphics driver from the computer's maker, then restart the computer.",
        ),
        // (Never a Mac: `software_drawing`.)
        System::Linux | System::Mac(_) => t(
            "ready.software_linux",
            "SoftPresenter isn't using this computer's graphics, so the screens are slow: videos stutter, clearing one can take seconds, and slides change without a fade. Install the graphics driver (Mesa, or the graphics maker's own), then restart the computer.",
        ),
    }
}

/// macOS' first number, from what `sw_vers -productVersion` says ("11.6", "12.7.6", "26.0").
fn macos_major(said: &str) -> Option<u32> {
    said.trim().split('.').next()?.parse().ok()
}

impl Failure {
    /// The part of the app the graphics refused, as the graphics library's error names it (the
    /// pipeline's label, `vello.fine_area`): the one technical word the message carries, because
    /// a report needs it. The graphics' own name when the error names no part.
    pub fn refused(error: &str, graphics: &str) -> Failure {
        let part = error.split_once("label = '").and_then(|(_, rest)| rest.split_once('\'')).map(|(label, _)| label);
        Failure::Refused(part.filter(|label| !label.is_empty()).unwrap_or(graphics).to_owned())
    }

    /// The first line: what happened.
    pub fn first_line(&self) -> String {
        match self {
            Failure::NoDevice => t(
                "dialogs.no_graphics.none",
                "This computer's graphics can't run SoftPresenter. No graphics device was found that it can use.",
            )
            .to_owned(),
            Failure::Refused(name) => tf(
                "dialogs.no_graphics.refused",
                "This computer's graphics can't run SoftPresenter. They refused a part it needs to draw: {name}.",
                &[("name", name)],
            ),
            Failure::Other(reason) => tf(
                "dialogs.cant_start.other",
                "SoftPresenter couldn't start. What went wrong: {reason}",
                &[("reason", reason)],
            ),
        }
    }

    /// The last line: where to tell us.
    fn last_line(&self) -> String {
        match self {
            Failure::NoDevice => tf(
                "dialogs.no_graphics.tell",
                "If you think it should work, tell us which computer this is: {address}",
                &[("address", ISSUES)],
            ),
            Failure::Refused(_) => tf(
                "dialogs.no_graphics.tell_name",
                "If you think it should work, tell us which computer this is: {address} and include the name above.",
                &[("address", ISSUES)],
            ),
            Failure::Other(_) => tf(
                "dialogs.cant_start.tell",
                "If it keeps happening, tell us which computer this is: {address} and include the words above.",
                &[("address", ISSUES)],
            ),
        }
    }

    /// The whole message for a system: what happened, what may fix it there, where to tell us.
    pub fn words(&self, system: System) -> String {
        let advice = match self {
            Failure::Other(_) => t(
                "dialogs.cant_start.again",
                "Starting it again may fix it. If it doesn't, restarting the computer may.",
            ),
            _ => advice(system),
        };
        format!("{}\n\n{advice}\n\n{}", self.first_line(), self.last_line())
    }

    /// The log's line for this failure, in English.
    pub fn log_line(&self) -> String {
        format!("The start failed: {}", crate::i18n::english_of(&self.first_line()))
    }

    /// What an anonymous report says of this failure: an event's code, and for the graphics'
    /// failures, whose words are the app's own (and the part refused, a name in the program),
    /// the log's line under the area a report takes lines from (`gpu`). Anything else's line
    /// holds what the system said, which may name a display or a file: it stays in the log and
    /// the message window, and the report has the code alone (when in doubt, left out).
    pub fn for_report(&self) -> (&'static str, Option<(&'static str, String)>) {
        match self {
            Failure::NoDevice => ("start_failed_no_gpu", Some(("gpu", self.log_line()))),
            Failure::Refused(_) => ("start_failed_shader", Some(("gpu", self.log_line()))),
            Failure::Other(_) => ("start_failed", None),
        }
    }

    /// The address of a new issue with only the version, the system and the first line (in
    /// English) filled in.
    pub fn report_url(&self, system: System) -> String {
        let system = match system {
            System::Mac(Some(major)) => format!("macOS {major}"),
            System::Mac(None) => "macOS".to_owned(),
            System::Windows => "Windows".to_owned(),
            System::Linux => "Linux".to_owned(),
        };
        let line = crate::i18n::english_of(&self.first_line());
        let body = format!("SoftPresenter {}\n{system}\n{line}\n\n", crate::updates::VERSION);
        format!("https://{ISSUES}/new?body={}", percent_encoded(&body))
    }

    /// Shows the message in a window of the system's own, titled "SoftPresenter can't start",
    /// with Quit (the default) and Report…, and waits on the window's thread for it to be
    /// closed; Report… opens the new issue in the browser first. The program ends after that,
    /// not before. No screen is open yet and nothing is on show, so no picture waits on it. The
    /// rest of the start is up, though: the control socket's thread listens (a command sent
    /// meanwhile waits for an answer that never comes), the screens' thread may run, and the
    /// copy still holds its data folder. So another start while the message is open is turned
    /// away as from any copy running: it asks this one to come to the front, gets no answer for
    /// ten seconds, and ends, on Windows with a message that sends the person to this one (`one_copy`),
    /// once for each such start. Not tried on a real screen.
    pub fn show_window(&self, system: System) {
        let quit = t("dialogs.no_graphics.quit", "Quit").to_owned();
        let report = t("dialogs.no_graphics.report", "Report…").to_owned();
        let answer = rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(t("dialogs.no_graphics.title", "SoftPresenter can't start"))
            .set_description(self.words(system))
            // The first is the default.
            .set_buttons(rfd::MessageButtons::OkCancelCustom(quit, report.clone()))
            .show();
        if report_chosen(&answer, &report)
            && let Err(e) = crate::canva::open_page(&self.report_url(system))
        {
            crate::applog::problem("start", &format!("The browser couldn't be opened for a report: {e}"));
        }
    }
}

/// How long, at most, a start that failed waits for its report to go before the program ends.
const REPORT_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// A start that failed: said in full on the standard error (for a terminal), in the log, in an
/// anonymous report where reports are on and the person was told in an earlier run, and, unless
/// `quiet` (a test's or a capture's run, which nobody watches and which must end by itself), in a
/// message window of the system's own, which is waited for. Then the report is given a few
/// seconds to go. Nothing is on screen: no screen ever opened.
pub fn start_failed(failure: &Failure, quiet: bool) {
    // "SoftPresenter is starting…" is no longer true, and would stand beside the message.
    crate::starting::down();
    let system = System::here();
    sp_video::say_err(crate::i18n::english_of(&failure.words(system)));
    crate::applog::event("start", &failure.log_line());
    let (kind, line) = failure.for_report();
    crate::reports::start_failed(kind, line.as_ref().map(|(area, line)| (*area, line.as_str())));
    if !quiet {
        crate::applog::last_run::says_why_it_failed();
        failure.show_window(system);
    }
    crate::reports::wait_sent(REPORT_WAIT);
}

/// Whether the window's answer is its Report… key: only that key by its own words. A window
/// closed any other way (Quit, Escape, a system that shows its own OK and Cancel) only quits, so
/// that nothing opens a browser the person didn't ask for.
pub(crate) fn report_chosen(answer: &rfd::MessageDialogResult, report: &str) -> bool {
    matches!(answer, rfd::MessageDialogResult::Custom(chosen) if chosen == report)
}

/// What may fix it, by system.
fn advice(system: System) -> &'static str {
    match system {
        // Unknown counts as a Mac of today.
        System::Mac(Some(major)) if major <= 12 => t(
            "dialogs.no_graphics.mac_before_13",
            "Updating macOS may fix it: System Preferences › Software Update. If this Mac is already up to date, its graphics are too old for SoftPresenter.",
        ),
        System::Mac(_) => t(
            "dialogs.no_graphics.mac",
            "Updating macOS may fix it: System Settings › General › Software Update. If this Mac is already up to date, its graphics are too old for SoftPresenter.",
        ),
        System::Windows => t(
            "dialogs.no_graphics.windows",
            "Updating the graphics driver may fix it: get the newest from the computer's maker, or from Intel, AMD or NVIDIA. If it is already the newest, this computer's graphics are too old for SoftPresenter.",
        ),
        System::Linux => t(
            "dialogs.no_graphics.linux",
            "Updating the graphics drivers may fix it (Mesa, or the graphics maker's own). If they are already the newest, this computer's graphics are too old for SoftPresenter.",
        ),
    }
}

/// Text as it goes into an address: letters, digits and `-._~` as they are, every other byte as
/// `%XX`.
fn percent_encoded(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};

    fn english<T>(run: impl FnOnce() -> T) -> T {
        with_language(Language::English, run)
    }

    const MAC_NOW: &str = "Updating macOS may fix it: System Settings › General › Software Update. If this Mac is already up to date, its graphics are too old for SoftPresenter.";
    const MAC_BEFORE_13: &str = "Updating macOS may fix it: System Preferences › Software Update. If this Mac is already up to date, its graphics are too old for SoftPresenter.";

    /// The words are the design's, to the letter (`handoff/03-behaviour.md`, "When the
    /// computer's graphics can't run SoftPresenter").
    #[test]
    fn each_system_gets_its_own_advice_between_what_happened_and_where_to_tell_us() {
        english(|| {
            let none =
                "This computer's graphics can't run SoftPresenter. No graphics device was found that it can use.";
            let tell =
                "If you think it should work, tell us which computer this is: github.com/esraell/SoftPresenter/issues";
            let windows = "Updating the graphics driver may fix it: get the newest from the computer's maker, or from Intel, AMD or NVIDIA. If it is already the newest, this computer's graphics are too old for SoftPresenter.";
            let linux = "Updating the graphics drivers may fix it (Mesa, or the graphics maker's own). If they are already the newest, this computer's graphics are too old for SoftPresenter.";
            for (system, advice) in [
                (System::Mac(Some(13)), MAC_NOW),
                (System::Mac(Some(11)), MAC_BEFORE_13),
                (System::Windows, windows),
                (System::Linux, linux),
            ] {
                assert_eq!(Failure::NoDevice.words(system), format!("{none}\n\n{advice}\n\n{tell}"), "{system:?}");
            }
        });
    }

    #[test]
    fn a_mac_is_sent_to_system_preferences_up_to_macos_12_and_to_system_settings_from_13() {
        english(|| {
            for (said, advice) in [
                ("10.15.7", MAC_BEFORE_13),
                ("11.6", MAC_BEFORE_13),
                ("11.7.10\n", MAC_BEFORE_13),
                ("12.7.6", MAC_BEFORE_13),
                ("13.0", MAC_NOW),
                ("15.8.1", MAC_NOW),
                ("26.0", MAC_NOW),
                // A version that couldn't be read is taken for today's.
                ("", MAC_NOW),
                ("unknown", MAC_NOW),
            ] {
                assert_eq!(super::advice(System::Mac(macos_major(said))), advice, "macOS {said:?}");
            }
        });
    }

    #[test]
    fn a_refused_part_is_named_and_asked_for_in_the_report() {
        english(|| {
            let error = "Validation Error Caused by: In Device::create_compute_pipeline, label = 'vello.fine_area' Internal error: …";
            let failure = Failure::refused(error, "Intel Iris Graphics");
            assert_eq!(failure, Failure::Refused("vello.fine_area".to_owned()));
            let words = failure.words(System::Mac(Some(11)));
            let lines: Vec<&str> = words.split("\n\n").collect();
            assert_eq!(
                lines,
                [
                    "This computer's graphics can't run SoftPresenter. They refused a part it needs to draw: vello.fine_area.",
                    MAC_BEFORE_13,
                    "If you think it should work, tell us which computer this is: github.com/esraell/SoftPresenter/issues and include the name above.",
                ]
            );
            // An error that names no part: the graphics' own name stands in.
            assert_eq!(
                Failure::refused("something else", "Intel Iris Graphics"),
                Failure::Refused("Intel Iris Graphics".to_owned())
            );
            // No "error", no code, no library's name: the part's name is the only technical word.
            for failure in [Failure::NoDevice, Failure::Refused("sp-render video colours".to_owned())] {
                for system in [System::Mac(Some(11)), System::Mac(None), System::Windows, System::Linux] {
                    let words = failure.words(system).to_lowercase();
                    for never in ["error", "wgpu", "vello", "metal", "vulkan", "directx", "shader", "pipeline"] {
                        assert!(!words.contains(never), "{never:?} in {words:?}");
                    }
                }
            }
        });
    }

    #[test]
    fn a_report_carries_only_the_version_the_system_and_the_first_line() {
        english(|| {
            let url = Failure::Refused("vello.fine_area".to_owned()).report_url(System::Mac(Some(11)));
            let body = format!(
                "SoftPresenter {}\nmacOS 11\nThis computer's graphics can't run SoftPresenter. They refused a part it needs to draw: vello.fine_area.\n\n",
                crate::updates::VERSION
            );
            assert_eq!(
                url,
                format!("https://github.com/esraell/SoftPresenter/issues/new?body={}", percent_encoded(&body))
            );
            assert!(url.is_ascii() && !url.contains(' ') && !url.contains('\n'), "{url}");
            assert_eq!(percent_encoded("a b\n'›"), "a%20b%0A%27%E2%80%BA");
            assert!(Failure::NoDevice.report_url(System::Windows).contains("%0AWindows%0A"));
        });
    }

    /// Anything else that stops the start (a home window that couldn't be made, the window
    /// system refusing) says what went wrong in the system's own words, that starting again may
    /// fix it, and where to tell us, on every system alike.
    #[test]
    fn any_other_failed_start_says_what_went_wrong_and_where_to_tell_us() {
        let failure = Failure::Other("Could not open the home window: the window system refused".to_owned());
        english(|| {
            let words = failure.words(System::Windows);
            let lines: Vec<&str> = words.split("\n\n").collect();
            assert_eq!(
                lines,
                [
                    "SoftPresenter couldn't start. What went wrong: Could not open the home window: the window system refused",
                    "Starting it again may fix it. If it doesn't, restarting the computer may.",
                    "If it keeps happening, tell us which computer this is: github.com/esraell/SoftPresenter/issues and include the words above.",
                ]
            );
            for system in [System::Mac(Some(11)), System::Mac(None), System::Linux] {
                assert_eq!(failure.words(system), words, "{system:?}");
            }
        });
        for language in [Language::Spanish, Language::Russian, Language::Ukrainian, Language::German] {
            let in_english = english(|| failure.words(System::Linux));
            with_language(language, || {
                let words = failure.words(System::Linux);
                let lines: Vec<&str> = words.split("\n\n").collect();
                assert_eq!(lines.len(), 3, "{language:?}: {words}");
                for (line, was) in lines.iter().zip(in_english.split("\n\n")) {
                    assert_ne!(*line, was, "{language:?}");
                }
                // What went wrong stays as the system said it; where to tell us is the same place.
                assert!(lines[0].contains("Could not open the home window: the window system refused"), "{words}");
                assert!(lines[2].contains("github.com/esraell/SoftPresenter/issues"), "{words}");
            });
        }
    }

    /// A report names the failure by a code, and the graphics' failures by one line in English
    /// too, under a log area the report takes lines from, which the report's cleaner keeps (they
    /// can hold no name). Any other failure's words, which are the system's, never go.
    #[test]
    fn a_failed_start_goes_into_a_report_as_a_code_and_a_line() {
        let (none, refused, other) = with_language(Language::Russian, || {
            (
                Failure::NoDevice.for_report(),
                Failure::Refused("vello.fine_area".to_owned()).for_report(),
                Failure::Other("Could not start the window system: no display".to_owned()).for_report(),
            )
        });
        assert_eq!(
            none,
            (
                "start_failed_no_gpu",
                Some((
                    "gpu",
                    "The start failed: This computer's graphics can't run SoftPresenter. No graphics device was found that it can use."
                        .to_owned()
                ))
            )
        );
        assert_eq!(
            refused,
            (
                "start_failed_shader",
                Some((
                    "gpu",
                    "The start failed: This computer's graphics can't run SoftPresenter. They refused a part it needs to draw: vello.fine_area."
                        .to_owned()
                ))
            )
        );
        assert_eq!(other, ("start_failed", None), "the system's words stay out of a report");
        let scrubber = crate::log_scrub::Scrubber::new(Some("/Users/someone"), Some("someone"));
        for (_, line) in [&none, &refused] {
            let (area, line) = line.as_ref().expect("a line");
            let kept = crate::reports::scrub::problem_line(&format!("[{area}] {line}"), &scrubber);
            assert_eq!(kept.as_deref(), Some(format!("[{area}] {line}").as_str()), "kept as said");
        }
        // The log has every one's line, the system's words too.
        let logged = with_language(Language::Russian, || {
            Failure::Other("Could not start the window system: no display".to_owned()).log_line()
        });
        assert!(logged.ends_with("What went wrong: Could not start the window system: no display"), "{logged}");
    }

    #[test]
    fn only_the_report_key_opens_a_report() {
        use rfd::MessageDialogResult as Answer;
        assert!(report_chosen(&Answer::Custom("Report…".to_owned()), "Report…"));
        for other in [Answer::Custom("Quit".to_owned()), Answer::Ok, Answer::Cancel, Answer::Yes, Answer::No] {
            assert!(!report_chosen(&other, "Report…"), "{other:?}");
        }
    }

    /// Every language has the whole message: nothing of it is left in English but the names.
    #[test]
    fn each_language_says_the_whole_message_in_its_own_words() {
        let in_english = english(|| Failure::Refused("x".to_owned()).words(System::Mac(Some(11))));
        for language in [Language::Spanish, Language::Russian, Language::Ukrainian, Language::German] {
            with_language(language, || {
                for system in [System::Mac(Some(11)), System::Mac(Some(13)), System::Windows, System::Linux] {
                    for failure in [Failure::NoDevice, Failure::Refused("x".to_owned())] {
                        let words = failure.words(system);
                        let lines: Vec<&str> = words.split("\n\n").collect();
                        assert_eq!(lines.len(), 3, "{language:?} {system:?}: {words}");
                        for (line, was) in lines.iter().zip(in_english.split("\n\n")) {
                            assert_ne!(*line, was, "{language:?} {system:?}");
                            assert!(
                                !line.contains("may fix it") && !line.contains("can't run"),
                                "{language:?}: {line}"
                            );
                        }
                        assert!(words.contains("github.com/esraell/SoftPresenter/issues"), "{language:?}: {words}");
                    }
                }
                let before = advice(System::Mac(Some(12)));
                let now = advice(System::Mac(Some(13)));
                assert_ne!(before, now, "{language:?}: the two Mac paths");
                for key in ["dialogs.no_graphics.title", "dialogs.no_graphics.quit", "dialogs.no_graphics.report"] {
                    assert_ne!(t(key, "\u{0}"), "\u{0}", "{language:?} has {key}");
                }
            });
        }
    }
}
