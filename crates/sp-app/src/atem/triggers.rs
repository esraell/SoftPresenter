//! What on the switcher can start a macro: "when camera 1 goes on program", "when the keyer
//! goes on air", "when the stream starts". A trigger is kept as plain values, written in words
//! like an action, and asked of each [`Event`] the connection gives.

use serde::{Deserialize, Serialize};

use super::state::{Event, RecordState, StreamState};

/// Mix effects and keyers count from 0 here, and from 1 in words.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "when", rename_all = "snake_case")]
pub enum Trigger {
    Connected,
    Disconnected,
    /// An input becomes a mix effect's program.
    Program {
        me: u8,
        input: u16,
    },
    Preview {
        me: u8,
        input: u16,
    },
    /// A downstream keyer goes on or off air.
    Dsk {
        keyer: u8,
        on: bool,
    },
    Usk {
        me: u8,
        keyer: u8,
        on: bool,
    },
    StreamStarted,
    StreamStopped,
    RecordingStarted,
    RecordingStopped,
    MacroStarted {
        index: u16,
    },
    VideoModeChanged,
}

impl Trigger {
    /// Whether this event sets the trigger off.
    pub fn fires(&self, event: &Event) -> bool {
        match (self, event) {
            (Trigger::Connected, Event::Connected) | (Trigger::Disconnected, Event::Disconnected) => true,
            (Trigger::Program { me, input }, Event::Program { me: at, input: now })
            | (Trigger::Preview { me, input }, Event::Preview { me: at, input: now }) => me == at && input == now,
            (Trigger::Dsk { keyer, on }, Event::DownstreamOnAir { keyer: at, on_air }) => keyer == at && on == on_air,
            (Trigger::Usk { me, keyer, on }, Event::UpstreamOnAir { me: at_me, keyer: at, on_air }) => {
                me == at_me && keyer == at && on == on_air
            }
            (Trigger::StreamStarted, Event::Streaming { now, .. }) => *now == StreamState::Streaming,
            (Trigger::StreamStopped, Event::Streaming { was, now }) => {
                *now == StreamState::Idle && *was != StreamState::Connecting
            }
            (Trigger::RecordingStarted, Event::Recording { now, .. }) => *now == RecordState::Recording,
            (Trigger::RecordingStopped, Event::Recording { now, .. }) => *now == RecordState::Idle,
            (Trigger::MacroStarted { index }, Event::MacroRunning { index: at, running }) => {
                *running && Some(*index) == *at
            }
            (Trigger::VideoModeChanged, Event::VideoMode { .. }) => true,
            _ => false,
        }
    }

    /// The trigger in words, as [`Trigger::parse`] reads them.
    pub fn said(&self) -> String {
        let me = |me: u8| if me == 0 { String::new() } else { format!(" me {}", u16::from(me) + 1) };
        let on_off = |on: bool| if on { "on" } else { "off" };
        match self {
            Trigger::Connected => "connected".to_owned(),
            Trigger::Disconnected => "disconnected".to_owned(),
            Trigger::Program { me: at, input } => format!("program {input}{}", me(*at)),
            Trigger::Preview { me: at, input } => format!("preview {input}{}", me(*at)),
            Trigger::Dsk { keyer, on } => format!("dsk {} {}", u16::from(*keyer) + 1, on_off(*on)),
            Trigger::Usk { me: at, keyer, on } => format!("usk {} {}{}", u16::from(*keyer) + 1, on_off(*on), me(*at)),
            Trigger::StreamStarted => "stream started".to_owned(),
            Trigger::StreamStopped => "stream stopped".to_owned(),
            Trigger::RecordingStarted => "recording started".to_owned(),
            Trigger::RecordingStopped => "recording stopped".to_owned(),
            Trigger::MacroStarted { index } => format!("macro {} started", u32::from(*index) + 1),
            Trigger::VideoModeChanged => "video standard changed".to_owned(),
        }
    }

    /// Reads a trigger from its words; inputs and macros by their numbers. `None` for words
    /// that aren't one.
    pub fn parse(words: &[&str]) -> Option<Trigger> {
        let from_one = |word: &str| word.parse::<u16>().ok().filter(|n| *n >= 1).map(|n| n - 1);
        let small = |word: &str| from_one(word).and_then(|n| u8::try_from(n).ok());
        let on_off = |word: &str| match word {
            "on" => Some(true),
            "off" => Some(false),
            _ => None,
        };
        let (words, me) = match words {
            [rest @ .., "me", number] => (rest, small(number)?),
            all => (all, 0),
        };
        Some(match words {
            ["connected"] => Trigger::Connected,
            ["disconnected"] => Trigger::Disconnected,
            ["program", input] => Trigger::Program { me, input: input.parse().ok()? },
            ["preview", input] => Trigger::Preview { me, input: input.parse().ok()? },
            ["dsk", keyer, on] if me == 0 => Trigger::Dsk { keyer: small(keyer)?, on: on_off(on)? },
            ["usk", keyer, on] => Trigger::Usk { me, keyer: small(keyer)?, on: on_off(on)? },
            ["stream", "started"] => Trigger::StreamStarted,
            ["stream", "stopped"] => Trigger::StreamStopped,
            ["recording", "started"] => Trigger::RecordingStarted,
            ["recording", "stopped"] => Trigger::RecordingStopped,
            ["macro", index, "started"] => Trigger::MacroStarted { index: from_one(index)? },
            ["video", "standard", "changed"] => Trigger::VideoModeChanged,
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trigger_fires_on_its_own_event_only() {
        let camera_one = Trigger::Program { me: 0, input: 1 };
        assert!(camera_one.fires(&Event::Program { me: 0, input: 1 }));
        assert!(!camera_one.fires(&Event::Program { me: 0, input: 2 }));
        assert!(!camera_one.fires(&Event::Program { me: 1, input: 1 }));
        assert!(!camera_one.fires(&Event::Preview { me: 0, input: 1 }));
        let keyer_on = Trigger::Dsk { keyer: 0, on: true };
        assert!(keyer_on.fires(&Event::DownstreamOnAir { keyer: 0, on_air: true }));
        assert!(!keyer_on.fires(&Event::DownstreamOnAir { keyer: 0, on_air: false }));
        let streaming = |was, now| Event::Streaming { was, now };
        assert!(Trigger::StreamStarted.fires(&streaming(StreamState::Connecting, StreamState::Streaming)));
        assert!(!Trigger::StreamStarted.fires(&streaming(StreamState::Idle, StreamState::Connecting)));
        assert!(Trigger::StreamStopped.fires(&streaming(StreamState::Stopping, StreamState::Idle)));
        assert!(Trigger::StreamStopped.fires(&streaming(StreamState::Streaming, StreamState::Idle)));
        assert!(
            !Trigger::StreamStopped.fires(&streaming(StreamState::Connecting, StreamState::Idle)),
            "it never started"
        );
        assert!(Trigger::MacroStarted { index: 4 }.fires(&Event::MacroRunning { index: Some(4), running: true }));
        assert!(!Trigger::MacroStarted { index: 4 }.fires(&Event::MacroRunning { index: Some(4), running: false }));
        assert!(Trigger::Connected.fires(&Event::Connected));
        assert!(!Trigger::Connected.fires(&Event::Disconnected));
    }

    #[test]
    fn words_are_read_and_written_back() {
        for trigger in [
            Trigger::Connected,
            Trigger::Disconnected,
            Trigger::Program { me: 0, input: 1 },
            Trigger::Preview { me: 1, input: 3010 },
            Trigger::Dsk { keyer: 0, on: true },
            Trigger::Usk { me: 1, keyer: 2, on: false },
            Trigger::StreamStarted,
            Trigger::StreamStopped,
            Trigger::RecordingStarted,
            Trigger::RecordingStopped,
            Trigger::MacroStarted { index: 4 },
            Trigger::VideoModeChanged,
        ] {
            let said = trigger.said();
            assert_eq!(Trigger::parse(&said.split(' ').collect::<Vec<_>>()), Some(trigger), "{said}");
        }
        assert_eq!(Trigger::parse(&["program", "one"]), None);
        assert_eq!(Trigger::parse(&["dsk", "0", "on"]), None);
        let kept = serde_json::to_string(&Trigger::Program { me: 0, input: 1 }).unwrap();
        assert_eq!(kept, r#"{"when":"program","me":0,"input":1}"#);
    }
}
