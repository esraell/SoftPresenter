//! The sound desk: an Allen & Heath CQ (the CQ-12T, CQ-18T and CQ-20B) over its network MIDI
//! connection, so that a studio's mics follow its cameras ("when camera 1 is on air, mic 1 is
//! unmuted"), and its mutes and levels can be set from SoftPresenter's commands and keys, and
//! from a Stream Deck or Companion going through SoftPresenter.
//!
//! - **The protocol** is Allen & Heath's "CQ MIDI Protocol, Firmware V1.2.0, issue 4": plain MIDI
//!   on channel 1 over TCP port 51325, NRPN for mutes, levels and pan, a bank and program change
//!   for a scene, notes for the soft keys, and a "get" that asks for a value. [`midi`] reads the
//!   byte stream and [`cq`] holds the desk's numbers. Another desk is another [`Mixer`].
//! - **One connection.** The desk takes one network MIDI connection at a time. While
//!   SoftPresenter holds it, Companion's CQ module and Allen & Heath's MIDI Control can't, and
//!   reach the desk through SoftPresenter instead. A connection refused, closed at once or not
//!   answered says so in the status, never "connected", and SoftPresenter keeps trying, waiting
//!   longer each time ([`worker`]).
//! - **Reads first.** On connecting it asks for every mute and level and sends nothing else until
//!   they have been read; only then is it connected, and only then is a step sent.
//! - **Nothing waits to be sent later.** A step that can't go out within a second is dropped and
//!   named, and nothing is sent again after a reconnect: the desk may have been changed by hand.
//! - **Guards** ([`guard`]): every kind of step has its own switch, off until turned on; a rule,
//!   macro or slide (anything that runs by itself) only sends explicit mute on or off and absolute
//!   levels, never a toggle, a step up or down, a scene, a soft key or Main LR; scenes and soft
//!   keys are only ever sent by a person's own press; a rate limit; levels have a ceiling.
//! - **The follow rule** ([`follow`]): "when input N is on program, unmute these, mute those", as
//!   rows of the triggers table.
//!
//! The tests talk to a pretend desk on this computer ([`fake`]), never a real one: a studio's
//! desk runs its sound, and holds only one connection.

mod belief;
mod cli;
mod connection;
pub mod cq;
#[cfg(test)]
pub(crate) mod fake;
pub mod follow;
pub mod guard;
pub mod midi;
pub mod step;
pub mod store;
#[cfg(test)]
pub(crate) mod tests;
mod worker;

// The module's surface for the command handler, the window and the triggers table, which don't
// call it yet.
pub(crate) use cli::{Change, MUTE_WAIT, SentMute, carry_out, change_of};
#[allow(unused_imports)]
pub use cli::{command, command_from};
#[allow(unused_imports)]
pub use connection::{Connection, Said};
#[allow(unused_imports)]
pub use follow::Row;
#[allow(unused_imports)]
pub use guard::{Origin, Refused};
#[allow(unused_imports)]
pub use store::Allow;
#[allow(unused_imports)]
pub use worker::{By, Heard, Status, Timing};

use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A strip on the desk: a channel, a master or a group, by the name the commands and the live
/// values use (`ch1`, `st1`, `usb`, `bt`, `fx1`, `main`, `out1`, `mg1`, `dca1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Strip {
    /// A mono input (Ip1–Ip16 on a CQ-18T).
    Input(u8),
    /// A stereo line input (ST1; ST2 on a CQ-20B).
    Stereo(u8),
    Usb,
    Bluetooth,
    /// An FX return.
    Fx(u8),
    /// Main LR.
    Main,
    /// A mix output.
    Out(u8),
    MuteGroup(u8),
    Dca(u8),
}

impl Strip {
    /// Its name in commands and live values.
    pub fn key(self) -> String {
        match self {
            Strip::Input(n) => format!("ch{n}"),
            Strip::Stereo(n) => format!("st{n}"),
            Strip::Usb => "usb".to_owned(),
            Strip::Bluetooth => "bt".to_owned(),
            Strip::Fx(n) => format!("fx{n}"),
            Strip::Main => "main".to_owned(),
            Strip::Out(n) => format!("out{n}"),
            Strip::MuteGroup(n) => format!("mg{n}"),
            Strip::Dca(n) => format!("dca{n}"),
        }
    }

    /// The strip a word names: `ch1` (or `ip1`, `in1`, `input1`), `st1`, `usb`, `bt`, `fx1`,
    /// `main` (or `lr`), `out1`, `mg1`, `dca1`. Whether this desk has it is the desk's to say.
    pub fn parse(word: &str) -> Option<Strip> {
        let word = word.trim().to_ascii_lowercase();
        match word.as_str() {
            "usb" => return Some(Strip::Usb),
            "bt" | "bluetooth" => return Some(Strip::Bluetooth),
            "main" | "lr" | "mainlr" => return Some(Strip::Main),
            _ => {}
        }
        let at = word.find(|c: char| c.is_ascii_digit())?;
        let (name, number) = word.split_at(at);
        let n: u8 = number.parse().ok().filter(|n| (1..=99).contains(n))?;
        match name {
            "ch" | "ip" | "in" | "input" => Some(Strip::Input(n)),
            "st" | "stereo" => Some(Strip::Stereo(n)),
            "fx" => Some(Strip::Fx(n)),
            "out" => Some(Strip::Out(n)),
            "mg" | "mgrp" => Some(Strip::MuteGroup(n)),
            "dca" => Some(Strip::Dca(n)),
            _ => None,
        }
    }

    /// The stereo pair it would be in, first and second: two inputs or two outputs side by side,
    /// odd first (ch7 and ch8, out1 and out2), as a desk links them.
    pub fn pair(self) -> Option<(Strip, Strip)> {
        let first = |n: u8| if n % 2 == 1 { n } else { n - 1 };
        match self {
            Strip::Input(n) if (1..=254).contains(&n) => Some((Strip::Input(first(n)), Strip::Input(first(n) + 1))),
            Strip::Out(n) if (1..=254).contains(&n) => Some((Strip::Out(first(n)), Strip::Out(first(n) + 1))),
            _ => None,
        }
    }

    /// Whether it carries a source (an input, the stereo, USB and Bluetooth returns, an FX
    /// return): the strips a rule may mute and unmute.
    pub fn is_channel(self) -> bool {
        matches!(self, Strip::Input(_) | Strip::Stereo(_) | Strip::Usb | Strip::Bluetooth | Strip::Fx(_))
    }
}

impl Serialize for Strip {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.key())
    }
}

impl<'de> Deserialize<'de> for Strip {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Strip, D::Error> {
        let word = String::deserialize(deserializer)?;
        Strip::parse(&word).ok_or_else(|| serde::de::Error::custom(format!("no strip called {word:?}")))
    }
}

/// A strip that carries a source: the only kind a rule may mute or unmute, so that a rule can't
/// even be written to touch Main LR, an output, a mute group or a DCA.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Channel(Strip);

impl Channel {
    pub fn new(strip: Strip) -> Option<Channel> {
        strip.is_channel().then_some(Channel(strip))
    }

    pub fn strip(self) -> Strip {
        self.0
    }
}

impl Serialize for Channel {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Channel {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Channel, D::Error> {
        let strip = Strip::deserialize(deserializer)?;
        Channel::new(strip).ok_or_else(|| serde::de::Error::custom(format!("{} isn't a channel", strip.key())))
    }
}

/// Where a channel's level is sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Bus {
    Main,
    Out(u8),
    /// An FX unit's input.
    Fx(u8),
}

/// A level on the desk.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Fader {
    /// A channel's send to a bus (to Main LR: its fader in the main mix).
    Send { from: Strip, to: Bus },
    /// The master of Main LR, an output or a DCA.
    Master(Strip),
    /// An FX unit's overall input.
    FxUnit(u8),
}

impl Fader {
    /// The level a strip's name means on its own: a channel's send to Main LR, or a master's own.
    pub fn of(strip: Strip) -> Fader {
        match strip.is_channel() {
            true => Fader::Send { from: strip, to: Bus::Main },
            false => Fader::Master(strip),
        }
    }

    /// Its name in commands and live values: `ch1` (to Main LR), `ch1>out2`, `ch1>fx1`, `out1`,
    /// `fxin1`.
    pub fn key(self) -> String {
        match self {
            Fader::Send { from, to: Bus::Main } => from.key(),
            Fader::Send { from, to: Bus::Out(n) } => format!("{}>out{n}", from.key()),
            Fader::Send { from, to: Bus::Fx(n) } => format!("{}>fx{n}", from.key()),
            Fader::Master(strip) => strip.key(),
            Fader::FxUnit(n) => format!("fxin{n}"),
        }
    }

    /// The level named by a strip and, for a channel, where it goes (`main`, `out2`, `fx1`).
    pub fn parse(strip: &str, to: Option<&str>) -> Option<Fader> {
        if let Some(n) = strip.trim().to_ascii_lowercase().strip_prefix("fxin") {
            return n.parse::<u8>().ok().filter(|n| *n >= 1 && to.is_none()).map(Fader::FxUnit);
        }
        let strip = Strip::parse(strip)?;
        match to {
            None => Some(Fader::of(strip)),
            Some(to) if strip.is_channel() => {
                let bus = match Strip::parse(to)? {
                    Strip::Main => Bus::Main,
                    Strip::Out(n) => Bus::Out(n),
                    Strip::Fx(n) => Bus::Fx(n),
                    _ => return None,
                };
                Some(Fader::Send { from: strip, to: bus })
            }
            Some(_) => None,
        }
    }

    /// Whether it is Main LR's own master level.
    pub fn is_main(self) -> bool {
        self == Fader::Master(Strip::Main)
    }
}

/// What a level is set to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LevelTo {
    /// In dB (−89 to +10 on a CQ).
    Db(f32),
    /// All the way down (−∞).
    Off,
    /// 1 dB up.
    Up,
    /// 1 dB down.
    Down,
}

/// What a pan (or a stereo channel's balance) is set to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PanTo {
    /// −100 (all left) to 100 (all right).
    At(i8),
    /// One step left.
    Left,
    /// One step right.
    Right,
}

/// What is done with a soft key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Press,
    Release,
    /// Pressed and let go at once.
    Tap,
}

/// One thing asked of the desk.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// Mute on (true) or off.
    Mute {
        strip: Strip,
        on: bool,
    },
    /// The opposite of the mute the desk has. Only from a person's own press, and only for a
    /// mute that has been read: it is sent as the explicit on or off ([`guard::check`]).
    ToggleMute(Strip),
    Level {
        fader: Fader,
        to: LevelTo,
    },
    Pan {
        fader: Fader,
        to: PanTo,
    },
    /// A soft key (1–3 on a CQ), which does whatever the desk has it set to.
    SoftKey {
        key: u8,
        press: Key,
    },
    /// Recalls a scene (1–100 on a CQ), which replaces the desk's gains, mutes, sends and soft keys.
    Scene(u16),
}

impl Action {
    /// The value it changes, if it changes one the desk can be asked for.
    pub fn param(&self) -> Option<Param> {
        match *self {
            Action::Mute { strip, .. } | Action::ToggleMute(strip) => Some(Param::Mute(strip)),
            Action::Level { fader, .. } => Some(Param::Level(fader)),
            Action::Pan { fader, .. } => Some(Param::Pan(fader)),
            Action::SoftKey { .. } | Action::Scene(_) => None,
        }
    }
}

/// A value on the desk that can be read, set and told of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Param {
    Mute(Strip),
    Level(Fader),
    Pan(Fader),
}

impl Param {
    /// Its name, for the log and the command line (`ch1 mute`, `ch1>out2 level`).
    pub fn key(self) -> String {
        match self {
            Param::Mute(strip) => format!("{} mute", strip.key()),
            Param::Level(fader) => format!("{} level", fader.key()),
            Param::Pan(fader) => format!("{} pan", fader.key()),
        }
    }
}

/// A value the desk said, as SoftPresenter understands it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Value {
    Mute(bool),
    /// In dB; `f32::NEG_INFINITY` is all the way down.
    Level(f32),
    /// −100 (all left) to 100 (all right).
    Pan(i8),
}

/// What a desk's bytes said.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reading {
    /// A value: an answer to a get, or a change made on the desk or in an app.
    Value { param: Param, raw: u16, value: Value },
    /// A scene recalled (if the desk says so; whether a CQ does is not known).
    Scene(u16),
}

/// What a desk has said on one connection: each value as last read, and nothing for one never
/// read (a CQ's mute groups and DCAs are never read: it answers "off" for them whatever they are).
/// What the window takes from it, and is sure of, is in [`belief::Beliefs`].
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub mutes: BTreeMap<Strip, bool>,
    /// In dB; `f32::NEG_INFINITY` is all the way down.
    pub levels: BTreeMap<Fader, f32>,
    /// Each level's 14 bits as the desk sent them, beside what they were read as.
    pub level_raws: BTreeMap<Fader, u16>,
    pub pans: BTreeMap<Fader, i8>,
    /// The scene last recalled from SoftPresenter, or that the desk said it recalled.
    pub scene: Option<u16>,
}

impl State {
    #[cfg(test)]
    pub fn muted(&self, strip: Strip) -> Option<bool> {
        self.mutes.get(&strip).copied()
    }

    #[cfg(test)]
    pub fn level(&self, fader: Fader) -> Option<f32> {
        self.levels.get(&fader).copied()
    }

    /// Takes in what the desk said.
    pub fn apply(&mut self, reading: &Reading) {
        match *reading {
            Reading::Value { param: Param::Mute(strip), value: Value::Mute(on), .. } => {
                self.mutes.insert(strip, on);
            }
            Reading::Value { param: Param::Level(fader), raw, value: Value::Level(db) } => {
                self.levels.insert(fader, db);
                self.level_raws.insert(fader, raw);
            }
            Reading::Value { param: Param::Pan(fader), value: Value::Pan(at), .. } => {
                self.pans.insert(fader, at);
            }
            Reading::Value { .. } => {}
            Reading::Scene(number) => self.scene = Some(number),
        }
    }
}

/// A desk SoftPresenter can speak to. It makes the bytes of each step (`None` for a step this desk
/// can't do: a strip it doesn't have, a scene past its last) and reads what the desk sends.
pub trait Mixer: Send {
    /// What it is, for the status ("Allen & Heath CQ").
    fn name(&self) -> &'static str;
    /// A mute on or off.
    fn mute(&self, strip: Strip, on: bool) -> Option<Vec<u8>>;
    /// A level, absolute or 1 dB up or down.
    fn level(&self, fader: Fader, to: LevelTo) -> Option<Vec<u8>>;
    /// A scene recalled.
    fn scene(&self, number: u16) -> Option<Vec<u8>>;
    /// Asks for a value.
    fn get(&self, param: Param) -> Option<Vec<u8>>;
    fn pan(&self, _fader: Fader, _to: PanTo) -> Option<Vec<u8>> {
        None
    }
    fn soft_key(&self, _key: u8, _press: Key) -> Option<Vec<u8>> {
        None
    }
    /// Every value read on connecting, in the order asked: each mute and level whose answer can
    /// be trusted.
    fn everything(&self) -> Vec<Param>;
    /// The value a step leaves, as the desk will answer it, to check that it was taken.
    fn expected(&self, action: &Action) -> Option<(Param, u16)>;
    /// Reads bytes from the desk: what they said, and the state they leave.
    fn read(&mut self, bytes: &[u8]) -> Vec<Reading>;
    /// What the desk has said so far.
    fn state(&self) -> &State;
    /// What a value's bits mean, as the desk would say them.
    fn meaning(&self, param: Param, raw: u16) -> Value;
    /// Forgets what the desk said, and any message half read, for a new connection.
    fn forget(&mut self);

    /// The bytes of a step, all of them written at once. A toggle is never sent as one: a person's
    /// toggle has already become an explicit on or off ([`guard::check`]).
    fn encode(&self, action: &Action) -> Option<Vec<u8>> {
        match *action {
            Action::Mute { strip, on } => self.mute(strip, on),
            Action::ToggleMute(_) => None,
            Action::Level { fader, to } => self.level(fader, to),
            Action::Pan { fader, to } => self.pan(fader, to),
            Action::SoftKey { key, press } => self.soft_key(key, press),
            Action::Scene(number) => self.scene(number),
        }
    }
}

/// The desk a model's name makes (only `cq` so far).
pub fn mixer_for(model: &str) -> Option<Box<dyn Mixer>> {
    match model {
        "" | "cq" => Some(Box::new(cq::Cq::new())),
        _ => None,
    }
}
