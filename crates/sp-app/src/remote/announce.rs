//! Being found on the network: while Remote Control listens on the network, it announces itself
//! with DNS-SD over multicast DNS (Bonjour), so a program (a button panel's module) can list this
//! computer instead of someone typing its address.
//!
//! What is announced is worked out by plain functions, so it can be checked without touching the
//! network ([`announcement`], [`txt`]); only [`Daemon::start`] opens sockets, and it is asked
//! to only in a copy started with `SOFTPRESENTER_REMOTE_ANNOUNCE=1` (off otherwise, until it has been
//! tried on real networks: [`SWITCH`]), while Remote Control is on and listens on the network:
//! never on this computer only, never in a quiet test copy. The record carries nothing secret: its version, the key's
//! fingerprint (public: every connection presents the key) and the WebSocket's path.
//!
//! The responder is kept across a restart of Remote Control that goes on announcing (a new port,
//! a new certificate, one made again): the next record is registered over the old one, of the
//! same name, in place, so lists keep the computer and nothing waits for a responder to stop and
//! another to start. The record is taken back only when announcing stops.

use std::time::Duration;

/// The kind of service a program looks for.
pub const SERVICE: &str = "_softpresenter._tcp.local.";
/// The version of the record's fields, for a program to tell a later record from this one.
const VERSION: &str = "1";
/// The WebSocket's path (`server.rs` serves it there).
const WS_PATH: &str = "/api/ws";
/// The longest a DNS label can be, in bytes.
const MAX_LABEL: usize = 63;
/// How long a responder's stop is waited for, at most.
const STOP_WAIT: Duration = Duration::from_millis(500);

/// The record's fields: the version, the key's fingerprint and the WebSocket's path.
pub fn txt(fingerprint_hex: &str) -> Vec<(&'static str, String)> {
    vec![("v", VERSION.to_owned()), ("fp", fingerprint_hex.to_owned()), ("ws", WS_PATH.to_owned())]
}

/// The switch that lets Remote Control announce itself: until the announcement has been tried on
/// real networks (the Mac's question about the local network, the Windows firewall), it runs only
/// in a copy started with `SOFTPRESENTER_REMOTE_ANNOUNCE=1`, so a copy with the phone remote on asks the
/// system nothing new, in a service or out of one.
pub const SWITCH: &str = "SOFTPRESENTER_REMOTE_ANNOUNCE";

/// Whether this copy was started with `SOFTPRESENTER_REMOTE_ANNOUNCE=1` (read once).
pub fn switched_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| crate::testing_aids::any_copy_var(SWITCH).is_some_and(|on| on.trim() == "1"))
}

/// Whether Remote Control, on, announces itself: only with its switch set ([`SWITCH`]), and only
/// when it listens on the network, so never on this computer only, and never in a quiet test copy
/// (which listens on this computer only whatever is chosen).
pub fn should_announce(switched_on: bool, quiet: bool, this_computer_only: bool) -> bool {
    switched_on && !quiet && !this_computer_only
}

/// The key's fingerprint as the record carries it, in 64 small hex figures, from the one
/// Settings shows (`AB:CD:…`, 32 pairs). `None` for anything else.
pub fn fingerprint_hex(fingerprint: &str) -> Option<String> {
    let pairs: Vec<&str> = fingerprint.split(':').collect();
    let whole =
        pairs.len() == 32 && pairs.iter().all(|pair| pair.len() == 2 && pair.bytes().all(|b| b.is_ascii_hexdigit()));
    whole.then(|| pairs.concat().to_ascii_lowercase())
}

/// The name announced: the computer's own name as Remote Control's address shows it
/// (`church-mac` of `church-mac.local`), nothing more.
pub fn instance(local_name: &str) -> Option<&str> {
    local_name.strip_suffix(".local").filter(|name| !name.is_empty() && name.len() <= MAX_LABEL)
}

/// The host the record points at: a name of the announcement's own
/// (`softpresenter-church-mac.local.`), never the computer's own name. The system's responder
/// answers for that one, and two responders answering for one name with different addresses is
/// a conflict that one of them settles by renaming itself, which could be the computer.
fn host(instance: &str) -> String {
    let label = format!("softpresenter-{instance}");
    // Cut on a character's edge (the computer's name is letters, figures and dashes anyway).
    let mut end = label.len().min(MAX_LABEL);
    while !label.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}.local.", label[..end].trim_end_matches('-'))
}

/// How Remote Control runs, as far as the announcement goes.
pub struct State<'a> {
    /// The copy was started with `SOFTPRESENTER_REMOTE_ANNOUNCE=1` ([`switched_on`]).
    pub switched_on: bool,
    /// The port the server listens on, while it is on.
    pub listening_on: Option<u16>,
    /// A quiet test copy.
    pub quiet: bool,
    /// The server running listens on this computer only.
    pub this_computer_only: bool,
    /// The computer's own name on the network (`church-mac.local`), when it has one.
    pub local_name: Option<&'a str>,
    /// The key's fingerprint, as Settings shows it.
    pub fingerprint: Option<&'a str>,
}

/// What to announce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Announcement {
    pub instance: String,
    pub port: u16,
    pub fingerprint_hex: String,
}

/// What Remote Control announces as it runs: nothing without its switch, while it is off, listens
/// on this computer only or is a quiet test copy; otherwise the computer's name, the port the server listens on
/// and the key's fingerprint. `Err` says why it can't be announced though it should be.
pub fn announcement(state: &State<'_>) -> Result<Option<Announcement>, &'static str> {
    let Some(port) = state.listening_on else { return Ok(None) };
    if !should_announce(state.switched_on, state.quiet, state.this_computer_only) {
        return Ok(None);
    }
    let name = state.local_name.and_then(instance).ok_or("this computer has no name on the network to be listed by")?;
    let key = state.fingerprint.and_then(fingerprint_hex).ok_or("the key's fingerprint could not be read")?;
    Ok(Some(Announcement { instance: name.to_owned(), port, fingerprint_hex: key }))
}

/// The record as the responder takes it. Building it touches no network.
fn service(instance: &str, port: u16, fingerprint_hex: &str) -> Result<mdns_sd::ServiceInfo, &'static str> {
    mdns_sd::ServiceInfo::new(SERVICE, instance, &host(instance), "", port, &txt(fingerprint_hex)[..])
        .map(mdns_sd::ServiceInfo::enable_addr_auto)
        .map_err(|_| "the record was refused")
}

/// What announces the record: the multicast DNS responder ([`Daemon`]), or in a test a stand-in
/// that only counts what it is asked (`Counted`).
pub trait Responder: Send {
    /// Announces the record, in place of the one this responder announced under the same name
    /// (its port and fields replaced where they are); one of another name is taken back first.
    fn announce(&mut self, record: &Announcement) -> Result<(), &'static str>;
    /// Takes the record back, with a goodbye, if one is announced. Asked, never waited for.
    fn withdraw(&mut self);
    /// Stops for good, the record taken back first, and the caller never waits: the stop is
    /// waited for on a thread of its own.
    fn stop_soon(self: Box<Self>);
    /// The same, waited for here, half a second at most: for the app's quit, which a thread of
    /// its own would race.
    fn stop_now(self: Box<Self>);
}

/// The multicast DNS responder, from its start until it is stopped (or dropped, which stops it
/// as [`Responder::stop_now`] does).
pub struct Daemon {
    /// `None` once it is stopping.
    daemon: Option<mdns_sd::ServiceDaemon>,
    /// The record announced now, by its full name.
    announced: Option<String>,
}

impl Daemon {
    /// Starts the responder, with nothing announced yet: the only place that opens its sockets.
    /// `Err` says why it couldn't, in plain words.
    pub fn start() -> Result<Daemon, &'static str> {
        // A test never announces: the computers the tests run on may be live.
        if cfg!(test) {
            panic!("a test would announce on the network");
        }
        let daemon =
            mdns_sd::ServiceDaemon::new().map_err(|_| "the port for announcing, UDP 5353, could not be opened")?;
        let started = Daemon { daemon: Some(daemon), announced: None };
        // Remote Control listens on IPv4 only (0.0.0.0): no record gives an IPv6 address, where
        // nothing would answer. Asked before any record, so none is announced with one. Refused,
        // the responder just started stops as it is dropped.
        if let Some(daemon) = &started.daemon {
            daemon.disable_interface(mdns_sd::IfKind::IPv6).map_err(|_| "the responder could not be set up")?;
        }
        Ok(started)
    }
}

impl Responder for Daemon {
    fn announce(&mut self, record: &Announcement) -> Result<(), &'static str> {
        let service = service(&record.instance, record.port, &record.fingerprint_hex)?;
        let fullname = service.get_fullname().to_owned();
        // A record of another name (the computer was renamed) never stays announced beside it.
        if self.announced.as_ref().is_some_and(|announced| *announced != fullname) {
            self.withdraw();
        }
        let daemon = self.daemon.as_ref().ok_or("the responder has stopped")?;
        daemon.register(service).map_err(|_| "the record was refused")?;
        self.announced = Some(fullname);
        Ok(())
    }

    fn withdraw(&mut self) {
        if let (Some(daemon), Some(fullname)) = (&self.daemon, self.announced.take()) {
            let _ = daemon.unregister(&fullname);
        }
    }

    fn stop_soon(mut self: Box<Self>) {
        self.withdraw();
        let Some(daemon) = self.daemon.take() else { return };
        // The stop is asked here, at once (a message to the responder's thread, which never
        // blocks), so it stops even if no thread can be started to wait for it.
        if let Ok(stopped) = daemon.shutdown() {
            let _ = std::thread::Builder::new().name("remote-announce".to_owned()).spawn(move || {
                let _ = stopped.recv_timeout(STOP_WAIT);
                drop(daemon);
            });
        }
    }

    fn stop_now(self: Box<Self>) {
        drop(self);
    }
}

impl Drop for Daemon {
    /// Takes the record back (a goodbye, so lists drop the computer now instead of when the
    /// record runs out, up to 75 minutes later), then stops the responder, waited for here: half
    /// a second at most.
    fn drop(&mut self) {
        self.withdraw();
        if let Some(daemon) = self.daemon.take()
            && let Ok(stopped) = daemon.shutdown()
        {
            let _ = stopped.recv_timeout(STOP_WAIT);
        }
    }
}

/// What a test's stand-in responders were asked, all together.
#[cfg(test)]
#[derive(Clone, Debug, Default)]
pub struct Asked {
    /// Responders started.
    pub started: usize,
    /// Each record announced, with the number of the responder it was announced on (1 for the
    /// first started).
    pub announced: Vec<(usize, Announcement)>,
    /// Records taken back.
    pub withdrawn: usize,
    /// Responders stopped without waiting, and waited for.
    pub stopped_soon: usize,
    pub stopped_now: usize,
}

/// A test's stand-in for the responder: it sends nothing, and counts what it is asked.
#[cfg(test)]
pub struct Counted {
    asked: std::sync::Arc<std::sync::Mutex<Asked>>,
    number: usize,
    announced: bool,
}

#[cfg(test)]
impl Counted {
    pub fn start(asked: &std::sync::Arc<std::sync::Mutex<Asked>>) -> Counted {
        let mut counts = asked.lock().expect("the counts");
        counts.started += 1;
        Counted { asked: asked.clone(), number: counts.started, announced: false }
    }

    fn counts(&self) -> std::sync::MutexGuard<'_, Asked> {
        self.asked.lock().expect("the counts")
    }
}

#[cfg(test)]
impl Responder for Counted {
    fn announce(&mut self, record: &Announcement) -> Result<(), &'static str> {
        let number = self.number;
        self.counts().announced.push((number, record.clone()));
        self.announced = true;
        Ok(())
    }

    fn withdraw(&mut self) {
        if std::mem::take(&mut self.announced) {
            self.counts().withdrawn += 1;
        }
    }

    fn stop_soon(mut self: Box<Self>) {
        self.withdraw();
        self.counts().stopped_soon += 1;
    }

    fn stop_now(mut self: Box<Self>) {
        self.withdraw();
        self.counts().stopped_now += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fingerprint as Settings shows it, and as the record carries it.
    const SHOWN: &str =
        "3F:A2:00:9C:3F:A2:00:9C:3F:A2:00:9C:3F:A2:00:9C:3F:A2:00:9C:3F:A2:00:9C:3F:A2:00:9C:3F:A2:00:9C";
    const CARRIED: &str = "3fa2009c3fa2009c3fa2009c3fa2009c3fa2009c3fa2009c3fa2009c3fa2009c";

    #[test]
    fn the_announcement_carries_the_version_fingerprint_and_path() {
        assert_eq!(
            txt(CARRIED),
            [("v", "1".to_owned()), ("fp", CARRIED.to_owned()), ("ws", "/api/ws".to_owned())],
            "these and nothing else: no password, code, token, user or church"
        );
        // The fingerprint Settings shows, as the record carries it: 64 small hex figures.
        assert_eq!(fingerprint_hex(SHOWN).as_deref(), Some(CARRIED));
        assert_eq!(CARRIED.len(), 64);
        for bad in
            ["", "3F:A2", &SHOWN[3..], &format!("{SHOWN}:00"), &SHOWN.replace("9C", "9G"), &SHOWN.replace(':', "")]
        {
            assert_eq!(fingerprint_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn nothing_is_announced_when_quiet_or_this_computer_only() {
        assert!(should_announce(true, false, false), "on, for the network, in a person's copy");
        assert!(!should_announce(true, false, true), "this computer only");
        assert!(!should_announce(true, true, false), "a quiet test copy");
        assert!(!should_announce(true, true, true));
    }

    #[test]
    fn nothing_is_announced_without_its_switch() {
        for (quiet, here) in [(false, false), (false, true), (true, false), (true, true)] {
            assert!(!should_announce(false, quiet, here), "quiet {quiet}, this computer only {here}");
        }
        let unswitched = State { switched_on: false, ..on_for_the_network() };
        assert_eq!(announcement(&unswitched), Ok(None));
        // Nothing to say either: not announced on purpose is no failure.
        assert_eq!(announcement(&State { local_name: None, fingerprint: None, ..unswitched }), Ok(None));
    }

    /// Remote Control as a person's copy runs it, on, for the network.
    fn on_for_the_network() -> State<'static> {
        State {
            switched_on: true,
            listening_on: Some(4316),
            quiet: false,
            this_computer_only: false,
            local_name: Some("church-mac.local"),
            fingerprint: Some(SHOWN),
        }
    }

    #[test]
    fn what_is_announced_follows_how_remote_control_runs() {
        let announced =
            Announcement { instance: "church-mac".to_owned(), port: 4316, fingerprint_hex: CARRIED.to_owned() };
        assert_eq!(announcement(&on_for_the_network()), Ok(Some(announced.clone())));
        // The port it listens on, which a new port changes.
        let moved = State { listening_on: Some(4400), ..on_for_the_network() };
        assert_eq!(announcement(&moved), Ok(Some(Announcement { port: 4400, ..announced.clone() })));
        // Off, on this computer only, or a quiet copy: nothing, whatever else is so.
        let off = State { listening_on: None, ..on_for_the_network() };
        let here = State { this_computer_only: true, ..on_for_the_network() };
        let quiet = State { quiet: true, ..on_for_the_network() };
        for state in [off, here, quiet] {
            assert_eq!(announcement(&state), Ok(None));
            assert_eq!(announcement(&State { local_name: None, fingerprint: None, ..state }), Ok(None));
        }
        // On for the network, but with no name to be announced by, or a key that can't be read:
        // said, never made up.
        assert!(announcement(&State { local_name: None, ..on_for_the_network() }).is_err());
        assert!(announcement(&State { local_name: Some("church-mac"), ..on_for_the_network() }).is_err());
        assert!(announcement(&State { fingerprint: Some("3F:A2"), ..on_for_the_network() }).is_err());
    }

    #[test]
    fn the_name_announced_is_the_computers_own_and_nothing_more() {
        assert_eq!(instance("church-mac.local"), Some("church-mac"));
        assert_eq!(instance("church-mac"), None, "not a name on the local network");
        assert_eq!(instance(".local"), None);
        assert_eq!(host("church-mac"), "softpresenter-church-mac.local.");
        // The longest name the computer can have still makes a host within a DNS label.
        let longest = "a".repeat(MAX_LABEL);
        assert_eq!(instance(&format!("{longest}.local")), Some(longest.as_str()));
        let long_host = host(&longest);
        let label = long_host.strip_suffix(".local.").expect("a .local host");
        assert!(label.len() <= MAX_LABEL && label.starts_with("softpresenter-a"), "{long_host}");
        // Cut where a dash would end it, the dash goes too.
        let dashed = format!("{}-b", "a".repeat(MAX_LABEL - "softpresenter-".len() - 1));
        assert!(!host(&dashed).contains("-."), "{}", host(&dashed));
    }

    /// Built, never registered: this touches no network.
    #[test]
    fn the_record_is_one_the_responder_takes() {
        let record = service("church-mac", 4316, CARRIED).expect("a record");
        assert_eq!(record.get_type(), SERVICE);
        assert_eq!(record.get_fullname(), "church-mac._softpresenter._tcp.local.");
        assert_eq!(record.get_hostname(), "softpresenter-church-mac.local.");
        assert_eq!(record.get_port(), 4316);
        assert!(record.is_addr_auto(), "the computer's own addresses, as they come and go");
        let fields: Vec<(String, String)> =
            record.get_properties().iter().map(|field| (field.key().to_owned(), field.val_str().to_owned())).collect();
        assert_eq!(
            fields,
            [
                ("v".to_owned(), "1".to_owned()),
                ("fp".to_owned(), CARRIED.to_owned()),
                ("ws".to_owned(), "/api/ws".to_owned())
            ]
        );
        // The longest name there can be is still a record.
        service(&"a".repeat(MAX_LABEL), 4316, CARRIED).expect("a record");
    }

    /// macOS blocks any Bonjour service the app's bundle leaves out of its list, so the
    /// announcement would never go out from the app people run.
    #[test]
    fn the_mac_bundle_lets_the_announcement_through() {
        let script = include_str!("../../../../scripts/macos-app.sh");
        let kind = SERVICE.trim_end_matches(".local.");
        assert_eq!(kind, "_softpresenter._tcp");
        assert!(script.contains(&format!("<string>{kind}</string>")), "{kind} is not in NSBonjourServices");
    }
}
