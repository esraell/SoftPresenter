//! The follow rule: rows of the triggers table ("When this happens → do this") that set the
//! desk's mutes. The studio's own: "when camera 1 is on air, mic 1 is unmuted", and mics 2 and 3
//! muted.
//!
//! - A row says what sets it off ([`When`]) and which channels it unmutes and mutes. Only
//!   channels can be named ([`Channel`]): a row can't be written to touch Main LR, an output, a
//!   mute group or a DCA, and it only ever sends an explicit mute on or off.
//! - **An input put on program** (the mix effect's program source, never the switcher's tally,
//!   which also counts a keyer's fill and key while the keyer is on air) runs the rows for that
//!   input. An input no row names changes nothing: the mics stay as they are
//!   (for a wide shot or full-screen graphics, say).
//! - **A mute changed on the desk** can set off a row too; such a row never changes the channel
//!   that set it off, so it can't undo the change that set it off, or set itself going again.
//! - Unmutes come before mutes, so the mic that is wanted is open before the others close.
//! - On a reconnect only the rule's result for what is on program now is sent
//!   ([`super::Connection::follow`]), never what was missed.

use serde::{Deserialize, Serialize};

use super::{Action, Channel, Heard, Param, Strip, Value};

/// What sets a row off.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "on", rename_all = "snake_case")]
pub enum When {
    /// A switcher's input put on program, by the switcher's number for it (an ATEM's runs past
    /// 255: 1000 is its colour bars).
    Program { input: u16 },
    /// A channel muted (`muted: true`) or unmuted on the desk itself.
    DeskMute { channel: Channel, muted: bool },
}

/// One row: when this happens, unmute these channels and mute those.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Row {
    pub when: When,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unmute: Vec<Channel>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mute: Vec<Channel>,
}

impl Row {
    /// The usual row: input `input` on program unmutes `open`, mutes `close`.
    pub fn program(input: u16, open: &[Channel], close: &[Channel]) -> Row {
        Row { when: When::Program { input }, unmute: open.to_vec(), mute: close.to_vec() }
    }
}

/// The steps the rows that `fires` picks ask for: unmutes, then mutes, each channel once. A
/// channel one row unmutes and another mutes is left alone; so is `skip`.
fn steps<'a>(rows: impl Iterator<Item = &'a Row>, skip: Option<Strip>) -> Vec<Action> {
    let mut open: Vec<Strip> = Vec::new();
    let mut close: Vec<Strip> = Vec::new();
    for row in rows {
        open.extend(row.unmute.iter().map(|channel| channel.strip()));
        close.extend(row.mute.iter().map(|channel| channel.strip()));
    }
    let both: Vec<Strip> = open.iter().filter(|strip| close.contains(strip)).copied().collect();
    let keep = |strip: &Strip| !both.contains(strip) && Some(*strip) != skip;
    let mut actions = Vec::new();
    for (strips, on) in [(open, false), (close, true)] {
        for strip in strips.into_iter().filter(keep) {
            let action = Action::Mute { strip, on };
            if !actions.contains(&action) {
                actions.push(action);
            }
        }
    }
    actions
}

/// What the rows ask for when `input` goes on program.
pub fn on_program(input: u16, rows: &[Row]) -> Vec<Action> {
    steps(rows.iter().filter(|row| row.when == When::Program { input }), None)
}

/// What the rows ask for when the desk says something: a mute changed on the desk itself sets
/// off the rows for it, which never change that channel back.
pub fn on_heard(heard: &Heard, rows: &[Row]) -> Vec<Action> {
    let Heard::Value { param: Param::Mute(strip), value: Value::Mute(muted), by: super::By::Desk, .. } = *heard else {
        return Vec::new();
    };
    let Some(channel) = Channel::new(strip) else { return Vec::new() };
    let when = When::DeskMute { channel, muted };
    steps(rows.iter().filter(|row| row.when == when), Some(strip))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::By;

    fn mic(n: u8) -> Channel {
        Channel::new(Strip::Input(n)).expect("a channel")
    }

    fn unmute(n: u8) -> Action {
        Action::Mute { strip: Strip::Input(n), on: false }
    }

    fn mute(n: u8) -> Action {
        Action::Mute { strip: Strip::Input(n), on: true }
    }

    /// The studio: cameras 1–3, each with its own mic; input 4 is a wide shot.
    fn studio() -> Vec<Row> {
        vec![
            Row::program(1, &[mic(1)], &[mic(2), mic(3)]),
            Row::program(2, &[mic(2)], &[mic(1), mic(3)]),
            Row::program(3, &[mic(3)], &[mic(1), mic(2)]),
        ]
    }

    #[test]
    fn each_camera_opens_its_own_mic_and_closes_the_others() {
        let rows = studio();
        assert_eq!(on_program(1, &rows), vec![unmute(1), mute(2), mute(3)]);
        assert_eq!(on_program(2, &rows), vec![unmute(2), mute(1), mute(3)]);
        assert_eq!(on_program(3, &rows), vec![unmute(3), mute(1), mute(2)]);
    }

    #[test]
    fn an_input_no_row_names_changes_nothing() {
        let rows = studio();
        assert!(on_program(4, &rows).is_empty(), "the wide shot leaves the mics as they are");
        assert!(on_program(1000, &rows).is_empty(), "colour bars");
        assert!(on_program(0, &[]).is_empty());
    }

    #[test]
    fn only_explicit_mutes_and_unmutes_of_channels() {
        for input in 1..=3 {
            for action in on_program(input, &studio()) {
                assert!(matches!(action, Action::Mute { strip: Strip::Input(1..=3), .. }), "{action:?}");
            }
        }
        // A row can't be written to touch Main LR, an output, a mute group or a DCA.
        for wrong in ["main", "out1", "mg1", "dca1"] {
            let text = format!(r#"{{"when": {{"on": "program", "input": 1}}, "unmute": ["{wrong}"]}}"#);
            assert!(serde_json::from_str::<Row>(&text).is_err(), "{wrong}");
        }
    }

    #[test]
    fn rows_for_one_input_add_up_and_a_clash_is_left_alone() {
        let rows = vec![
            Row::program(1, &[mic(1)], &[mic(2)]),
            Row::program(1, &[mic(4)], &[mic(3), mic(2)]),
            Row::program(1, &[mic(5)], &[mic(5)]),
        ];
        assert_eq!(on_program(1, &rows), vec![unmute(1), unmute(4), mute(2), mute(3)]);
    }

    #[test]
    fn a_desk_change_never_sets_its_own_channel_back() {
        let rows = vec![Row {
            when: When::DeskMute { channel: mic(1), muted: false },
            unmute: vec![mic(1)],
            mute: vec![mic(1), mic(2)],
        }];
        let heard =
            Heard::Value { param: Param::Mute(Strip::Input(1)), raw: 0, value: Value::Mute(false), by: By::Desk };
        assert_eq!(on_heard(&heard, &rows), vec![mute(2)]);
        // Our own step said back, or an answer, sets nothing off.
        let ours = Heard::Value { param: Param::Mute(Strip::Input(1)), raw: 0, value: Value::Mute(false), by: By::Us };
        assert!(on_heard(&ours, &rows).is_empty());
        let muted =
            Heard::Value { param: Param::Mute(Strip::Input(1)), raw: 0, value: Value::Mute(true), by: By::Desk };
        assert!(on_heard(&muted, &rows).is_empty());
    }

    #[test]
    fn rows_are_kept_as_the_triggers_table_will_read_them() {
        let text = serde_json::to_string(&studio()[0]).expect("write");
        assert_eq!(text, r#"{"when":{"on":"program","input":1},"unmute":["ch1"],"mute":["ch2","ch3"]}"#);
        assert_eq!(serde_json::from_str::<Row>(&text).expect("read"), studio()[0]);
    }
}
