//! Whether a picture's file answers.
//!
//! Each operation on a picture's file is noted for as long as it lasts ([`ask`]), so that no other waits
//! behind one that never answers (`sp_render::Readers`).
//!
//! What the system reads by itself (a Mac's own picture reader, a video's still) can't be noted.
//! [`super::read_through`] and [`super::read_start`] read those files here first.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub use sp_render::{AtFile, ask};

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
