//! What an H.264 stream says of its colours, read from its settings (the sequence parameter
//! set, ITU-T H.264 7.3.2.1 and E.1.1). FFmpeg reads it by itself; a chip's own decoder leaves
//! it to whoever shows the pictures, and an iPhone's screen comes with black at 0 where a
//! camera's is at 16.
//!
//! The bytes come from the network: every read is within them, every loop has an end, and what
//! doesn't read as it should is no answer.

use crate::{Colours, Matrix};

/// The longest settings looked at.
const LONGEST: usize = 1024;

/// The colours the stream says it has, where `unit` (Annex B: start codes) carries its settings
/// and they name them. A matrix that isn't known counts as BT.709.
pub fn h264_colours(unit: &[u8]) -> Option<Colours> {
    let settings = nal_units(unit).find(|nal| nal.first().is_some_and(|head| head & 0x9f == 7))?;
    read(&without_guards(settings.get(1..)?))
}

/// The units between the start codes, looked for no further than a unit's settings can be.
fn nal_units(unit: &[u8]) -> impl Iterator<Item = &[u8]> {
    let unit = &unit[..unit.len().min(4 * LONGEST)];
    let mut starts =
        (0..unit.len().saturating_sub(2)).filter(|at| unit[*at..].starts_with(&[0, 0, 1])).map(|at| at + 3);
    let mut from = starts.next();
    std::iter::from_fn(move || {
        let start = from?;
        from = starts.next();
        Some(&unit[start..from.map_or(unit.len(), |next| next - 3)])
    })
}

/// The bytes without the 3 put after two zeros, so that none reads as a start code.
fn without_guards(settings: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(settings.len().min(LONGEST));
    let mut zeros = 0;
    for &byte in settings.iter().take(LONGEST) {
        if zeros >= 2 && byte == 3 {
            zeros = 0;
            continue;
        }
        zeros = if byte == 0 { zeros + 1 } else { 0 };
        plain.push(byte);
    }
    plain
}

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<bool> {
        let byte = self.bytes.get(self.at / 8)?;
        let bit = byte >> (7 - self.at % 8) & 1;
        self.at += 1;
        Some(bit == 1)
    }

    fn bits(&mut self, count: u32) -> Option<u32> {
        (0..count).try_fold(0_u32, |sum, _| Some(sum << 1 | u32::from(self.bit()?)))
    }

    /// An Exp-Golomb number (`ue(v)`; a signed one takes the same bits).
    fn number(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while !self.bit()? {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some((1_u32 << zeros) - 1 + self.bits(zeros)?)
    }

    fn signed(&mut self) -> Option<i64> {
        let number = i64::from(self.number()?);
        Some(if number % 2 == 0 { -(number / 2) } else { (number + 1) / 2 })
    }
}

fn read(settings: &[u8]) -> Option<Colours> {
    let mut bits = Bits { bytes: settings, at: 0 };
    let profile = bits.bits(8)?;
    bits.bits(16)?;
    bits.number()?;
    if matches!(profile, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135) {
        let chroma = bits.number()?;
        if chroma == 3 {
            bits.bit()?;
        }
        bits.number()?;
        bits.number()?;
        bits.bit()?;
        if bits.bit()? {
            for list in 0..if chroma == 3 { 12 } else { 8 } {
                if bits.bit()? {
                    let (mut last, mut next) = (8_i64, 8_i64);
                    for _ in 0..if list < 6 { 16 } else { 64 } {
                        if next != 0 {
                            next = (last + bits.signed()?).rem_euclid(256);
                        }
                        last = if next == 0 { last } else { next };
                    }
                }
            }
        }
    }
    bits.number()?;
    match bits.number()? {
        0 => {
            bits.number()?;
        }
        1 => {
            bits.bit()?;
            bits.number()?;
            bits.number()?;
            for _ in 0..bits.number().filter(|count| *count < 256)? {
                bits.number()?;
            }
        }
        _ => {}
    }
    bits.number()?;
    bits.bit()?;
    bits.number()?;
    bits.number()?;
    if !bits.bit()? {
        bits.bit()?;
    }
    bits.bit()?;
    if bits.bit()? {
        for _ in 0..4 {
            bits.number()?;
        }
    }
    // What is not needed to decode them.
    if !bits.bit()? {
        return None;
    }
    if bits.bit()? && bits.bits(8)? == 255 {
        bits.bits(32)?;
    }
    if bits.bit()? {
        bits.bit()?;
    }
    if !bits.bit()? {
        return None;
    }
    bits.bits(3)?;
    let full_range = bits.bit()?;
    let named = if bits.bit()? { bits.bits(24)? & 0xff } else { 1 };
    let matrix = match named {
        4 => Matrix::Fcc,
        5 | 6 => Matrix::Bt601,
        7 => Matrix::Smpte240,
        9 | 10 => Matrix::Bt2020,
        _ => Matrix::Bt709,
    };
    Some(Colours { matrix, full_range })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Settings written a bit at a time.
    #[derive(Default)]
    struct Writer(Vec<bool>);

    impl Writer {
        fn bits(&mut self, value: u32, count: u32) -> &mut Writer {
            self.0.extend((0..count).rev().map(|at| value >> at & 1 == 1));
            self
        }

        fn number(&mut self, value: u32) -> &mut Writer {
            let length = 32 - (value + 1).leading_zeros();
            self.bits(0, length - 1).bits(value + 1, length)
        }

        /// As a unit behind its start code, guarded, with a picture's unit after it.
        fn unit(&self) -> Vec<u8> {
            let mut unit = vec![0, 0, 0, 1, 0x67];
            let mut zeros = 0;
            for byte in self.0.chunks(8) {
                let byte = byte.iter().enumerate().fold(0_u8, |sum, (at, bit)| sum | u8::from(*bit) << (7 - at));
                if zeros >= 2 && byte <= 3 {
                    unit.push(3);
                    zeros = 0;
                }
                zeros = if byte == 0 { zeros + 1 } else { 0 };
                unit.push(byte);
            }
            unit.extend([0, 0, 0, 1, 0x68, 0xce, 0, 0, 1, 0x65, 0x88, 0x80]);
            unit
        }
    }

    fn settings(profile: u32, named: Option<(bool, Option<u32>)>) -> Writer {
        let mut out = Writer::default();
        out.bits(profile, 8).bits(0, 8).bits(40, 8).number(0);
        if profile == 100 {
            // 4:2:0, eight bits, with one list of its own that ends early.
            out.number(1).number(0).number(0).bits(0, 1).bits(1, 1).bits(1, 1).number(16).bits(0, 7);
        }
        out.number(0).number(0).number(4).number(1).bits(0, 1);
        // 1920 x 1088, cut to 1080.
        out.number(119).number(67).bits(1, 1).bits(1, 1).bits(1, 1).number(0).number(0).number(0).number(4);
        let Some((full, matrix)) = named else {
            out.bits(0, 1).bits(1, 1);
            return out;
        };
        // Its pixels' shape, in numbers of its own that need guards.
        out.bits(1, 1).bits(1, 1).bits(255, 8).bits(1, 16).bits(1, 16).bits(0, 1);
        out.bits(1, 1).bits(5, 3).bits(u32::from(full), 1);
        match matrix {
            Some(matrix) => out.bits(1, 1).bits(1, 8).bits(1, 8).bits(matrix, 8),
            None => out.bits(0, 1),
        };
        out.bits(0, 2).bits(1, 1);
        out
    }

    #[test]
    fn the_colours_are_those_the_streams_settings_name() {
        for profile in [66, 77, 100] {
            for full_range in [false, true] {
                for (named, matrix) in [
                    (Some(1), Matrix::Bt709),
                    (Some(6), Matrix::Bt601),
                    (Some(9), Matrix::Bt2020),
                    (None, Matrix::Bt709),
                ] {
                    let unit = settings(profile, Some((full_range, named))).unit();
                    assert_eq!(h264_colours(&unit), Some(Colours { matrix, full_range }), "{profile} {named:?}");
                }
            }
            assert_eq!(h264_colours(&settings(profile, None).unit()), None, "it names none");
        }
    }

    /// Cut short anywhere, or any one bit another, it ends, and reads nothing past its end.
    #[test]
    fn settings_cut_short_or_damaged_are_read_no_further_than_they_go() {
        assert_eq!(h264_colours(&[]), None);
        assert_eq!(h264_colours(&[0, 0, 1]), None);
        assert_eq!(h264_colours(&[0, 0, 1, 0x65, 0x88]), None, "a picture without its settings");
        let unit = settings(100, Some((true, Some(1)))).unit();
        for len in 0..unit.len() {
            let _ = h264_colours(&unit[..len]);
        }
        for at in 0..unit.len() * 8 {
            let mut other = unit.clone();
            other[at / 8] ^= 1 << (at % 8);
            let _ = h264_colours(&other);
        }
        for fill in [0_u8, 0x55, 0xaa, 0xff] {
            let mut long = vec![0, 0, 1, 0x67];
            long.extend(vec![fill; 100_000]);
            let _ = h264_colours(&long);
        }
    }
}
