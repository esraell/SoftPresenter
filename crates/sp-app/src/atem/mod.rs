//! Blackmagic ATEM switchers, over the network: SoftPresenter reads what the switcher is doing
//! (its video standard, program and preview, keyers, macros, streaming and recording, and how
//! each input's sound is set in its mixer), checks that it is set up for our fill and key, and,
//! where the operator switched it on, does things on it (a cut, a keyer on air, a macro, an
//! input's sound on or off). The design is in §12 of the live graphics plan and
//! `docs/superpowers/specs/2026-11-26-automation-design.md`: the connection is made once, and
//! it adds actions ([`Action`]) and triggers ([`Trigger`]) to the one engine.
//!
//! - **Our own client,** written from the open descriptions of the protocol (UDP port 9910):
//!   `wire` is the bytes, `session` the conversation, `client` the thread, `state` what the
//!   switcher says. The sound mixer's commands, classic and Fairlight, follow the layouts of the
//!   open-source atem-connection library (github.com/Sofie-Automation/sofie-atem-connection at
//!   de1156fb; the files are named in `state` and `action`).
//! - **One connection per switcher.** A switcher has only a few client slots, shared with its
//!   own software and with button panels. [`Atem`] holds at most one connection, says goodbye
//!   before making another and when it is dropped, and backs off for a long time when the
//!   switcher says it is full.
//! - **It only reads, as it comes.** Each kind of action has a switch, all off; with them off
//!   nothing but the hello, acknowledgements, the goodbye and three harmless requests can go on
//!   the wire (`action::may_send`, the one gate). It never changes the video standard, never
//!   saves the start-up state, and never touches the media pool, whatever the switches say.
//! - **The stream key is never read.** Every client is sent it in plain text; `state` looks
//!   only at the service's name.
//! - **Never a real switcher in the tests:** they talk to a pretend one on this computer
//!   (`fake`). A studio's switcher may be on air.
//!
//! The app holds it in [`crate::gear`], which connects it as the app starts, carries out
//! `sp atem …` ([`command`]) and tells pages what it is doing. The action and trigger become a
//! macro's step and a row of Keys and triggers when those are joined up.

mod action;
mod checks;
mod cli;
mod client;
#[cfg(test)]
pub(crate) mod fake;
mod session;
mod state;
#[cfg(test)]
mod tests;
mod triggers;
mod wire;

use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub use action::{Action, Switch, Switches};
pub use checks::{FillSound, FormatMatch, KeyerProblem, KeyerWanted, OnAir};
pub use cli::command;
pub(crate) use cli::{Change, carry_out, change_of};
pub use client::{Known, Log, Status};
pub use state::{AtemState, Event, MixOption};
pub use triggers::Trigger;

use crate::gear::here::{self, Elsewhere, Here};
use crate::i18n::t;
use crate::whole_file::{self, Unread, What};

/// The port a switcher listens on.
pub const PORT: u16 = 9910;

/// The file's name in the data folder.
pub const FILE: &str = "atem.json";

/// Commands SoftPresenter never sends, whatever is switched on: the media pool's locks and
/// transfers, the video standard, the start-up state, clearing or capturing media, recording a
/// macro, the stream's service and key, fade to black and the transition's handle.
#[cfg(test)]
pub(crate) const NEVER_SENT: [&[u8; 4]; 20] = [
    b"LOCK", b"PLCK", b"FTSD", b"FTSU", b"FTDa", b"FTFD", b"FTUA", b"FTAD", b"CVdM", b"SRsv", b"SRcl", b"CSTL",
    b"CMPC", b"Capt", b"MSRc", b"CRSS", b"FtbA", b"CTPs", b"CMPr", b"AiVM",
];

/// What is kept about the switcher. Nothing in it is secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// The switcher's address; empty while none is set up, and then nothing is ever sent.
    pub address: String,
    /// Connects to the address as the app starts. Off keeps the address and connects to nothing
    /// (`atem off`), until it is turned on again. Of this computer alone, and not in this file
    /// (`gear::here`).
    #[serde(skip)]
    pub connect: bool,
    /// Why the switcher is left alone at this computer, though it is set up: said in the notices.
    #[serde(skip)]
    pub elsewhere: Option<Elsewhere>,
    /// The inputs our fill and key go into, the downstream keyer that shows them (from 0), and
    /// whether the fill is premultiplied.
    pub fill: u16,
    pub key: u16,
    pub keyer: u8,
    pub premultiplied: bool,
    /// The kinds of action switched on. None, as it comes.
    pub allowed: Switches,
}

impl Default for Config {
    fn default() -> Config {
        Config {
            address: String::new(),
            connect: false,
            elsewhere: None,
            fill: 7,
            key: 8,
            keyer: 0,
            premultiplied: true,
            allowed: Switches::default(),
        }
    }
}

/// The data folder's file, for the app (none in a run with no data folder).
pub fn file() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join(FILE))
}

/// What was kept; nothing kept (or a file that can't be read) is no switcher, every switch off.
/// Whether it connects is what was switched on at `computer` (`gear::here`).
/// A file that can't be read is kept beside itself, and is the second given, for the operator to
/// be told (`whole_file`).
pub fn load(path: Option<&Path>, computer: Option<&str>) -> (Config, Option<Unread>) {
    let Some(path) = path else { return (Config::default(), None) };
    let (mut config, unread) = whole_file::read_or_default(path, What::Atem, |text| {
        serde_json::from_str::<Config>(text).map_err(|error| error.to_string())
    });
    let (here, elsewhere) = here::standing(here::load(path, computer), &config.address);
    (config.connect, config.elsewhere) = (here.connect, elsewhere);
    (config, unread)
}

/// Keeps it, and whether it is on at `computer`. The error is a sentence.
pub fn save(path: Option<&Path>, config: &Config, computer: Option<&str>) -> Result<(), String> {
    let Some(path) = path else { return Ok(()) };
    let json = serde_json::to_string_pretty(config).unwrap_or_default();
    let saved = whole_file::save_now(path, What::Atem, json.as_bytes());
    let now = Here { connect: config.connect, automations: false, address: config.address.clone() };
    let here = here::to_keep(now, config.elsewhere.as_ref());
    saved.and(here::keep(path, What::Atem, computer, &here))
}

/// The switcher's address from what was typed: an IP address, with a port after a colon if it
/// isn't the usual one. The error is a sentence.
pub fn address(typed: &str) -> Result<SocketAddr, String> {
    let typed = typed.trim();
    typed
        .parse::<SocketAddr>()
        .ok()
        .or_else(|| typed.parse::<IpAddr>().ok().map(|ip| SocketAddr::new(ip, PORT)))
        .filter(|address| address.port() != 0 && !address.ip().is_unspecified() && !address.ip().is_multicast())
        .ok_or_else(|| {
            t(
                "integrations.atem.not_an_address",
                "That isn't an ATEM's address. Type its IP address, such as 192.168.10.240.",
            )
            .to_owned()
        })
}

fn not_connected() -> String {
    t("integrations.atem.not_connected", "The ATEM isn't connected.").to_owned()
}

/// The switcher, as the app holds it: what is kept, and the one connection.
pub struct Atem {
    path: Option<PathBuf>,
    /// This computer, by which what is switched on here is kept (`gear::here`).
    computer: Option<String>,
    /// The settings file, if it was there and couldn't be read: for the notices, once.
    pub unread: Option<Unread>,
    config: Config,
    client: Option<client::Client>,
    timing: session::Timing,
    log: Log,
}

impl Atem {
    /// Reads what was kept. Connects to nothing: [`Atem::start`] does.
    pub fn new(path: Option<PathBuf>, log: Log) -> Atem {
        let computer = path.as_ref().and_then(|_| crate::mcp::this_computer());
        Atem::at(path, log, computer)
    }

    /// [`Atem::new`], at the computer named.
    pub(crate) fn at(path: Option<PathBuf>, log: Log, computer: Option<String>) -> Atem {
        let (config, unread) = load(path.as_deref(), computer.as_deref());
        Atem { path, computer, unread, config, client: None, timing: session::Timing::default(), log }
    }

    /// For the app: its data folder's file, and its log.
    pub fn for_app() -> Atem {
        Atem::new(file(), std::sync::Arc::new(|line: &str| crate::applog::event("atem", line)))
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    /// Why the switcher is left alone at this computer, though it is set up, for the notices. That
    /// nobody has switched it on here is said once, as from then on it is kept as off here; that
    /// its address was changed elsewhere, at every start until somebody here switches it on or off.
    pub fn take_elsewhere(&mut self) -> Option<Elsewhere> {
        let elsewhere = self.config.elsewhere.clone();
        if elsewhere != Some(Elsewhere::Never) {
            return elsewhere;
        }
        self.config.elsewhere = None;
        if let Some(path) = &self.path {
            let kept = here::keep(path, What::Atem, self.computer.as_deref(), &Here::default());
            if let Err(problem) = kept {
                (self.log)(&problem);
            }
        }
        elsewhere
    }

    /// Connects to the address kept, if there is one and it is on at this computer.
    pub fn start(&mut self) -> Result<(), String> {
        if self.config.address.is_empty() || !self.config.connect || self.client.is_some() {
            return Ok(());
        }
        let to = address(&self.config.address)?;
        self.open(to)
    }

    fn open(&mut self, to: SocketAddr) -> Result<(), String> {
        // The old connection says goodbye before the new one says hello.
        self.client = None;
        (self.log)(&format!("connecting to {to}"));
        let client = client::Client::start(to, self.config.allowed.clone(), self.timing, self.log.clone())
            .map_err(|error| error.to_string())?;
        self.client = Some(client);
        Ok(())
    }

    /// Connects to a switcher and keeps its address. Any connection there was is ended first.
    pub fn connect(&mut self, typed: &str) -> Result<SocketAddr, String> {
        let to = address(typed)?;
        self.config.address = to.to_string();
        self.config.connect = true;
        self.config.elsewhere = None;
        // Connected first: a file that can't be saved now leaves it connected until SoftPresenter
        // quits.
        self.open(to)?;
        save(self.path.as_deref(), &self.config, self.computer.as_deref())?;
        Ok(to)
    }

    /// The off switch: off says goodbye and connects to nothing, now and at the next start, with
    /// the address kept; on connects to it again.
    pub fn switch(&mut self, on: bool) -> Result<(), String> {
        if !on {
            self.client = None;
        }
        let changed = self.config.elsewhere.take().is_some() || self.config.connect != on;
        self.config.connect = on;
        let saved = if changed { save(self.path.as_deref(), &self.config, self.computer.as_deref()) } else { Ok(()) };
        // Connected even when it couldn't be saved: it holds until SoftPresenter quits.
        if on {
            self.start()?;
        }
        saved
    }

    /// Says goodbye and forgets the address, so nothing connects at the next start.
    pub fn disconnect(&mut self) -> Result<(), String> {
        self.client = None;
        self.config.address.clear();
        self.config.elsewhere = None;
        save(self.path.as_deref(), &self.config, self.computer.as_deref())
    }

    /// How the connection stands and what the switcher last said; `None` with no connection.
    pub fn known(&self) -> Option<Known> {
        self.client.as_ref().map(client::Client::known)
    }

    /// The switcher's state, while it is connected.
    fn state(&self) -> Result<AtemState, String> {
        self.known()
            .filter(|known| known.status == Status::Connected)
            .map(|known| known.state)
            .ok_or_else(not_connected)
    }

    /// What changed on the switcher since this was last asked, for the triggers.
    pub fn events(&self) -> Vec<Event> {
        self.client.as_ref().map(client::Client::events).unwrap_or_default()
    }

    /// Switches a kind of action on or off, and keeps it.
    pub fn allow(&mut self, switch: Switch, on: bool) -> Result<(), String> {
        self.config.allowed.set(switch, on);
        if let Some(client) = &self.client {
            client.set_switches(self.config.allowed.clone());
        }
        save(self.path.as_deref(), &self.config, self.computer.as_deref())
    }

    /// Where the fill and key go, and the keyer that shows them.
    pub fn set_keyer(&mut self, wanted: KeyerWanted) -> Result<(), String> {
        self.config.keyer = wanted.keyer;
        self.config.fill = wanted.fill;
        self.config.key = wanted.key;
        self.config.premultiplied = wanted.premultiplied;
        save(self.path.as_deref(), &self.config, self.computer.as_deref())
    }

    /// Does something on the switcher, without waiting for it: refused, with the reason, when
    /// it isn't connected, the action's switch is off, or this is the wrong moment for it.
    pub fn act(&self, action: Action) -> Result<(), String> {
        self.may(&action)?;
        match &self.client {
            Some(client) => {
                client.act(action);
                Ok(())
            }
            None => Err(not_connected()),
        }
    }

    /// Whether an action may be done now, or why not; nothing is sent.
    pub(crate) fn may(&self, action: &Action) -> Result<(), String> {
        action.refusal(&self.state()?, &self.config.allowed).map_or(Ok(()), Err)
    }

    /// Reads an action from its words (an input or a macro may be named as the switcher names
    /// it).
    pub fn action(&self, words: &[&str]) -> Result<Action, String> {
        Action::parse(words, &self.state()?)
    }

    /// The number (from 1) and the name of the macro an action runs ([`Action::macro_run_by`]).
    pub(crate) fn macro_run_by(&self, action: &Action) -> Option<(u32, String)> {
        action.macro_run_by(&self.state().ok()?)
    }

    pub fn wanted(&self) -> KeyerWanted {
        let Config { keyer, fill, key, premultiplied, .. } = self.config;
        KeyerWanted { keyer, fill, key, premultiplied }
    }

    /// Which picture format to send the switcher.
    pub fn format(&self) -> Result<FormatMatch, String> {
        Ok(checks::format_match(&self.state()?))
    }

    /// What is wrong with the keyer's setup for our fill and key; nothing when it is right.
    pub fn keyer_problems(&self) -> Result<Vec<KeyerProblem>, String> {
        Ok(checks::keyer_check(&self.state()?, &self.wanted()))
    }

    /// Whether our graphics are on air, and where.
    pub fn on_air(&self) -> Result<OnAir, String> {
        Ok(checks::on_air(&self.state()?, self.config.fill))
    }

    /// How the sound sent with our fill is set in the switcher's mixer.
    pub fn fill_sound(&self) -> Result<FillSound, String> {
        Ok(checks::fill_sound(&self.state()?, self.config.fill))
    }

    /// The actions to offer in an Add action menu now: those whose switch is on, for the
    /// inputs, keyers and macros this switcher has.
    pub fn offered_actions(&self) -> Vec<Action> {
        let Ok(state) = self.state() else { return Vec::new() };
        let mut offered = Vec::new();
        for &me in state.mix_effects.keys() {
            offered.extend([Action::Cut { me }, Action::Auto { me }]);
            offered.extend(
                state.inputs.keys().flat_map(|&input| [Action::Program { me, input }, Action::Preview { me, input }]),
            );
            for &keyer in state.mix_effects[&me].keyers.keys() {
                offered.extend([true, false].map(|on| Action::UskOnAir { me, keyer, on }));
            }
        }
        for &keyer in state.downstream_keyers.keys() {
            offered.extend([true, false].map(|on| Action::DskOnAir { keyer, on }));
            offered.push(Action::DskAuto { keyer });
            offered.extend([true, false].map(|on| Action::DskTie { keyer, on }));
        }
        offered.extend(state.macros.keys().map(|&index| Action::MacroRun { index }));
        offered.push(Action::MacroStop);
        if state.streaming.is_some() {
            offered.extend([true, false].map(|on| Action::Stream { on }));
        }
        if state.recording.is_some() {
            offered.extend([true, false].map(|on| Action::Record { on }));
        }
        if let Some(audio) = &state.audio {
            for (&input, channels) in &audio.inputs {
                let offers = MixOption::ALL.into_iter().filter(|mix| channels.iter().all(|c| c.offers.contains(mix)));
                offered.extend(offers.map(|mix| Action::AudioMix { input, mix }));
            }
        }
        offered.retain(|action| self.config.allowed.has(action.switch()));
        offered
    }

    /// The triggers to offer in Keys and triggers now, for what this switcher has.
    pub fn offered_triggers(&self) -> Vec<Trigger> {
        let Ok(state) = self.state() else { return Vec::new() };
        let mut offered = vec![Trigger::Connected, Trigger::Disconnected];
        for &me in state.mix_effects.keys() {
            offered.extend(state.inputs.keys().map(|&input| Trigger::Program { me, input }));
            for &keyer in state.mix_effects[&me].keyers.keys() {
                offered.extend([true, false].map(|on| Trigger::Usk { me, keyer, on }));
            }
        }
        for &keyer in state.downstream_keyers.keys() {
            offered.extend([true, false].map(|on| Trigger::Dsk { keyer, on }));
        }
        if state.streaming.is_some() {
            offered.extend([Trigger::StreamStarted, Trigger::StreamStopped]);
        }
        if state.recording.is_some() {
            offered.extend([Trigger::RecordingStarted, Trigger::RecordingStopped]);
        }
        offered.extend(state.macros.keys().map(|&index| Trigger::MacroStarted { index }));
        offered.push(Trigger::VideoModeChanged);
        offered
    }
}
