//! `sp atem`: the switcher from the command line, as plain functions the command handler will
//! call. Its replies are in English, as `sp`'s are, and never hold the stream's address or key
//! (the state they are made from never has them).
//!
//! Connecting, disconnecting and the switches are the operator's: when this is wired in, the
//! phone page and the assistants must not reach `connect`, `disconnect`, `allow`, `forbid` or
//! `keyer`.

use super::state::{AtemState, AudioChannel, MixOption, Mixer, RecordState, StreamState};
use super::{Action, Atem, FormatMatch, KeyerWanted, Status, Switch};
use crate::control::Reply;

const USAGE: &str = "atem | atem connect ADDRESS | atem disconnect | atem on|off | atem check | atem allow SWITCH…|all | atem forbid SWITCH…|all | atem keyer [N] fill INPUT key INPUT [straight] | atem cut | atem auto | atem program INPUT | atem preview INPUT | atem dsk [N] on|off|auto | atem dsk [N] tie on|off | atem dsk [N] fill|key INPUT | atem dsk [N] premultiplied on|off | atem usk [N] on|off | atem macro run NAME|NUMBER | atem macro stop | atem label INPUT NAME [short ABCD] | atem stream start|stop | atem record start|stop | atem audio | atem audio INPUT on|off|afv";

fn status_words(status: Status) -> &'static str {
    match status {
        Status::Connecting => "connecting",
        Status::Reading => "reading its state",
        Status::Connected => "connected",
        Status::Refused => "the ATEM has no room for another controller; asking again later",
    }
}

fn hours(seconds: u32) -> String {
    format!("{} h {:02} min", seconds / 3600, seconds % 3600 / 60)
}

fn on_off(on: bool) -> &'static str {
    if on { "on" } else { "off" }
}

/// What the switcher is doing, as lines.
fn state_lines(atem: &Atem, state: &AtemState) -> Vec<String> {
    let mut lines = Vec::new();
    let version = state.version.map_or_else(|| "?".to_owned(), |(major, minor)| format!("{major}.{minor}"));
    lines.push(format!("Model: {} (protocol {version}).", state.product));
    lines.push(match super::checks::format_match(state) {
        FormatMatch::Use { mode, standard } => format!(
            "Video standard: {} ({}).",
            mode.name(),
            match standard {
                super::checks::Standard::Pinned => "set by hand",
                super::checks::Standard::Auto => "automatic: the first HDMI source can change it",
                super::checks::Standard::NotSaid => "the ATEM doesn't say whether it is automatic",
            }
        ),
        FormatMatch::Unknown { standard } => {
            format!("Video standard: number {standard}, which this version doesn't know.")
        }
        FormatMatch::NotKnown => "Video standard: not said.".to_owned(),
    });
    for (me, mix) in &state.mix_effects {
        let name = |input: Option<u16>| input.map_or_else(|| "?".to_owned(), |input| state.input_name(input));
        lines.push(format!(
            "Mix effect {}: program {}, preview {}{}.",
            u16::from(*me) + 1,
            name(mix.program),
            name(mix.preview),
            if mix.in_transition { ", in a transition" } else { "" }
        ));
        for (keyer, key) in &mix.keyers {
            lines.push(format!(
                "  Upstream keyer {}: fill {}, key {}, {}.",
                u16::from(*keyer) + 1,
                state.input_name(key.fill),
                state.input_name(key.key),
                if key.on_air { "on air" } else { "off air" }
            ));
        }
    }
    for (keyer, key) in &state.downstream_keyers {
        lines.push(format!(
            "Downstream keyer {}: fill {}, key {}, premultiplied {}, tie {}, rate {} frames, {}.",
            u16::from(*keyer) + 1,
            state.input_name(key.fill),
            state.input_name(key.key),
            on_off(key.premultiplied),
            on_off(key.tie),
            key.rate,
            if key.on_air { "on air" } else { "off air" }
        ));
    }
    let wanted = atem.wanted();
    let problems = super::checks::keyer_check(state, &wanted);
    if problems.is_empty() {
        lines.push("Keyer check: right for our fill and key.".to_owned());
    }
    lines.extend(problems.iter().map(|problem| format!("Keyer check: {}", problem.said(state, wanted.keyer))));
    let on_air = super::checks::on_air(state, wanted.fill);
    lines.push(format!("Our graphics: {}.", if on_air.is_on() { "on air" } else { "off air" }));
    if let Some(streaming) = &state.streaming {
        lines.push(format!(
            "Streaming: {}{}.",
            match streaming.state {
                StreamState::Idle => "not streaming".to_owned(),
                StreamState::Connecting => "connecting".to_owned(),
                StreamState::Streaming => format!("on, {:.1} Mb/s", f64::from(streaming.bitrate) / 1_048_576.0),
                StreamState::Stopping => "stopping".to_owned(),
            },
            streaming
                .duration
                .map_or_else(String::new, |at| format!(", {}:{:02}:{:02}", at.hours, at.minutes, at.seconds))
        ));
    }
    if let Some(recording) = &state.recording {
        lines.push(format!(
            "Recording: {}{}{}.",
            match recording.state {
                RecordState::Idle => "not recording",
                RecordState::Recording => "on",
                RecordState::Stopping => "stopping",
            },
            recording.seconds_left.map_or_else(String::new, |left| format!(", room for {}", hours(left))),
            match recording.iso {
                Some(true) => ", every input recorded too",
                _ => "",
            }
        ));
    }
    if let Some(audio) = &state.audio {
        lines.push(format!(
            "Sound mixer: {}, {} inputs (sp atem audio lists them). {}",
            mixer_words(audio.mixer),
            audio.inputs.len(),
            super::checks::fill_sound(state, wanted.fill).said(state, wanted.fill)
        ));
    }
    let running = state.macro_run;
    if let Some(index) = running.index.filter(|_| running.running) {
        let name = state.macros.get(&index).map_or_else(String::new, |named| format!(" ({})", named.name));
        lines.push(format!("Macro {}{name} is running.", u32::from(index) + 1));
    }
    lines
}

fn mixer_words(mixer: Mixer) -> &'static str {
    match mixer {
        Mixer::Classic => "classic",
        Mixer::Fairlight => "Fairlight",
    }
}

/// A channel's option and fader, as a few words: off is how the switcher mutes an input.
fn channel_words(channel: &AudioChannel) -> String {
    let mix = match channel.mix {
        Some(MixOption::Off) => "off (muted)",
        Some(MixOption::On) => "on",
        Some(MixOption::Afv) => "AFV (on while on program)",
        None => "set in a way this version doesn't know",
    };
    let level = if channel.level <= -10_000 {
        "silent".to_owned()
    } else {
        format!("{:.1} dB", f64::from(channel.level) / 100.0)
    };
    let side = match channel.source {
        -256 => "left ",
        -255 => "right ",
        _ => "",
    };
    format!("{side}{mix}, fader {level}")
}

/// `atem audio`: each input's sound as the switcher's mixer has it.
fn audio(atem: &Atem) -> Result<Reply, String> {
    let state = atem.state()?;
    let Some(audio) = &state.audio else {
        return Err("The ATEM hasn't said how its sound mixer is set.".to_owned());
    };
    let mut lines = vec![format!("Sound mixer: {}.", mixer_words(audio.mixer))];
    let mut inputs = Vec::new();
    for (&input, channels) in &audio.inputs {
        let name = state.input_name(input);
        let named = if name == input.to_string() { String::new() } else { format!(" ({name})") };
        let said: Vec<String> = channels.iter().map(channel_words).collect();
        lines.push(format!("Input {input}{named}: {}.", said.join("; ")));
        inputs.push(serde_json::json!({ "input": input, "name": name, "channels": channels }));
    }
    let fill = atem.config().fill;
    let fill_sound = super::checks::fill_sound(&state, fill);
    lines.push(fill_sound.said(&state, fill));
    let data = serde_json::json!({ "mixer": audio.mixer, "inputs": inputs, "fill_sound": fill_sound });
    Ok(Reply::with(lines.join("\n"), data))
}

fn status(atem: &Atem) -> Reply {
    let config = atem.config();
    let allowed: Vec<&str> = config.allowed.on().map(Switch::word).collect();
    let allowed_line = if allowed.is_empty() {
        "Allowed to do: nothing (it only reads).".to_owned()
    } else {
        format!("Allowed to do: {}.", allowed.join(", "))
    };
    let Some(known) = atem.known() else {
        let text = match (config.address.is_empty(), config.connect) {
            (true, _) => "No ATEM is set up.",
            (false, false) => "The ATEM is off (sp atem on connects to it).",
            (false, true) => "The ATEM isn't connected.",
        };
        return Reply::with(
            format!("{text}\n{allowed_line}"),
            serde_json::json!({ "status": "off", "address": config.address, "allowed": allowed }),
        );
    };
    let mut lines = vec![format!("ATEM at {}: {}.", config.address, status_words(known.status))];
    let connected = known.status == Status::Connected;
    if connected {
        lines.extend(state_lines(atem, &known.state));
    }
    lines.push(allowed_line);
    let mut data = serde_json::json!({ "status": known.status, "address": config.address, "allowed": allowed });
    if connected {
        let wanted = atem.wanted();
        data["state"] = serde_json::to_value(&known.state).unwrap_or_default();
        data["format"] = serde_json::to_value(super::checks::format_match(&known.state)).unwrap_or_default();
        data["keyer_problems"] =
            serde_json::to_value(super::checks::keyer_check(&known.state, &wanted)).unwrap_or_default();
        data["on_air"] = serde_json::to_value(super::checks::on_air(&known.state, wanted.fill)).unwrap_or_default();
    }
    Reply::with(lines.join("\n"), data)
}

/// The format match and the keyer check, and whether our graphics are on air.
fn check(atem: &Atem) -> Result<Reply, String> {
    let format = atem.format()?;
    let problems = atem.keyer_problems()?;
    let on_air = atem.on_air()?;
    let state = atem.known().map(|known| known.state).unwrap_or_default();
    let fill_sound = atem.fill_sound()?;
    let mut lines = vec![format.said()];
    lines.extend(format.warning());
    if problems.is_empty() {
        lines.push("The keyer is right for our fill and key.".to_owned());
    }
    lines.extend(problems.iter().map(|problem| problem.said(&state, atem.config().keyer)));
    lines.push(format!("Our graphics are {}.", if on_air.is_on() { "on air" } else { "off air" }));
    lines.push(fill_sound.said(&state, atem.config().fill));
    let data =
        serde_json::json!({ "format": format, "keyer_problems": problems, "on_air": on_air, "fill_sound": fill_sound });
    Ok(Reply::with(lines.join("\n"), data))
}

/// A change to what is kept about the switcher, to its connection, or on the switcher itself,
/// found.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Change {
    /// To the address typed.
    Connect(String),
    Disconnect,
    /// The off switch, which keeps the address.
    Switch(bool),
    /// Kinds of action switched on or off.
    Allow {
        switches: Vec<Switch>,
        on: bool,
    },
    /// Where our fill and key go.
    Keyer(KeyerWanted),
    /// Something done on the switcher.
    Act(Action),
}

/// The change `atem …` asks for, or why there is none: an action on the switcher is refused here
/// too when it isn't connected, the action's switch is off, or it is the wrong moment for it.
/// Nothing is changed, sent or opened.
pub(crate) fn change_of(atem: &Atem, args: &[String]) -> Result<Change, String> {
    let word = args.get(1).map(|word| word.to_lowercase());
    let rest = &args[args.len().min(2)..];
    match word.as_deref() {
        Some("connect") => {
            let [typed] = rest else { return Err("atem connect ADDRESS".to_owned()) };
            super::address(typed)?;
            Ok(Change::Connect(typed.clone()))
        }
        Some("disconnect") => Ok(Change::Disconnect),
        Some(word @ ("on" | "off")) if rest.is_empty() => {
            let on = word == "on";
            if on && atem.config().address.is_empty() {
                return Err("No ATEM is set up: sp atem connect ADDRESS".to_owned());
            }
            Ok(Change::Switch(on))
        }
        Some("allow") => switches(rest).map(|switches| Change::Allow { switches, on: true }),
        Some("forbid") => switches(rest).map(|switches| Change::Allow { switches, on: false }),
        Some("keyer") => keyer(atem, rest).map(Change::Keyer),
        None | Some("help") => Err(USAGE.to_owned()),
        Some(_) => {
            let words: Vec<&str> = args[1..].iter().map(String::as_str).collect();
            let action = atem.action(&words)?;
            atem.may(&action)?;
            Ok(Change::Act(action))
        }
    }
}

/// Makes the change, and says what it did, and that it isn't saved when it isn't.
pub(crate) fn carry_out(atem: &mut Atem, change: Change) -> Result<Reply, String> {
    // What is done on the switcher changes no setting.
    let sets = !matches!(change, Change::Act(_));
    let mut reply = carried_out(atem, change)?;
    if let Some(why) = atem.unsaved.why().filter(|_| sets) {
        reply.not_saved(why);
    }
    Ok(reply)
}

fn carried_out(atem: &mut Atem, change: Change) -> Result<Reply, String> {
    match change {
        Change::Connect(typed) => {
            let to = atem.connect(&typed)?;
            Ok(Reply::done(format!("Connecting to the ATEM at {to}; sp atem says how it went.")))
        }
        Change::Disconnect => {
            atem.disconnect();
            Ok(Reply::done("Disconnected from the ATEM."))
        }
        Change::Switch(on) => {
            atem.switch(on)?;
            Ok(Reply::done(match on {
                true => "Connecting to the ATEM; sp atem says how it went.",
                false => "The ATEM is off: SoftPresenter connects to nothing until sp atem on. Its address is kept.",
            }))
        }
        Change::Allow { switches, on } => {
            for switch in switches {
                atem.allow(switch, on);
            }
            Ok(status(atem))
        }
        Change::Keyer(wanted) => {
            atem.set_keyer(wanted);
            Ok(status(atem))
        }
        Change::Act(action) => {
            let said = action.said();
            atem.act(action)?;
            Ok(Reply::done(format!("Sent to the ATEM: {said}.")))
        }
    }
}

/// The switches `atem allow|forbid SWITCH…|all` names.
fn switches(words: &[String]) -> Result<Vec<Switch>, String> {
    match words {
        [] => Err(USAGE.to_owned()),
        [all] if all == "all" => Ok(Switch::ALL.to_vec()),
        words => words
            .iter()
            .map(|word| {
                Switch::from_word(word).ok_or_else(|| {
                    let every: Vec<&str> = Switch::ALL.into_iter().map(Switch::word).collect();
                    format!("There is no switch named {word}. The switches: {}.", every.join(", "))
                })
            })
            .collect(),
    }
}

/// `atem keyer [N] fill INPUT key INPUT [straight]`: where our fill and key go.
fn keyer(atem: &Atem, words: &[String]) -> Result<KeyerWanted, String> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let (number, rest) = match words.split_first() {
        Some((first, rest)) if first.parse::<u8>().is_ok_and(|n| n >= 1) => {
            (first.parse::<u8>().unwrap_or(1) - 1, rest)
        }
        _ => (atem.config().keyer, &words[..]),
    };
    let (fill, key, premultiplied) = match rest {
        ["fill", fill, "key", key] => (fill, key, true),
        ["fill", fill, "key", key, "straight"] => (fill, key, false),
        _ => return Err(USAGE.to_owned()),
    };
    let input = |word: &str| word.parse::<u16>().map_err(|_| USAGE.to_owned());
    Ok(KeyerWanted { keyer: number, fill: input(fill)?, key: input(key)?, premultiplied })
}

/// Carries out `atem …` (`args[0]` is `atem`).
pub fn command(atem: &mut Atem, args: &[String]) -> Result<Reply, String> {
    let word = args.get(1).map(|word| word.to_lowercase());
    match word.as_deref() {
        None | Some("status") => Ok(status(atem)),
        Some("check") => check(atem),
        Some("audio") if args.len() == 2 => audio(atem),
        _ => change_of(atem, args).and_then(|change| carry_out(atem, change)),
    }
}
