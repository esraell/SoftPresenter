//! An Allen & Heath CQ (CQ-12T, CQ-18T, CQ-20B), as its "CQ MIDI Protocol, Firmware V1.2.0,
//! issue 4" describes it: MIDI channel 1, over TCP port 51325.
//!
//! - **Mutes, levels and pan** are NRPN: `B0 63 MB  B0 62 LB  B0 06 VC  B0 26 VF`, the parameter's
//!   number in MB/LB and its value in VC/VF (a mute's is 0 or 1). A step of 1 dB (or one pan step)
//!   is `B0 60 00` (up, right) or `B0 61 00` (down, left) after the number, and a get is
//!   `B0 60 7F`. The desk sends the first form whenever a value changes on it or in an app, and
//!   in answer to a get.
//! - **A scene** is `B0 00 00  C0 PG`, PG being the scene's number less one.
//! - **A soft key** is a note from C3 (`30`): `90 SK 7F` presses it, `80 SK 00` lets it go. The
//!   desk sends nothing when its own soft keys are pressed.
//! - A mute toggle exists (`B0 60 00` on a mute's number) and is never sent from here; the
//!   document says it doesn't work for mute groups and DCAs anyway.
//!
//! The numbers follow the document's reference tables, which run in regular steps; the tests
//! check them against every example the document prints. **The dB table is the document's
//! "Example Level Values", still to check on the real desk**: the document also mentions an NRPN
//! fader law setting that the CQ's guide never shows, so until a level set on the desk has been
//! read back, the levels here are as the document says, not as the desk is known to do.

use std::collections::BTreeMap;

use super::midi::{Message, Reader};
use super::{Action, Bus, Fader, Key, LevelTo, Mixer, PanTo, Param, Reading, State, Strip, Value};

/// The TCP port the desk listens on.
pub const PORT: u16 = 51325;

/// Its highest scene.
pub const SCENES: u16 = 100;

/// Its soft keys.
pub const SOFT_KEYS: u8 = 3;

/// The index of a source in the parameter tables: Ip1–Ip16 are 0–15, then ST1, ST2, USB and BT
/// at the numbers of their mutes.
fn source(strip: Strip) -> Option<u16> {
    match strip {
        Strip::Input(n @ 1..=16) => Some(u16::from(n) - 1),
        Strip::Stereo(1) => Some(0x18),
        Strip::Stereo(2) => Some(0x1A),
        Strip::Usb => Some(0x1C),
        Strip::Bluetooth => Some(0x1E),
        _ => None,
    }
}

/// A 14-bit parameter number from the document's MSB and LSB.
const fn number(msb: u16, lsb: u16) -> u16 {
    (msb << 7) | lsb
}

/// A strip's mute.
pub fn mute_number(strip: Strip) -> Option<u16> {
    match strip {
        Strip::Fx(n @ 1..=4) => Some(number(0x00, 0x50 + u16::from(n))),
        Strip::Main => Some(number(0x00, 0x44)),
        Strip::Out(n @ 1..=6) => Some(number(0x00, 0x44 + u16::from(n))),
        Strip::MuteGroup(n @ 1..=4) => Some(number(0x04, u16::from(n) - 1)),
        Strip::Dca(n @ 1..=4) => Some(number(0x02, u16::from(n) - 1)),
        _ => source(strip),
    }
}

/// A level.
pub fn level_number(fader: Fader) -> Option<u16> {
    let fx = |n: u8| (1..=4).contains(&n).then(|| u16::from(n) - 1);
    let out = |n: u8| (1..=6).contains(&n).then(|| u16::from(n) - 1);
    match fader {
        Fader::Send { from: Strip::Fx(n), to } => {
            let from = fx(n)?;
            match to {
                Bus::Main => Some(number(0x40, 0x3C) + from),
                Bus::Out(o) => Some(number(0x46, 0x14) + from * 12 + out(o)?),
                // An FX unit's return can't be sent to itself.
                Bus::Fx(f) if f != n => Some(number(0x4E, 0x04) + from * 4 + fx(f)?),
                Bus::Fx(_) => None,
            }
        }
        Fader::Send { from, to } => {
            let from = source(from)?;
            match to {
                Bus::Main => Some(number(0x40, 0x00) + from),
                Bus::Out(o) => Some(number(0x40, 0x44) + from * 12 + out(o)?),
                Bus::Fx(f) => Some(number(0x4C, 0x14) + from * 4 + fx(f)?),
            }
        }
        Fader::Master(Strip::Main) => Some(number(0x4F, 0x00)),
        Fader::Master(Strip::Out(o)) => Some(number(0x4F, 0x01) + out(o)?),
        Fader::Master(Strip::Dca(d)) => Some(number(0x4F, 0x20) + u16::from(d.checked_sub(1).filter(|d| *d < 4)?)),
        Fader::Master(_) => None,
        Fader::FxUnit(f) => Some(number(0x4F, 0x0D) + fx(f)?),
    }
}

/// A pan (or a stereo channel's balance): channels to Main LR or to an output pair, at the
/// number of their send to it (to the pair's odd output) moved up by 0x800.
pub fn pan_number(fader: Fader) -> Option<u16> {
    let Fader::Send { from, to } = fader else { return None };
    let to = match to {
        Bus::Main => Bus::Main,
        // The pair's odd output: Out 2 pans in Out 1/2.
        Bus::Out(o @ 1..) => Bus::Out(if o % 2 == 0 { o - 1 } else { o }),
        Bus::Out(_) | Bus::Fx(_) => return None,
    };
    level_number(Fader::Send { from, to }).map(|level| level + 0x800)
}

/// The document's "Example Level Values": dB, then the value's coarse and fine bytes. Below the
/// first is −∞ (`00 00`). To check on the real desk.
const LEVELS: [(f32, u8, u8); 59] = [
    (-89.0, 0x01, 0x40),
    (-85.0, 0x02, 0x00),
    (-80.0, 0x02, 0x40),
    (-75.0, 0x03, 0x40),
    (-70.0, 0x04, 0x00),
    (-65.0, 0x05, 0x00),
    (-60.0, 0x06, 0x00),
    (-55.0, 0x07, 0x00),
    (-50.0, 0x08, 0x00),
    (-45.0, 0x0C, 0x00),
    (-40.0, 0x0F, 0x40),
    (-38.0, 0x12, 0x40),
    (-36.0, 0x15, 0x40),
    (-35.0, 0x17, 0x00),
    (-34.0, 0x19, 0x00),
    (-33.0, 0x1A, 0x40),
    (-32.0, 0x1C, 0x00),
    (-31.0, 0x1D, 0x40),
    (-30.0, 0x1F, 0x00),
    (-29.0, 0x20, 0x40),
    (-28.0, 0x22, 0x00),
    (-27.0, 0x23, 0x40),
    (-26.0, 0x25, 0x00),
    (-25.0, 0x26, 0x40),
    (-24.0, 0x28, 0x40),
    (-23.0, 0x2A, 0x00),
    (-22.0, 0x2B, 0x40),
    (-21.0, 0x2D, 0x00),
    (-20.0, 0x2E, 0x40),
    (-19.0, 0x30, 0x00),
    (-18.0, 0x31, 0x40),
    (-17.0, 0x33, 0x00),
    (-16.0, 0x34, 0x40),
    (-15.0, 0x36, 0x00),
    (-14.0, 0x38, 0x00),
    (-13.0, 0x39, 0x40),
    (-12.0, 0x3B, 0x00),
    (-11.0, 0x3C, 0x40),
    (-10.0, 0x3E, 0x00),
    (-9.0, 0x41, 0x40),
    (-8.0, 0x44, 0x40),
    (-7.0, 0x48, 0x00),
    (-6.0, 0x4B, 0x00),
    (-5.0, 0x4E, 0x40),
    (-4.0, 0x52, 0x40),
    (-3.0, 0x56, 0x40),
    (-2.0, 0x5A, 0x00),
    (-1.0, 0x5E, 0x00),
    (0.0, 0x62, 0x00),
    (1.0, 0x65, 0x40),
    (2.0, 0x69, 0x00),
    (3.0, 0x6C, 0x40),
    (4.0, 0x70, 0x00),
    (5.0, 0x73, 0x40),
    (6.0, 0x75, 0x40),
    (7.0, 0x78, 0x00),
    (8.0, 0x7A, 0x40),
    (9.0, 0x7D, 0x00),
    (10.0, 0x7F, 0x40),
];

/// The document's "Example Pan/Balance Values": −100 is all left, 100 all right.
const PANS: [(i8, u8, u8); 25] = [
    (-100, 0x00, 0x00),
    (-90, 0x06, 0x33),
    (-80, 0x0C, 0x66),
    (-70, 0x13, 0x19),
    (-60, 0x19, 0x4C),
    (-50, 0x1F, 0x7F),
    (-40, 0x26, 0x32),
    (-30, 0x2C, 0x65),
    (-20, 0x33, 0x18),
    (-15, 0x36, 0x32),
    (-10, 0x39, 0x4B),
    (-5, 0x3C, 0x65),
    (0, 0x40, 0x00),
    (5, 0x43, 0x18),
    (10, 0x46, 0x32),
    (15, 0x49, 0x4B),
    (20, 0x4C, 0x65),
    (30, 0x53, 0x18),
    (40, 0x59, 0x4B),
    (50, 0x5F, 0x7F),
    (60, 0x66, 0x32),
    (70, 0x6C, 0x65),
    (80, 0x73, 0x18),
    (90, 0x79, 0x4B),
    (100, 0x7F, 0x7F),
];

fn raw(coarse: u8, fine: u8) -> u16 {
    (u16::from(coarse & 0x7F) << 7) | u16::from(fine & 0x7F)
}

/// Where `x` falls in a table, as the value between its two nearest points.
fn between(points: impl Iterator<Item = (f32, u16)> + Clone, x: f32) -> u16 {
    let mut below = points.clone().next().unwrap_or((0.0, 0));
    for (at, value) in points {
        if x <= at {
            if at <= below.0 {
                return value;
            }
            let share = (x - below.0) / (at - below.0);
            return (f32::from(below.1) + share * (f32::from(value) - f32::from(below.1))).round() as u16;
        }
        below = (at, value);
    }
    below.1
}

/// The point in a table nearest a value, as the `x` between its two nearest points.
fn back(points: impl Iterator<Item = (f32, u16)> + Clone, value: u16) -> f32 {
    let mut below = points.clone().next().unwrap_or((0.0, 0));
    for (at, here) in points {
        if value <= here {
            if here <= below.1 {
                return at;
            }
            let share = f32::from(value - below.1) / f32::from(here - below.1);
            return below.0 + share * (at - below.0);
        }
        below = (at, here);
    }
    below.0
}

fn level_points() -> impl Iterator<Item = (f32, u16)> + Clone {
    LEVELS.iter().map(|&(db, coarse, fine)| (db, raw(coarse, fine)))
}

fn pan_points() -> impl Iterator<Item = (f32, u16)> + Clone {
    PANS.iter().map(|&(at, coarse, fine)| (f32::from(at), raw(coarse, fine)))
}

/// A level's 14-bit value: −89 dB to +10 dB, between the table's points.
pub fn level_value(db: f32) -> u16 {
    let db = if db.is_nan() { -89.0 } else { db.clamp(-89.0, 10.0) };
    between(level_points(), db)
}

/// A level's dB, from its 14-bit value; `f32::NEG_INFINITY` for all the way down. Values below the
/// table's first (−89 dB) are below anything the table names, and read as −90.
pub fn level_db(value: u16) -> f32 {
    match value {
        0 => f32::NEG_INFINITY,
        v if v < raw(0x01, 0x40) => -90.0,
        v => (back(level_points(), v) * 10.0).round() / 10.0,
    }
}

/// A pan's 14-bit value, from −100 (all left) to 100.
pub fn pan_value(at: i8) -> u16 {
    between(pan_points(), f32::from(at.clamp(-100, 100)))
}

/// A pan from its 14-bit value.
pub fn pan_at(value: u16) -> i8 {
    back(pan_points(), value).round().clamp(-100.0, 100.0) as i8
}

/// An NRPN: the parameter's number and its value, all four messages with their status byte.
fn nrpn(number: u16, value: u16) -> Vec<u8> {
    let msb = ((number >> 7) & 0x7F) as u8;
    let lsb = (number & 0x7F) as u8;
    let coarse = ((value >> 7) & 0x7F) as u8;
    let fine = (value & 0x7F) as u8;
    vec![0xB0, 0x63, msb, 0xB0, 0x62, lsb, 0xB0, 0x06, coarse, 0xB0, 0x26, fine]
}

/// An NRPN increment (`0x60`) or decrement (`0x61`), with its value byte.
fn nrpn_step(number: u16, control: u8, value: u8) -> Vec<u8> {
    let msb = ((number >> 7) & 0x7F) as u8;
    let lsb = (number & 0x7F) as u8;
    vec![0xB0, 0x63, msb, 0xB0, 0x62, lsb, 0xB0, control, value & 0x7F]
}

/// The NRPN under way in what the desk sends.
#[derive(Clone, Debug, Default)]
struct Nrpn {
    msb: Option<u8>,
    lsb: Option<u8>,
    coarse: Option<u8>,
}

impl Nrpn {
    /// Takes in a control change on channel 1; a whole value gives the parameter's number and
    /// its value. A value is taken only after its own number, never paired with another's.
    fn control(&mut self, control: u8, value: u8) -> Option<(u16, u16)> {
        match control {
            0x63 => {
                *self = Nrpn { msb: Some(value), lsb: None, coarse: None };
                None
            }
            0x62 => {
                self.lsb = self.msb.map(|_| value);
                self.coarse = None;
                None
            }
            0x06 => {
                if self.lsb.is_some() {
                    self.coarse = Some(value);
                }
                None
            }
            0x26 => {
                let (msb, lsb, coarse) = (self.msb?, self.lsb?, self.coarse.take()?);
                Some((number(u16::from(msb), u16::from(lsb)), raw(coarse, value)))
            }
            _ => None,
        }
    }
}

/// An Allen & Heath CQ.
pub struct Cq {
    reader: Reader,
    nrpn: Nrpn,
    /// A program change follows a bank select.
    bank: bool,
    state: State,
    /// Every parameter by its number, to read what the desk sends.
    params: BTreeMap<u16, Param>,
}

impl Default for Cq {
    fn default() -> Cq {
        Cq::new()
    }
}

impl Cq {
    pub fn new() -> Cq {
        let mut params = BTreeMap::new();
        for strip in Cq::strips() {
            if let Some(number) = mute_number(strip) {
                params.insert(number, Param::Mute(strip));
            }
        }
        for fader in Cq::faders() {
            if let Some(number) = level_number(fader) {
                params.insert(number, Param::Level(fader));
            }
            if let Some(number) = pan_number(fader)
                && matches!(fader, Fader::Send { to: Bus::Main | Bus::Out(1 | 3 | 5), .. })
            {
                params.insert(number, Param::Pan(fader));
            }
        }
        Cq { reader: Reader::default(), nrpn: Nrpn::default(), bank: false, state: State::default(), params }
    }

    /// The channels (sources) of the protocol's tables.
    fn channels() -> impl Iterator<Item = Strip> {
        (1..=16)
            .map(Strip::Input)
            .chain([Strip::Stereo(1), Strip::Stereo(2), Strip::Usb, Strip::Bluetooth])
            .chain((1..=4).map(Strip::Fx))
    }

    /// Every strip with a mute.
    fn strips() -> impl Iterator<Item = Strip> {
        Cq::channels()
            .chain(std::iter::once(Strip::Main))
            .chain((1..=6).map(Strip::Out))
            .chain((1..=4).map(Strip::MuteGroup))
            .chain((1..=4).map(Strip::Dca))
    }

    /// Every level.
    fn faders() -> Vec<Fader> {
        let buses: Vec<Bus> =
            std::iter::once(Bus::Main).chain((1..=6).map(Bus::Out)).chain((1..=4).map(Bus::Fx)).collect();
        let mut faders: Vec<Fader> =
            Cq::channels().flat_map(|from| buses.iter().map(move |&to| Fader::Send { from, to })).collect();
        faders.push(Fader::Master(Strip::Main));
        faders.extend((1..=6).map(|n| Fader::Master(Strip::Out(n))));
        faders.extend((1..=4).map(|n| Fader::Master(Strip::Dca(n))));
        faders.extend((1..=4).map(Fader::FxUnit));
        faders
    }

    fn value(param: Param, raw: u16) -> Value {
        match param {
            Param::Mute(_) => Value::Mute(raw & 0x7F != 0),
            Param::Level(_) => Value::Level(level_db(raw)),
            Param::Pan(_) => Value::Pan(pan_at(raw)),
        }
    }
}

impl Mixer for Cq {
    fn name(&self) -> &'static str {
        "Allen & Heath CQ"
    }

    fn mute(&self, strip: Strip, on: bool) -> Option<Vec<u8>> {
        mute_number(strip).map(|number| nrpn(number, u16::from(on)))
    }

    fn level(&self, fader: Fader, to: LevelTo) -> Option<Vec<u8>> {
        let number = level_number(fader)?;
        Some(match to {
            LevelTo::Db(db) => nrpn(number, level_value(db)),
            LevelTo::Off => nrpn(number, 0),
            LevelTo::Up => nrpn_step(number, 0x60, 0x00),
            LevelTo::Down => nrpn_step(number, 0x61, 0x00),
        })
    }

    fn scene(&self, number: u16) -> Option<Vec<u8>> {
        let program = number.checked_sub(1).filter(|_| number <= SCENES)?;
        Some(vec![0xB0, 0x00, 0x00, 0xC0, (program & 0x7F) as u8])
    }

    fn get(&self, param: Param) -> Option<Vec<u8>> {
        let number = match param {
            Param::Mute(strip) => mute_number(strip),
            Param::Level(fader) => level_number(fader),
            Param::Pan(fader) => pan_number(fader),
        }?;
        Some(nrpn_step(number, 0x60, 0x7F))
    }

    fn pan(&self, fader: Fader, to: PanTo) -> Option<Vec<u8>> {
        let number = pan_number(fader)?;
        Some(match to {
            PanTo::At(at) => nrpn(number, pan_value(at)),
            PanTo::Left => nrpn_step(number, 0x61, 0x00),
            PanTo::Right => nrpn_step(number, 0x60, 0x00),
        })
    }

    fn soft_key(&self, key: u8, press: Key) -> Option<Vec<u8>> {
        let note = 0x2F + (1..=SOFT_KEYS).contains(&key).then_some(key)?;
        Some(match press {
            Key::Press => vec![0x90, note, 0x7F],
            Key::Release => vec![0x80, note, 0x00],
            Key::Tap => vec![0x90, note, 0x7F, 0x80, note, 0x00],
        })
    }

    /// Every mute of a CQ-18T but its mute groups' and DCAs' (a get answers "off" for those
    /// whatever they are), each channel's level in the main mix, and the masters.
    fn everything(&self) -> Vec<Param> {
        let channels = (1..=16)
            .map(Strip::Input)
            .chain([Strip::Stereo(1), Strip::Usb, Strip::Bluetooth])
            .chain((1..=4).map(Strip::Fx));
        let mut params: Vec<Param> = channels.clone().map(Param::Mute).collect();
        params.push(Param::Mute(Strip::Main));
        params.extend((1..=6).map(|n| Param::Mute(Strip::Out(n))));
        params.extend(channels.map(|from| Param::Level(Fader::Send { from, to: Bus::Main })));
        params.push(Param::Level(Fader::Master(Strip::Main)));
        params.extend((1..=6).map(|n| Param::Level(Fader::Master(Strip::Out(n)))));
        params.extend((1..=4).map(|n| Param::Level(Fader::Master(Strip::Dca(n)))));
        params
    }

    fn expected(&self, action: &Action) -> Option<(Param, u16)> {
        match *action {
            Action::Mute { strip, on } => mute_number(strip).map(|_| (Param::Mute(strip), u16::from(on))),
            Action::Level { fader, to: LevelTo::Db(db) } => {
                level_number(fader).map(|_| (Param::Level(fader), level_value(db)))
            }
            Action::Level { fader, to: LevelTo::Off } => level_number(fader).map(|_| (Param::Level(fader), 0)),
            Action::Pan { fader, to: PanTo::At(at) } => pan_number(fader).map(|_| (Param::Pan(fader), pan_value(at))),
            _ => None,
        }
    }

    fn read(&mut self, bytes: &[u8]) -> Vec<Reading> {
        let mut messages = Vec::new();
        self.reader.feed(bytes, &mut messages);
        let mut readings = Vec::new();
        for message in messages {
            match message {
                // The CQ speaks on channel 1 only.
                Message::Control { channel: 0, number: 0x00, .. } => self.bank = true,
                Message::Control { channel: 0, number, value } => {
                    self.bank = false;
                    if let Some((at, raw)) = self.nrpn.control(number, value)
                        && let Some(&param) = self.params.get(&at)
                    {
                        // A mute group's or DCA's mute is told, but never kept: see `everything`.
                        let kept = !matches!(param, Param::Mute(Strip::MuteGroup(_) | Strip::Dca(_)));
                        let reading = Reading::Value { param, raw, value: Cq::value(param, raw) };
                        if kept {
                            self.state.apply(&reading);
                        }
                        readings.push(reading);
                    }
                }
                Message::Program { channel: 0, program } if std::mem::take(&mut self.bank) => {
                    let reading = Reading::Scene(u16::from(program) + 1);
                    self.state.apply(&reading);
                    readings.push(reading);
                }
                _ => self.bank = false,
            }
        }
        readings
    }

    fn state(&self) -> &State {
        &self.state
    }

    fn meaning(&self, param: Param, raw: u16) -> Value {
        Cq::value(param, raw)
    }

    fn forget(&mut self) {
        self.reader = Reader::default();
        self.nrpn = Nrpn::default();
        self.bank = false;
        self.state = State::default();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hex as the document prints it, `B0 63 40 …`.
    fn hex(text: &str) -> Vec<u8> {
        text.split_whitespace().map(|byte| u8::from_str_radix(byte, 16).expect("hex")).collect()
    }

    fn ch(n: u8) -> Strip {
        Strip::Input(n)
    }

    fn send(from: Strip, to: Bus) -> Fader {
        Fader::Send { from, to }
    }

    // Every example the protocol document prints, byte for byte.

    #[test]
    fn scenes_as_the_document_writes_them() {
        let cq = Cq::new();
        assert_eq!(cq.scene(1), Some(hex("B0 00 00 C0 00")));
        assert_eq!(cq.scene(7), Some(hex("B0 00 00 C0 06")));
        assert_eq!(cq.scene(64), Some(hex("B0 00 00 C0 3F")));
        assert_eq!(cq.scene(100), Some(hex("B0 00 00 C0 63")));
        assert_eq!(cq.scene(0), None, "scenes count from 1");
        assert_eq!(cq.scene(101), None, "a CQ has 100");
    }

    #[test]
    fn soft_keys_as_the_document_writes_them() {
        let cq = Cq::new();
        assert_eq!(cq.soft_key(1, Key::Press), Some(hex("90 30 7F")));
        assert_eq!(cq.soft_key(1, Key::Release), Some(hex("80 30 00")));
        assert_eq!(cq.soft_key(2, Key::Press), Some(hex("90 31 7F")));
        assert_eq!(cq.soft_key(3, Key::Release), Some(hex("80 32 00")));
        assert_eq!(cq.soft_key(3, Key::Tap), Some(hex("90 32 7F 80 32 00")));
        assert_eq!(cq.soft_key(0, Key::Tap), None);
        assert_eq!(cq.soft_key(4, Key::Tap), None);
    }

    #[test]
    fn mutes_as_the_document_writes_them() {
        let cq = Cq::new();
        assert_eq!(cq.mute(ch(1), true), Some(hex("B0 63 00 B0 62 00 B0 06 00 B0 26 01")));
        assert_eq!(cq.mute(Strip::Main, false), Some(hex("B0 63 00 B0 62 44 B0 06 00 B0 26 00")));
        // The mute table, row by row.
        let table = [
            (ch(16), "00 0F"),
            (Strip::Stereo(1), "00 18"),
            (Strip::Stereo(2), "00 1A"),
            (Strip::Usb, "00 1C"),
            (Strip::Bluetooth, "00 1E"),
            (Strip::Fx(1), "00 51"),
            (Strip::Fx(4), "00 54"),
            (Strip::Out(1), "00 45"),
            (Strip::Out(6), "00 4A"),
            (Strip::MuteGroup(1), "04 00"),
            (Strip::MuteGroup(4), "04 03"),
            (Strip::Dca(1), "02 00"),
            (Strip::Dca(4), "02 03"),
        ];
        for (strip, at) in table {
            let at = hex(at);
            assert_eq!(
                cq.mute(strip, true),
                Some(hex(&format!("B0 63 {:02X} B0 62 {:02X} B0 06 00 B0 26 01", at[0], at[1]))),
                "{strip:?}"
            );
        }
        for missing in
            [ch(0), ch(17), Strip::Fx(5), Strip::Out(7), Strip::MuteGroup(5), Strip::Dca(0), Strip::Stereo(3)]
        {
            assert_eq!(cq.mute(missing, true), None, "{missing:?}");
        }
    }

    #[test]
    fn levels_as_the_document_writes_them() {
        let cq = Cq::new();
        let level = |fader, db| cq.level(fader, LevelTo::Db(db));
        assert_eq!(level(send(ch(1), Bus::Main), 0.0), Some(hex("B0 63 40 B0 62 00 B0 06 62 B0 26 00")));
        assert_eq!(level(send(ch(1), Bus::Main), -20.0), Some(hex("B0 63 40 B0 62 00 B0 06 2E B0 26 40")));
        assert_eq!(level(send(ch(12), Bus::Out(2)), -5.0), Some(hex("B0 63 41 B0 62 49 B0 06 4E B0 26 40")));
        assert_eq!(level(Fader::Master(Strip::Out(5)), 5.0), Some(hex("B0 63 4F B0 62 05 B0 06 73 B0 26 40")));
        assert_eq!(level(send(Strip::Fx(2), Bus::Out(1)), -10.0), Some(hex("B0 63 46 B0 62 20 B0 06 3E B0 26 00")));
        assert_eq!(level(send(Strip::Fx(1), Bus::Fx(2)), -15.0), Some(hex("B0 63 4E B0 62 05 B0 06 36 B0 26 00")));
        assert_eq!(level(Fader::Master(Strip::Dca(1)), -40.0), Some(hex("B0 63 4F B0 62 20 B0 06 0F B0 26 40")));
        assert_eq!(cq.level(send(ch(1), Bus::Main), LevelTo::Up), Some(hex("B0 63 40 B0 62 00 B0 60 00")));
        assert_eq!(cq.level(send(ch(1), Bus::Main), LevelTo::Down), Some(hex("B0 63 40 B0 62 00 B0 61 00")));
        assert_eq!(cq.level(send(Strip::Fx(3), Bus::Out(3)), LevelTo::Up), Some(hex("B0 63 46 B0 62 2E B0 60 00")));
        assert_eq!(cq.level(send(ch(1), Bus::Main), LevelTo::Off), Some(hex("B0 63 40 B0 62 00 B0 06 00 B0 26 00")));
    }

    #[test]
    fn level_numbers_follow_the_tables_across_each_carry() {
        let at = |fader| level_number(fader).map(|n| [(n >> 7) as u8, (n & 0x7F) as u8]);
        // Rows of the document's level tables, where the LSB runs past 7F into the next MSB.
        assert_eq!(at(send(ch(5), Bus::Out(6))), Some([0x40, 0x79]));
        assert_eq!(at(send(ch(6), Bus::Out(1))), Some([0x41, 0x00]));
        assert_eq!(at(send(ch(16), Bus::Out(6))), Some([0x41, 0x7D]));
        assert_eq!(at(send(Strip::Stereo(1), Bus::Out(1))), Some([0x42, 0x64]));
        assert_eq!(at(send(Strip::Stereo(2), Bus::Out(4))), Some([0x42, 0x7F]));
        assert_eq!(at(send(Strip::Stereo(2), Bus::Out(5))), Some([0x43, 0x00]));
        assert_eq!(at(send(Strip::Usb, Bus::Out(1))), Some([0x43, 0x14]));
        assert_eq!(at(send(Strip::Bluetooth, Bus::Out(6))), Some([0x43, 0x31]));
        assert_eq!(at(send(ch(1), Bus::Fx(1))), Some([0x4C, 0x14]));
        assert_eq!(at(send(ch(16), Bus::Fx(4))), Some([0x4C, 0x53]));
        assert_eq!(at(send(Strip::Stereo(1), Bus::Fx(1))), Some([0x4C, 0x74]));
        assert_eq!(at(send(Strip::Usb, Bus::Fx(1))), Some([0x4D, 0x04]));
        assert_eq!(at(send(Strip::Bluetooth, Bus::Fx(4))), Some([0x4D, 0x0F]));
        assert_eq!(at(send(Strip::Stereo(1), Bus::Main)), Some([0x40, 0x18]));
        assert_eq!(at(send(Strip::Fx(1), Bus::Main)), Some([0x40, 0x3C]));
        assert_eq!(at(send(Strip::Fx(4), Bus::Main)), Some([0x40, 0x3F]));
        assert_eq!(at(send(Strip::Fx(4), Bus::Out(6))), Some([0x46, 0x3D]));
        assert_eq!(at(send(Strip::Fx(2), Bus::Fx(1))), Some([0x4E, 0x08]));
        assert_eq!(at(send(Strip::Fx(4), Bus::Fx(3))), Some([0x4E, 0x12]));
        assert_eq!(at(send(Strip::Fx(2), Bus::Fx(2))), None, "an FX unit isn't sent to itself");
        assert_eq!(at(Fader::Master(Strip::Main)), Some([0x4F, 0x00]));
        assert_eq!(at(Fader::Master(Strip::Out(1))), Some([0x4F, 0x01]));
        assert_eq!(at(Fader::Master(Strip::Out(6))), Some([0x4F, 0x06]));
        assert_eq!(at(Fader::FxUnit(1)), Some([0x4F, 0x0D]));
        assert_eq!(at(Fader::FxUnit(4)), Some([0x4F, 0x10]));
        assert_eq!(at(Fader::Master(Strip::Dca(4))), Some([0x4F, 0x23]));
        assert_eq!(at(Fader::Master(Strip::MuteGroup(1))), None);
        assert_eq!(at(send(ch(1), Bus::Out(7))), None);
    }

    #[test]
    fn pans_as_the_document_writes_them() {
        let cq = Cq::new();
        let pan = |fader, to| cq.pan(fader, to);
        assert_eq!(pan(send(ch(1), Bus::Main), PanTo::At(-100)), Some(hex("B0 63 50 B0 62 00 B0 06 00 B0 26 00")));
        assert_eq!(pan(send(ch(1), Bus::Main), PanTo::At(0)), Some(hex("B0 63 50 B0 62 00 B0 06 40 B0 26 00")));
        assert_eq!(pan(send(ch(1), Bus::Main), PanTo::At(100)), Some(hex("B0 63 50 B0 62 00 B0 06 7F B0 26 7F")));
        assert_eq!(pan(send(ch(3), Bus::Out(5)), PanTo::At(-30)), Some(hex("B0 63 50 B0 62 60 B0 06 2C B0 26 65")));
        assert_eq!(
            pan(send(Strip::Fx(1), Bus::Out(1)), PanTo::At(10)),
            Some(hex("B0 63 56 B0 62 14 B0 06 46 B0 26 32"))
        );
        assert_eq!(pan(send(ch(1), Bus::Main), PanTo::Right), Some(hex("B0 63 50 B0 62 00 B0 60 00")));
        assert_eq!(pan(send(ch(1), Bus::Main), PanTo::Left), Some(hex("B0 63 50 B0 62 00 B0 61 00")));
        assert_eq!(pan(send(ch(10), Bus::Out(1)), PanTo::Left), Some(hex("B0 63 51 B0 62 30 B0 61 00")));
        assert_eq!(pan(send(Strip::Bluetooth, Bus::Out(5)), PanTo::Left), Some(hex("B0 63 53 B0 62 30 B0 61 00")));
        // Out 2 is in the pair Out 1/2.
        assert_eq!(pan(send(ch(1), Bus::Out(2)), PanTo::At(0)), pan(send(ch(1), Bus::Out(1)), PanTo::At(0)));
        assert_eq!(pan_number(send(Strip::Stereo(2), Bus::Out(5))), Some(number(0x53, 0x00)));
        assert_eq!(pan(send(ch(1), Bus::Fx(1)), PanTo::At(0)), None, "no pan into an FX unit");
        assert_eq!(pan(send(ch(1), Bus::Out(0)), PanTo::At(0)), None);
    }

    #[test]
    fn gets_as_the_document_writes_them() {
        let cq = Cq::new();
        assert_eq!(cq.get(Param::Mute(ch(1))), Some(hex("B0 63 00 B0 62 00 B0 60 7F")));
        assert_eq!(cq.get(Param::Level(send(ch(1), Bus::Main))), Some(hex("B0 63 40 B0 62 00 B0 60 7F")));
        assert_eq!(cq.get(Param::Pan(send(Strip::Stereo(1), Bus::Out(1)))), Some(hex("B0 63 52 B0 62 64 B0 60 7F")));
        assert_eq!(cq.get(Param::Level(Fader::FxUnit(2))), Some(hex("B0 63 4F B0 62 0E B0 60 7F")));
    }

    #[test]
    fn the_level_table_is_kept_exactly_and_read_back() {
        for (db, coarse, fine) in LEVELS {
            let value = level_value(db);
            assert_eq!(value, raw(coarse, fine), "{db} dB");
            assert_eq!(level_db(value), db, "{db} dB read back");
        }
        assert_eq!(level_db(0), f32::NEG_INFINITY);
        assert_eq!(level_db(1), -90.0, "below the table's first point");
        assert_eq!(level_value(50.0), raw(0x7F, 0x40), "no higher than +10 dB");
        assert_eq!(level_value(-200.0), raw(0x01, 0x40), "no lower than -89 dB: Off is its own step");
        assert_eq!(level_value(f32::NAN), raw(0x01, 0x40));
        // Between two points: −0.5 dB is halfway between −1 and 0.
        assert_eq!(level_value(-0.5), (raw(0x5E, 0) + raw(0x62, 0)) / 2);
        assert!((level_db(level_value(-0.5)) + 0.5).abs() < 0.05);
    }

    #[test]
    fn the_pan_table_is_kept_exactly_and_read_back() {
        for (at, coarse, fine) in PANS {
            assert_eq!(pan_value(at), raw(coarse, fine), "{at}");
            assert_eq!(pan_at(raw(coarse, fine)), at);
        }
        assert_eq!(pan_value(i8::MIN), 0);
    }

    #[test]
    fn reads_what_the_desk_sends() {
        let mut cq = Cq::new();
        let read = cq.read(&hex("B0 63 00 B0 62 02 B0 06 00 B0 26 01"));
        assert_eq!(read, vec![Reading::Value { param: Param::Mute(ch(3)), raw: 1, value: Value::Mute(true) }]);
        assert_eq!(cq.state().muted(ch(3)), Some(true));
        // Running status, and a level.
        let read = cq.read(&hex("B0 63 40 62 00 06 2E 26 40"));
        assert_eq!(
            read,
            vec![Reading::Value {
                param: Param::Level(send(ch(1), Bus::Main)),
                raw: raw(0x2E, 0x40),
                value: Value::Level(-20.0)
            }]
        );
        assert_eq!(cq.state().level(send(ch(1), Bus::Main)), Some(-20.0));
        // A pan and a master.
        assert_eq!(
            cq.read(&hex("B0 63 50 B0 62 00 B0 06 40 B0 26 00")),
            vec![Reading::Value { param: Param::Pan(send(ch(1), Bus::Main)), raw: 0x2000, value: Value::Pan(0) }]
        );
        assert_eq!(cq.read(&hex("B0 63 4F B0 62 00 B0 06 00 B0 26 00")).len(), 1);
        assert_eq!(cq.state().level(Fader::Master(Strip::Main)), Some(f32::NEG_INFINITY));
        // A scene, if the desk says one.
        assert_eq!(cq.read(&hex("B0 00 00 C0 06")), vec![Reading::Scene(7)]);
        assert_eq!(cq.state().scene, Some(7));
    }

    #[test]
    fn a_value_is_never_paired_with_another_parameters_number() {
        let mut cq = Cq::new();
        // A value with no number, a number cut short, another channel's NRPN: nothing.
        assert!(cq.read(&hex("B0 06 00 B0 26 01")).is_empty());
        assert!(cq.read(&hex("B0 63 00 B0 06 00 B0 26 01")).is_empty(), "no LSB");
        assert!(cq.read(&hex("B1 63 00 B1 62 00 B1 06 00 B1 26 01")).is_empty(), "channel 2");
        // A new MSB starts again: its LSB must come before a value.
        assert!(cq.read(&hex("B0 63 00 B0 62 01 B0 63 40 B0 06 00 B0 26 01")).is_empty());
        // A number the desk has no parameter at.
        assert!(cq.read(&hex("B0 63 7F B0 62 7F B0 06 00 B0 26 01")).is_empty());
        // A program change without its bank select first isn't a scene.
        assert!(cq.read(&hex("C0 05")).is_empty());
        assert!(cq.state().mutes.is_empty());
        assert_eq!(cq.state().scene, None);
        // A fine byte twice: only the first, which follows its coarse byte, is a value.
        assert_eq!(cq.read(&hex("B0 63 00 B0 62 01 B0 06 00 B0 26 01 B0 26 00")).len(), 1);
        assert_eq!(cq.state().muted(ch(2)), Some(true));
    }

    #[test]
    fn mute_groups_and_dcas_are_told_but_never_kept() {
        let mut cq = Cq::new();
        let read = cq.read(&hex("B0 63 04 B0 62 00 B0 06 00 B0 26 00 B0 63 02 B0 62 01 B0 06 00 B0 26 01"));
        assert_eq!(read.len(), 2);
        assert_eq!(cq.state().muted(Strip::MuteGroup(1)), None, "unknown, never \"off\"");
        assert_eq!(cq.state().muted(Strip::Dca(2)), None);
        assert!(!cq.everything().iter().any(|param| matches!(param, Param::Mute(Strip::MuteGroup(_) | Strip::Dca(_)))));
    }

    #[test]
    fn every_parameter_read_on_connecting_can_be_asked_for() {
        let cq = Cq::new();
        let everything = cq.everything();
        assert_eq!(everything.len(), 30 + 34);
        for param in everything {
            let get = cq.get(param).unwrap_or_else(|| panic!("{param:?}"));
            assert_eq!(get.len(), 9);
            assert_eq!(&get[6..], &[0xB0, 0x60, 0x7F]);
        }
    }

    #[test]
    fn every_number_names_one_parameter() {
        let cq = Cq::new();
        // Mutes, levels and pans never share a number, and each reads back as itself.
        let mut seen = std::collections::BTreeSet::new();
        for strip in Cq::strips() {
            assert!(seen.insert(mute_number(strip).expect("mute")), "{strip:?}");
        }
        for fader in Cq::faders() {
            if let Some(number) = level_number(fader) {
                assert!(seen.insert(number), "{fader:?}");
                assert_eq!(cq.params.get(&number), Some(&Param::Level(fader)));
            }
        }
    }

    #[test]
    fn what_a_step_leaves_is_what_it_sends() {
        let cq = Cq::new();
        assert_eq!(cq.expected(&Action::Mute { strip: ch(2), on: true }), Some((Param::Mute(ch(2)), 1)));
        let fader = send(ch(2), Bus::Main);
        assert_eq!(
            cq.expected(&Action::Level { fader, to: LevelTo::Db(-20.0) }),
            Some((Param::Level(fader), raw(0x2E, 0x40)))
        );
        assert_eq!(cq.expected(&Action::Level { fader, to: LevelTo::Up }), None, "a step's result isn't known");
        assert_eq!(cq.encode(&Action::ToggleMute(ch(1))), None, "a toggle is never sent");
    }
}
