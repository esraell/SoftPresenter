//! A start after one that never finished: the last time, SoftPresenter ended before its window was
//! up (its graphics driver crashed it, say), so the person saw nothing at all. This start says so,
//! in the log and in a message window with where the log is and a key that opens its folder, then
//! goes on. How many starts in a row did, and which endings count, is `applog::last_run`'s.
//!
//! After two in a row this start tries software graphics (`RenderContext::software_first`): a
//! computer whose own graphics end the program then has a window at last, a slower one. The start
//! after that uses the usual graphics again, whether it finished or not ([`tries_software`]).
//!
//! The message never keeps a computer nobody is at from starting: the start waits for it at most
//! [`WAIT`], then goes on beneath it.

use std::future::Future;
use std::path::Path;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::task::{Context, Poll, Waker};
use std::time::{Duration, Instant};

use crate::i18n::{t, tf};

/// How long, at most, the start waits for the message to be read.
const WAIT: Duration = Duration::from_secs(30);
/// How often the message's own thread looks whether it was answered.
const LOOK_EVERY: Duration = Duration::from_millis(100);
/// This many unfinished starts in a row, and the next tries software graphics.
const SOFTWARE_AFTER: u32 = 2;

/// Whether this start tries software graphics before the computer's own: after two starts in a row
/// that never finished, or after one where software graphics got the last start through that did
/// (`worked`). Never twice running (`last_software`: the last start tried them): where they end the
/// program too, the computer's own get their turn.
pub fn tries_software(unfinished: u32, last_software: bool, worked: bool) -> bool {
    !last_software && unfinished >= if worked { 1 } else { SOFTWARE_AFTER }
}

/// Whether software graphics may be tried: not where the person chose the graphics themselves
/// (`asked`: `WGPU_BACKEND` and the like), nor on a Mac, which has none.
fn may_try(asked: bool, system: &str) -> bool {
    !asked && system != "macos"
}

/// The same, on this computer.
pub fn may_try_here() -> bool {
    may_try(sp_render::vello::util::asked_by_env(), std::env::consts::OS)
}

/// How many starts before this one never finished, in the middle of a sentence of the log's.
pub fn count_words(unfinished: u32) -> String {
    if unfinished == 1 {
        "the last start ended before the window was up".to_owned()
    } else {
        format!("the last {unfinished} starts ended before the window was up")
    }
}

/// The log's line, in English.
fn log_words(unfinished: u32, software: bool) -> String {
    let last = if unfinished == 1 {
        "an unfinished start: the last time, SoftPresenter ended before its window was up".to_owned()
    } else {
        format!("unfinished starts: the last {unfinished} times, SoftPresenter ended before its window was up")
    };
    let now =
        if software { ". This start tries software graphics first; the next uses the usual graphics" } else { "" };
    format!("{last}{now}")
}

/// What the message says: what happened, what this start does about it, where the log is, and where
/// to tell us.
fn words(unfinished: u32, software: bool, folder: &Path) -> String {
    let mut said = vec![if unfinished == 1 {
        t(
            "dialogs.unfinished_start.once",
            "The last time, SoftPresenter stopped before its window opened. It is starting again now.",
        )
        .to_owned()
    } else {
        t(
            "dialogs.unfinished_start.again",
            "SoftPresenter stopped before its window opened, more than once in a row. It is starting again now.",
        )
        .to_owned()
    }];
    if software {
        said.push(
            t(
                "dialogs.unfinished_start.software",
                "This time it tries without the graphics card, which is slower. Once it has opened, the next start uses the graphics card again.",
            )
            .to_owned(),
        );
    }
    said.push(tf(
        "dialogs.unfinished_start.log",
        "SoftPresenter.log in this folder says when it started, and may say why it stopped: {folder}",
        &[("folder", &folder.display().to_string())],
    ));
    said.push(tf(
        "dialogs.unfinished_start.tell",
        "If it keeps happening, tell us which computer this is: {address}",
        &[("address", crate::no_graphics::ISSUES)],
    ));
    said.join("\n\n")
}

/// Says that the last start, or the last few, never finished: in the log, and, unless `quiet`, in
/// a message window, waited for until it is closed or [`WAIT`] is over. Whether the message is
/// still open: nothing else of the start's may come up over its keys then.
#[must_use]
pub fn say(unfinished: u32, software: bool, quiet: bool) -> bool {
    crate::applog::event("start", &log_words(unfinished, software));
    if quiet {
        return false;
    }
    let Some(folder) = crate::applog::folder() else { return false };
    learn_language();
    let (tell, told) = std::sync::mpsc::channel::<()>();
    let title = t("dialogs.unfinished_start.title", "SoftPresenter didn't finish starting").to_owned();
    let go_on = t("dialogs.unfinished_start.continue", "Continue").to_owned();
    let open = t("dialogs.unfinished_start.open_folder", "Open Folder").to_owned();
    let words = words(unfinished, software, &folder);
    // A thread of its own, which outlives the wait: a folder asked for later still opens. If it
    // can't be had, `tell` goes with it and the start goes on at once.
    let _ = std::thread::Builder::new().name("unfinished start".to_owned()).spawn(move || {
        // The window that doesn't need the program's first thread, on every system (`show` alone
        // would, on a Mac).
        let shown = rfd::AsyncMessageDialog::new()
            .set_level(rfd::MessageLevel::Warning)
            .set_title(title)
            .set_description(words)
            // The first is the default.
            .set_buttons(rfd::MessageButtons::OkCancelCustom(go_on, open.clone()))
            .show();
        let answer = answered(shown);
        if crate::no_graphics::report_chosen(&answer, &open)
            && let Err(e) = open_folder(&folder)
        {
            crate::applog::problem("start", &format!("The log's folder couldn't be opened: {e}"));
        }
        let _ = tell.send(());
    });
    let open_still = left_open(&told, WAIT);
    if open_still {
        crate::applog::event("start", "nobody answered the message about it; the start goes on");
    }
    open_still
}

/// Waits for the message's thread to tell of an answer, for `wait` at most: whether the message is
/// open still. One that never came up, its thread gone without a word, isn't.
fn left_open(told: &Receiver<()>, wait: Duration) -> bool {
    told.recv_timeout(wait) == Err(RecvTimeoutError::Timeout)
}

/// What a message window's answer comes to, looked for until it is there.
fn answered<T>(shown: impl Future<Output = T>) -> T {
    let mut shown = std::pin::pin!(shown);
    let mut context = Context::from_waker(Waker::noop());
    let began = Instant::now();
    loop {
        if let Poll::Ready(answer) = shown.as_mut().poll(&mut context) {
            crate::applog::event("start", &format!("the message was closed after {} s", began.elapsed().as_secs()));
            return answer;
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// The language the message is in, asked for early: the rest of the start learns it later.
fn learn_language() {
    crate::one_copy::learn_language();
    if !cfg!(windows) && std::env::var_os("SOFTPRESENTER_LANGUAGE").is_none() {
        crate::i18n::set_computer(&crate::system_language::read_system());
    }
}

/// Opens a folder in the computer's own file window.
pub(crate) fn open_folder(folder: &Path) -> std::io::Result<()> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(folder).spawn().map(|_| ())
}

/// Shows a file picked out in the computer's own file window (on Linux, whose file windows have no one
/// way to do that, its folder).
pub(crate) fn show_file(file: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = std::process::Command::new("open");
        command.arg("-R").arg(file);
        command
    };
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        // Explorer reads its own command line: the quotes go round the path alone (which can't hold one).
        let mut command = std::process::Command::new("explorer");
        let mut select = std::ffi::OsString::from("/select,\"");
        select.push(file);
        select.push("\"");
        command.raw_arg(select);
        command
    };
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut command = {
        let mut command = std::process::Command::new("xdg-open");
        command.arg(file.parent().unwrap_or(file));
        command
    };
    command.spawn().map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};

    #[test]
    fn software_graphics_are_tried_after_two_starts_in_a_row_that_never_finished() {
        assert!(!tries_software(0, false, false) && !tries_software(0, false, true), "the last one finished");
        assert!(!tries_software(1, false, false), "once may be anything");
        assert!(tries_software(1, false, true), "software graphics worked after others hadn't");
        assert!(tries_software(2, false, false) && tries_software(3, false, false));
        assert!(!tries_software(3, true, false) && !tries_software(2, true, true), "they had their turn");
        for system in ["windows", "linux"] {
            assert!(may_try(false, system) && !may_try(true, system), "not where the person chose");
        }
        assert!(!may_try(false, "macos"), "a Mac has none");
    }

    #[test]
    fn the_message_says_what_happened_what_is_tried_and_where_the_log_is() {
        let folder = Path::new("/the/log's/folder");
        with_language(Language::English, || {
            let once = words(1, false, folder);
            assert_eq!(
                once,
                "The last time, SoftPresenter stopped before its window opened. It is starting again now.\n\n\
                 SoftPresenter.log in this folder says when it started, and may say why it stopped: /the/log's/folder\n\n\
                 If it keeps happening, tell us which computer this is: github.com/esraell/SoftPresenter/issues"
            );
            let twice = words(2, true, folder);
            assert!(
                twice.contains("more than once in a row") && twice.contains("without the graphics card"),
                "{twice}"
            );
        });
        let mut said = Vec::new();
        for language in [Language::Spanish, Language::Russian, Language::Ukrainian, Language::German] {
            for (unfinished, software) in [(1, false), (2, true)] {
                let words = with_language(language, || words(unfinished, software, folder));
                for part in ["SoftPresenter.log", "/the/log's/folder", "github.com/esraell/SoftPresenter/issues"] {
                    assert!(words.contains(part), "{part:?} in {words:?}");
                }
                assert!(!words.contains('{') && !words.contains("starting again"), "{words}");
                assert!(!said.contains(&words), "in a language of its own: {words}");
                said.push(words);
            }
        }
    }

    #[test]
    fn the_log_says_how_many_starts_never_finished_and_what_this_one_does() {
        assert_eq!(
            log_words(1, false),
            "an unfinished start: the last time, SoftPresenter ended before its window was up"
        );
        assert_eq!(
            log_words(2, true),
            "unfinished starts: the last 2 times, SoftPresenter ended before its window was up. This start tries \
             software graphics first; the next uses the usual graphics"
        );
        assert_eq!(count_words(1), "the last start ended before the window was up");
        assert_eq!(count_words(3), "the last 3 starts ended before the window was up");
    }

    #[test]
    fn a_message_is_left_open_only_when_no_answer_came_in_time() {
        let (tell, told) = std::sync::mpsc::channel();
        let soon = Duration::from_millis(20);
        assert!(left_open(&told, soon), "nobody answered");
        tell.send(()).unwrap();
        assert!(!left_open(&told, soon), "answered");
        drop(tell);
        assert!(!left_open(&told, soon), "it couldn't be shown");
    }

    /// An answer that isn't there at the first look is waited for, with nothing to wake the look.
    #[test]
    fn an_answer_that_comes_late_is_still_taken() {
        let mut looks = 0;
        let late = std::future::poll_fn(move |_| {
            looks += 1;
            if looks < 3 { Poll::Pending } else { Poll::Ready("Open Folder") }
        });
        assert_eq!(answered(late), "Open Folder");
    }
}
