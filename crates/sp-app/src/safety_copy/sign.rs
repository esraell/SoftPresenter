//! The sign that a start is copying the songs and settings first (`safety_copy::at_start`), which
//! the app's own window waits for. It is up only when the copy takes longer than a moment, and
//! goes when the copy is made or given up. On Windows the small window of every start says it
//! (`starting`). Elsewhere nothing of the app's can be on the screen yet, so it is a message of
//! the system's own, as a start that fails has (`no_graphics`): a dialog on a Mac, zenity's on
//! Linux where it is installed. Closing it changes nothing. None in a quiet run.

use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread::JoinHandle;
use std::time::Duration;

/// How long a copy takes before it is said.
const AFTER: Duration = Duration::from_millis(700);
/// The system's message closes by itself after this many seconds, should this program end badly.
#[cfg(any(not(windows), test))]
const CLOSES_AFTER: &str = "40";

/// The sign, from when it is asked for; dropped, it goes.
pub struct Sign {
    end: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

/// Puts the sign up in a moment, unless this run is `quiet`.
pub fn soon(quiet: bool) -> Option<Sign> {
    if quiet { None } else { Sign::after(AFTER, Shown::new) }
}

impl Sign {
    /// `show`s it once `wait` has passed; what that gives takes it down as it is dropped.
    fn after<T>(wait: Duration, show: impl FnOnce() -> T + Send + 'static) -> Option<Sign> {
        let (end, ended) = channel::<()>();
        let thread = std::thread::Builder::new()
            .name("copying sign".to_owned())
            .spawn(move || {
                if ended.recv_timeout(wait) == Err(RecvTimeoutError::Timeout) {
                    let shown = show();
                    let _ = ended.recv();
                    drop(shown);
                }
            })
            .ok()?;
        Some(Sign { end: Some(end), thread: Some(thread) })
    }
}

impl Drop for Sign {
    fn drop(&mut self) {
        drop(self.end.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The start's own small window, saying it is copying.
#[cfg(windows)]
struct Shown {
    /// The window was up before, saying that SoftPresenter is starting: it says so again.
    was_up: bool,
}

#[cfg(windows)]
impl Shown {
    fn new() -> Shown {
        let was_up = crate::starting::is_up();
        crate::starting::says_copying(true);
        Shown { was_up }
    }
}

#[cfg(windows)]
impl Drop for Shown {
    fn drop(&mut self) {
        if self.was_up {
            crate::starting::says_copying(false);
        } else {
            crate::starting::down();
        }
    }
}

/// The system's message, by the program that shows it; none where there is no such program.
#[cfg(not(windows))]
struct Shown(Option<std::process::Child>);

#[cfg(not(windows))]
impl Shown {
    fn new() -> Shown {
        // The app's own language isn't set yet, and isn't by this.
        let (choice, computer) = crate::one_copy::asked_language();
        let computer = if computer.is_empty() { crate::system_language::read_system() } else { computer };
        let language = crate::i18n::language_of(choice, &computer);
        let words = crate::i18n::with_language(language, crate::starting::copying_words);
        Shown(message(cfg!(target_os = "macos"), &words).spawn().ok())
    }
}

#[cfg(not(windows))]
impl Drop for Shown {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// The program that shows `words` until it is ended. The words are handed over beside the script,
/// never in it.
#[cfg(any(not(windows), test))]
fn message(mac: bool, words: &str) -> std::process::Command {
    use std::process::{Command, Stdio};
    let mut command = if mac {
        let mut command = Command::new("/usr/bin/osascript");
        let show = format!(
            "display dialog (item 1 of argv) with title \"SoftPresenter\" buttons {{\"OK\"}} default button 1 with icon note giving up after {CLOSES_AFTER}"
        );
        command.args(["-e", "on run argv", "-e", &show, "-e", "end run", words]);
        command
    } else {
        let mut command = Command::new("zenity");
        command.args(["--progress", "--pulsate", "--no-cancel", "--title=SoftPresenter", "--width=360"]);
        command.arg(format!("--timeout={CLOSES_AFTER}")).arg(format!("--text={words}"));
        command
    };
    // (Zenity's bar moves until what it reads from ends.)
    command.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    command
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

    use super::*;

    /// Counts ten more as it goes.
    struct Up(Arc<AtomicU32>);
    impl Drop for Up {
        fn drop(&mut self) {
            self.0.fetch_add(10, SeqCst);
        }
    }

    #[test]
    fn a_quick_copy_has_no_sign_and_a_slow_one_has_it_until_it_is_made() {
        let count = Arc::new(AtomicU32::new(0));
        let sign = |wait| {
            let count = count.clone();
            let (tell, told) = channel();
            let sign = Sign::after(wait, move || {
                count.fetch_add(1, SeqCst);
                let _ = tell.send(());
                Up(count)
            });
            (sign.unwrap(), told)
        };
        let (quick, _told) = sign(Duration::from_secs(60));
        drop(quick);
        assert_eq!(count.load(SeqCst), 0, "never shown, and not waited for");
        let (slow, told) = sign(Duration::ZERO);
        told.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(count.load(SeqCst), 1, "up while the copy is made");
        drop(slow);
        assert_eq!(count.load(SeqCst), 11, "gone once the start goes on");
        assert!(soon(true).is_none(), "none in a quiet run");
    }

    #[test]
    fn the_words_are_never_part_of_a_script() {
        let words = "Songs\" & (do shell script \"x\") & \"";
        let args = |mac| -> Vec<String> {
            message(mac, words).get_args().map(|arg| arg.to_string_lossy().into_owned()).collect()
        };
        let mac = args(true);
        assert_eq!(mac.last().map(String::as_str), Some(words));
        assert!(mac[..mac.len() - 1].iter().all(|arg| !arg.contains("shell")), "{mac:?}");
        assert!(args(false).contains(&format!("--text={words}")));
    }
}
