//! Reading from the network with a time limit, and losing nothing by it.
//!
//! On Windows a packet that comes just as a read's time is up can be lost: of the sound's packets one
//! in some four hundred was, on the PC this was measured on, and none with a look before each read. So
//! there the wait is a look, which takes nothing, and what has come is read after it. (Microsoft calls
//! a socket whose read timed out one in an indeterminate state. Waiting for it by `WSAPoll` would keep
//! clear of that too, but needs unsafe code.) No loss of this kind is known on a Mac or on Linux.

use std::io::{ErrorKind, Read, Result};
use std::net::{SocketAddr, TcpStream, UdpSocket};

/// Whether a read or a look ended because its time was up.
pub fn nothing_came(error: &std::io::Error) -> bool {
    matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut)
}

/// A connection with a time limit on its reads, to read from. The limit is to be set on this very
/// handle: on Windows it doesn't hold for another one of the same connection.
pub struct Coming<'a>(pub &'a TcpStream);

impl Read for Coming<'_> {
    fn read(&mut self, into: &mut [u8]) -> Result<usize> {
        if cfg!(windows) {
            self.0.peek(&mut [0])?;
        }
        let mut stream = self.0;
        stream.read(into)
    }
}

/// The next packet of a socket with a time limit on its reads.
pub fn packet(socket: &UdpSocket, into: &mut [u8]) -> Result<(usize, SocketAddr)> {
    if cfg!(windows)
        && let Err(error) = socket.peek_from(into)
        && nothing_came(&error)
    {
        return Err(error);
    }
    // (Any other trouble, such as a packet longer than there is room for, is the read's to tell: the
    // look would meet the same one again.)
    socket.recv_from(into)
}
