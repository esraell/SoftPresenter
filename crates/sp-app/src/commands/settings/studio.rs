//! The studio's sound desk and video switcher: what is kept about each, their connections, and
//! what is done on the switcher (`mixer connect|disconnect|allow|ceiling|automation|follow|name|
//! link …`, `atem …`).
//!
//! Each command's words are read into a change by the desk's or the switcher's own command
//! (`mixer::change_of`, `atem::change_of`), and made by it (`carry_out`). Making the plan opens
//! no connection and sends nothing: what is done on the switcher is looked at against what it
//! last said, and refused by its switches, which are off until someone turns them on. Doing it
//! looks again. A step sent to the desk (`mixer mute`, `level`, `scene`…) isn't planned: whether
//! it may go is known only as it is counted against the rate limit, and depends on who sends it.
//!
//! No plan says an address that wasn't typed: `mixer connect` alone says "the address kept".

use serde_json::{Value, json};

use crate::atem::{self, Atem};
use crate::commands::perform::{Outcome, Refusal};
use crate::i18n::{t, tf};
use crate::mixer::{self, Connection};

/// The plan of a desk's command: the change, what it changes as it is now, and the address kept
/// when the change goes by it.
#[derive(Clone, Debug)]
pub struct Desk {
    change: mixer::Change,
    now: Value,
    kept: Option<String>,
}

/// The plan of a switcher's command.
#[derive(Clone, Debug)]
pub struct Switcher {
    change: atem::Change,
    now: Value,
}

/// What a desk's change changes, as it is now.
fn desk_now(mixer: &Connection, change: &mixer::Change) -> Value {
    use mixer::Change;
    let settings = &mixer.settings;
    match change {
        Change::Connect(_) | Change::Disconnect { .. } => json!(settings.connect),
        Change::Allow { .. } => json!(settings.allow),
        Change::Ceiling(_) => json!(settings.ceiling_db),
        Change::Automation(_) => json!(mixer.armed),
        Change::Follow { .. } | Change::FollowClear => json!(settings.follow),
        Change::Name { strip, .. } => json!(settings.names.get(strip)),
        Change::Link { .. } => json!(settings.links.iter().map(|first| first.key()).collect::<Vec<_>>()),
    }
}

/// The address kept, for a change that goes by it.
fn kept(mixer: &Connection, change: &mixer::Change) -> Option<String> {
    matches!(change, mixer::Change::Connect(None)).then(|| mixer.where_to())
}

/// What a switcher's change changes, as it is now; nothing for what is done on the switcher,
/// which others change too, and which is looked at again as it is done.
fn switcher_now(atem: &Atem, change: &atem::Change) -> Value {
    use atem::Change;
    let config = atem.config();
    match change {
        Change::Connect(_) | Change::Disconnect | Change::Switch(_) => {
            json!({"set_up": !config.address.is_empty(), "on": config.connect})
        }
        Change::Allow { .. } => json!(config.allowed.on().map(atem::Switch::word).collect::<Vec<_>>()),
        Change::Keyer(_) => json!(atem.wanted()),
        Change::Act(_) => Value::Null,
    }
}

pub(crate) fn plan_desk(mixer: &Connection, args: &[String]) -> Result<Desk, String> {
    let change = mixer::change_of(mixer, args)?;
    Ok(Desk { now: desk_now(mixer, &change), kept: kept(mixer, &change), change })
}

pub(crate) fn plan_switcher(atem: &Atem, args: &[String]) -> Result<Switcher, String> {
    let change = atem::change_of(atem, args)?;
    Ok(Switcher { now: switcher_now(atem, &change), change })
}

/// A desk's plan carried out: refused, with nothing changed, when what it changes has changed
/// since.
pub(crate) fn apply_desk(mixer: &mut Connection, planned: Desk) -> Outcome {
    let Desk { change, now, kept: was } = planned;
    if desk_now(mixer, &change) != now || kept(mixer, &change) != was {
        return Err(Refusal::moved("mixer", t("control.plan.mixer.settings", "What is kept about the mixer")));
    }
    mixer::carry_out(mixer, change).map_err(|text| Refusal::of(text, "mixer"))
}

/// A switcher's plan carried out, the same way.
pub(crate) fn apply_switcher(atem: &mut Atem, planned: Switcher) -> Outcome {
    let Switcher { change, now } = planned;
    if switcher_now(atem, &change) != now {
        return Err(Refusal::moved("atem", t("control.plan.atem.settings", "What is kept about the ATEM")));
    }
    atem::carry_out(atem, change).map_err(|text| Refusal::of(text, "atem"))
}

/// Channels as a plan names them: "ch1, ch2".
fn channels(channels: &[mixer::Channel]) -> String {
    channels.iter().map(|channel| channel.strip().key()).collect::<Vec<_>>().join(", ")
}

impl Desk {
    /// Whether this links, or parts, a pair of channels a camera's row names one of: a step for a
    /// linked pair's second goes to its first, so the row would open, or close, another
    /// microphone than the one it was given.
    pub(crate) fn moves_a_rules_microphone(&self, mixer: &Connection) -> bool {
        let mixer::Change::Link { first, second, .. } = &self.change else { return false };
        let named = |channel: &mixer::Channel| [*first, *second].contains(&channel.strip());
        mixer.settings.follow.iter().any(|row| row.unmute.iter().chain(&row.mute).any(named))
    }

    pub(crate) fn words(&self) -> String {
        use mixer::Change;
        match &self.change {
            Change::Connect(Some(address)) => tf(
                "control.plan.mixer.connect",
                "Connect to the mixer at {address}, now and at each start.",
                &[("address", address)],
            ),
            Change::Connect(None) => {
                t("control.plan.mixer.connect_kept", "Connect to the mixer at the address kept, now and at each start.")
                    .to_owned()
            }
            Change::Disconnect { .. } => t(
                "control.plan.mixer.disconnect",
                "Let go of the mixer\u{2019}s control connection, and stop connecting to it.",
            )
            .to_owned(),
            Change::Allow { what, on: true } => {
                tf("control.plan.mixer.allow", "Let SoftPresenter send {what} to the mixer.", &[("what", what)])
            }
            Change::Allow { what, on: false } => {
                tf("control.plan.mixer.forbid", "Stop SoftPresenter sending {what} to the mixer.", &[("what", what)])
            }
            Change::Ceiling(db) => tf(
                "control.plan.mixer.ceiling",
                "Send no level above {db} dB to the mixer (now {now} dB).",
                &[("db", &db.to_string()), ("now", &self.now.to_string())],
            ),
            Change::Automation(true) => t(
                "control.plan.mixer.automation_on",
                "Turn mixer automations on: rules and macros may mute and unmute.",
            )
            .to_owned(),
            Change::Automation(false) => t(
                "control.plan.mixer.automation_off",
                "Turn mixer automations off: rules and macros send nothing to the mixer.",
            )
            .to_owned(),
            Change::Follow { input, row: Some(row) } => {
                let mut does = Vec::new();
                if !row.unmute.is_empty() {
                    let channels = channels(&row.unmute);
                    does.push(tf("control.plan.mixer.unmute", "unmute {channels}", &[("channels", &channels)]));
                }
                if !row.mute.is_empty() {
                    let channels = channels(&row.mute);
                    does.push(tf("control.plan.mixer.mute", "mute {channels}", &[("channels", &channels)]));
                }
                tf(
                    "control.plan.mixer.follow",
                    "Set the follow rule for input {input} on program: {does}.",
                    &[("input", &input.to_string()), ("does", &does.join(", "))],
                )
            }
            Change::Follow { input, row: None } => tf(
                "control.plan.mixer.follow_off",
                "Take input {input} out of the follow rule.",
                &[("input", &input.to_string())],
            ),
            Change::FollowClear => {
                t("control.plan.mixer.follow_clear", "Take every camera out of the follow rule.").to_owned()
            }
            Change::Name { strip, name } if name.is_empty() => tf(
                "control.plan.mixer.unname",
                "Take away the name of {strip} on the mixer.",
                &[("strip", &strip.key())],
            ),
            Change::Name { strip, name } => tf(
                "control.plan.mixer.name",
                "Name {strip} on the mixer {name}.",
                &[("strip", &strip.key()), ("name", name)],
            ),
            Change::Link { first, second, linked: true } => tf(
                "control.plan.mixer.link",
                "Take {first} and {second} as a stereo-linked pair.",
                &[("first", &first.key()), ("second", &second.key())],
            ),
            Change::Link { first, second, linked: false } => tf(
                "control.plan.mixer.unlink",
                "Take {first} and {second} as no longer stereo-linked.",
                &[("first", &first.key()), ("second", &second.key())],
            ),
        }
    }

    /// What is set (`set`) and what it is `now`.
    pub(crate) fn data(&self) -> Value {
        use mixer::Change;
        let set = match &self.change {
            Change::Connect(address) => json!({"connect": true, "address": address}),
            Change::Disconnect { yes } => json!({"connect": false, "yes": yes}),
            Change::Allow { what, on } => json!({"allow": what, "on": on}),
            Change::Ceiling(db) => json!({"ceiling_db": db}),
            Change::Automation(on) => json!({"automations": on}),
            Change::Follow { input, row } => json!({"input": input, "follow": row}),
            Change::FollowClear => json!({"follow": null}),
            Change::Name { strip, name } => json!({"strip": strip.key(), "name": name}),
            Change::Link { first, linked, .. } => json!({"strip": first.key(), "linked": linked}),
        };
        json!({"set": set, "now": self.now})
    }
}

impl Switcher {
    pub(crate) fn words(&self) -> String {
        use atem::Change;
        match &self.change {
            Change::Connect(address) => tf(
                "control.plan.atem.connect",
                "Connect to the ATEM at {address}, now and at each start.",
                &[("address", address)],
            ),
            Change::Disconnect => {
                t("control.plan.atem.disconnect", "Disconnect from the ATEM, and forget its address.").to_owned()
            }
            Change::Switch(true) => t("control.plan.atem.on", "Connect to the ATEM, now and at each start.").to_owned(),
            Change::Switch(false) => {
                t("control.plan.atem.off", "Turn the ATEM off: connect to nothing, and keep its address.").to_owned()
            }
            Change::Allow { switches, on } => {
                let what = switches.iter().map(|switch| switch.word()).collect::<Vec<_>>().join(", ");
                match on {
                    true => tf(
                        "control.plan.atem.allow",
                        "Let SoftPresenter do this on the ATEM: {what}.",
                        &[("what", &what)],
                    ),
                    false => tf(
                        "control.plan.atem.forbid",
                        "Stop SoftPresenter doing this on the ATEM: {what}.",
                        &[("what", &what)],
                    ),
                }
            }
            Change::Keyer(wanted) => tf(
                "control.plan.atem.keyer",
                "Take the ATEM\u{2019}s input {fill} as our fill and input {key} as our key, shown by keyer {keyer}.",
                &[
                    ("fill", &wanted.fill.to_string()),
                    ("key", &wanted.key.to_string()),
                    ("keyer", &(u16::from(wanted.keyer) + 1).to_string()),
                ],
            ),
            Change::Act(action) => {
                tf("control.plan.atem.act", "Do this on the ATEM: {action}.", &[("action", &action.said())])
            }
        }
    }

    /// What is set (`set`) and what it is `now`; or what is done on the switcher (`do`).
    pub(crate) fn data(&self) -> Value {
        use atem::Change;
        let set = match &self.change {
            Change::Connect(address) => json!({"on": true, "address": address}),
            Change::Disconnect => json!({"set_up": false}),
            Change::Switch(on) => json!({"on": on}),
            Change::Allow { switches, on } => {
                json!({"switches": switches.iter().map(|switch| switch.word()).collect::<Vec<_>>(), "on": on})
            }
            Change::Keyer(wanted) => json!(wanted),
            Change::Act(action) => return json!({"do": action.said()}),
        };
        json!({"set": set, "now": self.now})
    }
}
