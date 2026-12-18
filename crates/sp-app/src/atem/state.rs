//! What the switcher says about itself, kept as plain values, and what changed between two
//! moments as events the automation can start from.
//!
//! Each command's body is read by its documented places, and only when it is long enough: a
//! body cut short changes nothing. Names are cleaned of control characters, and the lists are
//! capped, so nothing a made-up switcher sends can grow without end or write odd bytes to a log.
//!
//! **The stream key is never read.** `SRSU` carries the service's name, its address and the key
//! in plain text; only the name's 64 bytes are looked at, so neither the address nor the key
//! ever reaches a value, a log line or a reply.

use std::collections::BTreeMap;

use serde::Serialize;

/// The most of each numbered thing kept.
const MOST_MIX_EFFECTS: u8 = 8;
const MOST_KEYERS: u8 = 16;
const MOST_INPUTS: usize = 512;
const MOST_MACROS: u16 = 1000;
const MOST_DISKS: usize = 16;
const MOST_MODES: usize = 64;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AtemState {
    /// The protocol's version, as the switcher says it (2.30 is firmware 8.1.1).
    pub version: Option<(u16, u16)>,
    /// The switcher's name for its model, and the model's number.
    pub product: String,
    pub model: Option<u8>,
    /// The video standard's number (8 is 1080p23.98), and the ones it can be set to.
    pub video_mode: Option<u8>,
    pub supported_modes: Vec<u8>,
    /// Whether the standard is chosen automatically, where the switcher says.
    pub auto_mode: Option<AutoMode>,
    pub mix_effects: BTreeMap<u8, MixEffect>,
    /// Each input the switcher's own tally counts on program or preview.
    pub tally: BTreeMap<u16, Tally>,
    pub downstream_keyers: BTreeMap<u8, DownstreamKeyer>,
    pub inputs: BTreeMap<u16, Input>,
    /// The macro slots in use.
    pub macros: BTreeMap<u16, Macro>,
    pub macro_run: MacroRun,
    /// Present on the models that stream.
    pub streaming: Option<Streaming>,
    /// Present on the models that record.
    pub recording: Option<Recording>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct AutoMode {
    pub enabled: bool,
    pub detected: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct MixEffect {
    pub program: Option<u16>,
    pub preview: Option<u16>,
    pub in_transition: bool,
    pub frames_left: u8,
    /// How far the transition is, 0 to 10000.
    pub position: u16,
    pub style: u8,
    pub next_style: u8,
    pub keyers: BTreeMap<u8, UpstreamKeyer>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct UpstreamKeyer {
    pub on_air: bool,
    /// 0 luma, 1 chroma, 2 pattern, 3 DVE.
    pub kind: u8,
    pub fly: bool,
    pub fill: u16,
    pub key: u16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Tally {
    pub program: bool,
    pub preview: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct DownstreamKeyer {
    pub fill: u16,
    pub key: u16,
    pub tie: bool,
    /// The auto fade's length in frames.
    pub rate: u8,
    pub premultiplied: bool,
    pub clip: u16,
    pub gain: u16,
    pub invert: bool,
    pub masked: bool,
    pub on_air: bool,
    pub in_transition: bool,
    pub auto: bool,
    pub frames_left: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Input {
    pub name: String,
    pub short: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Macro {
    pub name: String,
    pub description: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct MacroRun {
    pub running: bool,
    pub waiting: bool,
    pub looping: bool,
    pub index: Option<u16>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamState {
    #[default]
    Idle,
    Connecting,
    Streaming,
    Stopping,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Timecode {
    pub hours: u8,
    pub minutes: u8,
    pub seconds: u8,
    pub frames: u8,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Streaming {
    pub state: StreamState,
    pub error: bool,
    /// The encoder's bitrate, in bits a second.
    pub bitrate: u32,
    pub cache_used: u16,
    /// Asked for while streaming.
    pub duration: Option<Timecode>,
    /// The service's name only: never its address or key.
    pub service: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordState {
    #[default]
    Idle,
    Recording,
    Stopping,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordError {
    None,
    #[default]
    NoMedia,
    MediaFull,
    MediaError,
    MediaUnformatted,
    DroppingFrames,
    Unknown,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Disk {
    pub name: String,
    pub seconds_left: u32,
    pub status: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Recording {
    pub state: RecordState,
    pub error: RecordError,
    /// How many seconds of recording there is room for.
    pub seconds_left: Option<u32>,
    /// Whether every input is recorded too.
    pub iso: Option<bool>,
    /// Asked for while recording.
    pub duration: Option<Timecode>,
    pub disks: BTreeMap<u32, Disk>,
}

/// A body read by place, every read checked.
struct Body<'a>(&'a [u8]);

impl Body<'_> {
    fn u8(&self, at: usize) -> Option<u8> {
        self.0.get(at).copied()
    }

    fn flag(&self, at: usize) -> Option<bool> {
        self.u8(at).map(|byte| byte == 1)
    }

    fn u16(&self, at: usize) -> Option<u16> {
        let bytes = self.0.get(at..at.checked_add(2)?)?;
        Some(u16::from_be_bytes([bytes[0], bytes[1]]))
    }

    fn u32(&self, at: usize) -> Option<u32> {
        let bytes = self.0.get(at..at.checked_add(4)?)?;
        Some(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    /// Text of at most `length` bytes ending at its first zero, without control characters.
    fn text(&self, at: usize, length: usize) -> Option<String> {
        let bytes = self.0.get(at..at.checked_add(length)?)?;
        let end = bytes.iter().position(|byte| *byte == 0).unwrap_or(bytes.len());
        Some(String::from_utf8_lossy(&bytes[..end]).chars().filter(|c| !c.is_control()).collect())
    }

    fn timecode(&self) -> Option<Timecode> {
        Some(Timecode { hours: self.u8(0)?, minutes: self.u8(1)?, seconds: self.u8(2)?, frames: self.u8(3)? })
    }
}

impl AtemState {
    fn at_least(&self, major: u16, minor: u16) -> bool {
        // A switcher that hasn't said is taken as a current one.
        self.version.is_none_or(|version| version >= (major, minor))
    }

    fn mix_effect(&mut self, index: u8) -> Option<&mut MixEffect> {
        (index < MOST_MIX_EFFECTS).then(|| self.mix_effects.entry(index).or_default())
    }

    fn downstream(&mut self, index: u8) -> Option<&mut DownstreamKeyer> {
        (index < MOST_KEYERS).then(|| self.downstream_keyers.entry(index).or_default())
    }

    fn upstream(&mut self, me: u8, keyer: u8) -> Option<&mut UpstreamKeyer> {
        if keyer >= MOST_KEYERS {
            return None;
        }
        Some(self.mix_effect(me)?.keyers.entry(keyer).or_default())
    }

    /// Takes in one command. `false` for one it doesn't read, or whose body is too short.
    pub fn apply(&mut self, name: [u8; 4], body: &[u8]) -> bool {
        self.read(name, &Body(body)).is_some()
    }

    fn read(&mut self, name: [u8; 4], body: &Body) -> Option<()> {
        match &name {
            b"_ver" => self.version = Some((body.u16(0)?, body.u16(2)?)),
            b"_pin" => {
                self.product = body.text(0, 40)?;
                self.model = body.u8(40);
            }
            b"VidM" => self.video_mode = Some(body.u8(0)?),
            b"_VMC" => {
                let each = if self.at_least(2, 28) { 13 } else { 12 };
                let count = usize::from(body.u16(0)?).min(MOST_MODES);
                self.supported_modes = (0..count).map_while(|i| body.u8(4 + i * each)).collect();
            }
            b"AiVM" => self.auto_mode = Some(AutoMode { enabled: body.flag(0)?, detected: body.flag(1)? }),
            b"PrgI" => {
                let input = body.u16(2)?;
                self.mix_effect(body.u8(0)?)?.program = Some(input);
            }
            b"PrvI" => {
                let input = body.u16(2)?;
                self.mix_effect(body.u8(0)?)?.preview = Some(input);
            }
            b"TrPs" => {
                let (running, frames, position) = (body.flag(1)?, body.u8(2)?, body.u16(4)?);
                let me = self.mix_effect(body.u8(0)?)?;
                me.in_transition = running;
                me.frames_left = frames;
                me.position = position;
            }
            b"TrSS" => {
                let (style, next) = (body.u8(1)?, body.u8(3)?);
                let me = self.mix_effect(body.u8(0)?)?;
                me.style = style;
                me.next_style = next;
            }
            b"TlSr" => {
                let count = usize::from(body.u16(0)?).min(MOST_INPUTS);
                self.tally = (0..count)
                    .map_while(|i| {
                        let bits = body.u8(4 + i * 3)?;
                        Some((body.u16(2 + i * 3)?, Tally { program: bits & 1 != 0, preview: bits & 2 != 0 }))
                    })
                    .collect();
            }
            b"KeOn" => {
                let on_air = body.flag(2)?;
                self.upstream(body.u8(0)?, body.u8(1)?)?.on_air = on_air;
            }
            b"KeBP" => {
                let (kind, fly, fill, key) = (body.u8(2)?, body.flag(5)?, body.u16(6)?, body.u16(8)?);
                let keyer = self.upstream(body.u8(0)?, body.u8(1)?)?;
                keyer.kind = kind;
                keyer.fly = fly;
                keyer.fill = fill;
                keyer.key = key;
            }
            b"DskB" => {
                let (fill, key) = (body.u16(2)?, body.u16(4)?);
                let keyer = self.downstream(body.u8(0)?)?;
                keyer.fill = fill;
                keyer.key = key;
            }
            b"DskP" => {
                let (tie, rate, premultiplied) = (body.flag(1)?, body.u8(2)?, body.flag(3)?);
                let (clip, gain, invert, masked) = (body.u16(4)?, body.u16(6)?, body.flag(8)?, body.flag(9)?);
                let keyer = self.downstream(body.u8(0)?)?;
                keyer.tie = tie;
                keyer.rate = rate;
                keyer.premultiplied = premultiplied;
                keyer.clip = clip;
                keyer.gain = gain;
                keyer.invert = invert;
                keyer.masked = masked;
            }
            b"DskS" => {
                // From 2.29 a byte saying which way the fade goes comes before the frames left.
                let frames_at = if self.at_least(2, 29) { 5 } else { 4 };
                let (on_air, in_transition, auto) = (body.flag(1)?, body.flag(2)?, body.flag(3)?);
                let frames = body.u8(frames_at)?;
                let keyer = self.downstream(body.u8(0)?)?;
                keyer.on_air = on_air;
                keyer.in_transition = in_transition;
                keyer.auto = auto;
                keyer.frames_left = frames;
            }
            b"InPr" => {
                let id = body.u16(0)?;
                let input = Input { name: body.text(2, 20)?, short: body.text(22, 4)? };
                if self.inputs.len() < MOST_INPUTS || self.inputs.contains_key(&id) {
                    self.inputs.insert(id, input);
                }
            }
            b"MPrp" => {
                let index = body.u16(0)?;
                let used = body.u8(2)? != 0;
                let (name_length, description_length) = (usize::from(body.u16(4)?), usize::from(body.u16(6)?));
                if !used || index >= MOST_MACROS {
                    self.macros.remove(&index);
                } else {
                    let name = body.text(8, name_length.min(256))?;
                    let description = body.text(8 + name_length, description_length.min(1024))?;
                    self.macros.insert(index, Macro { name, description });
                }
            }
            b"MRPr" => {
                let bits = body.u8(0)?;
                let index = body.u16(2)?;
                self.macro_run = MacroRun {
                    running: bits & 1 != 0,
                    waiting: bits & 2 != 0,
                    looping: body.u8(1)? != 0,
                    index: (index != 0xffff).then_some(index),
                };
            }
            b"StRS" => {
                let bits = body.u16(0)?;
                let streaming = self.streaming.get_or_insert_with(Streaming::default);
                streaming.state = if bits & 1 != 0 {
                    StreamState::Idle
                } else if bits & 2 != 0 {
                    StreamState::Connecting
                } else if bits & 0x20 != 0 {
                    StreamState::Stopping
                } else if bits & 4 != 0 {
                    StreamState::Streaming
                } else {
                    StreamState::Idle
                };
                streaming.error = bits & 0x8010 != 0;
                if streaming.state == StreamState::Idle {
                    streaming.duration = None;
                }
            }
            b"SRSS" => {
                let (bitrate, cache) = (body.u32(0)?, body.u16(4)?);
                let streaming = self.streaming.get_or_insert_with(Streaming::default);
                streaming.bitrate = bitrate;
                streaming.cache_used = cache;
            }
            b"SRST" => {
                let duration = body.timecode()?;
                self.streaming.get_or_insert_with(Streaming::default).duration = Some(duration);
            }
            // The service's name only: the address and the key that follow are never read.
            b"SRSU" => {
                let service = body.text(0, 64)?;
                self.streaming.get_or_insert_with(Streaming::default).service = service;
            }
            b"RTMS" => {
                let bits = body.u16(0)?;
                let recording = self.recording.get_or_insert_with(Recording::default);
                recording.state = if bits & 1 != 0 {
                    RecordState::Recording
                } else if bits & 0x80 != 0 {
                    RecordState::Stopping
                } else {
                    RecordState::Idle
                };
                recording.error = if bits & 4 != 0 {
                    RecordError::MediaFull
                } else if bits & 8 != 0 {
                    RecordError::MediaError
                } else if bits & 0x10 != 0 {
                    RecordError::MediaUnformatted
                } else if bits & 0x20 != 0 {
                    RecordError::DroppingFrames
                } else if bits & 0x8000 != 0 {
                    RecordError::Unknown
                } else if bits & 2 != 0 {
                    RecordError::None
                } else {
                    RecordError::NoMedia
                };
                // All ones is the switcher's way of saying there is no disk to count.
                recording.seconds_left = body.u32(4).filter(|seconds| *seconds != u32::MAX);
                if recording.state == RecordState::Idle {
                    recording.duration = None;
                }
            }
            b"RTMR" => {
                let duration = body.timecode()?;
                self.recording.get_or_insert_with(Recording::default).duration = Some(duration);
            }
            b"ISOi" => {
                let iso = body.u8(0)? != 0;
                self.recording.get_or_insert_with(Recording::default).iso = Some(iso);
            }
            b"RTMD" => {
                let (id, seconds_left, status) = (body.u32(0)?, body.u32(4)?, body.u16(8)?);
                let name = body.text(10, 64)?;
                let disks = &mut self.recording.get_or_insert_with(Recording::default).disks;
                // Bit 5 says the disk has gone.
                if status & 0x20 != 0 {
                    disks.remove(&id);
                } else if disks.len() < MOST_DISKS || disks.contains_key(&id) {
                    disks.insert(id, Disk { name, seconds_left, status });
                }
            }
            _ => return None,
        }
        Some(())
    }

    /// An input as people name it: the switcher's name for it, or its number.
    pub fn input_name(&self, input: u16) -> String {
        match self.inputs.get(&input) {
            Some(named) if !named.name.is_empty() => named.name.clone(),
            _ => input.to_string(),
        }
    }
}

/// Something that changed on the switcher. Mix effects and keyers count from 0, as the
/// switcher numbers them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// The switcher answered and its whole state is read.
    Connected,
    /// The connection was lost; it is being tried again.
    Disconnected,
    VideoMode {
        mode: u8,
    },
    Program {
        me: u8,
        input: u16,
    },
    Preview {
        me: u8,
        input: u16,
    },
    /// The switcher's own tally for an input.
    Tally {
        input: u16,
        program: bool,
        preview: bool,
    },
    Transition {
        me: u8,
        running: bool,
    },
    DownstreamOnAir {
        keyer: u8,
        on_air: bool,
    },
    /// A downstream keyer's sources or settings changed.
    DownstreamSetup {
        keyer: u8,
    },
    UpstreamOnAir {
        me: u8,
        keyer: u8,
        on_air: bool,
    },
    MacroRunning {
        index: Option<u16>,
        running: bool,
    },
    Streaming {
        was: StreamState,
        now: StreamState,
    },
    Recording {
        was: RecordState,
        now: RecordState,
    },
    InputName {
        input: u16,
    },
}

/// What changed from `before` to `after`.
pub fn changes(before: &AtemState, after: &AtemState) -> Vec<Event> {
    let mut events = Vec::new();
    if let Some(mode) = after.video_mode.filter(|_| before.video_mode != after.video_mode) {
        events.push(Event::VideoMode { mode });
    }
    for (&me, now) in &after.mix_effects {
        let was = before.mix_effects.get(&me);
        if let Some(input) = now.program.filter(|_| was.and_then(|was| was.program) != now.program) {
            events.push(Event::Program { me, input });
        }
        if let Some(input) = now.preview.filter(|_| was.and_then(|was| was.preview) != now.preview) {
            events.push(Event::Preview { me, input });
        }
        if was.is_some_and(|was| was.in_transition) != now.in_transition {
            events.push(Event::Transition { me, running: now.in_transition });
        }
        for (&keyer, key) in &now.keyers {
            let was_on = was.and_then(|was| was.keyers.get(&keyer)).is_some_and(|was| was.on_air);
            if was_on != key.on_air {
                events.push(Event::UpstreamOnAir { me, keyer, on_air: key.on_air });
            }
        }
    }
    let inputs: std::collections::BTreeSet<u16> = before.tally.keys().chain(after.tally.keys()).copied().collect();
    for input in inputs {
        let now = after.tally.get(&input).copied().unwrap_or_default();
        if before.tally.get(&input).copied().unwrap_or_default() != now {
            events.push(Event::Tally { input, program: now.program, preview: now.preview });
        }
    }
    for (&keyer, now) in &after.downstream_keyers {
        let was = before.downstream_keyers.get(&keyer).copied().unwrap_or_default();
        if was.on_air != now.on_air {
            events.push(Event::DownstreamOnAir { keyer, on_air: now.on_air });
        }
        let setup = |keyer: &DownstreamKeyer| (keyer.fill, keyer.key, keyer.tie, keyer.premultiplied, keyer.invert);
        if setup(&was) != setup(now) {
            events.push(Event::DownstreamSetup { keyer });
        }
    }
    if before.macro_run.running != after.macro_run.running || before.macro_run.index != after.macro_run.index {
        let run = after.macro_run;
        events.push(Event::MacroRunning { index: run.index, running: run.running });
    }
    let stream = |state: &AtemState| state.streaming.as_ref().map(|streaming| streaming.state).unwrap_or_default();
    if stream(before) != stream(after) {
        events.push(Event::Streaming { was: stream(before), now: stream(after) });
    }
    let record = |state: &AtemState| state.recording.as_ref().map(|recording| recording.state).unwrap_or_default();
    if record(before) != record(after) {
        events.push(Event::Recording { was: record(before), now: record(after) });
    }
    for (&input, now) in &after.inputs {
        if before.inputs.get(&input) != Some(now) {
            events.push(Event::InputName { input });
        }
    }
    events
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keyers_state_is_read_by_the_layout_of_the_switchers_version() {
        // Keyer 2 on air, fading by itself towards off air, 9 frames left: as 2.29 and later
        // send it, the frames follow a byte for the direction.
        let newer = [1, 1, 1, 1, 0, 9, 0, 0];
        let mut state = AtemState { version: Some((2, 31)), ..AtemState::default() };
        assert!(state.apply(*b"DskS", &newer));
        let keyer = state.downstream_keyers[&1];
        assert_eq!((keyer.on_air, keyer.in_transition, keyer.auto, keyer.frames_left), (true, true, true, 9));
        // Before 2.29 the frames are the fifth byte.
        let mut older = AtemState { version: Some((2, 28)), ..AtemState::default() };
        assert!(older.apply(*b"DskS", &[0, 0, 1, 0, 7, 0, 0, 0]));
        assert_eq!(older.downstream_keyers[&0].frames_left, 7);
        // Its settings: tie, a rate of 30 frames, premultiplied, clip 50.0 %, gain 70.0 %, inverted.
        assert!(state.apply(*b"DskP", &[1, 1, 30, 1, 0x01, 0xf4, 0x02, 0xbc, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        let keyer = state.downstream_keyers[&1];
        assert_eq!((keyer.tie, keyer.rate, keyer.premultiplied, keyer.clip, keyer.gain), (true, 30, true, 500, 700));
        assert!(keyer.invert && !keyer.masked);
        // And its sources: fill 7, key 8.
        assert!(state.apply(*b"DskB", &[1, 0, 0, 7, 0, 8, 0, 0]));
        assert_eq!((state.downstream_keyers[&1].fill, state.downstream_keyers[&1].key), (7, 8));
    }

    #[test]
    fn a_body_cut_short_or_out_of_range_changes_nothing() {
        let mut state = AtemState::default();
        for (name, body) in [
            (*b"VidM", &[][..]),
            (*b"PrgI", &[0, 0, 0]),
            (*b"DskS", &[0, 1, 0, 0, 0]),
            (*b"DskP", &[0, 1, 30, 1, 0, 0, 0, 0]),
            (*b"InPr", &[0, 1, b'C', b'a', b'm']),
            (*b"TrPs", &[0, 1, 2]),
            (*b"MPrp", &[0, 1, 1, 0, 0, 40, 0, 0, b'x']),
            (*b"SRSU", &[b'Y'; 10]),
            (*b"RTMD", &[0; 20]),
            // A mix effect and a keyer no switcher has.
            (*b"PrgI", &[200, 0, 0, 1]),
            (*b"DskB", &[99, 0, 0, 7, 0, 8]),
            (*b"KeOn", &[0, 99, 1, 0]),
            (*b"Zzzz", &[1, 2, 3, 4]),
        ] {
            assert!(!state.apply(name, body), "{}", String::from_utf8_lossy(&name));
        }
        assert_eq!(state.downstream_keyers.len() + state.inputs.len() + state.macros.len(), 0);
        assert!(state.mix_effects.values().all(|mix| mix.program.is_none() && mix.keyers.is_empty()));
        assert!(state.streaming.is_none() && state.recording.is_none());
    }

    #[test]
    fn names_lose_their_control_characters_and_the_stream_key_is_never_read() {
        let mut state = AtemState::default();
        let mut input = [0u8; 36];
        input[1] = 5;
        input[2..9].copy_from_slice(b"Ca\nm\x1b5\r");
        input[9] = 0;
        assert!(state.apply(*b"InPr", &input));
        assert_eq!(state.inputs[&5].name, "Cam5");
        let mut service = vec![b'K'; 1096];
        service[..8].copy_from_slice(b"Service\0");
        assert!(state.apply(*b"SRSU", &service));
        assert!(!format!("{state:?}").contains("KK"), "nothing after the name is kept");
        assert_eq!(state.streaming.unwrap().service, "Service");
    }

    #[test]
    fn the_stream_and_the_recording_are_read_from_their_bits() {
        let mut state = AtemState::default();
        let stream = |state: &mut AtemState, bits: u16| {
            assert!(state.apply(*b"StRS", &[(bits >> 8) as u8, bits as u8, 0, 0]));
            state.streaming.as_ref().unwrap().state
        };
        assert_eq!(stream(&mut state, 1), StreamState::Idle);
        assert_eq!(stream(&mut state, 2), StreamState::Connecting);
        assert_eq!(stream(&mut state, 4), StreamState::Streaming);
        assert_eq!(stream(&mut state, 0x24), StreamState::Stopping);
        // Recording with no error, room for an hour; then stopped with the disk full; then a
        // switcher with no disk, which says all ones for the room left.
        assert!(state.apply(*b"RTMS", &[0, 3, 0, 0, 0, 0, 0x0e, 0x10]));
        let recording = state.recording.clone().unwrap();
        assert_eq!(
            (recording.state, recording.error, recording.seconds_left),
            (RecordState::Recording, RecordError::None, Some(3600))
        );
        assert!(state.apply(*b"RTMS", &[0, 4, 0, 0, 0, 0, 0, 0]));
        let recording = state.recording.clone().unwrap();
        assert_eq!(
            (recording.state, recording.error, recording.seconds_left),
            (RecordState::Idle, RecordError::MediaFull, Some(0))
        );
        assert!(state.apply(*b"RTMS", &[0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff]));
        let recording = state.recording.clone().unwrap();
        assert_eq!((recording.error, recording.seconds_left), (RecordError::NoMedia, None));
        // A macro running: its number, and none when the switcher says 0xffff.
        assert!(state.apply(*b"MRPr", &[1, 0, 0, 4]));
        assert_eq!(state.macro_run, MacroRun { running: true, waiting: false, looping: false, index: Some(4) });
        assert!(state.apply(*b"MRPr", &[0, 0, 0xff, 0xff]));
        assert_eq!(state.macro_run.index, None);
    }
}
