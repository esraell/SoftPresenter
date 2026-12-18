//! `sp mixer`: the mixer from the command line, and from anything that speaks to SoftPresenter's
//! commands (Companion, a Stream Deck, the phone page once they are allowed it). Each is a
//! person's own press ([`Origin::Person`]); rules and macros go through
//! [`super::Connection::act`] as automation. Replies are in English, as every command's are.
//!
//! The command handler (`control.rs`) calls [`command`] with the words after `sp`.

use super::connection::value_words;
use super::follow::When;
use super::guard::Origin;
use super::{Action, Channel, Connection, Fader, Key, LevelTo, PanTo, Row, Strip};
use crate::control::Reply;

const USAGE: &str = "mixer [status] | mixer connect [ADDRESS[:PORT]] | mixer disconnect --yes | mixer mute|unmute STRIP… | mixer toggle STRIP | mixer level STRIP [main|outN|fxN] DB|up|down|off | mixer pan STRIP main|outN left|right|centre|-100..100 | mixer softkey N [tap|press|release] | mixer scene N --yes | mixer allow mutes|levels|pan|softkeys|scenes|masters on|off | mixer automation on|off | mixer follow [INPUT unmute CHANNEL… [mute CHANNEL…] | INPUT off | clear] | mixer name STRIP [NAME]   (a STRIP is 1–16 or ch1–ch16, st1, usb, bt, fx1–fx4, main, out1–out6, mg1–mg4, dca1–dca4, or a name given)";

const FOLLOW_USAGE: &str = "mixer follow | mixer follow INPUT unmute CHANNEL… [mute CHANNEL…] | mixer follow INPUT mute CHANNEL… | mixer follow INPUT off | mixer follow clear   (INPUT is the switcher's number for a camera; a CHANNEL is 1–16 or ch1, st1, usb, bt, fx1)";

/// Runs `sp mixer …` typed at the computer; `args` are the words after `sp`
/// (`["mixer", "mute", "ch1"]`).
pub fn command(mixer: &mut Connection, args: &[String]) -> Result<Reply, String> {
    command_from(mixer, args, false)
}

/// Runs `mixer …`. `outside`: it came from a page, a paired device or an assistant, which mute
/// and unmute channels only (never Main LR, an output, a mute group or a DCA, whatever name it
/// was given), and aren't told the desk's address. Which of the other commands they may send at
/// all is the policies' to say.
pub fn command_from(mixer: &mut Connection, args: &[String], outside: bool) -> Result<Reply, String> {
    let word = args.get(1).map(|word| word.to_lowercase());
    let rest = &args[args.len().min(2)..];
    match word.as_deref() {
        None | Some("status") => Ok(status(mixer, outside)),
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
        // One strip or several: every word is read before anything is sent, and the steps go
        // together or not at all, so a press for five mics never leaves some of them open.
        Some(word @ ("mute" | "unmute")) => {
            if rest.is_empty() {
                return Err(USAGE.to_owned());
            }
            let mut strips: Vec<Strip> = Vec::new();
            for typed in rest {
                let strip = strip_of(mixer, typed)?;
                if outside && !strip.is_channel() {
                    return Err(format!(
                        "Only a channel is muted or unmuted from a page or a paired device, not {}: that is done at the computer.",
                        strip.key()
                    ));
                }
                if !strips.contains(&strip) {
                    strips.push(strip);
                }
            }
            let on = word == "mute";
            let actions: Vec<Action> = strips.iter().map(|&strip| Action::Mute { strip, on }).collect();
            mixer.act_all(&actions, Origin::Person).map_err(|refused| refused.english())?;
            let shown: Vec<String> = strips.iter().map(|&strip| shown(mixer, strip)).collect();
            let text = format!("{} {}.", if on { "Muted" } else { "Unmuted" }, shown.join(", "));
            crate::applog::event("mixer", &text);
            let keys: Vec<String> = strips.iter().map(|strip| strip.key()).collect();
            Ok(Reply::with(text, serde_json::json!({ "sent": true, "muted": on, "strips": keys })))
        }
        Some("toggle") => {
            let [strip] = rest else { return Err(USAGE.to_owned()) };
            let strip = strip_of(mixer, strip)?;
            send(mixer, Action::ToggleMute(strip))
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
            crate::applog::event("mixer", if on { "automations on" } else { "automations off" });
            Ok(Reply::done(match on {
                true => {
                    "Mixer automations are on, and stay on when SoftPresenter starts again: rules and macros may mute and unmute. The follow rule acts from the next change of camera."
                }
                false => "Mixer automations are off: rules and macros send nothing to the mixer.",
            }))
        }
        Some("follow") => follow(mixer, rest),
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

/// The follow rule's rows for cameras, read and set: `mixer follow`, `mixer follow 1 unmute 1
/// mute 2 3`, `mixer follow 1 off`, `mixer follow clear`. Setting an input's row replaces the one
/// it had. Only channels can be named, so a row can't touch Main LR, an output or a group.
fn follow(mixer: &mut Connection, words: &[String]) -> Result<Reply, String> {
    let usage = || FOLLOW_USAGE.to_owned();
    let Some((first, rest)) = words.split_first() else { return Ok(follow_rows(mixer)) };
    if first.eq_ignore_ascii_case("clear") && rest.is_empty() {
        mixer.settings.follow.retain(|row| !matches!(row.when, When::Program { .. }));
        mixer.save();
        return Ok(follow_rows(mixer));
    }
    let input = first.parse::<u16>().map_err(|_| usage())?;
    let of_input = |row: &Row| row.when == When::Program { input };
    if let [off] = rest
        && off.eq_ignore_ascii_case("off")
    {
        mixer.settings.follow.retain(|row| !of_input(row));
        mixer.save();
        return Ok(follow_rows(mixer));
    }
    let (mut open, mut close): (Vec<Channel>, Vec<Channel>) = (Vec::new(), Vec::new());
    let mut into: Option<bool> = None;
    for word in rest {
        match word.to_lowercase().as_str() {
            "unmute" | "open" => into = Some(false),
            "mute" | "close" => into = Some(true),
            typed => {
                let channel = Channel::new(strip_of(mixer, typed)?).ok_or_else(|| {
                    format!("The follow rule only mutes and unmutes channels, never {typed}: use 1–16, st1, usb, bt or fx1–fx4.")
                })?;
                let list = match into.ok_or_else(usage)? {
                    false => &mut open,
                    true => &mut close,
                };
                if !list.contains(&channel) {
                    list.push(channel);
                }
            }
        }
    }
    if open.is_empty() && close.is_empty() {
        return Err(usage());
    }
    if let Some(both) = open.iter().find(|channel| close.contains(channel)) {
        return Err(format!("{} can't be both unmuted and muted by one camera.", both.strip().key()));
    }
    let row = Row::program(input, &open, &close);
    match mixer.settings.follow.iter().position(of_input) {
        Some(at) => {
            mixer.settings.follow.retain(|row| !of_input(row));
            mixer.settings.follow.insert(at.min(mixer.settings.follow.len()), row);
        }
        None => mixer.settings.follow.push(row),
    }
    mixer.save();
    Ok(follow_rows(mixer))
}

/// The follow rule as it stands: each camera's row, and whether anything would be sent.
fn follow_rows(mixer: &Connection) -> Reply {
    let keys =
        |channels: &[Channel]| channels.iter().map(|channel| channel.strip().key()).collect::<Vec<_>>().join(", ");
    let mut lines = Vec::new();
    for row in &mixer.settings.follow {
        let When::Program { input } = row.when else { continue };
        let mut does = Vec::new();
        if !row.unmute.is_empty() {
            does.push(format!("unmutes {}", keys(&row.unmute)));
        }
        if !row.mute.is_empty() {
            does.push(format!("mutes {}", keys(&row.mute)));
        }
        lines.push(format!("  Input {input} on program {}.", does.join(" and ")));
    }
    let mut text = match lines.is_empty() {
        true => "The follow rule has no cameras: sp mixer follow INPUT unmute CHANNEL… mute CHANNEL…".to_owned(),
        false => format!("When the switcher's program changes:\n{}", lines.join("\n")),
    };
    text.push_str(match (mixer.armed, mixer.settings.allow.mutes) {
        (true, true) => "\nMixer automations are on: the rule acts from the next change of camera.",
        (true, false) => "\nNothing is sent: mutes aren't allowed (sp mixer allow mutes on).",
        (false, _) => "\nNothing is sent: mixer automations are off (sp mixer automation on).",
    });
    Reply::with(
        text,
        serde_json::json!({
            "follow": mixer.settings.follow,
            "automations": mixer.armed,
            "mutes_allowed": mixer.settings.allow.mutes,
        }),
    )
}

/// A strip by its key (`ch1`), by an input's number alone (`1` is `ch1`: what a paired device
/// sends), or by the name it was given.
fn strip_of(mixer: &Connection, word: &str) -> Result<Strip, String> {
    let numbered = || word.trim().parse::<u8>().ok().filter(|n| (1..=99).contains(n)).map(Strip::Input);
    Strip::parse(word)
        .or_else(numbered)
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
                "No such channel: {word}. Use 1–16 or ch1–ch16, st1, usb, bt, fx1–fx4, main, out1–out6, mg1–mg4 or dca1–dca4."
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
/// strip's mute and level as last read. Its data is the `mixer` part pages and paired devices
/// are sent ([`Connection::part`]), and beside it every strip read (`strips`, each level with the
/// desk's own 14 bits for it), what is allowed, and the follow rule. Never the desk's address.
fn status(mixer: &Connection, outside: bool) -> Reply {
    if mixer.settings.address.is_empty() {
        let mut data = mixer.part();
        data["said"] = serde_json::json!("No mixer is set up.");
        return Reply::with("No mixer is set up. sp mixer connect ADDRESS (its IP address on this network)", data);
    }
    let mut text = format!("Mixer: {}", mixer.status.english());
    if mixer.status != super::Status::Off && !outside {
        text.push_str(&format!(" ({})", mixer.where_to()));
    }
    let mut strips = Vec::new();
    if mixer.holds() {
        let mut lines = Vec::new();
        for (strip, muted) in &mixer.state.mutes {
            let fader = Fader::of(*strip);
            let level = mixer.state.level(fader);
            let raw = mixer.state.level_raws.get(&fader).copied();
            let level_words = match (level, raw) {
                (Some(db), Some(raw)) => format!("{} (the desk's value {raw})", value_words(super::Value::Level(db))),
                (Some(db), None) => value_words(super::Value::Level(db)),
                (None, _) => String::new(),
            };
            lines.push(format!("  {:<6}{:<9}{level_words}", strip.key(), if *muted { "muted" } else { "on" }));
            strips.push(serde_json::json!({
                "strip": strip.key(),
                "name": mixer.name(*strip),
                "muted": muted,
                "level_db": level.filter(|db| db.is_finite()),
                "level_raw": raw,
            }));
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
    let mut data = mixer.part();
    data["said"] = serde_json::json!(mixer.status.english());
    data["allow"] = serde_json::json!(mixer.settings.allow);
    data["follow"] = serde_json::json!(mixer.settings.follow);
    data["strips"] = serde_json::json!(strips);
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
