//! Being told to stop on a Mac and Linux (SIGTERM). The app's side is its own `stop_signal`.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::sync::OnceLock;

use nix::errno::Errno;
use nix::sys::signal::{SaFlags, SigAction, SigHandler, SigSet, Signal, raise, sigaction};

/// The end of the socket pair the handler writes to. Set before the handler is, and never closed.
static TOLD: OnceLock<UnixStream> = OnceLock::new();

/// Waits to be told to stop.
pub struct Told(UnixStream);

impl Told {
    /// Until the first signal comes. An error: it can't be waited for.
    pub fn wait(&mut self) -> std::io::Result<()> {
        self.0.read_exact(&mut [0])
    }
}

/// All that happens inside the signal: a byte is written to the socket.
extern "C" fn told(_signal: std::ffi::c_int) {
    // What the interrupted code was about to read of its own last call is left as it was.
    let before = Errno::last_raw();
    if let Some(mut socket) = TOLD.get() {
        // One write(2) or send(2), whichever std uses for a socket: a handler may call both. The
        // socket is empty, and set never to wait.
        let _ = socket.write(&[1]);
    }
    Errno::set_raw(before);
}

/// Takes the first SIGTERM from here on: whoever waits is told, and nothing else happens. A second
/// one ends the program at once, as the system does by itself. The programs this one starts are
/// ended by theirs as ever: a handler isn't handed on to them. Once in a run.
pub fn take() -> std::io::Result<Told> {
    let (waits, tells) = UnixStream::pair()?;
    // Never waits, whatever is in it.
    tells.set_nonblocking(true)?;
    TOLD.set(tells).map_err(|_| std::io::Error::other("the signal is taken already"))?;
    let flags = SaFlags::SA_RESETHAND | SaFlags::SA_RESTART;
    let action = SigAction::new(SigHandler::Handler(told), flags, SigSet::empty());
    // SAFETY: `told` has a handler's signature and lives as long as the program. All it does is
    // allowed in a handler: it reads a `OnceLock` set before this call and never changed after
    // (no lock, no allocation), makes one call of write(2) or send(2) (std chooses; POSIX allows both
    // in a handler), and puts errno back.
    unsafe { sigaction(Signal::SIGTERM, &action) }?;
    Ok(Told(waits))
}

/// Ends the program as a SIGTERM does by itself, once the first has come ([`take`]).
pub fn end_by_it() {
    let _ = raise(Signal::SIGTERM);
}
