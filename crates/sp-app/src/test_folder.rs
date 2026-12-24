//! The folder a test makes its files in, for the tests of every crate here (each takes this file in with
//! `#[path]`). It is one for each test, made the first time the test asks, and it goes when the test's
//! thread ends: when the test passes, and when it panics.
//!
//! It is `sp-tests/<process>/<number>` in the system's temporary folder. A run that is killed leaves its
//! own; whoever starts the runs can see by the process which are old. No test takes away another run's.
//!
//! The name is short, as a Mac's temporary folder is long and a socket's whole path may have about 100
//! letters.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

thread_local! {
    static MINE: Mine = Mine::made();
}

/// This test's own folder; it is there. A thread the test starts has another, which goes when that thread
/// ends: ask on the test's own thread, and hand the path on.
pub fn folder() -> PathBuf {
    MINE.with(|mine| mine.0.clone())
}

/// A folder made here, and nobody else's: only [`Mine::made`] makes one.
struct Mine(PathBuf);

impl Mine {
    fn made() -> Mine {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let (temporary, process) = (std::env::temp_dir(), std::process::id().to_string());
        let mut why = None;
        // (Where another user of the computer made `sp-tests`, one beside it.)
        for all in ["sp-tests".to_owned(), format!("sp-tests-{process}")] {
            let run = temporary.join(all).join(&process);
            // A place may be taken by an earlier process of the same number, and the test before this one may
            // just be taking the run's empty folder away: the next number then.
            for _ in 0..100 {
                let mine = run.join(NEXT.fetch_add(1, Ordering::Relaxed).to_string());
                // `create_dir` refuses a place where anything is, a link too: what it makes is ours.
                match std::fs::create_dir_all(&run).and_then(|()| std::fs::create_dir(&mine)) {
                    Ok(()) => return Mine(mine),
                    Err(e) => why = Some(e),
                }
            }
        }
        panic!("no folder for a test could be made in {}: {why:?}", temporary.display());
    }
}

impl Drop for Mine {
    /// What can't go stays, and the test is as green or red as it was: on Windows a file still open, or
    /// what a thread the test left running writes meanwhile. Such a thread mostly ends right after the
    /// test, so it is tried again for a moment.
    fn drop(&mut self) {
        for wait in [0, 50, 200] {
            std::thread::sleep(Duration::from_millis(wait));
            if gone(&self.0) {
                break;
            }
        }
        // The run's folder, once it is empty.
        if let Some(run) = self.0.parent() {
            let _ = std::fs::remove_dir(run);
        }
    }
}

/// Takes the folder away, never through a link: not one put in its place, nor one in it.
fn gone(folder: &Path) -> bool {
    match std::fs::symlink_metadata(folder) {
        Ok(what) => what.is_dir() && std::fs::remove_dir_all(folder).is_ok(),
        Err(e) => e.kind() == ErrorKind::NotFound,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tests_folder_goes_when_it_ends_also_by_a_panic() {
        let mine = folder();
        assert!(mine.is_dir() && mine.starts_with(std::env::temp_dir()));
        assert_eq!(folder(), mine, "one for the whole test");
        for panics in [false, true] {
            let (send, told) = std::sync::mpsc::channel();
            let ended = std::thread::spawn(move || {
                let theirs = folder();
                std::fs::create_dir_all(theirs.join("Songs/Old")).unwrap();
                std::fs::write(theirs.join("Songs/Old/One.txt"), "One").unwrap();
                send.send(theirs).unwrap();
                // (Not `panic!`, which would write to the test's output.)
                if panics {
                    std::panic::resume_unwind(Box::new(()));
                }
            })
            .join();
            assert_eq!(ended.is_err(), panics);
            let theirs = told.recv().unwrap();
            assert!(theirs != mine && !theirs.exists(), "{}", theirs.display());
        }
        assert!(mine.is_dir(), "each takes only its own");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_never_followed() {
        let kept = folder().join("kept");
        std::fs::create_dir(&kept).unwrap();
        std::fs::write(kept.join("One.txt"), "One").unwrap();
        // One in the folder, and one in its place.
        let own = folder().join("own");
        std::fs::create_dir(&own).unwrap();
        std::os::unix::fs::symlink(&kept, own.join("link")).unwrap();
        assert!(gone(&own) && !own.exists());
        std::os::unix::fs::symlink(&kept, &own).unwrap();
        assert!(!gone(&own));
        assert!(kept.join("One.txt").is_file());
    }
}
