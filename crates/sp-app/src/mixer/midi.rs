//! Reading a stream of MIDI bytes from the network into whole messages. The bytes can arrive cut
//! anywhere (a TCP read ends where it ends), with running status (a message's status byte left
//! out because it is the same as the last one's), with real-time bytes (clock, active sensing)
//! in the middle of a message, and with system exclusive messages, which are skipped as they go
//! by and never kept, so nothing the desk (or anything else on the network) sends can make the
//! reader hold more than two bytes. No byte value can make it panic.

/// A whole channel message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    /// A control change (`Bn`): its number and value.
    Control {
        channel: u8,
        number: u8,
        value: u8,
    },
    /// A program change (`Cn`).
    Program {
        channel: u8,
        program: u8,
    },
    NoteOn {
        channel: u8,
        note: u8,
        velocity: u8,
    },
    /// A note off (`8n`), or a note on with no velocity, which means the same.
    NoteOff {
        channel: u8,
        note: u8,
    },
}

/// What has been read of the message under way.
#[derive(Clone, Debug, Default)]
pub struct Reader {
    /// The channel message's status byte in force (running status), if any.
    status: Option<u8>,
    /// Its first data byte, for a message that has two.
    first: Option<u8>,
    /// Inside a system exclusive message, whose bytes are skipped.
    sysex: bool,
}

impl Reader {
    /// Reads `bytes`, adding each message they finish to `out`.
    pub fn feed(&mut self, bytes: &[u8], out: &mut Vec<Message>) {
        for &byte in bytes {
            if byte >= 0xF8 {
                // Real-time: may come anywhere, even inside a message, and changes nothing.
                continue;
            }
            if byte & 0x80 != 0 {
                // A status byte. A channel message's starts running status; system exclusive and
                // the system common messages (F0–F7) end it, and their data is skipped.
                self.first = None;
                self.sysex = byte == 0xF0;
                self.status = (byte < 0xF0).then_some(byte);
                continue;
            }
            if self.sysex {
                continue;
            }
            let Some(status) = self.status else { continue };
            let channel = status & 0x0F;
            match status & 0xF0 {
                0xC0 => out.push(Message::Program { channel, program: byte }),
                // Channel pressure: one data byte, not wanted.
                0xD0 => {}
                kind => match self.first.take() {
                    None => self.first = Some(byte),
                    Some(first) => match kind {
                        0x80 => out.push(Message::NoteOff { channel, note: first }),
                        0x90 if byte == 0 => out.push(Message::NoteOff { channel, note: first }),
                        0x90 => out.push(Message::NoteOn { channel, note: first, velocity: byte }),
                        0xB0 => out.push(Message::Control { channel, number: first, value: byte }),
                        // Key pressure and pitch bend: not wanted.
                        _ => {}
                    },
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(bytes: &[u8]) -> Vec<Message> {
        let mut out = Vec::new();
        Reader::default().feed(bytes, &mut out);
        out
    }

    fn cc(number: u8, value: u8) -> Message {
        Message::Control { channel: 0, number, value }
    }

    /// A mute on for Ip1, as the protocol document writes it.
    const MUTE_ON: [u8; 12] = [0xB0, 0x63, 0x00, 0xB0, 0x62, 0x00, 0xB0, 0x06, 0x00, 0xB0, 0x26, 0x01];

    #[test]
    fn reads_whole_messages() {
        assert_eq!(read(&MUTE_ON), vec![cc(0x63, 0), cc(0x62, 0), cc(0x06, 0), cc(0x26, 1)]);
        assert_eq!(
            read(&[0xB0, 0x00, 0x00, 0xC0, 0x06]),
            vec![cc(0x00, 0), Message::Program { channel: 0, program: 6 }]
        );
        assert_eq!(
            read(&[0x90, 0x30, 0x7F, 0x80, 0x30, 0x00, 0x90, 0x31, 0x00]),
            vec![
                Message::NoteOn { channel: 0, note: 0x30, velocity: 0x7F },
                Message::NoteOff { channel: 0, note: 0x30 },
                Message::NoteOff { channel: 0, note: 0x31 },
            ]
        );
    }

    #[test]
    fn running_status_carries_on() {
        // B0 once, then three more controls without their status byte.
        let bytes = [0xB0, 0x63, 0x00, 0x62, 0x00, 0x06, 0x00, 0x26, 0x01];
        assert_eq!(read(&bytes), read(&MUTE_ON));
    }

    #[test]
    fn a_stream_cut_anywhere_reads_the_same() {
        let mut stream = MUTE_ON.to_vec();
        stream.extend([0xB0, 0x00, 0x00, 0xC0, 0x3F]);
        stream.extend([0xB0, 0x63, 0x40, 0x62, 0x00, 0x06, 0x62, 0x26, 0x00]);
        let whole = read(&stream);
        assert_eq!(whole.len(), 10);
        for cut in 0..=stream.len() {
            let mut reader = Reader::default();
            let mut out = Vec::new();
            reader.feed(&stream[..cut], &mut out);
            reader.feed(&stream[cut..], &mut out);
            assert_eq!(out, whole, "cut at byte {cut}");
        }
        // And one byte at a time.
        let mut reader = Reader::default();
        let mut out = Vec::new();
        for byte in &stream {
            reader.feed(std::slice::from_ref(byte), &mut out);
        }
        assert_eq!(out, whole);
    }

    #[test]
    fn real_time_bytes_inside_a_message_change_nothing() {
        let mut bytes = Vec::new();
        for byte in MUTE_ON {
            bytes.push(byte);
            bytes.push(0xF8);
            bytes.push(0xFE);
        }
        assert_eq!(read(&bytes), read(&MUTE_ON));
    }

    #[test]
    fn system_exclusive_is_skipped_and_ends_running_status() {
        let mut bytes = vec![0xF0, 0x00, 0x00, 0x1A, 0x50, 0x10, 0x01, 0x00, 0x00, 0x12, 0xF7];
        bytes.extend(MUTE_ON);
        assert_eq!(read(&bytes), read(&MUTE_ON));
        // Data after a system exclusive with no new status byte belongs to nothing.
        assert!(read(&[0xB0, 0x63, 0x00, 0xF0, 0x01, 0xF7, 0x62, 0x00]).len() == 1);
        // A system exclusive that never ends keeps nothing, however long it runs.
        let endless: Vec<u8> = std::iter::once(0xF0).chain(std::iter::repeat_n(0x11, 100_000)).collect();
        let mut reader = Reader::default();
        let mut out = Vec::new();
        reader.feed(&endless, &mut out);
        assert!(out.is_empty());
        reader.feed(&MUTE_ON, &mut out);
        assert_eq!(out, read(&MUTE_ON), "a new status byte ends it");
    }

    #[test]
    fn any_bytes_at_all_never_panic() {
        // Every byte value, in a few orders.
        let all: Vec<u8> = (0..=255u8).collect();
        let _ = read(&all);
        let _ = read(&all.iter().rev().copied().collect::<Vec<u8>>());
        let mut x: u32 = 12345;
        let noise: Vec<u8> = (0..50_000)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (x >> 16) as u8
            })
            .collect();
        let _ = read(&noise);
    }

    #[test]
    fn other_channels_are_read_as_theirs() {
        assert_eq!(read(&[0xB3, 0x07, 0x40]), vec![Message::Control { channel: 3, number: 7, value: 0x40 }]);
    }
}
