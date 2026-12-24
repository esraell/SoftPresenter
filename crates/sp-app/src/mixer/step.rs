//! A mixer step, as a macro, a slide or a media item will keep it: mute or unmute a channel, or set
//! its level in the main mix. Kept in the shape of the other integrations' steps, by the strip's
//! name, and checked again when read from a file ([`MixerStep::allowed`]) so a file changed by
//! hand can't make a step that a rule may not send. Scenes and soft keys are never steps: only a
//! person's own press sends them.
//!
//! The app's list of steps doesn't hold these yet: that waits for steps from a newer version to
//! be kept rather than dropped (the automation design's first slice), so that older versions
//! don't lose a church's macros.

use serde::{Deserialize, Serialize};

use super::{Action, Channel, Fader, LevelTo};
use crate::i18n::tf;

/// What a step does.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    Mute,
    Unmute,
    /// Sets the channel's level in the main mix to `db`.
    Level,
}

/// One mixer step.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MixerStep {
    pub act: Act,
    pub channel: Channel,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub db: Option<f32>,
}

impl MixerStep {
    /// Whether it is one SoftPresenter sends: a mute or unmute with no level, or a level of −89
    /// to +10 dB.
    pub fn allowed(&self) -> bool {
        match self.act {
            Act::Mute | Act::Unmute => self.db.is_none(),
            Act::Level => self.db.is_some_and(|db| db.is_finite() && (-89.0..=10.0).contains(&db)),
        }
    }

    /// What it asks of the desk, if it is allowed.
    pub fn action(&self) -> Option<Action> {
        if !self.allowed() {
            return None;
        }
        let strip = self.channel.strip();
        Some(match self.act {
            Act::Mute => Action::Mute { strip, on: true },
            Act::Unmute => Action::Mute { strip, on: false },
            Act::Level => Action::Level { fader: Fader::of(strip), to: LevelTo::Db(self.db.unwrap_or(-89.0)) },
        })
    }

    /// In English, for the command line, with the channel's name if it has one.
    pub fn describe(&self, name: Option<&str>) -> String {
        let channel = named(self.channel, name);
        match (self.act, self.db) {
            (Act::Mute, _) => format!("Mixer: mute {channel}"),
            (Act::Unmute, _) => format!("Mixer: unmute {channel}"),
            (Act::Level, db) => format!("Mixer: {channel} to {} dB", db.unwrap_or(f32::NAN)),
        }
    }

    /// In the window's language.
    pub fn said(&self, name: Option<&str>) -> String {
        let channel = named(self.channel, name);
        match self.act {
            Act::Mute => tf("integrations.mixer.step.mute", "Mixer: mute {channel}", &[("channel", &channel)]),
            Act::Unmute => tf("integrations.mixer.step.unmute", "Mixer: unmute {channel}", &[("channel", &channel)]),
            Act::Level => tf(
                "integrations.mixer.step.level",
                "Mixer: {channel} to {db} dB",
                &[("channel", &channel), ("db", &self.db.unwrap_or(f32::NAN).to_string())],
            ),
        }
    }
}

/// A channel as a step shows it: its name, with its strip after it (`Pastor (ch1)`).
fn named(channel: Channel, name: Option<&str>) -> String {
    match name {
        Some(name) if !name.trim().is_empty() => format!("{} ({})", name.trim(), channel.strip().key()),
        _ => channel.strip().key(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mixer::Strip;

    #[test]
    fn steps_read_back_and_refuse_what_a_rule_may_not_send() {
        let step: MixerStep = serde_json::from_str(r#"{"act": "unmute", "channel": "ch2"}"#).expect("read");
        assert_eq!(step.action(), Some(Action::Mute { strip: Strip::Input(2), on: false }));
        assert_eq!(step.describe(Some("Pastor")), "Mixer: unmute Pastor (ch2)");
        let loud: MixerStep = serde_json::from_str(r#"{"act": "level", "channel": "ch2", "db": 40}"#).expect("read");
        assert_eq!(loud.action(), None);
        let level: MixerStep = serde_json::from_str(r#"{"act": "level", "channel": "ch2", "db": -10}"#).expect("read");
        assert_eq!(level.action(), Some(Action::Level { fader: Fader::of(Strip::Input(2)), to: LevelTo::Db(-10.0) }));
        assert!(serde_json::from_str::<MixerStep>(r#"{"act": "mute", "channel": "main"}"#).is_err());
        assert!(serde_json::from_str::<MixerStep>(r#"{"act": "scene", "channel": "ch1"}"#).is_err());
    }
}
