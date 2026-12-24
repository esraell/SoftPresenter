//! A video's H.264 access units with their times, as FFmpeg gives them without decoding
//! (`-c:v copy -f flv`), for a decoder of the computer's own that takes them one by one
//! (a Raspberry Pi 4's; see [`crate::ChipDecoder`]).
//!
//! FLV is the simplest of FFmpeg's containers that keeps each unit whole and its time: a tag
//! per unit, its decoding time in milliseconds and how much later it is shown. The units come
//! as NAL units each after its length; the decoder takes them after start codes (Annex B), so
//! each is given one, and a key unit is given the stream's parameter sets before it (sent once,
//! at the start, in FLV), so a decoder can start at any key unit.

use std::io::{self, Read};

/// The most bytes one tag may hold (FLV's own limit: a 24-bit size).
const MOST: usize = (1 << 24) - 1;

/// One access unit of H.264, in Annex B.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Unit {
    pub(crate) bytes: Vec<u8>,
    /// When its picture is shown, in the stream's milliseconds.
    pub(crate) millis: i64,
    pub(crate) key: bool,
}

/// A container's times as one line that goes on. Its clock has only so many bits, and after a
/// `round` starts again at 0, which a looping background reaches; left so, every picture after
/// that would count as a day late. Each time is taken in the round that puts it nearest the one
/// before it: pictures are shown a little before and after each other (B pictures), so those at
/// the join come from either side of it.
pub(crate) struct Times {
    round: i64,
    last: Option<i64>,
}

impl Times {
    pub(crate) fn new(round: i64) -> Times {
        Times { round, last: None }
    }

    /// Says about when the first unit is shown: a file's own times may start past a round.
    /// (Within bounds: a file may say anything of its start, and the times are still counted
    /// with, in microseconds too.)
    pub(crate) fn near(&mut self, time: i64) {
        self.last = Some(time.clamp(-(1 << 50), 1 << 50));
    }

    pub(crate) fn whole(&mut self, time: i64) -> i64 {
        let last = self.last.unwrap_or(time);
        let whole = time + (last - time + self.round / 2).div_euclid(self.round) * self.round;
        self.last = Some(whole);
        whole
    }
}

/// How many milliseconds FFmpeg's FLV counts to: it writes 31 bits of them (24.9 days).
const ROUND: i64 = 1 << 31;

/// Reads FLV as FFmpeg writes it, for its H.264 video only.
pub(crate) struct Flv<R> {
    input: R,
    started: bool,
    /// The parameter sets, each after a start code.
    parameters: Vec<u8>,
    /// How many bytes each NAL unit's length takes (from the decoder configuration).
    length_size: usize,
    tag: Vec<u8>,
    times: Times,
}

const START: [u8; 4] = [0, 0, 0, 1];

fn bad(said: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, format!("FFmpeg's FLV: {said}"))
}

impl<R: Read> Flv<R> {
    pub(crate) fn new(input: R) -> Flv<R> {
        let times = Times::new(ROUND);
        Flv { input, started: false, parameters: Vec::new(), length_size: 4, tag: Vec::new(), times }
    }

    /// Says about when the first unit is shown, in milliseconds (see [`Times::near`]).
    pub(crate) fn near(&mut self, millis: i64) {
        self.times.near(millis);
    }

    /// Reads exactly `into.len()` bytes; false at the end of the input, before any.
    fn fill(&mut self, into: &mut [u8]) -> io::Result<bool> {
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

    fn skip(&mut self, mut count: usize) -> io::Result<()> {
        let mut sink = [0u8; 512];
        while count > 0 {
            let take = count.min(sink.len());
            if !self.fill(&mut sink[..take])? {
                return Err(io::Error::from(io::ErrorKind::UnexpectedEof));
            }
            count -= take;
        }
        Ok(())
    }

    /// The next access unit; `None` at the end of the stream.
    pub(crate) fn next_unit(&mut self) -> io::Result<Option<Unit>> {
        if !self.started {
            let mut header = [0u8; 9];
            if !self.fill(&mut header)? {
                return Ok(None);
            }
            if &header[..3] != b"FLV" {
                return Err(bad("no FLV header"));
            }
            let length = u32::from_be_bytes([header[5], header[6], header[7], header[8]]) as usize;
            // The header, then the size of a tag before the first (none): four bytes.
            self.skip(length.saturating_sub(9) + 4)?;
            self.started = true;
        }
        loop {
            let mut head = [0u8; 11];
            if !self.fill(&mut head)? {
                return Ok(None);
            }
            let kind = head[0] & 0x1f;
            let size = u32::from_be_bytes([0, head[1], head[2], head[3]]) as usize;
            let stamp = u32::from_be_bytes([head[7], head[4], head[5], head[6]]);
            if size > MOST {
                return Err(bad("a tag too large"));
            }
            if kind != 9 {
                // Sound or the stream's description: passed over, with the size after it.
                self.skip(size + 4)?;
                continue;
            }
            self.tag.resize(size, 0);
            let mut tag = std::mem::take(&mut self.tag);
            let read = self.fill(&mut tag);
            let unit = match read {
                Ok(true) => self.video_tag(&tag, i64::from(stamp)),
                Ok(false) => Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
                Err(e) => Err(e),
            };
            self.tag = tag;
            self.skip(4)?;
            if let Some(unit) = unit? {
                return Ok(Some(unit));
            }
        }
    }

    /// A video tag's access unit, if it has one (not the decoder configuration).
    fn video_tag(&mut self, tag: &[u8], stamp: i64) -> io::Result<Option<Unit>> {
        let [first, packet, c0, c1, c2, body @ ..] = tag else {
            return Err(bad("a video tag too short"));
        };
        if first & 0x80 != 0 || first & 0x0f != 7 {
            return Err(bad("a video that is not H.264"));
        }
        let key = first >> 4 == 1;
        // How much later than it is decoded the picture is shown: a signed 24-bit number.
        let after = (i32::from_be_bytes([*c0, *c1, *c2, 0]) >> 8) as i64;
        match *packet {
            0 => {
                self.configure(body)?;
                Ok(None)
            }
            1 => {
                let mut bytes = Vec::with_capacity(body.len() + self.parameters.len() + 16);
                if key {
                    bytes.extend_from_slice(&self.parameters);
                }
                let mut rest = body;
                while !rest.is_empty() {
                    if rest.len() < self.length_size {
                        return Err(bad("a NAL unit's length cut short"));
                    }
                    let (length, after_length) = rest.split_at(self.length_size);
                    let length = length.iter().fold(0usize, |sum, byte| (sum << 8) | usize::from(*byte));
                    if length > after_length.len() {
                        return Err(bad("a NAL unit longer than its tag"));
                    }
                    let (nal, next) = after_length.split_at(length);
                    if !nal.is_empty() {
                        bytes.extend_from_slice(&START);
                        bytes.extend_from_slice(nal);
                    }
                    rest = next;
                }
                if bytes.is_empty() {
                    return Ok(None);
                }
                Ok(Some(Unit { bytes, millis: self.times.whole(stamp + after), key }))
            }
            // The end of the sequence.
            _ => Ok(None),
        }
    }

    /// Takes the parameter sets and the length size from an AVC decoder configuration record.
    fn configure(&mut self, record: &[u8]) -> io::Result<()> {
        let [_version, _profile, _compatible, _level, sizes, count, rest @ ..] = record else {
            return Err(bad("a decoder configuration too short"));
        };
        self.length_size = usize::from(sizes & 0x03) + 1;
        let mut parameters = Vec::new();
        let mut rest = rest;
        // The sequence parameter sets, then a count and the picture parameter sets.
        for count in [Some(usize::from(count & 0x1f)), None] {
            let count = match count {
                Some(count) => count,
                None => {
                    let [count, after @ ..] = rest else { return Err(bad("no picture parameter sets")) };
                    rest = after;
                    usize::from(*count)
                }
            };
            for _ in 0..count {
                let [high, low, after @ ..] = rest else { return Err(bad("a parameter set cut short")) };
                let length = usize::from(u16::from_be_bytes([*high, *low]));
                if length > after.len() {
                    return Err(bad("a parameter set cut short"));
                }
                parameters.extend_from_slice(&START);
                parameters.extend_from_slice(&after[..length]);
                rest = &after[length..];
            }
        }
        self.parameters = parameters;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tag of a kind, at a time, with its data, and the size after it.
    fn tag(kind: u8, stamp: u32, data: &[u8]) -> Vec<u8> {
        let size = data.len() as u32;
        let mut tag = vec![kind];
        tag.extend_from_slice(&size.to_be_bytes()[1..]);
        tag.extend_from_slice(&stamp.to_be_bytes()[1..]);
        tag.push((stamp >> 24) as u8);
        tag.extend_from_slice(&[0, 0, 0]);
        tag.extend_from_slice(data);
        tag.extend_from_slice(&(size + 11).to_be_bytes());
        tag
    }

    fn header() -> Vec<u8> {
        let mut header = b"FLV\x01\x05".to_vec();
        header.extend_from_slice(&9u32.to_be_bytes());
        header.extend_from_slice(&0u32.to_be_bytes());
        header
    }

    /// A video tag's data: key or not, its packet type, how much later it is shown.
    fn video(key: bool, packet: u8, after: i32, body: &[u8]) -> Vec<u8> {
        let mut data = vec![if key { 0x17 } else { 0x27 }, packet];
        data.extend_from_slice(&after.to_be_bytes()[1..]);
        data.extend_from_slice(body);
        data
    }

    #[test]
    fn units_come_in_annex_b_with_their_times_and_key_units_with_the_parameter_sets() {
        let sps = [0x67, 0x64, 0x00, 0x2a];
        let pps = [0x68, 0xee];
        let mut record = vec![1, 0x64, 0, 0x2a, 0xff, 0xe1];
        record.extend_from_slice(&(sps.len() as u16).to_be_bytes());
        record.extend_from_slice(&sps);
        record.push(1);
        record.extend_from_slice(&(pps.len() as u16).to_be_bytes());
        record.extend_from_slice(&pps);
        let slice = [0x65, 0x88, 0x84];
        let mut key_body = (slice.len() as u32).to_be_bytes().to_vec();
        key_body.extend_from_slice(&slice);
        let other = [0x41, 0x9a];
        let mut other_body = (other.len() as u32).to_be_bytes().to_vec();
        other_body.extend_from_slice(&other);
        // Two NAL units in one tag (a SEI before the slice).
        let sei = [0x06, 0x05];
        let mut two = (sei.len() as u32).to_be_bytes().to_vec();
        two.extend_from_slice(&sei);
        two.extend_from_slice(&other_body);

        let mut stream = header();
        stream.extend(tag(18, 0, b"onMetaData and so on"));
        stream.extend(tag(9, 9_967, &video(true, 0, 0, &record)));
        stream.extend(tag(8, 9_967, &[0xaf, 1, 2, 3]));
        stream.extend(tag(9, 9_967, &video(true, 1, 33, &key_body)));
        stream.extend(tag(9, 9_983, &video(false, 1, 84, &two)));
        // A time past 24 bits (over 4.6 hours), and one shown before it is decoded.
        stream.extend(tag(9, 0x0100_0010, &video(false, 1, -16, &other_body)));
        let mut flv = Flv::new(&stream[..]);

        let first = flv.next_unit().expect("read").expect("a unit");
        assert_eq!(first.millis, 10_000);
        assert!(first.key);
        assert_eq!(first.bytes, [&START[..], &sps, &START, &pps, &START, &slice].concat());
        let second = flv.next_unit().expect("read").expect("a unit");
        assert_eq!((second.millis, second.key), (10_067, false));
        assert_eq!(second.bytes, [&START[..], &sei, &START, &other].concat());
        let third = flv.next_unit().expect("read").expect("a unit");
        assert_eq!(third.millis, 0x0100_0010 - 16);
        assert_eq!(flv.next_unit().expect("the end"), None);
    }

    /// FFmpeg writes 31 bits of a unit's milliseconds, so its times start again at 0 after 24.9
    /// days of a looping background; the pictures' own go on.
    #[test]
    fn times_go_on_where_ffmpegs_start_again() {
        let body = [0, 0, 0, 1, 0x41];
        // When each is decoded, and how much later it is shown.
        let units = [(-50, 33), (-17, 100), (16, 0), (49, 0), (83, 33)];
        let mut stream = header();
        for (at, after) in units {
            stream.extend(tag(9, ((ROUND + at) % ROUND) as u32, &video(false, 1, after, &body)));
        }
        let mut flv = Flv::new(&stream[..]);
        let millis: Vec<i64> = std::iter::from_fn(|| flv.next_unit().expect("read")).map(|unit| unit.millis).collect();
        assert_eq!(millis, units.map(|(at, after)| ROUND + at + i64::from(after)));
    }

    #[test]
    fn broken_streams_are_errors_not_panics() {
        let mut stream = header();
        // A NAL unit's length past the end of its tag.
        stream.extend(tag(9, 0, &video(false, 1, 0, &[0, 0, 0, 9, 0x41])));
        assert!(Flv::new(&stream[..]).next_unit().is_err());
        // Another codec.
        let mut stream = header();
        stream.extend(tag(9, 0, &[0x12, 1, 0, 0, 0]));
        assert!(Flv::new(&stream[..]).next_unit().is_err());
        // Not FLV, and a stream cut in a tag.
        assert!(Flv::new(&b"RIFF and more bytes"[..]).next_unit().is_err());
        let mut cut = header();
        cut.extend(tag(9, 0, &video(false, 1, 0, &[0, 0, 0, 1, 0x41])));
        cut.truncate(cut.len() - 6);
        assert!(Flv::new(&cut[..]).next_unit().is_err());
        // Nothing at all is the end.
        assert_eq!(Flv::new(&b""[..]).next_unit().expect("the end"), None);
    }
}
