//! Whether a picture's file answers.
//!
//! A file on a drive or a share that has gone may never answer, and nothing ends an operation the
//! system is in: the thread that asked stays there. Others must not wait behind it, but a reading that
//! only takes long (a large picture being unpacked, or waiting for its turn) is no such thing. So each
//! operation on a picture's file is noted for as long as it lasts ([`ask`]): a file doesn't answer when
//! one single operation on it lasts too long.
//!
//! What the system reads by itself (a Mac's own picture reader, a video's still) can't be noted.
//! [`super::read_through`] and [`super::read_start`] read those files here first.

use std::cell::RefCell;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Since when a thread has been in the operation on a file it is in, if it is in one: shared by that
/// thread and whoever waits for it.
#[derive(Clone, Debug, Default)]
pub struct AtFile(Arc<Mutex<Option<Instant>>>);

thread_local! {
    static MINE: RefCell<AtFile> = RefCell::default();
}

impl AtFile {
    /// This thread's.
    pub fn mine() -> AtFile {
        MINE.with_borrow(AtFile::clone)
    }

    /// Has this one be the thread's, from now on.
    pub fn be_mine(self) {
        MINE.set(self);
    }

    pub fn is(&self, other: &AtFile) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    fn note(&self, since: Option<Instant>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = since;
    }

    /// When its file will not have answered for `within`, if it stays in the operation it is in at `now`,
    /// or goes into one straight after: to be looked at again then. In the past for one that doesn't
    /// answer.
    pub fn due(&self, now: Instant, within: Duration) -> Instant {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).unwrap_or(now) + within
    }

    /// Whether its file hasn't answered for `within`.
    pub fn hangs(&self, now: Instant, within: Duration) -> bool {
        self.due(now, within) <= now
    }
}

/// Does one operation on a file, noted while it lasts.
pub fn ask<T>(operation: impl FnOnce() -> T) -> T {
    struct Noted(AtFile);
    impl Drop for Noted {
        fn drop(&mut self) {
            self.0.note(None);
        }
    }
    let noted = Noted(AtFile::mine());
    noted.0.note(Some(Instant::now()));
    operation()
}

/// A file whose every operation is noted. One that answered so late that the turn to unpack went to
/// another picture waits for it again before it goes on.
#[derive(Debug)]
pub struct Answering(File);

impl Answering {
    pub fn open(path: &Path) -> std::io::Result<Answering> {
        ask(|| File::open(path)).map(Answering)
    }
}

impl Read for Answering {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let read = ask(|| self.0.read(into));
        super::take_turn_back()?;
        read
    }
}

impl Seek for Answering {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let at = ask(|| self.0.seek(to));
        super::take_turn_back()?;
        at
    }
}
