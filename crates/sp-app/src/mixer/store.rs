//! What the app keeps of the mixer, in the data folder's `mixer.json`: the desk's address, which
//! kinds of step it may send (all off until turned on), the level ceiling, how long a change made
//! on the desk is left alone by rules, the channels' names, the stereo-linked pairs, and the
//! follow rule's rows. Nothing in it is secret: the desk's MIDI connection has no password.
//!
//! Channel names and stereo links are typed here: the CQ's MIDI protocol has no way to read them
//! from the desk.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::Strip;
use super::follow::Row;
use super::guard::Switch;
use crate::gear::here::{self, Here};
use crate::whole_file::{self, Unread, What};

/// The file's name in the data folder.
pub const FILE: &str = "mixer.json";

/// Which kinds of step SoftPresenter may send. Every one is off until someone turns it on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Allow {
    pub mutes: bool,
    pub levels: bool,
    pub pan: bool,
    pub soft_keys: bool,
    pub scenes: bool,
    /// Rules and macros may also change outputs, mute groups and DCAs (never Main LR).
    pub masters: bool,
}

impl Allow {
    pub fn allows(self, switch: Switch) -> bool {
        match switch {
            Switch::Mutes => self.mutes,
            Switch::Levels => self.levels,
            Switch::Pan => self.pan,
            Switch::SoftKeys => self.soft_keys,
            Switch::Scenes => self.scenes,
        }
    }

    /// Sets the switch a word names (`mutes`, `levels`, `pan`, `softkeys`, `scenes`, `masters`);
    /// false for no such switch.
    pub fn set(&mut self, word: &str, on: bool) -> bool {
        let switch = match word.to_ascii_lowercase().as_str() {
            "mutes" | "mute" => &mut self.mutes,
            "levels" | "level" => &mut self.levels,
            "pan" | "pans" => &mut self.pan,
            "softkeys" | "softkey" | "soft_keys" => &mut self.soft_keys,
            "scenes" | "scene" => &mut self.scenes,
            "masters" => &mut self.masters,
            _ => return false,
        };
        *switch = on;
        true
    }
}

/// What is kept about the mixer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Which desk: `cq`.
    pub model: String,
    /// Its address on the studio's network, as typed (an IP address, or a `.local` name). Each
    /// computer goes by its own once it has one (`gear::here`); this file has the last one saved.
    pub address: String,
    pub port: u16,
    /// Connects as the app starts, until someone disconnects. Of this computer alone, as
    /// `automations` is: neither is in this file (`gear::here`).
    #[serde(skip)]
    pub connect: bool,
    pub allow: Allow,
    /// The highest level sent, in dB.
    pub ceiling_db: f32,
    /// How long a value changed on the desk is left alone by rules, in seconds (0: rules win).
    pub desk_wins_seconds: u64,
    /// The channels' names, as typed.
    pub names: BTreeMap<Strip, String>,
    /// The stereo-linked pairs, each by its first strip (`ch7` for ch7+8, `out1` for out1+2). The
    /// desk answers and takes steps for the first only; a step for the second goes to it.
    pub links: Vec<Strip>,
    /// The follow rule's rows.
    pub follow: Vec<Row>,
    /// Mixer automations (the follow rule, and steps of macros and slides) were left on: they are
    /// on again as the app starts. Off until someone turns them on.
    #[serde(skip)]
    pub automations: bool,
    /// The mixer is set up with this library and nobody has switched it on or off at this computer:
    /// it is left alone, and the notices say so.
    #[serde(skip)]
    pub never_here: bool,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            model: "cq".to_owned(),
            address: String::new(),
            port: super::cq::PORT,
            connect: false,
            allow: Allow::default(),
            ceiling_db: 0.0,
            desk_wins_seconds: 10,
            names: BTreeMap::new(),
            links: Vec::new(),
            follow: Vec::new(),
            automations: false,
            never_here: false,
        }
    }
}

impl Settings {
    /// Puts values no desk should be sent back in range: a ceiling that isn't a number, or is
    /// above the desk's +10 dB, becomes 0 dB; a port of 0 the desk's own.
    fn fit(mut self) -> Settings {
        if !self.ceiling_db.is_finite() || self.ceiling_db > 10.0 {
            self.ceiling_db = 0.0;
        }
        self.ceiling_db = self.ceiling_db.max(-89.0);
        if self.port == 0 {
            self.port = super::cq::PORT;
        }
        self.desk_wins_seconds = self.desk_wins_seconds.min(600);
        // Only the first of a pair of inputs or outputs, each once.
        self.links.retain(|strip| strip.pair().is_some_and(|(first, _)| first == *strip));
        self.links.sort();
        self.links.dedup();
        self
    }

    /// The address as its page shows it, and as it can be typed back: with the port when that isn't
    /// the desk's own, so that a changed one is seen.
    pub fn address_shown(&self) -> String {
        if self.port == super::cq::PORT { self.address.clone() } else { self.where_to() }
    }

    /// The address and port, as `sp mixer connect` takes them; empty while no mixer is set up.
    pub fn where_to(&self) -> String {
        match (self.address.is_empty(), self.address.contains(':')) {
            (true, _) => String::new(),
            (_, true) => format!("[{}]:{}", self.address, self.port),
            (_, false) => format!("{}:{}", self.address, self.port),
        }
    }
}

/// The data folder's file, for the app (none in a run with no data folder).
pub fn file() -> Option<PathBuf> {
    crate::bible_store::data_dir().map(|dir| dir.join(FILE))
}

/// What was kept. Nothing kept, or a file that can't be read, is the default: not connecting, and
/// nothing allowed. Its address, whether it connects and whether its rules act are `computer`'s
/// (`gear::here`). A file that can't be read is kept beside itself, and is the second given, for
/// the operator to be told (`whole_file`).
pub fn load(path: Option<&Path>, computer: Option<&str>) -> (Settings, Option<Unread>) {
    let Some(path) = path else { return (Settings::default(), None) };
    let (settings, unread) = whole_file::read_or_default(path, What::Mixer, |text| {
        serde_json::from_str::<Settings>(text).map_err(|error| error.to_string())
    });
    let mut settings = settings.fit();
    let (here, never_here) = here::standing(here::load(path, computer), &settings.where_to());
    (settings.connect, settings.automations) = (here.connect, here.automations);
    match address(&here.address) {
        Ok((host, port)) => (settings.address, settings.port) = (host, port.unwrap_or(super::cq::PORT)),
        // Its own can't be read: never another room's in its place.
        Err(_) if !here.address.is_empty() => (settings.connect, settings.automations) = (false, false),
        Err(_) => {}
    }
    settings.never_here = never_here;
    (settings, unread)
}

/// Keeps the settings, and what is switched on at `computer`. The error is a sentence.
pub fn save(path: Option<&Path>, settings: &Settings, computer: Option<&str>) -> Result<(), String> {
    let Some(path) = path else { return Ok(()) };
    let json = serde_json::to_string_pretty(settings).unwrap_or_default();
    let saved = whole_file::save_now(path, What::Mixer, json.as_bytes());
    let now = Here { connect: settings.connect, automations: settings.automations, address: settings.where_to() };
    saved.and(here::keep(path, What::Mixer, computer, &here::own(now, path, computer)))
}

/// Whether an address is on the studio's own network: a private, loopback or link-local one.
/// The desk's control has no password and isn't encrypted, so nothing else is ever connected to.
pub fn local(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ip.is_private() || ip.is_loopback() || ip.is_link_local(),
        IpAddr::V6(ip) => {
            let first = ip.segments()[0];
            ip.is_loopback() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
    }
}

/// The host and port typed (`192.168.1.20`, `192.168.1.20:51325`, `cq18t.local`,
/// `[fd00::20]:51325`): an IP address on the studio's network, or a name only the local network
/// answers (`….local`, `localhost`). The error is a sentence.
pub fn address(typed: &str) -> Result<(String, Option<u16>), String> {
    let not = || {
        crate::i18n::t(
            "integrations.mixer.not_an_address",
            "That isn't a mixer address on this network: type its IP address, such as 192.168.1.20, as the mixer's network settings show it.",
        )
        .to_owned()
    };
    let typed = typed.trim();
    if typed.is_empty() || typed.len() > 255 || typed.contains(['/', '@', ' ']) {
        return Err(not());
    }
    let (host, port) = if let Some(inside) = typed.strip_prefix('[') {
        let (host, after) = inside.split_once(']').ok_or_else(not)?;
        match after {
            "" => (host.to_owned(), None),
            _ => (host.to_owned(), Some(after.strip_prefix(':').ok_or_else(not)?)),
        }
    } else if typed.matches(':').count() == 1 {
        let (host, port) = typed.split_once(':').ok_or_else(not)?;
        (host.to_owned(), Some(port))
    } else {
        (typed.to_owned(), None)
    };
    let port = match port {
        None => None,
        Some(port) => Some(port.parse::<u16>().ok().filter(|port| *port > 0).ok_or_else(not)?),
    };
    let host = host.to_ascii_lowercase();
    let fits = match host.parse::<IpAddr>() {
        Ok(ip) => local(ip),
        Err(_) => {
            (host == "localhost" || host.ends_with(".local"))
                && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        }
    };
    match fits {
        true => Ok((host, port)),
        false => Err(not()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_allowed_by_default_or_from_a_half_empty_file() {
        let settings = Settings::default();
        assert_eq!(settings.allow, Allow::default());
        assert!(!settings.connect);
        assert!(!settings.automations && settings.follow.is_empty());
        assert_eq!(settings.port, 51325);
        let half: Settings =
            serde_json::from_str(r#"{"address": "192.168.1.20", "allow": {"mutes": true}}"#).expect("read");
        assert!(half.allow.mutes);
        assert!(
            !half.allow.levels && !half.allow.scenes && !half.allow.soft_keys && !half.allow.masters && !half.allow.pan
        );
        assert_eq!(half.ceiling_db, 0.0);
    }

    #[test]
    fn a_file_that_cant_be_read_allows_nothing() {
        let dir = std::env::temp_dir().join(format!("sp-mixer-store-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("dir");
        let path = dir.join(FILE);
        std::fs::write(&path, "{ not json").expect("write");
        let (settings, unread) = load(Some(&path), None);
        assert_eq!(settings, Settings::default());
        assert!(unread.is_some_and(|unread| unread.kept.is_ok()), "kept beside itself, and told");
        std::fs::write(&path, r#"{"ceiling_db": 40.0, "port": 0}"#).expect("write");
        let fitted = load(Some(&path), None).0;
        assert_eq!((fitted.ceiling_db, fitted.port), (0.0, 51325), "a ceiling above +10 dB isn't kept");
        let mut settings = Settings { address: "192.168.1.20".to_owned(), ..Settings::default() };
        settings.allow.mutes = true;
        settings.names.insert(Strip::Input(1), "Pastor".to_owned());
        save(Some(&path), &settings, Some("here")).expect("save");
        assert_eq!(load(Some(&path), Some("here")), (settings, None));
        let text = std::fs::read_to_string(&path).expect("read");
        assert!(text.contains("\"ch1\": \"Pastor\""), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Channel names, camera rows and the address typed over an afternoon aren't lost to one
    /// start that couldn't read them.
    #[test]
    fn a_damaged_file_is_kept_aside_told_and_never_saved_over() {
        let mut settings = Settings { address: "192.168.1.20".to_owned(), ..Settings::default() };
        settings.names.insert(Strip::Input(1), "Pastor".to_owned());
        let good = serde_json::to_vec_pretty(&settings).expect("json");
        whole_file::tests::check_loader(
            FILE,
            What::Mixer,
            &good,
            |path| load(Some(path), None).1,
            |path| save(Some(path), &Settings::default(), None).expect("saved"),
        );
    }

    #[test]
    fn only_addresses_on_the_studios_network() {
        assert_eq!(address("192.168.1.20"), Ok(("192.168.1.20".to_owned(), None)));
        assert_eq!(address(" 10.0.0.7:51325 "), Ok(("10.0.0.7".to_owned(), Some(51325))));
        assert_eq!(address("CQ18T.local"), Ok(("cq18t.local".to_owned(), None)));
        assert_eq!(address("[fd00::20]:51325"), Ok(("fd00::20".to_owned(), Some(51325))));
        assert_eq!(address("127.0.0.1:4000"), Ok(("127.0.0.1".to_owned(), Some(4000))));
        assert_eq!(address("169.254.3.4"), Ok(("169.254.3.4".to_owned(), None)));
        for wrong in [
            "",
            "8.8.8.8",
            "mixer.example.com",
            "192.168.1.20:0",
            "192.168.1.20:x",
            "http://192.168.1.20",
            "a@b.local",
            "[fd00::20",
            "2001:db8::1",
        ] {
            assert!(address(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn switches_by_their_words() {
        let mut allow = Allow::default();
        assert!(allow.set("Mutes", true) && allow.mutes);
        assert!(allow.set("softkeys", true) && allow.soft_keys);
        assert!(allow.set("masters", true) && allow.masters);
        assert!(allow.set("mutes", false) && !allow.mutes);
        assert!(!allow.set("everything", true));
    }
}
