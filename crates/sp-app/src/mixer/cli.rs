//! `sp mixer`: the mixer from the command line, and from anything that speaks to SoftPresenter's
//! commands (Companion, a Stream Deck, the phone page once they are allowed it). Each is a
//! person's own press ([`Origin::Person`]); rules and macros go through
//! [`super::Connection::act`] as automation. Replies are in English, as every command's are.
//!
//! The command handler (`control.rs`) calls [`command`] with the words after `sp`.

use super::connection::value_words;
use super::guard::Origin;
use super::{Action, Connection, Fader, Key, LevelTo, PanTo, Strip};
use crate::control::Reply;

const USAGE: &str = "mixer [status] | mixer connect [ADDRESS[:PORT]] | mixer disconnect --yes | mixer mute|unmute|toggle STRIP | mixer level STRIP [main|outN|fxN] DB|up|down|off | mixer pan STRIP [main|outN] -100..100|left|right | mixer softkey 1-3 [tap|press|release] | mixer scene N --yes | mixer allow mutes|levels|pan|softkeys|scenes|masters on|off | mixer automation on|off | mixer name STRIP [NAME]";

/// Runs `sp mixer …`; `args` are the words after `sp` (`["mixer", "mute", "ch1"]`).
pub fn command(mixer: &mut Connection, args: &[String]) -> Result<Reply, String> {
    let word = args.get(1).map(|word| word.to_lowercase());
    let rest = &args[args.len().min(2)..];
    match word.as_deref() {
        None | Some("status") => Ok(status(mixer)),
        Some("connect") => {
            let typed = match rest {
                [] if mixer.settings.address.is_empty() => {
                    return Err("Which mixer? sp mixer connect ADDRESS (its IP address on this network)".to_owned());
                }
                [] => None,
                [address] => Some(address.as_str()),
                _ => return Err(USAGE.to_owned()),
            };
            let to = mixer.connect(typed)?;
            crate::applog::event("mixer", &format!("connecting to {to}"));
            Ok(Reply::done(format!(
                "Connecting to the mixer at {to}. SoftPresenter reads every mute and level first and sends nothing else until it has; sp mixer says how it went."
            )))
        }
        Some("disconnect") => {
            if !rest.iter().any(|word| word == "--yes") {
                return Err(
                    "This lets go of the mixer's control connection, so another program can take it, and SoftPresenter stops connecting to it. Add --yes to do it."
                        .to_owned(),
                );
            }
            mixer.disconnect();
            crate::applog::event("mixer", "disconnected");
            Ok(Reply::done("Let go of the mixer's control connection."))
        }
        Some(word @ ("mute" | "unmute" | "toggle")) => {
            let [strip] = rest else { return Err(USAGE.to_owned()) };
            let strip = strip_of(mixer, strip)?;
            let action = match word {
                "mute" => Action::Mute { strip, on: true },
                "unmute" => Action::Mute { strip, on: false },
                _ => Action::ToggleMute(strip),
            };
            send(mixer, action)
        }
        Some("level") => {
            let (strip, to, amount) = match rest {
                [strip, amount] => (strip, None, amount),
                [strip, to, amount] => (strip, Some(to.as_str()), amount),
                _ => return Err(USAGE.to_owned()),
            };
            let fader = Fader::parse(strip, to).ok_or_else(|| {
                format!("No such level: {strip}{}", to.map(|to| format!(" {to}")).unwrap_or_default())
            })?;
            let to = match amount.to_lowercase().trim_end_matches("db") {
                "up" | "+" => LevelTo::Up,
                "down" | "-" => LevelTo::Down,
                "off" | "-inf" => LevelTo::Off,
                number => {
                    LevelTo::Db(number.parse::<f32>().ok().filter(|db| db.is_finite()).ok_or_else(|| USAGE.to_owned())?)
                }
            };
            send(mixer, Action::Level { fader, to })
        }
        Some("pan") => {
            let (strip, to, amount) = match rest {
                [strip, amount] => (strip, None, amount),
                [strip, to, amount] => (strip, Some(to.as_str()), amount),
                _ => return Err(USAGE.to_owned()),
            };
            let fader = Fader::parse(strip, to)
                .filter(|fader| matches!(fader, Fader::Send { .. }))
                .ok_or_else(|| USAGE.to_owned())?;
            let to = match amount.to_lowercase().as_str() {
                "left" => PanTo::Left,
                "right" => PanTo::Right,
                "centre" | "center" | "c" => PanTo::At(0),
                number => PanTo::At(
                    number.parse::<i8>().ok().filter(|at| (-100..=100).contains(at)).ok_or_else(|| USAGE.to_owned())?,
                ),
            };
            send(mixer, Action::Pan { fader, to })
        }
        Some("softkey") => {
            let (key, press) = match rest {
                [key] => (key, Key::Tap),
                [key, press] => (
                    key,
                    match press.to_lowercase().as_str() {
                        "tap" => Key::Tap,
                        "press" => Key::Press,
                        "release" => Key::Release,
                        _ => return Err(USAGE.to_owned()),
                    },
                ),
                _ => return Err(USAGE.to_owned()),
            };
            let key = key.parse::<u8>().map_err(|_| USAGE.to_owned())?;
            send(mixer, Action::SoftKey { key, press })
        }
        Some("scene") => {
            let number = rest.first().and_then(|n| n.parse::<u16>().ok()).ok_or_else(|| USAGE.to_owned())?;
            if !rest.iter().any(|word| word == "--yes") {
                return Err(format!(
                    "Recalling scene {number} replaces the mixer's gains, mutes, sends, FX and soft keys with the scene's, and can't be undone. Add --yes to do it."
                ));
            }
            send(mixer, Action::Scene(number))
        }
        Some("allow") => {
            let [what, on] = rest else { return Err(USAGE.to_owned()) };
            let on = on_off(on)?;
            if !mixer.settings.allow.set(what, on) {
                return Err(USAGE.to_owned());
            }
            mixer.save();
            Ok(Reply::with(
                format!("SoftPresenter {} send {what} to the mixer.", if on { "may now" } else { "no longer may" }),
                serde_json::json!({ "allow": mixer.settings.allow }),
            ))
        }
        Some("automation" | "automations") => {
            let [on] = rest else { return Err(USAGE.to_owned()) };
            let on = on_off(on)?;
            mixer.arm(on);
            Ok(Reply::done(match on {
                true => "Mixer automations are on: rules and macros may mute and unmute.",
                false => "Mixer automations are off: rules and macros send nothing to the mixer.",
            }))
        }
        Some("name") => {
            let Some((strip, name)) = rest.split_first() else { return Err(USAGE.to_owned()) };
            let strip = strip_of(mixer, strip)?;
            let name = name.join(" ").trim().to_owned();
            if name.chars().count() > 40 {
                return Err("A name is at most 40 letters.".to_owned());
            }
            match name.is_empty() {
                true => mixer.settings.names.remove(&strip),
                false => mixer.settings.names.insert(strip, name.clone()),
            };
            mixer.save();
            Ok(Reply::done(match name.is_empty() {
                true => format!("{} has no name now.", strip.key()),
                false => format!("{} is called {name}.", strip.key()),
            }))
        }
        _ => Err(USAGE.to_owned()),
    }
}

/// A strip by its key (`ch1`) or by the name it was given.
fn strip_of(mixer: &Connection, word: &str) -> Result<Strip, String> {
    Strip::parse(word)
        .or_else(|| {
            mixer
                .settings
                .names
                .iter()
                .find(|(_, name)| name.eq_ignore_ascii_case(word.trim()))
                .map(|(strip, _)| *strip)
        })
        .ok_or_else(|| {
            format!(
                "No such channel: {word}. Use ch1–ch16, st1, usb, bt, fx1–fx4, main, out1–out6, mg1–mg4 or dca1–dca4."
            )
        })
}

fn on_off(word: &str) -> Result<bool, String> {
    match word.to_lowercase().as_str() {
        "on" | "yes" | "true" => Ok(true),
        "off" | "no" | "false" => Ok(false),
        _ => Err("on or off?".to_owned()),
    }
}

/// Sends a person's step, or says why it wasn't sent.
fn send(mixer: &mut Connection, action: Action) -> Result<Reply, String> {
    let sent = mixer.act(action, Origin::Person).map_err(|refused| refused.english())?;
    let text = match sent {
        Action::Mute { strip, on } => format!("{} {}.", if on { "Muted" } else { "Unmuted" }, shown(mixer, strip)),
        Action::Level { fader, to } => match to {
            LevelTo::Db(db) => format!("Set {} to {db} dB.", fader.key()),
            LevelTo::Off => format!("Set {} all the way down.", fader.key()),
            LevelTo::Up => format!("Raised {} by 1 dB.", fader.key()),
            LevelTo::Down => format!("Lowered {} by 1 dB.", fader.key()),
        },
        Action::Pan { fader, .. } => format!("Panned {}.", fader.key()),
        Action::SoftKey { key, .. } => format!("Soft key {key} sent."),
        Action::Scene(number) => format!("Recalled scene {number}."),
        Action::ToggleMute(strip) => format!("Toggled {}.", strip.key()),
    };
    crate::applog::event("mixer", &text);
    Ok(Reply::with(text, serde_json::json!({ "sent": true })))
}

/// A strip as a reply shows it: `ch1` or `ch1 (Pastor)`.
fn shown(mixer: &Connection, strip: Strip) -> String {
    match mixer.name(strip) {
        Some(name) => format!("{} ({name})", strip.key()),
        None => strip.key(),
    }
}

/// `sp mixer`: how the connection stands, in one sentence that says who holds it, then each
/// channel's mute and level as last read.
fn status(mixer: &Connection) -> Reply {
    let mut text = format!("Mixer: {}", mixer.status.english());
    if !mixer.settings.address.is_empty() && mixer.status != super::Status::Off {
        text.push_str(&format!(" ({})", mixer.where_to()));
    }
    if mixer.holds() {
        let mut lines = Vec::new();
        for (strip, muted) in &mixer.state.mutes {
            let level = mixer.state.level(Fader::of(*strip)).map(|db| value_words(super::Value::Level(db)));
            lines.push(format!(
                "  {:<6}{:<9}{}",
                strip.key(),
                if *muted { "muted" } else { "on" },
                level.unwrap_or_default()
            ));
        }
        if !lines.is_empty() {
            text.push('\n');
            text.push_str(&lines.join("\n"));
        }
        text.push_str(&format!(
            "\nAutomations {}. Allowed: {}.",
            if mixer.armed { "on" } else { "off" },
            allowed_words(mixer)
        ));
    }
    let mut data = mixer.values();
    if let Some(object) = data.get_mut("mixer").and_then(|mixer| mixer.as_object_mut()) {
        object.insert("address".to_owned(), serde_json::json!(mixer.settings.address));
        object.insert("allow".to_owned(), serde_json::json!(mixer.settings.allow));
        object.insert("said".to_owned(), serde_json::json!(mixer.status.english()));
    }
    Reply::with(text, data)
}

fn allowed_words(mixer: &Connection) -> String {
    let allow = mixer.settings.allow;
    let words: Vec<&str> = [
        (allow.mutes, "mutes"),
        (allow.levels, "levels"),
        (allow.pan, "pan"),
        (allow.soft_keys, "soft keys"),
        (allow.scenes, "scenes"),
        (allow.masters, "masters by rules"),
    ]
    .into_iter()
    .filter_map(|(on, word)| on.then_some(word))
    .collect();
    match words.is_empty() {
        true => "nothing".to_owned(),
        false => words.join(", "),
    }
}
