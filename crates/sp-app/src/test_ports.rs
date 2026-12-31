//! The ports a test names itself, for the unit tests and the end-to-end tests (which take this file in
//! with `#[path]`): one a server is told to listen on, or one nothing listens on.
//!
//! A port the system chose (port 0) and the test let go again is anybody's: the system gives it to the
//! next listener or outgoing connection that asks for one, of any test running beside this one, and the
//! server then says that its port is in use by another program. These are below the ports a system chooses
//! from (from 32768 on Linux, from 49152 on a Mac and on Windows), so nobody is given one unasked.
//!
//! They begin at 28500, clear of what services listen on by habit, so that no test ever stands in the way
//! of a live one that starts just then: Minecraft and its RCON and query (24454 to 25585; one of our test
//! computers runs it), games' and databases' servers (26000, 27015 to 27050), and Companion's Stream Deck
//! plugin (28492). They end below 32000, before Plex (32400). NDI, OBS, RTMP, ATEM switchers and mixers,
//! and SoftPresenter's own ports, are all below 20000 or above 49151.
//!
//! Tests run in several processes at once. Each process holds a row of ports for itself, by listening on
//! the row's first one for as long as it runs: the system lets one process do that, and frees the row
//! however the process ends. The others of the row are handed out, each once.

use std::net::{Ipv4Addr, TcpListener};
use std::sync::Mutex;

const FIRST: u16 = 28_500;
const ROW: u16 = 16;
const ROWS: u16 = 218;

/// A port nothing listens on now, below those the system chooses from, and handed out to no other test
/// that runs at the same time.
pub fn free() -> u16 {
    static MINE: Mutex<Option<Ports>> = Mutex::new(None);
    let mut mine = MINE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    mine.get_or_insert_with(Ports::new).free()
}

/// The rows one process holds.
pub struct Ports {
    /// Each row's first port, listened on.
    held: Vec<TcpListener>,
    /// The row to try next: begun at the process's number, so that a row let go rests a while before the
    /// next process has it.
    next_row: u16,
    /// Of the row held last, those not handed out.
    left: std::ops::Range<u16>,
}

impl Ports {
    pub fn new() -> Ports {
        let next_row = (std::process::id() % u32::from(ROWS)) as u16;
        Ports { held: Vec::new(), next_row, left: 0..0 }
    }

    pub fn free(&mut self) -> u16 {
        loop {
            let port = self.left.next().unwrap_or_else(|| self.another_row());
            if listen(port).is_some() {
                return port;
            }
        }
    }

    /// Holds one more row, and gives the first port of it that is handed out.
    fn another_row(&mut self) -> u16 {
        for _ in 0..ROWS {
            let first = FIRST + self.next_row * ROW;
            self.next_row = (self.next_row + 1) % ROWS;
            if let Some(held) = listen(first) {
                self.held.push(held);
                self.left = first + 2..first + ROW;
                return first + 1;
            }
        }
        panic!("no row of ports from {FIRST} up is free");
    }
}

/// Listening there, where nobody does yet.
fn listen(port: u16) -> Option<TcpListener> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, port)).ok()
}
