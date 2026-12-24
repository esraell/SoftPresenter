//! A video's HEVC access units with their times, as FFmpeg gives them without decoding
//! (`-c:v copy -f mpegts`), for a decoder of the computer's own that takes them one by one
//! (a Raspberry Pi's; see [`crate::ChipDecoder`]).
//!
//! FLV, which carries H.264 so ([`crate::flv`]), takes HEVC only from FFmpeg 6.1 on, and a
//! Raspberry Pi's FFmpeg may be older. An MPEG transport stream takes it in every FFmpeg: 188
//! byte packets, the video's in a stream of their own, each access unit in one PES packet
//! with the time its picture is shown. FFmpeg writes the units in Annex B already, with the
//! stream's parameter sets before each key picture.
//!
//! The bytes come from FFmpeg, which read them from a file anyone may have made: every length
//! is checked against the bytes there are, and a unit is no larger than [`MOST`].

use std::io::{self, Read};

use crate::flv::{Times, Unit};

/// A transport stream packet's length, and the byte each starts with.
const PACKET: usize = 188;
const SYNC: u8 = 0x47;

/// The most bytes one access unit may hold (as [`crate::flv`]'s: no picture a decoder takes
/// is larger).
const MOST: usize = (1 << 24) - 1;

/// A transport stream's clock ticks 90 000 times a second.
const TICKS_A_MILLISECOND: i64 = 90;

/// How many ticks the clock counts to: a time has 33 bits (26.5 hours).
const ROUND: i64 = 1 << 33;

fn bad(said: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("FFmpeg's transport stream: {said}"))
}

/// Reads a transport stream as FFmpeg writes it, for its video only: the first stream in it
/// whose packets are a video's.
pub(crate) struct Ts<R> {
    input: R,
    /// Which stream the video is, once one has started.
    video: Option<u16>,
    /// The unit being gathered: its bytes so far, and its time in the stream's ticks.
    unit: Vec<u8>,
    ticks: Option<i64>,
    times: Times,
    /// How many of a PES packet's header bytes are still to be passed over: the header may
    /// run past its first packet.
    header_left: usize,
    ended: bool,
    /// Whether a unit holds a key picture.
    key: fn(&[u8]) -> bool,
}

impl<R: Read> Ts<R> {
    pub(crate) fn new(input: R, key: fn(&[u8]) -> bool) -> Ts<R> {
        let times = Times::new(ROUND);
        Ts { input, video: None, unit: Vec::new(), ticks: None, times, header_left: 0, ended: false, key }
    }

    /// Says about when the first unit is shown, in milliseconds (see [`Times::near`]).
    pub(crate) fn near(&mut self, millis: i64) {
        self.times.near(millis.saturating_mul(TICKS_A_MILLISECOND));
    }

    /// Reads one packet; false at the end of the input, before any of it.
    fn fill(&mut self, into: &mut [u8; PACKET]) -> io::Result<bool> {
        let mut at = 0;
        while at < into.len() {
            match self.input.read(&mut into[at..]) {
                Ok(0) if at == 0 => return Ok(false),
                Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
                Ok(n) => at += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(true)
    }

    /// The unit gathered so far, if it holds anything.
    fn take(&mut self) -> Option<Unit> {
        let millis = self.ticks.take()?.div_euclid(TICKS_A_MILLISECOND);
        let bytes = std::mem::take(&mut self.unit);
        (!bytes.is_empty()).then(|| Unit { key: (self.key)(&bytes), bytes, millis })
    }

    /// The next access unit; `None` at the end of the stream. A unit is whole once the next
    /// one starts, or the stream ends.
    pub(crate) fn next_unit(&mut self) -> io::Result<Option<Unit>> {
        let mut packet = [0u8; PACKET];
        while !self.ended {
            if !self.fill(&mut packet)? {
                self.ended = true;
                break;
            }
            if packet[0] != SYNC {
                return Err(bad("a packet that does not start as one"));
            }
            let starts = packet[1] & 0x40 != 0;
            let stream = u16::from_be_bytes([packet[1] & 0x1f, packet[2]]);
            let (has_field, has_payload) = (packet[3] & 0x20 != 0, packet[3] & 0x10 != 0);
            if !has_payload {
                continue;
            }
            // (After the adaptation field, which says its own length.)
            let from = if has_field { 5 + usize::from(packet[4]) } else { 4 };
            let Some(payload) = packet.get(from..) else { continue };
            // A PES packet of a video stream starts with 00 00 01 and a stream id of E0 to
            // EF; the tables' sections start otherwise.
            let pes = starts && matches!(payload, [0, 0, 1, 0xe0..=0xef, ..]);
            if self.video.is_none() && pes {
                self.video = Some(stream);
            }
            if self.video != Some(stream) {
                continue;
            }
            let mut done = None;
            let mut payload = payload;
            if starts {
                if !pes {
                    return Err(bad("a video packet that does not start as one"));
                }
                done = self.take();
                let [_, _, _, _, _, _, _, flags, header, rest @ ..] = payload else {
                    return Err(bad("a video packet's header cut short"));
                };
                self.ticks = Some(0);
                if flags & 0x80 != 0 {
                    // The time shown: 33 bits in five bytes, with marker bits between.
                    let [a, b, c, d, e, ..] = rest else { return Err(bad("a video packet's time cut short")) };
                    let ticks = (i64::from((a >> 1) & 7) << 30)
                        | (i64::from(*b) << 22)
                        | (i64::from(c >> 1) << 15)
                        | (i64::from(*d) << 7)
                        | i64::from(e >> 1);
                    self.ticks = Some(self.times.whole(ticks));
                }
                self.header_left = usize::from(*header);
                payload = rest;
            }
            let passed = self.header_left.min(payload.len());
            self.header_left -= passed;
            let data = &payload[passed..];
            if self.ticks.is_some() {
                if self.unit.len() + data.len() > MOST {
                    return Err(bad("an access unit too large"));
                }
                self.unit.extend_from_slice(data);
            }
            if let Some(unit) = done {
                return Ok(Some(unit));
            }
        }
        Ok(self.take())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A packet of a stream: `starts` a unit or goes on with one, after an adaptation field
    /// of `field` bytes (with its length byte), filled out to 188 bytes with `payload`.
    fn packet(stream: u16, starts: bool, field: Option<u8>, payload: &[u8]) -> Vec<u8> {
        let mut packet = vec![SYNC, (u8::from(starts) << 6) | (stream >> 8) as u8, stream as u8];
        match field {
            Some(length) => {
                packet.push(0x30);
                packet.push(length);
                packet.extend(std::iter::repeat_n(0xff, usize::from(length)));
            }
            None => packet.push(0x10),
        }
        packet.extend_from_slice(payload);
        assert!(packet.len() <= PACKET, "{} bytes", packet.len());
        packet
    }

    /// A PES header for a video's unit shown at `ticks`, with `stuffing` more header bytes.
    fn pes(ticks: i64, stuffing: u8) -> Vec<u8> {
        let mut header = vec![0, 0, 1, 0xe0, 0, 0, 0x80, 0x80, 5 + stuffing];
        header.push(0x21 | ((ticks >> 30) as u8 & 7) << 1);
        header.push((ticks >> 22) as u8);
        header.push(((ticks >> 15) as u8) << 1 | 1);
        header.push((ticks >> 7) as u8);
        header.push((ticks as u8) << 1 | 1);
        header.extend(std::iter::repeat_n(0xff, usize::from(stuffing)));
        header
    }

    /// A whole packet starting a unit, its payload filled out with an adaptation field.
    fn start(stream: u16, ticks: i64, data: &[u8]) -> Vec<u8> {
        let mut payload = pes(ticks, 0);
        payload.extend_from_slice(data);
        let field = PACKET - 5 - payload.len();
        packet(stream, true, Some(field as u8), &payload)
    }

    fn more(stream: u16, data: &[u8]) -> Vec<u8> {
        let field = PACKET - 5 - data.len();
        packet(stream, false, Some(field as u8), data)
    }

    fn key(unit: &[u8]) -> bool {
        unit.contains(&0x26)
    }

    fn units(bytes: &[u8]) -> io::Result<Vec<Unit>> {
        let mut ts = Ts::new(bytes, key);
        let mut units = Vec::new();
        while let Some(unit) = ts.next_unit()? {
            units.push(unit);
        }
        Ok(units)
    }

    #[test]
    fn units_come_whole_with_their_times_from_the_videos_stream_only() {
        let mut bytes = Vec::new();
        // The tables first, as FFmpeg writes them: sections, not PES packets.
        let mut table = vec![0, 0, 0xb0, 0x0d];
        table.resize(PACKET - 4, 0xff);
        bytes.extend(packet(0, true, None, &table));
        // A unit in two packets, sound between them, then a unit in one.
        bytes.extend(start(0x100, 900_000, &[0, 0, 0, 1, 0x26, 1, 2]));
        let mut sound = vec![0, 0, 1, 0xc0, 0, 0, 0x80, 0, 0];
        sound.resize(PACKET - 4, 0x55);
        bytes.extend(packet(0x101, true, None, &sound));
        bytes.extend(more(0x100, &[3, 4, 5]));
        bytes.extend(start(0x100, 903_003, &[0, 0, 1, 2, 9]));
        let units = units(&bytes).expect("a stream");
        assert_eq!(
            units,
            vec![
                Unit { bytes: vec![0, 0, 0, 1, 0x26, 1, 2, 3, 4, 5], millis: 10_000, key: true },
                Unit { bytes: vec![0, 0, 1, 2, 9], millis: 10_033, key: false },
            ]
        );
        // A time past 32 bits.
        let late = units_of_one((1 << 32) + 90);
        assert_eq!(late, (1i64 << 32) / 90 + 1);
    }

    /// The stream's clock has 33 bits and starts again at 0 after 26.5 hours, which a looping
    /// background reaches. FFmpeg gives the times like that; the pictures' own go on. Units of
    /// pictures shown before the one ahead of them (B pictures) come on either side of the join.
    #[test]
    fn times_go_on_where_the_streams_clock_starts_again() {
        let shown = [-6_000, 3_000, -3_000, 0, 12_000, 6_000, 9_000];
        // The first join, and (some way in each time, as a video's units come) the second.
        let far = (1..=5).map(|third| third * ROUND / 3 + ROUND);
        let ticks = shown.iter().map(|at| ROUND + at).chain(far).chain(shown.iter().map(|at| 3 * ROUND + at));
        let ticks: Vec<i64> = ticks.collect();
        let bytes: Vec<u8> = ticks.iter().flat_map(|at| start(0x100, at % ROUND, &[0, 0, 1, 2])).collect();
        let millis: Vec<i64> = units(&bytes).expect("a stream").iter().map(|unit| unit.millis).collect();
        assert_eq!(millis, ticks.iter().map(|at| at / 90).collect::<Vec<_>>());
    }

    /// A file whose own times start past the clock's end (a long recording's part): its first
    /// unit's is put where the run expects it, and a time the file claims far beyond any is
    /// still counted with.
    #[test]
    fn a_file_that_starts_past_the_clocks_end_keeps_its_times() {
        let bytes = start(0x100, 900_000, &[0, 0, 1, 2]);
        let first = |near: i64| {
            let mut ts = Ts::new(&bytes[..], key);
            ts.near(near);
            ts.next_unit().expect("a stream").expect("a unit").millis
        };
        let whole = (ROUND + 900_000) / 90;
        assert_eq!([first(whole - 4_000), first(whole + 4_000)], [whole; 2]);
        assert_eq!(first(0), 10_000);
        assert!(first(i64::MAX).checked_mul(1000).is_some() && first(i64::MIN).checked_mul(1000).is_some());
    }

    fn units_of_one(ticks: i64) -> i64 {
        units(&start(0x100, ticks, &[0, 0, 1, 2])).expect("a stream")[0].millis
    }

    #[test]
    fn a_header_that_runs_into_the_next_packet_is_passed_over() {
        // A header of 5 time bytes and 180 more: its last 10 bytes are in the next packet.
        let mut first = pes(90, 180);
        let rest = first.split_off(PACKET - 4);
        assert_eq!(rest.len(), 10);
        let mut bytes = packet(0x100, true, None, &first);
        let mut second = rest;
        second.extend_from_slice(&[0, 0, 1, 2, 7]);
        bytes.extend(more(0x100, &second));
        assert_eq!(units(&bytes).expect("a stream"), vec![Unit { bytes: vec![0, 0, 1, 2, 7], millis: 1, key: false }]);
    }

    #[test]
    fn a_stream_cut_short_or_not_one_is_refused_and_nothing_is_read_past_a_packet() {
        let whole = start(0x100, 90, &[0, 0, 1, 2, 7]);
        assert!(units(&whole[..100]).is_err(), "half a packet");
        let mut wrong = whole.clone();
        wrong[0] = 0x48;
        assert!(units(&wrong).is_err(), "no sync byte");
        // An adaptation field said to be longer than the packet: no payload, no unit.
        let mut long = whole.clone();
        long[4] = 250;
        assert_eq!(units(&long).expect("a stream"), vec![]);
        // A video packet whose header is cut off by the packet's end.
        let short = packet(0x100, true, Some((PACKET - 5 - 8) as u8), &[0, 0, 1, 0xe0, 0, 0, 0x80, 0x80]);
        assert!(units(&short).is_err(), "a header cut short");
        // Every packet turned to every other kind of byte, one byte at a time: an error or
        // units, never more.
        for at in 0..whole.len() {
            for with in [0x00, 0x47, 0x7f, 0xff] {
                let mut turned = whole.clone();
                turned[at] = with;
                let _ = units(&turned);
            }
        }
        assert_eq!(units(&[]).expect("nothing"), vec![]);
    }
}
