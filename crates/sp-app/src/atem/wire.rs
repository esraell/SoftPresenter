//! The bytes of the switcher's protocol: a datagram's 12-byte header, and the commands packed
//! after it. Everything is big-endian. Every read checks the length first, so a datagram cut
//! short or made up is dropped, never indexed past its end.
//!
//! - **Header:** bytes 0–1 hold 5 bits of flags and 11 bits of the whole length; 2–3 the session
//!   id; 4–5 the packet id being acknowledged; 6–7 the packet id a resend is asked from; 10–11
//!   this packet's own id.
//! - **Command:** a 16-bit length (its 8-byte head included), two unused bytes, four letters,
//!   then the body.

/// The header's length.
pub const HEADER: usize = 12;
/// Packet ids are 15 bits: they wrap here.
pub const MAX_ID: u16 = 1 << 15;
/// The largest datagram the 11-bit length can say.
pub const MAX_DATAGRAM: usize = 0x07ff;

/// The sender wants this packet acknowledged.
pub const ACK_REQUEST: u8 = 0x01;
/// A hello, its answer, or a goodbye.
pub const HELLO: u8 = 0x02;
/// Sent again.
pub const RESEND: u8 = 0x04;
/// Asks the other side to send again, from the id in bytes 6–7.
pub const RESEND_REQUEST: u8 = 0x08;
/// Acknowledges the id in bytes 4–5.
pub const ACK: u8 = 0x10;

/// The first payload byte of a hello from the client.
pub const STATUS_HELLO: u8 = 0x01;
/// The switcher's answer: accepted.
pub const STATUS_ACCEPTED: u8 = 0x02;
/// The switcher's answer: every client slot is taken.
pub const STATUS_FULL: u8 = 0x03;
/// From the client: goodbye. From a switcher, some sources read it as "start again".
pub const STATUS_GOODBYE: u8 = 0x04;

/// A datagram's header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub flags: u8,
    pub session: u16,
    pub acked: u16,
    pub resend_from: u16,
    pub id: u16,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let pair = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_be_bytes([pair[0], pair[1]]))
}

/// Reads a datagram: its header and what follows it. `None` for one too short, or whose length
/// isn't the length it says.
pub fn read(datagram: &[u8]) -> Option<(Header, &[u8])> {
    if datagram.len() < HEADER || datagram.len() > MAX_DATAGRAM {
        return None;
    }
    let first = u16_at(datagram, 0)?;
    if usize::from(first & 0x07ff) != datagram.len() {
        return None;
    }
    let header = Header {
        flags: (first >> 11) as u8,
        session: u16_at(datagram, 2)?,
        acked: u16_at(datagram, 4)?,
        resend_from: u16_at(datagram, 6)?,
        id: u16_at(datagram, 10)?,
    };
    Some((header, &datagram[HEADER..]))
}

/// Builds a datagram. `None` when the payload is too long for one.
pub fn datagram(header: Header, payload: &[u8]) -> Option<Vec<u8>> {
    let length = HEADER + payload.len();
    if length > MAX_DATAGRAM {
        return None;
    }
    let mut bytes = Vec::with_capacity(length);
    bytes.extend_from_slice(&((u16::from(header.flags & 0x1f) << 11) | length as u16).to_be_bytes());
    bytes.extend_from_slice(&header.session.to_be_bytes());
    bytes.extend_from_slice(&header.acked.to_be_bytes());
    bytes.extend_from_slice(&header.resend_from.to_be_bytes());
    bytes.extend_from_slice(&[0, 0]);
    bytes.extend_from_slice(&header.id.to_be_bytes());
    bytes.extend_from_slice(payload);
    Some(bytes)
}

/// A hello or a goodbye: 20 bytes, the status in the first payload byte. Byte 9 is `0x3a` in a
/// hello, as the open clients send it.
pub fn greeting(session: u16, status: u8) -> Vec<u8> {
    let mut bytes = vec![0u8; 20];
    bytes[0] = HELLO << 3;
    bytes[1] = 20;
    bytes[2..4].copy_from_slice(&session.to_be_bytes());
    if status == STATUS_HELLO {
        bytes[9] = 0x3a;
    }
    bytes[12] = status;
    bytes
}

/// An acknowledgement of `id`.
pub fn ack(session: u16, id: u16) -> Vec<u8> {
    let header = Header { flags: ACK, session, acked: id, resend_from: 0, id: 0 };
    datagram(header, &[]).unwrap_or_default()
}

/// One command's bytes: its length, two unused bytes, its four letters and its body.
pub fn command(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(8 + body.len());
    bytes.extend_from_slice(&((8 + body.len()) as u16).to_be_bytes());
    bytes.extend_from_slice(&[0, 0]);
    bytes.extend_from_slice(name);
    bytes.extend_from_slice(body);
    bytes
}

/// The commands in a payload, each as its four letters and its body. Stops at the first whose
/// length can't be right.
pub fn commands(mut payload: &[u8]) -> impl Iterator<Item = ([u8; 4], &[u8])> {
    std::iter::from_fn(move || {
        let length = usize::from(u16_at(payload, 0)?);
        if length < 8 || length > payload.len() {
            return None;
        }
        let (this, rest) = payload.split_at(length);
        payload = rest;
        Some(([this[4], this[5], this[6], this[7]], &this[8..]))
    })
}

/// Whether an acknowledgement of `acked` covers packet `id`: it, or one shortly before it, with
/// the ids wrapping at [`MAX_ID`].
pub fn covers(acked: u16, id: u16) -> bool {
    let distance = (i32::from(acked) - i32::from(id)).rem_euclid(i32::from(MAX_ID));
    distance < i32::from(MAX_ID / 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hello_is_the_twenty_bytes_the_open_clients_send() {
        assert_eq!(
            greeting(0x53ab, STATUS_HELLO),
            [0x10, 0x14, 0x53, 0xab, 0, 0, 0, 0, 0, 0x3a, 0, 0, 0x01, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            greeting(0x8003, STATUS_GOODBYE),
            [0x10, 0x14, 0x80, 0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0x04, 0, 0, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn an_ack_is_twelve_bytes_naming_the_packet() {
        assert_eq!(ack(0x8001, 0x0102), [0x80, 0x0c, 0x80, 0x01, 0x01, 0x02, 0, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_datagram_is_read_back_and_a_wrong_length_is_dropped() {
        let header = Header { flags: ACK_REQUEST, session: 0x8001, acked: 0, resend_from: 0, id: 7 };
        let bytes = datagram(header, &command(b"DCut", &[0, 0, 0, 0])).unwrap();
        assert_eq!(
            bytes,
            [0x08, 0x18, 0x80, 0x01, 0, 0, 0, 0, 0, 0, 0, 7, 0, 12, 0, 0, b'D', b'C', b'u', b't', 0, 0, 0, 0]
        );
        let (read_header, payload) = read(&bytes).unwrap();
        assert_eq!(read_header, header);
        assert_eq!(commands(payload).collect::<Vec<_>>(), [(*b"DCut", &[0u8, 0, 0, 0][..])]);
        assert!(read(&bytes[..bytes.len() - 1]).is_none());
        assert!(read(&bytes[..5]).is_none());
        assert!(datagram(header, &[0; 2040]).is_none());
    }

    #[test]
    fn commands_stop_at_a_length_that_cannot_be_right() {
        let mut payload = command(b"VidM", &[8, 0, 0, 0]);
        payload.extend_from_slice(&[0, 4, 0, 0, b'B', b'a', b'd', b'!']);
        assert_eq!(commands(&payload).count(), 1);
        let mut long = command(b"VidM", &[8, 0, 0, 0]);
        long[1] = 200;
        assert_eq!(commands(&long).count(), 0);
        assert_eq!(commands(&[0, 8, 0]).count(), 0);
    }

    #[test]
    fn an_ack_covers_what_came_shortly_before_it_across_the_wrap() {
        assert!(covers(5, 5));
        assert!(covers(5, 3));
        assert!(!covers(5, 6));
        assert!(covers(1, MAX_ID - 1));
        assert!(!covers(MAX_ID - 1, 1));
    }
}
