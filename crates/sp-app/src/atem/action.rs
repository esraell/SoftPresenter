//! What SoftPresenter may do to the switcher, and the one gate every command it sends goes
//! through.
//!
//! - **Each kind of action has its own switch, off as it comes.** With every switch off the
//!   connection only reads: [`may_send`] then passes nothing but the two duration requests and
//!   the time request.
//! - **The gate goes by the command's four letters and denies by default.** A command with no
//!   switch of its own can't be sent at all, and there is none for the media pool's locks and
//!   transfers, the video standard, or saving the start-up state: this file can't even build
//!   them.
//! - **An action is refused at the wrong moment:** a cut, an auto or a change of program or
//!   preview while that mix effect's transition runs; a keyer's sources or its Pre Multiplied
//!   Key while it is on air; and anything naming a keyer, input or macro the switcher hasn't.
//!
//! An action is written in words (`dsk 1 on`, `program 3`), the same for `sp atem …` and for a
//! macro's step, with mix effects and keyers counted from 1 as the switcher's own software
//! shows them.
//!
//! **An input's sound** (`audio 7 on`) is set in whichever mixer the switcher has, with the
//! layouts the open-source atem-connection library writes
//! (github.com/Sofie-Automation/sofie-atem-connection at de1156fb): on the classic mixer `CAMI`
//! (`src/commands/Audio/AudioMixerInputCommand.ts`), and on the Fairlight mixer a `CFSP` for each
//! of the input's channels (`src/commands/Fairlight/FairlightMixerSourceCommand.ts`). Each starts
//! with a mask saying which of its settings are set; ours names the mix option alone, so the
//! input's gain, fader, balance, delay and equaliser, whose places hold zeros, are left as they
//! are.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::state::{AtemState, MixOption, Mixer, RecordState, StreamState};
use crate::i18n::{t, tf};

/// One thing done to the switcher. Mix effects and keyers count from 0 here, as on the wire.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "atem", rename_all = "snake_case")]
pub enum Action {
    Cut {
        me: u8,
    },
    Auto {
        me: u8,
    },
    Program {
        me: u8,
        input: u16,
    },
    Preview {
        me: u8,
        input: u16,
    },
    DskOnAir {
        keyer: u8,
        on: bool,
    },
    /// The keyer's own fade, on or off air, at its rate.
    DskAuto {
        keyer: u8,
    },
    DskTie {
        keyer: u8,
        on: bool,
    },
    DskFill {
        keyer: u8,
        input: u16,
    },
    DskKey {
        keyer: u8,
        input: u16,
    },
    DskPremultiplied {
        keyer: u8,
        on: bool,
    },
    UskOnAir {
        me: u8,
        keyer: u8,
        on: bool,
    },
    MacroRun {
        index: u16,
    },
    MacroStop,
    /// Names an input: up to 20 bytes, and a short name of up to 4 where one is given.
    Label {
        input: u16,
        name: String,
        short: Option<String>,
    },
    Stream {
        on: bool,
    },
    Record {
        on: bool,
    },
    /// An input's sound in the switcher's mixer: off, on, or following the video. Every channel
    /// of the input is set (both, when it is split into mono).
    AudioMix {
        input: u16,
        mix: MixOption,
    },
}

/// The switch a kind of action waits behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Switch {
    Cut,
    Auto,
    Program,
    Preview,
    DskOnAir,
    DskAuto,
    DskTie,
    DskSources,
    DskPremultiplied,
    Usk,
    Macro,
    Label,
    Stream,
    Record,
    Audio,
}

impl Switch {
    pub const ALL: [Switch; 15] = [
        Switch::Cut,
        Switch::Auto,
        Switch::Program,
        Switch::Preview,
        Switch::DskOnAir,
        Switch::DskAuto,
        Switch::DskTie,
        Switch::DskSources,
        Switch::DskPremultiplied,
        Switch::Usk,
        Switch::Macro,
        Switch::Label,
        Switch::Stream,
        Switch::Record,
        Switch::Audio,
    ];

    /// The switch's word, for `sp atem allow …` and the settings file.
    pub fn word(self) -> &'static str {
        match self {
            Switch::Cut => "cut",
            Switch::Auto => "auto",
            Switch::Program => "program",
            Switch::Preview => "preview",
            Switch::DskOnAir => "dsk-on-air",
            Switch::DskAuto => "dsk-auto",
            Switch::DskTie => "dsk-tie",
            Switch::DskSources => "dsk-sources",
            Switch::DskPremultiplied => "dsk-premultiplied",
            Switch::Usk => "usk",
            Switch::Macro => "macro",
            Switch::Label => "label",
            Switch::Stream => "stream",
            Switch::Record => "record",
            Switch::Audio => "audio",
        }
    }

    pub fn from_word(word: &str) -> Option<Switch> {
        Switch::ALL.into_iter().find(|switch| switch.word() == word)
    }

    /// The switch a command waits behind, by its four letters; `None` for every command
    /// SoftPresenter never sends.
    fn of_command(name: &[u8; 4]) -> Option<Switch> {
        Some(match name {
            b"DCut" => Switch::Cut,
            b"DAut" => Switch::Auto,
            b"CPgI" => Switch::Program,
            b"CPvI" => Switch::Preview,
            b"CDsL" => Switch::DskOnAir,
            b"DDsA" => Switch::DskAuto,
            b"CDsT" => Switch::DskTie,
            b"CDsF" | b"CDsC" => Switch::DskSources,
            b"CDsG" => Switch::DskPremultiplied,
            b"CKOn" => Switch::Usk,
            b"MAct" => Switch::Macro,
            b"CInL" => Switch::Label,
            b"StrR" => Switch::Stream,
            b"RcTM" => Switch::Record,
            b"CAMI" | b"CFSP" => Switch::Audio,
            _ => return None,
        })
    }
}

/// The switches that are on. None, as it comes. Read, a word this version has no switch for (a
/// later one's) is left out: it allows nothing, and the rest of the file is read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Switches(BTreeSet<Switch>);

impl<'de> Deserialize<'de> for Switches {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Switches, D::Error> {
        let words = Vec::<serde_json::Value>::deserialize(from)?;
        Ok(Switches(words.into_iter().filter_map(|word| serde_json::from_value(word).ok()).collect()))
    }
}

impl Switches {
    pub fn has(&self, switch: Switch) -> bool {
        self.0.contains(&switch)
    }

    pub fn set(&mut self, switch: Switch, on: bool) {
        if on {
            self.0.insert(switch);
        } else {
            self.0.remove(&switch);
        }
    }

    /// Whether the connection only reads.
    pub fn read_only(&self) -> bool {
        self.0.is_empty()
    }

    pub fn on(&self) -> impl Iterator<Item = Switch> + '_ {
        self.0.iter().copied()
    }
}

/// The requests a connection that only reads may make: the stream's and the recording's
/// duration, and the time.
pub const READS: [&[u8; 4]; 3] = [b"SRDR", b"RMDR", b"TiRq"];

/// The gate: whether a command may go on the wire with these switches. Everything not named
/// here is refused.
pub fn may_send(name: &[u8; 4], switches: &Switches) -> bool {
    READS.contains(&name) || Switch::of_command(name).is_some_and(|switch| switches.has(switch))
}

/// An input's sound set to `mix`: on the classic mixer one `CAMI` (mask 1, the mix option alone);
/// on the Fairlight mixer a `CFSP` for each of the input's channels (mask 0x0100, the mix option
/// alone), naming the channel by its number. The other places are as atem-connection fills them
/// when they aren't set (the classic gain's 0 dB is 0x8000), and the mask leaves them unread.
fn audio_mix(state: &AtemState, input: u16, mix: MixOption) -> Vec<([u8; 4], Vec<u8>)> {
    let Some((mixer, channels)) = state.audio_of(input) else { return Vec::new() };
    let [high, low] = input.to_be_bytes();
    match mixer {
        Mixer::Classic => vec![(*b"CAMI", vec![0x01, 0, high, low, mix.wire(mixer), 0, 0x80, 0, 0, 0, 0, 0])],
        Mixer::Fairlight => channels
            .iter()
            .map(|channel| {
                let mut body = vec![0u8; 48];
                body[..4].copy_from_slice(&[0x01, 0x00, high, low]);
                body[8..16].copy_from_slice(&channel.source.to_be_bytes());
                body[44] = mix.wire(mixer);
                (*b"CFSP", body)
            })
            .collect(),
    }
}

/// Text cut to at most `most` bytes, at a whole letter.
fn cut(text: &str, most: usize) -> &str {
    let mut end = text.len().min(most);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

impl Action {
    pub fn switch(&self) -> Switch {
        match self {
            Action::Cut { .. } => Switch::Cut,
            Action::Auto { .. } => Switch::Auto,
            Action::Program { .. } => Switch::Program,
            Action::Preview { .. } => Switch::Preview,
            Action::DskOnAir { .. } => Switch::DskOnAir,
            Action::DskAuto { .. } => Switch::DskAuto,
            Action::DskTie { .. } => Switch::DskTie,
            Action::DskFill { .. } | Action::DskKey { .. } => Switch::DskSources,
            Action::DskPremultiplied { .. } => Switch::DskPremultiplied,
            Action::UskOnAir { .. } => Switch::Usk,
            Action::MacroRun { .. } | Action::MacroStop => Switch::Macro,
            Action::Label { .. } => Switch::Label,
            Action::Stream { .. } => Switch::Stream,
            Action::Record { .. } => Switch::Record,
            Action::AudioMix { .. } => Switch::Audio,
        }
    }

    /// The commands' four letters and bodies, as the switcher takes them, from what it said of
    /// itself: its protocol's version decides the keyer fade's layout, and its mixer and the
    /// input's channels the sound's. Nothing for an input's sound the switcher hasn't said
    /// ([`Action::refusal`] says why).
    pub fn encode(&self, state: &AtemState) -> Vec<([u8; 4], Vec<u8>)> {
        let source = |index: u8, input: u16| {
            let [high, low] = input.to_be_bytes();
            vec![index, 0, high, low]
        };
        let one = match self {
            Action::AudioMix { input, mix } => return audio_mix(state, *input, *mix),
            Action::Cut { me } => (*b"DCut", vec![*me, 0, 0, 0]),
            Action::Auto { me } => (*b"DAut", vec![*me, 0, 0, 0]),
            Action::Program { me, input } => (*b"CPgI", source(*me, *input)),
            Action::Preview { me, input } => (*b"CPvI", source(*me, *input)),
            Action::DskOnAir { keyer, on } => (*b"CDsL", vec![*keyer, u8::from(*on), 0, 0]),
            // From 2.29 the keyer follows a byte saying which of the next are set (none: the
            // fade goes whichever way the keyer isn't).
            Action::DskAuto { keyer } if state.version.is_none_or(|version| version >= (2, 29)) => {
                (*b"DDsA", vec![0, *keyer, 0, 0])
            }
            Action::DskAuto { keyer } => (*b"DDsA", vec![*keyer, 0, 0, 0]),
            Action::DskTie { keyer, on } => (*b"CDsT", vec![*keyer, u8::from(*on), 0, 0]),
            Action::DskFill { keyer, input } => (*b"CDsF", source(*keyer, *input)),
            Action::DskKey { keyer, input } => (*b"CDsC", source(*keyer, *input)),
            // The first byte says which settings are set: 1 is Pre Multiplied Key alone.
            Action::DskPremultiplied { keyer, on } => {
                (*b"CDsG", vec![1, *keyer, u8::from(*on), 0, 0, 0, 0, 0, 0, 0, 0, 0])
            }
            Action::UskOnAir { me, keyer, on } => (*b"CKOn", vec![*me, *keyer, u8::from(*on), 0]),
            Action::MacroRun { index } => {
                let [high, low] = index.to_be_bytes();
                (*b"MAct", vec![high, low, 0, 0])
            }
            Action::MacroStop => (*b"MAct", vec![0xff, 0xff, 1, 0]),
            Action::Label { input, name, short } => {
                let mut body = vec![0u8; 32];
                // Which names are set: 1 the long one, 2 the short one.
                body[0] = if short.is_some() { 3 } else { 1 };
                body[2..4].copy_from_slice(&input.to_be_bytes());
                let name = cut(name, 20).as_bytes();
                body[4..4 + name.len()].copy_from_slice(name);
                let short = cut(short.as_deref().unwrap_or(""), 4).as_bytes();
                body[24..24 + short.len()].copy_from_slice(short);
                (*b"CInL", body)
            }
            Action::Stream { on } => (*b"StrR", vec![u8::from(*on), 0, 0, 0]),
            Action::Record { on } => (*b"RcTM", vec![u8::from(*on), 0, 0, 0]),
        };
        vec![one]
    }

    /// Why the action can't be done now, as a sentence; `None` when it can.
    pub fn refusal(&self, state: &AtemState, switches: &Switches) -> Option<String> {
        if !switches.has(self.switch()) {
            return Some(tf(
                "integrations.atem.refused.switch_off",
                "SoftPresenter isn't allowed to do that on the ATEM. Its switch ({switch}) is off.",
                &[("switch", self.switch().word())],
            ));
        }
        let no_mix = |me: u8| {
            (!state.mix_effects.contains_key(&me)).then(|| {
                tf(
                    "integrations.atem.refused.no_mix_effect",
                    "The ATEM has no mix effect {number}.",
                    &[("number", &(u16::from(me) + 1).to_string())],
                )
            })
        };
        let no_input = |input: u16| {
            (!state.inputs.contains_key(&input)).then(|| {
                tf(
                    "integrations.atem.refused.no_input",
                    "The ATEM has no input {number}.",
                    &[("number", &input.to_string())],
                )
            })
        };
        let in_transition = |me: u8| {
            state.mix_effects.get(&me).is_some_and(|mix| mix.in_transition).then(|| {
                t(
                    "integrations.atem.refused.in_transition",
                    "The ATEM is in the middle of a transition. Try again when it has finished.",
                )
                .to_owned()
            })
        };
        let no_dsk = |keyer: u8| {
            (!state.downstream_keyers.contains_key(&keyer)).then(|| {
                tf(
                    "integrations.atem.keyer.none",
                    "The ATEM has no downstream keyer {number}.",
                    &[("number", &(u16::from(keyer) + 1).to_string())],
                )
            })
        };
        let dsk_showing = |keyer: u8| {
            state.downstream_keyers.get(&keyer).is_some_and(|key| key.on_air || key.in_transition).then(|| {
                t(
                    "integrations.atem.refused.keyer_on_air",
                    "That keyer is on air. Take it off air before changing how it is set up.",
                )
                .to_owned()
            })
        };
        match self {
            Action::Cut { me } | Action::Auto { me } => no_mix(*me).or_else(|| in_transition(*me)),
            Action::Program { me, input } | Action::Preview { me, input } => {
                no_mix(*me).or_else(|| no_input(*input)).or_else(|| in_transition(*me))
            }
            Action::DskOnAir { keyer, .. } | Action::DskTie { keyer, .. } => no_dsk(*keyer),
            Action::DskAuto { keyer } => no_dsk(*keyer).or_else(|| {
                state.downstream_keyers.get(keyer).is_some_and(|key| key.in_transition).then(|| {
                    t(
                        "integrations.atem.refused.keyer_fading",
                        "That keyer is already fading. Try again when it has finished.",
                    )
                    .to_owned()
                })
            }),
            Action::DskFill { keyer, input } | Action::DskKey { keyer, input } => {
                no_dsk(*keyer).or_else(|| no_input(*input)).or_else(|| dsk_showing(*keyer))
            }
            Action::DskPremultiplied { keyer, .. } => no_dsk(*keyer).or_else(|| dsk_showing(*keyer)),
            Action::UskOnAir { me, keyer, .. } => no_mix(*me).or_else(|| {
                (!state.mix_effects.get(me).is_some_and(|mix| mix.keyers.contains_key(keyer))).then(|| {
                    tf(
                        "integrations.atem.refused.no_usk",
                        "The ATEM has no upstream keyer {number}.",
                        &[("number", &(u16::from(*keyer) + 1).to_string())],
                    )
                })
            }),
            Action::MacroRun { index } => (!state.macros.contains_key(index)).then(|| {
                tf(
                    "integrations.atem.refused.no_macro",
                    "The ATEM has no macro {number}.",
                    &[("number", &(u32::from(*index) + 1).to_string())],
                )
            }),
            Action::MacroStop => None,
            Action::Label { input, name, .. } => no_input(*input).or_else(|| {
                (name.trim().is_empty() || name.chars().any(char::is_control))
                    .then(|| t("integrations.atem.refused.no_name", "Type a name for the input.").to_owned())
            }),
            Action::Stream { on } => match &state.streaming {
                None => Some(t("integrations.atem.refused.no_streaming", "This ATEM doesn't stream.").to_owned()),
                Some(streaming) if *on && streaming.state != StreamState::Idle => {
                    Some(t("integrations.atem.refused.streaming", "The ATEM is already streaming.").to_owned())
                }
                Some(_) => None,
            },
            Action::Record { on } => match &state.recording {
                None => Some(t("integrations.atem.refused.no_recording", "This ATEM doesn't record.").to_owned()),
                Some(recording) if *on && recording.state != RecordState::Idle => {
                    Some(t("integrations.atem.refused.recording", "The ATEM is already recording.").to_owned())
                }
                Some(_) => None,
            },
            Action::AudioMix { input, mix } => match state.audio_of(*input) {
                None => Some(tf(
                    "integrations.atem.refused.no_audio",
                    "The ATEM's sound mixer has no input {number}.",
                    &[("number", &input.to_string())],
                )),
                Some((_, channels)) if channels.iter().any(|channel| !channel.offers.contains(mix)) => Some(tf(
                    "integrations.atem.refused.audio_option",
                    "The sound of input {number} can't be set to {option} on the ATEM.",
                    &[("number", &input.to_string()), ("option", &mix.word().to_uppercase())],
                )),
                Some(_) => None,
            },
        }
    }

    /// The action in words, as [`Action::parse`] reads them.
    pub fn said(&self) -> String {
        let me = |me: u8| if me == 0 { String::new() } else { format!(" me {}", u16::from(me) + 1) };
        let on_off = |on: bool| if on { "on" } else { "off" };
        let dsk = |keyer: u8| u16::from(keyer) + 1;
        match self {
            Action::Cut { me: at } => format!("cut{}", me(*at)),
            Action::Auto { me: at } => format!("auto{}", me(*at)),
            Action::Program { me: at, input } => format!("program {input}{}", me(*at)),
            Action::Preview { me: at, input } => format!("preview {input}{}", me(*at)),
            Action::DskOnAir { keyer, on } => format!("dsk {} {}", dsk(*keyer), on_off(*on)),
            Action::DskAuto { keyer } => format!("dsk {} auto", dsk(*keyer)),
            Action::DskTie { keyer, on } => format!("dsk {} tie {}", dsk(*keyer), on_off(*on)),
            Action::DskFill { keyer, input } => format!("dsk {} fill {input}", dsk(*keyer)),
            Action::DskKey { keyer, input } => format!("dsk {} key {input}", dsk(*keyer)),
            Action::DskPremultiplied { keyer, on } => format!("dsk {} premultiplied {}", dsk(*keyer), on_off(*on)),
            Action::UskOnAir { me: at, keyer, on } => format!("usk {} {}{}", dsk(*keyer), on_off(*on), me(*at)),
            Action::MacroRun { index } => format!("macro run {}", u32::from(*index) + 1),
            Action::MacroStop => "macro stop".to_owned(),
            Action::Label { input, name, short: Some(short) } => format!("label {input} {name} short {short}"),
            Action::Label { input, name, short: None } => format!("label {input} {name}"),
            Action::Stream { on } => format!("stream {}", if *on { "start" } else { "stop" }),
            Action::Record { on } => format!("record {}", if *on { "start" } else { "stop" }),
            Action::AudioMix { input, mix } => format!("audio {input} {}", mix.word()),
        }
    }

    /// The number (from 1) and the name of the macro these words name (`run 3`, `run Intro`, after
    /// `atem macro`), where the switcher has it and gave it a name.
    pub fn macro_named(typed: &[String], state: &AtemState) -> Option<(u16, String)> {
        let words: Vec<&str> = ["macro", "run"].into_iter().chain(typed.iter().map(String::as_str)).collect();
        let Ok(Action::MacroRun { index }) = Self::parse(&words, state) else { return None };
        let name = state.macros.get(&index).map(|named| named.name.trim()).filter(|name| !name.is_empty())?;
        Some((index + 1, name.to_owned()))
    }

    /// Reads an action from its words. An input is its number on the switcher, or its name
    /// there; a macro its number (from 1) or its name. The error is how to write it.
    pub fn parse(words: &[&str], state: &AtemState) -> Result<Action, String> {
        const USAGE: &str = "cut | auto | program INPUT | preview INPUT (each may end: me N) | dsk [N] on|off|auto | dsk [N] tie on|off | dsk [N] fill|key INPUT | dsk [N] premultiplied on|off | usk [N] on|off [me N] | macro run NAME|NUMBER | macro stop | label INPUT NAME [short ABCD] | stream start|stop | record start|stop | audio INPUT on|off|afv";
        let usage = || USAGE.to_owned();
        let lower: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
        let mut rest: Vec<&str> = lower.iter().map(String::as_str).collect();
        // Counted from 1 in words, from 0 on the wire.
        let from_one = |word: &str| word.parse::<u8>().ok().filter(|n| *n >= 1).map(|n| n - 1);
        let on_off = |word: Option<&&str>| match word.copied() {
            Some("on") => Ok(true),
            Some("off") => Ok(false),
            _ => Err(usage()),
        };
        let input = |typed: &[&str]| -> Result<u16, String> {
            let typed = typed.join(" ");
            if typed.is_empty() {
                return Err(usage());
            }
            if let Ok(number) = typed.parse::<u16>() {
                return Ok(number);
            }
            let named = |name: &str| name.to_lowercase() == typed;
            state
                .inputs
                .iter()
                .find(|(_, input)| named(&input.name) || named(&input.short))
                .map(|(id, _)| *id)
                .ok_or_else(|| format!("The ATEM has no input named {typed}."))
        };
        let Some(verb) = rest.first().copied() else { return Err(usage()) };
        rest.remove(0);
        // A mix effect named at the end, where the action has one.
        let mut me = 0;
        if matches!(verb, "cut" | "auto" | "program" | "preview" | "usk")
            && rest.len() >= 2
            && rest[rest.len() - 2] == "me"
        {
            me = from_one(rest[rest.len() - 1]).ok_or_else(usage)?;
            rest.truncate(rest.len() - 2);
        }
        // A keyer's number first, where the action has one.
        let mut keyer = 0;
        if matches!(verb, "dsk" | "usk")
            && let Some(number) = rest.first().and_then(|word| from_one(word))
        {
            keyer = number;
            rest.remove(0);
        }
        match (verb, rest.as_slice()) {
            ("cut", []) => Ok(Action::Cut { me }),
            ("auto", []) => Ok(Action::Auto { me }),
            ("program", typed) => Ok(Action::Program { me, input: input(typed)? }),
            ("preview", typed) => Ok(Action::Preview { me, input: input(typed)? }),
            ("dsk", ["auto"]) => Ok(Action::DskAuto { keyer }),
            ("dsk", ["on" | "off"]) => Ok(Action::DskOnAir { keyer, on: on_off(rest.first())? }),
            ("dsk", ["tie", _]) => Ok(Action::DskTie { keyer, on: on_off(rest.get(1))? }),
            ("dsk", ["premultiplied", _]) => Ok(Action::DskPremultiplied { keyer, on: on_off(rest.get(1))? }),
            ("dsk", ["fill", typed @ ..]) => Ok(Action::DskFill { keyer, input: input(typed)? }),
            ("dsk", ["key", typed @ ..]) => Ok(Action::DskKey { keyer, input: input(typed)? }),
            ("usk", [_]) => Ok(Action::UskOnAir { me, keyer, on: on_off(rest.first())? }),
            ("macro", ["stop"]) => Ok(Action::MacroStop),
            ("macro", ["run", typed @ ..]) if !typed.is_empty() => {
                let typed = typed.join(" ");
                let by_number = typed.parse::<u16>().ok().filter(|n| *n >= 1).map(|n| n - 1);
                let by_name =
                    state.macros.iter().find(|(_, named)| named.name.to_lowercase() == typed).map(|(at, _)| *at);
                by_name
                    .or(by_number)
                    .map(|index| Action::MacroRun { index })
                    .ok_or_else(|| format!("The ATEM has no macro named {typed}."))
            }
            ("label", [typed, ..]) if words.len() >= 3 => {
                // The name keeps its capitals: taken from the words as typed.
                let input = input(&[*typed])?;
                let named = &words[2..];
                let (name, short) = match named.iter().rposition(|word| word.eq_ignore_ascii_case("short")) {
                    Some(at) if at > 0 && at + 2 == named.len() => {
                        (named[..at].join(" "), Some(named[at + 1].to_owned()))
                    }
                    _ => (named.join(" "), None),
                };
                Ok(Action::Label { input, name, short })
            }
            ("stream", ["start"]) => Ok(Action::Stream { on: true }),
            ("stream", ["stop"]) => Ok(Action::Stream { on: false }),
            ("record", ["start"]) => Ok(Action::Record { on: true }),
            ("record", ["stop"]) => Ok(Action::Record { on: false }),
            // The input may be named with spaces in it; the option is the last word.
            ("audio", [typed @ .., option]) if !typed.is_empty() => {
                let mix = MixOption::from_word(option).ok_or_else(usage)?;
                Ok(Action::AudioMix { input: input(typed)?, mix })
            }
            _ => Err(usage()),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::atem::state::{
        Audio, AudioChannel, DownstreamKeyer, Input, Macro, MixEffect, Recording, Streaming, UpstreamKeyer,
    };

    /// Every kind of action, once.
    pub(crate) fn every_action() -> Vec<Action> {
        vec![
            Action::Cut { me: 0 },
            Action::Auto { me: 1 },
            Action::Program { me: 0, input: 3 },
            Action::Preview { me: 1, input: 3010 },
            Action::DskOnAir { keyer: 0, on: true },
            Action::DskOnAir { keyer: 1, on: false },
            Action::DskAuto { keyer: 1 },
            Action::DskTie { keyer: 0, on: true },
            Action::DskFill { keyer: 0, input: 7 },
            Action::DskKey { keyer: 1, input: 8 },
            Action::DskPremultiplied { keyer: 0, on: true },
            Action::UskOnAir { me: 0, keyer: 2, on: true },
            Action::MacroRun { index: 258 },
            Action::MacroStop,
            Action::Label { input: 7, name: "SP Fill".to_owned(), short: Some("SPF".to_owned()) },
            Action::Stream { on: true },
            Action::Record { on: false },
            Action::AudioMix { input: 7, mix: MixOption::On },
        ]
    }

    #[test]
    fn every_action_is_encoded_as_the_switcher_takes_it() {
        // Written out from the documented layouts, byte by byte.
        let mut label = vec![3, 0, 0, 7];
        label.extend_from_slice(b"SP Fill\0\0\0\0\0\0\0\0\0\0\0\0\0");
        label.extend_from_slice(b"SPF\0");
        label.extend_from_slice(&[0, 0, 0, 0]);
        let wanted: Vec<(&[u8; 4], Vec<u8>)> = vec![
            (b"DCut", vec![0, 0, 0, 0]),
            (b"DAut", vec![1, 0, 0, 0]),
            (b"CPgI", vec![0, 0, 0, 3]),
            (b"CPvI", vec![1, 0, 0x0b, 0xc2]),
            (b"CDsL", vec![0, 1, 0, 0]),
            (b"CDsL", vec![1, 0, 0, 0]),
            (b"DDsA", vec![0, 1, 0, 0]),
            (b"CDsT", vec![0, 1, 0, 0]),
            (b"CDsF", vec![0, 0, 0, 7]),
            (b"CDsC", vec![1, 0, 0, 8]),
            (b"CDsG", vec![1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0]),
            (b"CKOn", vec![0, 2, 1, 0]),
            (b"MAct", vec![1, 2, 0, 0]),
            (b"MAct", vec![0xff, 0xff, 1, 0]),
            (b"CInL", label),
            (b"StrR", vec![1, 0, 0, 0]),
            (b"RcTM", vec![0, 0, 0, 0]),
            (b"CFSP", fairlight_mix(7, -65280, 2)),
        ];
        let actions = every_action();
        assert_eq!(actions.len(), wanted.len());
        let state = AtemState { version: Some((2, 30)), ..studio() };
        for (action, (name, body)) in actions.iter().zip(wanted) {
            assert_eq!(action.encode(&state), [(*name, body)], "{action:?}");
        }
        // Before 2.29 the keyer's fade names the keyer first.
        let older = AtemState { version: Some((2, 28)), ..studio() };
        assert_eq!(Action::DskAuto { keyer: 1 }.encode(&older), [(*b"DDsA", vec![1, 0, 0, 0])]);
        let unsaid = AtemState { version: None, ..studio() };
        assert_eq!(Action::DskAuto { keyer: 1 }.encode(&unsaid), [(*b"DDsA", vec![0, 1, 0, 0])]);
    }

    /// A `CFSP` as atem-connection writes it with only the mix option set: the mask 0x0100,
    /// the input, the channel's number at 8, the option at 44, zeros elsewhere; 48 bytes.
    fn fairlight_mix(input: u16, source: i64, option: u8) -> Vec<u8> {
        let mut body = vec![0x01, 0x00];
        body.extend_from_slice(&input.to_be_bytes());
        body.extend_from_slice(&[0, 0, 0, 0]);
        body.extend_from_slice(&source.to_be_bytes());
        body.extend_from_slice(&[0; 28]);
        body.push(option);
        body.extend_from_slice(&[0, 0, 0]);
        assert_eq!(body.len(), 48);
        body
    }

    #[test]
    fn an_inputs_sound_is_encoded_for_the_mixer_the_switcher_has() {
        let state = studio();
        let on = |input: u16, mix: MixOption| Action::AudioMix { input, mix }.encode(&state);
        // Fairlight: on is 2, off 1, AFV 4; a stereo input is one channel, -65280.
        assert_eq!(on(7, MixOption::On), [(*b"CFSP", fairlight_mix(7, -65280, 2))]);
        assert_eq!(on(8, MixOption::Off), [(*b"CFSP", fairlight_mix(8, -65280, 1))]);
        assert_eq!(on(7, MixOption::Afv), [(*b"CFSP", fairlight_mix(7, -65280, 4))]);
        // Byte by byte, as it goes on the wire for `audio 7 on`.
        assert_eq!(
            on(7, MixOption::On)[0].1,
            [
                0x01, 0x00, 0x00, 0x07, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01, 0x00, 0, 0, 0, 0, 0, 0,
                0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x02, 0, 0, 0
            ]
        );
        // An input split into mono: both its channels, left (-256) then right (-255).
        assert_eq!(
            on(1, MixOption::Afv),
            [(*b"CFSP", fairlight_mix(1, -256, 4)), (*b"CFSP", fairlight_mix(1, -255, 4))]
        );
        // The classic mixer: one `CAMI`, mask 1, off 0, on 1, AFV 2; the gain's place holds
        // 0 dB (0x8000) as atem-connection leaves it, unread under the mask.
        let mut classic = studio();
        let channel = AudioChannel { source: 0, mix: Some(MixOption::Off), offers: MixOption::ALL.to_vec(), level: 0 };
        classic.audio = Some(Audio { mixer: Mixer::Classic, inputs: [(7, vec![channel])].into() });
        for (mix, byte) in [(MixOption::Off, 0), (MixOption::On, 1), (MixOption::Afv, 2)] {
            assert_eq!(
                Action::AudioMix { input: 7, mix }.encode(&classic),
                [(*b"CAMI", vec![0x01, 0, 0, 7, byte, 0, 0x80, 0, 0, 0, 0, 0])]
            );
        }
        // An input the mixer hasn't: nothing.
        assert_eq!(on(99, MixOption::On), []);
        let mut silent = studio();
        silent.audio = None;
        assert_eq!(Action::AudioMix { input: 7, mix: MixOption::On }.encode(&silent), []);
    }

    #[test]
    fn an_inputs_sound_is_refused_with_its_switch_off_and_where_it_cant_be_set() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let state = studio();
            let mut audio = Switches::default();
            audio.set(Switch::Audio, true);
            let fill_on = Action::AudioMix { input: 7, mix: MixOption::On };
            let refused = fill_on.refusal(&state, &all_on_but(Switch::Audio)).unwrap();
            assert!(refused.contains("switch (audio) is off"), "{refused}");
            assert_eq!(fill_on.refusal(&state, &audio), None);
            // The audio switch lets nothing else through.
            for action in every_action().iter().filter(|action| action.switch() != Switch::Audio) {
                assert!(action.refusal(&state, &audio).unwrap().contains("is off"), "{action:?}");
            }
            let refused = Action::AudioMix { input: 99, mix: MixOption::On }.refusal(&state, &audio).unwrap();
            assert_eq!(refused, "The ATEM's sound mixer has no input 99.");
            // A microphone can't follow a picture.
            let refused = Action::AudioMix { input: 1301, mix: MixOption::Afv }.refusal(&state, &audio).unwrap();
            assert_eq!(refused, "The sound of input 1301 can't be set to AFV on the ATEM.");
            assert_eq!(Action::AudioMix { input: 1301, mix: MixOption::On }.refusal(&state, &audio), None);
        });
    }

    pub(crate) fn all_on_but(off: Switch) -> Switches {
        let mut switches = all_on();
        switches.set(off, false);
        switches
    }

    #[test]
    fn a_long_name_is_cut_at_a_whole_letter() {
        let action = Action::Label { input: 1, name: "Камера номер один".to_owned(), short: None };
        let body = action.encode(&AtemState::default()).remove(0).1;
        assert_eq!(body.len(), 32);
        assert_eq!(body[0], 1, "only the long name is set");
        assert_eq!(std::str::from_utf8(&body[4..24]).unwrap(), "Камера ном\0");
        assert_eq!(body[24..], [0; 8]);
    }

    #[test]
    fn the_gate_passes_only_what_a_switch_allows() {
        let state = studio();
        let names = |action: &Action| action.encode(&state).into_iter().map(|(name, _)| name).collect::<Vec<_>>();
        let mut switches = Switches::default();
        assert!(switches.read_only());
        for action in every_action() {
            assert!(!names(&action).is_empty(), "{action:?}");
            for name in names(&action) {
                assert!(!may_send(&name, &switches), "{action:?} with every switch off");
            }
        }
        for name in READS {
            assert!(may_send(name, &switches));
        }
        // The classic mixer's command waits behind the same switch.
        assert!(!may_send(b"CAMI", &switches));
        // With every switch on, what SoftPresenter never sends is still refused.
        for switch in Switch::ALL {
            switches.set(switch, true);
        }
        for action in every_action() {
            assert!(names(&action).iter().all(|name| may_send(name, &switches)));
        }
        assert!(may_send(b"CAMI", &switches));
        for name in super::super::NEVER_SENT {
            assert!(!may_send(name, &switches), "{}", String::from_utf8_lossy(&name[..]));
        }
        // One switch lets its own commands through and no others.
        let mut one = Switches::default();
        one.set(Switch::DskSources, true);
        let passed = |switches: &Switches| -> Vec<String> {
            every_action()
                .iter()
                .filter(|action| names(action).iter().any(|name| may_send(name, switches)))
                .map(Action::said)
                .collect()
        };
        assert_eq!(passed(&one), ["dsk 1 fill 7", "dsk 2 key 8"]);
        let mut audio = Switches::default();
        audio.set(Switch::Audio, true);
        assert_eq!(passed(&audio), ["audio 7 on"]);
    }

    pub(crate) fn studio() -> AtemState {
        let mut state = AtemState::default();
        let mut mix = MixEffect { program: Some(1), preview: Some(2), ..MixEffect::default() };
        mix.keyers.insert(0, UpstreamKeyer::default());
        state.mix_effects.insert(0, mix);
        state
            .downstream_keyers
            .insert(0, DownstreamKeyer { fill: 7, key: 8, premultiplied: true, ..DownstreamKeyer::default() });
        for (id, name, short) in
            [(1, "Camera 1", "CAM1"), (2, "Camera 2", "CAM2"), (7, "SP Fill", "SPF"), (8, "SP Key", "SPK")]
        {
            state.inputs.insert(id, Input { name: name.to_owned(), short: short.to_owned() });
        }
        state.macros.insert(4, Macro { name: "Open the show".to_owned(), description: String::new() });
        state.streaming = Some(Streaming::default());
        state.recording = Some(Recording::default());
        // The Fairlight mixer: camera 1 split into mono, the cameras and our fill and key in
        // stereo, a microphone that takes no AFV.
        let channel = |source: i64, offers: &[MixOption]| AudioChannel {
            source,
            mix: Some(MixOption::Off),
            offers: offers.to_vec(),
            level: 0,
        };
        let mut inputs = std::collections::BTreeMap::new();
        inputs.insert(1, vec![channel(-256, &MixOption::ALL), channel(-255, &MixOption::ALL)]);
        for input in [2, 7, 8] {
            inputs.insert(input, vec![channel(-65280, &MixOption::ALL)]);
        }
        inputs.insert(1301, vec![channel(-65280, &[MixOption::Off, MixOption::On])]);
        state.audio = Some(Audio { mixer: Mixer::Fairlight, inputs });
        state
    }

    pub(crate) fn all_on() -> Switches {
        let mut switches = Switches::default();
        for switch in Switch::ALL {
            switches.set(switch, true);
        }
        switches
    }

    #[test]
    fn words_are_read_and_written_back() {
        let state = studio();
        let read = |words: &str| Action::parse(&words.split(' ').collect::<Vec<_>>(), &state);
        for (words, action) in [
            ("cut", Action::Cut { me: 0 }),
            ("auto me 2", Action::Auto { me: 1 }),
            ("program 2", Action::Program { me: 0, input: 2 }),
            ("preview 1 me 2", Action::Preview { me: 1, input: 1 }),
            ("dsk 1 on", Action::DskOnAir { keyer: 0, on: true }),
            ("dsk 2 off", Action::DskOnAir { keyer: 1, on: false }),
            ("dsk 1 auto", Action::DskAuto { keyer: 0 }),
            ("dsk 1 tie on", Action::DskTie { keyer: 0, on: true }),
            ("dsk 1 fill 7", Action::DskFill { keyer: 0, input: 7 }),
            ("dsk 1 key 8", Action::DskKey { keyer: 0, input: 8 }),
            ("dsk 1 premultiplied off", Action::DskPremultiplied { keyer: 0, on: false }),
            ("usk 1 on", Action::UskOnAir { me: 0, keyer: 0, on: true }),
            ("macro run 5", Action::MacroRun { index: 4 }),
            ("macro stop", Action::MacroStop),
            (
                "label 7 SP Fill short SPF",
                Action::Label { input: 7, name: "SP Fill".to_owned(), short: Some("SPF".to_owned()) },
            ),
            ("label 8 SP Key", Action::Label { input: 8, name: "SP Key".to_owned(), short: None }),
            ("stream start", Action::Stream { on: true }),
            ("record stop", Action::Record { on: false }),
            ("audio 7 on", Action::AudioMix { input: 7, mix: MixOption::On }),
            ("audio 1301 off", Action::AudioMix { input: 1301, mix: MixOption::Off }),
            ("audio 2 afv", Action::AudioMix { input: 2, mix: MixOption::Afv }),
        ] {
            assert_eq!(read(words), Ok(action.clone()), "{words}");
            assert_eq!(action.said(), words);
        }
        // Names, and the keyer left out.
        assert_eq!(read("program Camera 2"), Ok(Action::Program { me: 0, input: 2 }));
        assert_eq!(read("dsk fill spf"), Ok(Action::DskFill { keyer: 0, input: 7 }));
        assert_eq!(read("dsk on"), Ok(Action::DskOnAir { keyer: 0, on: true }));
        assert_eq!(read("macro run open the show"), Ok(Action::MacroRun { index: 4 }));
        // Its name for a question, however it was named; none for one the switcher hasn't.
        let named = |typed: &str| Action::macro_named(&[typed.to_owned()], &state);
        assert_eq!(named("5"), Some((5, "Open the show".to_owned())));
        assert_eq!(named("OPEN the show"), Some((5, "Open the show".to_owned())));
        assert_eq!(named("3"), None);
        assert_eq!(read("audio SP Fill ON"), Ok(Action::AudioMix { input: 7, mix: MixOption::On }));
        for wrong in [
            "",
            "cut now",
            "dsk",
            "dsk 0 on",
            "program",
            "program Camera 9",
            "stream",
            "upload still",
            "video 8",
            "audio",
            "audio 7",
            "audio on",
            "audio 7 loud",
            "audio Camera 9 on",
        ] {
            assert!(read(wrong).is_err(), "{wrong}");
        }
        // As a macro's step would keep it.
        let kept = serde_json::to_string(&Action::DskOnAir { keyer: 0, on: true }).unwrap();
        assert_eq!(kept, r#"{"atem":"dsk_on_air","keyer":0,"on":true}"#);
        assert_eq!(serde_json::from_str::<Action>(&kept).unwrap(), Action::DskOnAir { keyer: 0, on: true });
        let kept = serde_json::to_string(&Action::AudioMix { input: 7, mix: MixOption::On }).unwrap();
        assert_eq!(kept, r#"{"atem":"audio_mix","input":7,"mix":"on"}"#);
    }

    #[test]
    fn an_action_is_refused_while_its_switch_is_off_and_at_the_wrong_moment() {
        crate::i18n::with_language(crate::i18n::Language::English, || {
            let mut state = studio();
            let none = Switches::default();
            let all = all_on();
            let cut = Action::Cut { me: 0 };
            assert!(cut.refusal(&state, &none).unwrap().contains("switch (cut) is off"));
            assert_eq!(cut.refusal(&state, &all), None);

            state.mix_effects.get_mut(&0).unwrap().in_transition = true;
            for action in [
                cut.clone(),
                Action::Auto { me: 0 },
                Action::Program { me: 0, input: 2 },
                Action::Preview { me: 0, input: 2 },
            ] {
                assert!(action.refusal(&state, &all).unwrap().contains("middle of a transition"), "{action:?}");
            }
            // The keyer is another matter: it may still go on or off.
            assert_eq!(Action::DskOnAir { keyer: 0, on: true }.refusal(&state, &all), None);
            state.mix_effects.get_mut(&0).unwrap().in_transition = false;

            let fill = Action::DskFill { keyer: 0, input: 1 };
            let premultiplied = Action::DskPremultiplied { keyer: 0, on: false };
            assert_eq!(fill.refusal(&state, &all), None);
            state.downstream_keyers.get_mut(&0).unwrap().on_air = true;
            assert!(fill.refusal(&state, &all).unwrap().contains("on air"));
            assert!(premultiplied.refusal(&state, &all).unwrap().contains("on air"));
            assert_eq!(Action::DskOnAir { keyer: 0, on: false }.refusal(&state, &all), None);
            state.downstream_keyers.get_mut(&0).unwrap().on_air = false;
            state.downstream_keyers.get_mut(&0).unwrap().in_transition = true;
            assert!(Action::DskAuto { keyer: 0 }.refusal(&state, &all).unwrap().contains("already fading"));

            for missing in [
                Action::Cut { me: 3 },
                Action::Program { me: 0, input: 99 },
                Action::DskOnAir { keyer: 5, on: true },
                Action::UskOnAir { me: 0, keyer: 9, on: true },
                Action::MacroRun { index: 0 },
                Action::Label { input: 7, name: " ".to_owned(), short: None },
            ] {
                assert!(missing.refusal(&state, &all).is_some(), "{missing:?}");
            }
            assert_eq!(Action::MacroRun { index: 4 }.refusal(&state, &all), None);

            assert_eq!(Action::Stream { on: true }.refusal(&state, &all), None);
            state.streaming.as_mut().unwrap().state = StreamState::Streaming;
            assert!(Action::Stream { on: true }.refusal(&state, &all).is_some());
            assert_eq!(Action::Stream { on: false }.refusal(&state, &all), None);
            state.streaming = None;
            assert!(Action::Stream { on: false }.refusal(&state, &all).unwrap().contains("doesn't stream"));
            state.recording = None;
            assert!(Action::Record { on: true }.refusal(&state, &all).unwrap().contains("doesn't record"));
        });
    }
}
