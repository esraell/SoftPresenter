//! `sp mixer`: the mixer from the command line, and from anything that speaks to SoftPresenter's
//! commands (Companion, a Stream Deck, the phone page once they are allowed it). Each is a
//! person's own press ([`Origin::Person`]); rules and macros go through
//! [`super::Connection::act`] as automation. Replies are in English, as every command's are.
//!
//! The command handler (`control.rs`) calls [`command`] with the words after `sp`.

use super::connection::value_words;
use super::follow::When;
use super::guard::Origin;
use super::{Action, Channel, Connection, Fader, Key, LevelTo, PanTo, Param, Row, Strip, Value};
use crate::control::Reply;

const USAGE: &str = "mixer [status] | mixer connect [ADDRESS[:PORT]] | mixer disconnect --yes | mixer mute|unmute STRIP… | mixer toggle STRIP | mixer level STRIP [main|outN|fxN] DB|up|down|off | mixer pan STRIP main|outN left|right|centre|-100..100 | mixer softkey N [tap|press|release] | mixer scene N --yes | mixer allow mutes|levels|pan|softkeys|scenes|masters on|off | mixer ceiling [DB] | mixer automation on|off | mixer follow [INPUT unmute CHANNEL… [mute CHANNEL…] | INPUT off | clear] | mixer name STRIP [NAME] | mixer link [STRIP [off]]   (a STRIP is 1–16 or ch1–ch16, st1, usb, bt, fx1–fx4, main, out1–out6, mg1–mg4, dca1–dca4, or a name given)";

const FOLLOW_USAGE: &str = "mixer follow | mixer follow INPUT unmute CHANNEL… [mute CHANNEL…] | mixer follow INPUT mute CHANNEL… | mixer follow INPUT off | mixer follow clear   (INPUT is the switcher's number for a camera; a CHANNEL is 1–16 or ch1, st1, usb, bt, fx1)";

/// Runs `sp mixer …` typed at the computer; `args` are the words after `sp`
/// (`["mixer", "mute", "ch1"]`).
pub fn command(mixer: &mut Connection, args: &[String]) -> Result<Reply, String> {
    command_from(mixer, args, false)
}

/// Runs `mixer …`. `outside`: it came from a page, a paired device or an assistant, which change
/// channels only (never Main LR, an output, a mute group or a DCA, whatever name it was given;
/// nor by a soft key or a scene, which may do that at the desk), and aren't told the desk's
/// address. Which of the other commands they may send at all is the policies' to say.
pub fn command_from(mixer: &mut Connection, args: &[String], outside: bool) -> Result<Reply, String> {
    let word = args.get(1).map(|word| word.to_lowercase());
    let rest = &args[args.len().min(2)..];
    match word.as_deref() {
        None | Some("status") => Ok(status(mixer, outside)),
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
                    return Err(only_channels(&strip.key()));
                }
                // The second of a stereo-linked pair is its first, on the desk.
                let strip = mixer.controlling(strip);
                if !strips.contains(&strip) {
                    strips.push(strip);
                }
            }
            let on = word == "mute";
            let actions: Vec<Action> = strips.iter().map(|&strip| Action::Mute { strip, on }).collect();
            let sent = SentMute::of(mixer, &strips, on);
            mixer.act_all(&actions, Origin::Person).map_err(|refused| refused.english())?;
            let mut reply = sent.sent(mixer);
            let keys: Vec<String> = strips.iter().map(|strip| strip.key()).collect();
            reply.put("strips", serde_json::json!(keys));
            Ok(reply)
        }
        Some("toggle") => {
            let [strip] = rest else { return Err(USAGE.to_owned()) };
            let strip = strip_of(mixer, strip)?;
            if outside && !strip.is_channel() {
                return Err(only_channels(&strip.key()));
            }
            send(mixer, Action::ToggleMute(strip))
        }
        Some("level") => {
            let (strip, to, amount) = match rest {
                [strip, amount] => (strip, None, amount),
                [strip, to, amount] => (strip, Some(to.as_str()), amount),
                _ => return Err(USAGE.to_owned()),
            };
            let fader = fader_of(mixer, strip, to)?;
            // A channel's level is its send to a mix; a master's own is the computer's.
            if outside && !matches!(fader, Fader::Send { .. }) {
                return Err(only_channels(&fader.key()));
            }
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
            let fader = fader_of(mixer, strip, to)?;
            if !matches!(fader, Fader::Send { .. }) {
                return Err(if outside { only_channels(&fader.key()) } else { USAGE.to_owned() });
            }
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
        // What a soft key does is set at the desk, and a scene brings its own mutes and levels:
        // either may change Main LR.
        Some(word @ ("softkey" | "scene")) if outside => Err(format!(
            "A {} may change Main LR, so it is only sent at the computer.",
            if word == "scene" { "scene" } else { "soft key" }
        )),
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
        // The highest level SoftPresenter sends, for everyone.
        Some("ceiling") if rest.is_empty() => Ok(ceiling(mixer)),
        Some("follow") if rest.is_empty() => Ok(follow_rows(mixer)),
        Some("link") if rest.is_empty() => Ok(links(mixer)),
        _ => change_of(mixer, args).and_then(|change| carry_out(mixer, change)),
    }
}

/// Why a page, a paired device or an assistant can't change `what`, a strip that isn't a channel.
fn only_channels(what: &str) -> String {
    format!(
        "Only a channel is changed from a page, a paired device or an assistant, not {what}: that is done at the computer."
    )
}

/// A change to what is kept about the mixer, or to its connection, found: nothing a step does to
/// the desk itself.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Change {
    /// To the address typed, or the one kept.
    Connect(Option<String>),
    /// `yes`: whether `--yes` was typed, without which it is refused.
    Disconnect {
        yes: bool,
    },
    /// A kind of step SoftPresenter may send, by the word typed for it.
    Allow {
        what: String,
        on: bool,
    },
    /// The highest level sent, in dB.
    Ceiling(f32),
    Automation(bool),
    /// A camera's row of the follow rule, in place of the one it had; none takes it out.
    Follow {
        input: u16,
        row: Option<Row>,
    },
    FollowClear,
    /// A strip's name; an empty one takes it off.
    Name {
        strip: Strip,
        name: String,
    },
    /// A pair, by its first strip, set as stereo-linked or not.
    Link {
        first: Strip,
        second: Strip,
        linked: bool,
    },
}

/// The change `mixer connect|disconnect|allow|ceiling|automation|follow|name|link …` asks for, or
/// why there is none. Nothing is changed, and no connection opened.
pub(crate) fn change_of(mixer: &Connection, args: &[String]) -> Result<Change, String> {
    let word = args.get(1).map(|word| word.to_lowercase());
    let rest = &args[args.len().min(2)..];
    match word.as_deref() {
        Some("connect") => {
            let typed = match rest {
                [] if mixer.settings.address.is_empty() => {
                    return Err("Which mixer? sp mixer connect ADDRESS (its IP address on this network)".to_owned());
                }
                [] => None,
                [address] => Some(address.clone()),
                _ => return Err(USAGE.to_owned()),
            };
            super::store::address(typed.as_deref().unwrap_or(&mixer.where_to()))?;
            Ok(Change::Connect(typed))
        }
        Some("disconnect") => Ok(Change::Disconnect { yes: rest.iter().any(|word| word == "--yes") }),
        Some("allow") => {
            let [what, on] = rest else { return Err(USAGE.to_owned()) };
            let on = on_off(on)?;
            // Tried on a copy: whether there is such a switch.
            if !mixer.settings.allow.clone().set(what, on) {
                return Err(USAGE.to_owned());
            }
            Ok(Change::Allow { what: what.clone(), on })
        }
        Some("ceiling") => {
            let db = match rest {
                [typed] => typed.to_lowercase().trim_end_matches("db").trim().parse::<f32>().ok(),
                _ => None,
            };
            db.filter(|db| (-89.0..=10.0).contains(db))
                .map(Change::Ceiling)
                .ok_or_else(|| "mixer ceiling DB, from -89 to 10 (the mixer's own highest is +10 dB)".to_owned())
        }
        Some("automation" | "automations") => {
            let [on] = rest else { return Err(USAGE.to_owned()) };
            on_off(on).map(Change::Automation)
        }
        Some("follow") => followed(mixer, rest),
        Some("link") => linked(mixer, rest),
        Some("name") => {
            let Some((strip, name)) = rest.split_first() else { return Err(USAGE.to_owned()) };
            let strip = strip_of(mixer, strip)?;
            let name = name.join(" ").trim().to_owned();
            if name.chars().count() > 40 {
                return Err("A name is at most 40 letters.".to_owned());
            }
            not_taken(mixer, strip, &name)?;
            Ok(Change::Name { strip, name })
        }
        _ => Err(USAGE.to_owned()),
    }
}

/// Makes the change, and says what it did, and that it isn't saved when it isn't.
pub(crate) fn carry_out(mixer: &mut Connection, change: Change) -> Result<Reply, String> {
    let mut reply = carried_out(mixer, change)?;
    if let Some(why) = mixer.unsaved.why() {
        reply.not_saved(why);
    }
    Ok(reply)
}

fn carried_out(mixer: &mut Connection, change: Change) -> Result<Reply, String> {
    match change {
        Change::Connect(typed) => {
            let to = mixer.connect(typed.as_deref())?;
            crate::applog::event("mixer", &format!("connecting to {to}"));
            Ok(Reply::done(format!(
                "Connecting to the mixer at {to}. SoftPresenter reads every mute and level first and sends nothing else until it has; sp mixer says how it went."
            )))
        }
        Change::Disconnect { yes: false } => Err(
            "This lets go of the mixer's control connection, so another program can take it, and SoftPresenter stops connecting to it. Add --yes to do it."
                .to_owned(),
        ),
        Change::Disconnect { yes: true } => {
            mixer.disconnect();
            crate::applog::event("mixer", "disconnected");
            Ok(Reply::done("Let go of the mixer's control connection."))
        }
        Change::Allow { what, on } => {
            mixer.settings.allow.set(&what, on);
            mixer.save();
            Ok(Reply::with(
                format!("SoftPresenter {} send {what} to the mixer.", if on { "may now" } else { "no longer may" }),
                serde_json::json!({ "allow": mixer.settings.allow }),
            ))
        }
        Change::Ceiling(db) => {
            mixer.settings.ceiling_db = db;
            mixer.save();
            crate::applog::event("mixer", &format!("the level ceiling is {db} dB"));
            Ok(ceiling(mixer))
        }
        Change::Automation(on) => {
            mixer.arm(on);
            crate::applog::event("mixer", if on { "automations on" } else { "automations off" });
            Ok(Reply::done(match on {
                true if mixer.unsaved.why().is_some() => {
                    "Mixer automations are on: rules and macros may mute and unmute. The follow rule acts from the next change of camera."
                }
                true => {
                    "Mixer automations are on, and stay on when SoftPresenter starts again: rules and macros may mute and unmute. The follow rule acts from the next change of camera."
                }
                false => "Mixer automations are off: rules and macros send nothing to the mixer.",
            }))
        }
        Change::Follow { input, row } => {
            let rows = &mut mixer.settings.follow;
            let at = rows.iter().position(|row| row.when == When::Program { input });
            rows.retain(|row| row.when != When::Program { input });
            if let Some(row) = row {
                // In the place of the row it had.
                rows.insert(at.unwrap_or(rows.len()).min(rows.len()), row);
            }
            mixer.save();
            Ok(follow_rows(mixer))
        }
        Change::FollowClear => {
            mixer.settings.follow.retain(|row| !matches!(row.when, When::Program { .. }));
            mixer.save();
            Ok(follow_rows(mixer))
        }
        Change::Name { strip, name } => {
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
        Change::Link { first, second, linked } => {
            match linked {
                false => mixer.settings.links.retain(|kept| *kept != first),
                true if !mixer.settings.links.contains(&first) => mixer.settings.links.push(first),
                true => {}
            }
            mixer.settings.links.sort();
            mixer.save();
            crate::applog::event(
                "mixer",
                &format!("{} and {} {}", first.key(), second.key(), if linked { "linked" } else { "not linked" }),
            );
            Ok(links(mixer))
        }
    }
}

/// The highest level SoftPresenter sends, for everyone.
fn ceiling(mixer: &Connection) -> Reply {
    let db = mixer.settings.ceiling_db;
    Reply::with(format!("No level above {db} dB is sent to the mixer."), serde_json::json!({ "ceiling_db": db }))
}

/// A stereo-linked pair to set: `mixer link 7` (ch7+8), `mixer link out1`, `mixer link 7 off`.
/// The desk can't be asked which strips it has linked, and it answers and takes steps only for a
/// pair's first, so a step for ch8 is sent to ch7 once the pair is set.
fn linked(mixer: &Connection, words: &[String]) -> Result<Change, String> {
    let usage = || {
        "mixer link | mixer link STRIP | mixer link STRIP off   (a pair of inputs side by side, 7 for ch7+8, or outputs, out1 for out1+2)".to_owned()
    };
    let off = match words {
        [_] => false,
        [_, off] if off.eq_ignore_ascii_case("off") => true,
        _ => return Err(usage()),
    };
    let strip = strip_of(mixer, &words[0])?;
    let Some((first, second)) =
        strip.pair().filter(|(first, second)| mixer.has_strip(*first) && mixer.has_strip(*second))
    else {
        return Err(format!(
            "{} isn't one of a pair of inputs or outputs this mixer can link. {}",
            strip.key(),
            usage()
        ));
    };
    Ok(Change::Link { first, second, linked: !off })
}

/// The stereo-linked pairs as they stand.
fn links(mixer: &Connection) -> Reply {
    let pairs: Vec<String> = mixer.settings.links.iter().map(|first| mixer.label(*first)).collect();
    let text = match pairs.is_empty() {
        true => "No stereo-linked pairs are set. sp mixer link 7 sets ch7+8, so a step for ch8 goes to ch7.".to_owned(),
        false => {
            format!("Stereo-linked: {}. A step for a pair's second channel is sent to its first.", pairs.join(", "))
        }
    };
    let keys: Vec<String> = mixer.settings.links.iter().map(|first| first.key()).collect();
    Reply::with(text, serde_json::json!({ "links": keys }))
}

/// The follow rule's rows for cameras to set: `mixer follow 1 unmute 1 mute 2 3`, `mixer follow 1
/// off`, `mixer follow clear`. Setting an input's row replaces the one it had. Only channels can
/// be named, so a row can't touch Main LR, an output or a group.
fn followed(mixer: &Connection, words: &[String]) -> Result<Change, String> {
    let usage = || FOLLOW_USAGE.to_owned();
    let Some((first, rest)) = words.split_first() else { return Err(usage()) };
    if first.eq_ignore_ascii_case("clear") && rest.is_empty() {
        return Ok(Change::FollowClear);
    }
    let input = first.parse::<u16>().map_err(|_| usage())?;
    if let [off] = rest
        && off.eq_ignore_ascii_case("off")
    {
        return Ok(Change::Follow { input, row: None });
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
    Ok(Change::Follow { input, row: Some(Row::program(input, &open, &close)) })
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

/// Refuses a name that means something else in a command: a word of `mixer follow`, a number, a strip's own word (`ch3`,
/// `main`, `fxin1`), which always win over a name given ([`strip_of`], [`fader_of`]), or the name
/// another strip has.
fn not_taken(mixer: &Connection, strip: Strip, name: &str) -> Result<(), String> {
    let unit = name.to_ascii_lowercase().strip_prefix("fxin").is_some_and(|n| n.parse::<u8>().is_ok());
    if unit || name.parse::<u32>().is_ok() || Strip::parse(name).is_some() {
        return Err(format!(
            "{name} can't be a name: in a command it always means the mixer's own {name}, not the strip it was given to. Use a word, such as Pastor."
        ));
    }
    if ["mute", "unmute", "open", "close"].iter().any(|word| name.eq_ignore_ascii_case(word)) {
        return Err(format!(
            "{name} can't be a name: it is a word of the camera rows' own. Use another, such as Pastor."
        ));
    }
    match mixer.settings.names.iter().find(|(other, kept)| **other != strip && kept.eq_ignore_ascii_case(name)) {
        Some((other, kept)) => Err(format!(
            "{} is called {kept} already, so a command couldn't tell the two apart. Use another name, or take that one off with sp mixer name {}.",
            other.key(),
            other.key()
        )),
        None => Ok(()),
    }
}

/// A strip by its key (`ch1`), by an input's number alone (`1` is `ch1`: what a paired device
/// sends), or by the name it was given. A name two strips have (files kept before [`not_taken`]
/// may hold one) is refused: it doesn't say which.
fn strip_of(mixer: &Connection, word: &str) -> Result<Strip, String> {
    let numbered = || word.trim().parse::<u8>().ok().filter(|n| (1..=99).contains(n)).map(Strip::Input);
    if let Some(strip) = Strip::parse(word).or_else(numbered) {
        return Ok(strip);
    }
    let mut named = mixer.settings.names.iter().filter(|(_, name)| name.eq_ignore_ascii_case(word.trim()));
    match (named.next(), named.next()) {
        (Some((strip, _)), None) => Ok(*strip),
        (Some((first, _)), Some((second, _))) => {
            let (first, second) = (first.key(), second.key());
            Err(format!("{first} and {second} are both called {word}. Say which: {first} or {second}."))
        }
        (None, _) => Err(format!(
            "No such channel: {word}. Use 1–16 or ch1–ch16, st1, usb, bt, fx1–fx4, main, out1–out6, mg1–mg4 or dca1–dca4."
        )),
    }
}

/// A level by its strip, named as for a mute ([`strip_of`]), and where a channel's goes; an effect
/// unit's input is `fxin1`.
fn fader_of(mixer: &Connection, strip: &str, to: Option<&str>) -> Result<Fader, String> {
    let unit = strip.trim().to_ascii_lowercase().strip_prefix("fxin").and_then(|n| n.parse::<u8>().ok());
    let fader = match unit.filter(|n| *n >= 1) {
        Some(n) => to.is_none().then_some(Fader::FxUnit(n)),
        None => Fader::to(strip_of(mixer, strip)?, to),
    };
    fader.ok_or_else(|| format!("No such level: {strip}{}", to.map(|to| format!(" {to}")).unwrap_or_default()))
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
    // The desk's words so far, for a toggle, which is sent as a mute or an unmute.
    let before = match action {
        Action::ToggleMute(strip) => Some(SentMute::of(mixer, &[mixer.controlling(strip)], true)),
        _ => None,
    };
    let sent = mixer.act(action, Origin::Person).map_err(|refused| refused.english())?;
    if let (Action::Mute { on, .. }, Some(before)) = (sent, before) {
        return Ok(SentMute { on, ..before }.sent(mixer));
    }
    let text = match sent {
        Action::Mute { strip, on } => format!("Sent the {} for {}.", mute_word(on), shown(mixer, strip)),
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

/// How long the reply to a mute or an unmute waits for the desk's own word that it took it: long
/// enough for the second time it is asked (`Timing::confirm`: a quarter of a second after the
/// step, then three quarters after an answer that still has the old value).
pub(crate) const MUTE_WAIT: std::time::Duration = std::time::Duration::from_millis(1200);

fn mute_word(on: bool) -> &'static str {
    if on { "mute" } else { "unmute" }
}

/// A mute or an unmute just sent. The desk says nothing back by itself: it is asked, a moment
/// later, and until it has answered a reply says only that the step was sent.
#[derive(Clone, Debug)]
pub(crate) struct SentMute {
    on: bool,
    /// Each strip, and how many times the desk had said its mute before the step.
    strips: Vec<(Strip, u64)>,
    /// The strips, as a reply names them.
    shown: String,
}

impl SentMute {
    fn of(mixer: &Connection, strips: &[Strip], on: bool) -> SentMute {
        let shown: Vec<String> = strips.iter().map(|&strip| shown(mixer, strip)).collect();
        let strips = strips.iter().map(|&strip| (strip, mixer.desk_word(Param::Mute(strip)).0)).collect();
        SentMute { on, strips, shown: shown.join(", ") }
    }

    /// The reply as the step has gone out, before the desk has said anything; and the step noted
    /// for the app, which may hold the reply for the desk's word.
    fn sent(self, mixer: &mut Connection) -> Reply {
        crate::applog::event("mixer", &format!("sent the {} for {}", mute_word(self.on), self.shown));
        let text = format!("Sent the {} for {}; the mixer hasn't confirmed it.", mute_word(self.on), self.shown);
        let reply = Reply::with(text, serde_json::json!({ "sent": true, "muted": self.on, "confirmed": false }));
        mixer.sent_mute = Some(self);
        reply
    }

    /// What the desk says of it now: it has it on every strip (`Some(true)`), it says otherwise of
    /// one (`Some(false)`), or it hasn't answered yet.
    pub(crate) fn confirmed(&self, mixer: &Connection) -> Option<bool> {
        let word = |&(strip, before): &(Strip, u64)| match mixer.desk_word(Param::Mute(strip)) {
            (count, Some(Value::Mute(on))) if count > before => Some(on == self.on),
            _ => None,
        };
        let words: Vec<Option<bool>> = self.strips.iter().map(word).collect();
        if words.contains(&Some(false)) {
            return Some(false);
        }
        words.iter().all(|word| *word == Some(true)).then_some(true)
    }

    /// `reply` once the desk has confirmed the step: that it is done.
    pub(crate) fn done(&self, mut reply: Reply) -> Reply {
        reply.text = format!("{} {}.", if self.on { "Muted" } else { "Unmuted" }, self.shown);
        reply.put("confirmed", serde_json::json!(true));
        reply
    }
}

/// A strip as a reply shows it: `ch1`, `ch1 (Pastor)`, or `ch7+8` for a stereo-linked pair.
fn shown(mixer: &Connection, strip: Strip) -> String {
    match mixer.name(strip) {
        Some(name) => format!("{} ({name})", mixer.label(strip)),
        None => mixer.label(strip),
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
        for (strip, muted) in mixer.state.mutes() {
            // A stereo-linked pair is one line, under its first.
            if mixer.controlling(strip) != strip {
                continue;
            }
            let fader = Fader::of(strip);
            let level = mixer.state.level(fader);
            let raw = mixer.state.level_raw(fader);
            let level_words = match (level, raw) {
                (Some(db), Some(raw)) => format!("{} (the desk's value {raw})", value_words(super::Value::Level(db))),
                (Some(db), None) => value_words(super::Value::Level(db)),
                (None, _) => String::new(),
            };
            lines.push(format!("  {:<7}{:<9}{level_words}", mixer.label(strip), if muted { "muted" } else { "on" }));
            strips.push(serde_json::json!({
                "strip": strip.key(),
                "linked": mixer.linked_with(strip).map(Strip::key),
                "name": mixer.name(strip),
                "muted": muted,
                "level_db": level.filter(|db| db.is_finite()),
                "level_raw": raw,
            }));
        }
        if !lines.is_empty() {
            text.push('\n');
            text.push_str(&lines.join("\n"));
        }
        // The second of a pair that never answered, its first having answered: the desk links them
        // so, it seems (ch8, ch10 and out2 on the studio's desk, 18 Dec).
        let unlinked: Vec<(Strip, Strip)> = [Strip::Input as fn(u8) -> Strip, Strip::Out]
            .iter()
            .flat_map(|kind| (1..=16).map(kind))
            .filter_map(Strip::pair)
            .filter(|(first, second)| {
                mixer.has_strip(*second)
                    && !mixer.settings.links.contains(first)
                    && mixer.state.muted(*first).is_some()
                    && mixer.state.muted(*second).is_none()
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        if !unlinked.is_empty() {
            let named: Vec<String> = unlinked.iter().map(|(_, second)| second.key()).collect();
            let commands: Vec<String> =
                unlinked.iter().map(|(first, _)| format!("sp mixer link {}", first.key())).collect();
            text.push_str(&format!(
                "\nNot read: {} (the desk doesn't answer for the second of a stereo-linked pair; if linked: {}).",
                named.join(", "),
                commands.join(", ")
            ));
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
