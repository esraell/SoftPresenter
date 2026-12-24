//! SoftPresenter Room's waiting screen: what a room's TV shows while nothing is on it, in a copy
//! that runs its screens only (`screens_only`). The picture itself is `sp_render::Waiting`, a
//! scene the screens' own painter draws; this says which of its screens is shown and in what
//! words, and keeps the screens' thread told.
//!
//! - **Only a screens-only copy** is ever sent one ([`Kept::look`]): on a desk's computer an empty
//!   screen stays black, whatever Remote Control does. The screens' thread shows it only on an
//!   audience screen, and only while nothing is on the screens (`output::ScreenLayers`).
//! - **Ready**: Remote Control listens on the network and a room code is drawn (`sp remote room
//!   open`): the address a phone opens to join, as a QR code. The address is https with the
//!   certificate made on this computer, which a phone's browser warns about, so the line about
//!   that is shown with it ([`browser_warns`], the one place that says so).
//! - **Phone control is off**: Remote Control is off, listens on this computer only, or no
//!   room code is drawn.
//! - **No network**: Remote Control is on, but the computer has no address a phone could reach.
//! - **Attaching** to a main computer isn't built yet: its screen is drawn only for a testing
//!   aid's six figures.
//! - **Over what is showing** (prototype): once the room phone's hold has lapsed, a new phone
//!   may join over what the screens show, so while one is remembered a screen showing something
//!   has the Ready screen's code small in its corner, over everything ([`with_corner`],
//!   `sp_render::Waiting::corner_scene`). It goes when a phone holds the room again.
//!
//! A room code works once and the next one is drawn as a phone joins, and nothing says that the
//! network gave the computer an address, or another one. So the state is looked at every second
//! ([`Kept::look`]): a look reads what Remote Control already knows, and the address on the
//! network every five seconds. While all of that is as it was, nothing is made or sent.

use std::net::IpAddr;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use sp_render::{WAITING_MODULES, Waiting, WaitingCode, WaitingCorner, WaitingState, WaitingWords};

use crate::i18n::t;
use crate::remote::RoomDoor;

/// The most letters a room's name has (`sp settings set room_name=…`).
pub(crate) const NAME_MOST: usize = 40;

/// How often a screens-only copy looks at what its waiting screen should say.
const LOOK_AGAIN: Duration = Duration::from_secs(1);

/// How often it looks for the computer's address on the network, which opens a socket.
const NETWORK_AGAIN: Duration = Duration::from_secs(5);

/// How many times a waiting screen the screens' thread dropped is sent again: once. The thread
/// stops drawing for good at its third panic with nothing on screen within a minute, so a
/// waiting screen whose own picture were the fault must not be what brings the third.
const DROPS_MOST: u32 = 1;

/// Whether a phone's browser warns about the page at the address to join: it does for https to
/// an address in figures or a `.local` name, which Remote Control serves with a certificate made
/// on this computer that no phone knows. The Ready screen then has the line that says to go on.
/// Any other name is the box's public name, which the join address holds only while a
/// certificate a phone trusts is held for it ([`crate::remote::Remote::uses_public_name`]), so
/// no warning comes.
fn browser_warns(address: &str) -> bool {
    let Some(rest) = address.strip_prefix("https://") else {
        return false;
    };
    let authority = rest.split('/').next().unwrap_or("");
    if authority.starts_with('[') {
        return true;
    }
    let host = authority.rsplit_once(':').map_or(authority, |(host, _)| host);
    host.parse::<std::net::IpAddr>().is_ok() || host.ends_with(".local")
}

/// A room's name as it is kept: without control characters or space around it. `Err` for one of
/// more than [`NAME_MOST`] letters.
pub(crate) fn name_typed(typed: &str) -> Result<String, String> {
    let name: String = typed.chars().filter(|c| !c.is_control()).collect();
    let name = name.trim().to_owned();
    if name.chars().count() > NAME_MOST {
        return Err(format!("A room's name is at most {NAME_MOST} letters."));
    }
    Ok(name)
}

/// The name the waiting screen shows: the one set, or until one is, the computer's own.
pub(crate) fn name_shown(set: &str) -> String {
    static COMPUTER: OnceLock<Option<String>> = OnceLock::new();
    let set = set.trim();
    if !set.is_empty() {
        return set.chars().take(NAME_MOST).collect();
    }
    COMPUTER
        .get_or_init(crate::mirror::computer_name)
        .as_deref()
        .map_or_else(|| "SoftPresenter Room".to_owned(), |name| name.chars().take(NAME_MOST).collect())
}

/// The QR code of an address: its bytes at error-correction level M, in the smallest version
/// that holds them. `None` for an address too long for any code.
pub(crate) fn code_of(address: &str) -> Option<WaitingCode> {
    use qrcodegen::{QrCode, QrCodeEcc, QrSegment, Version};
    let segments = QrSegment::make_segments(address);
    let code =
        QrCode::encode_segments_advanced(&segments, QrCodeEcc::Medium, Version::MIN, Version::MAX, None, false).ok()?;
    let modules = usize::try_from(code.size()).ok()?;
    let dark = (0..code.size()).flat_map(|y| (0..code.size()).map(move |x| (x, y))).map(|(x, y)| code.get_module(x, y));
    WaitingCode::new(modules, dark.collect())
}

/// Six figures as the attaching screen shows them: three and three ("482 917"). `None` for
/// anything else.
fn figures_shown(typed: &str) -> Option<String> {
    let typed = typed.trim();
    (typed.len() == 6 && typed.bytes().all(|b| b.is_ascii_digit())).then(|| format!("{} {}", &typed[..3], &typed[3..]))
}

/// What the waiting screen is to be.
#[derive(Debug, PartialEq)]
pub(crate) enum Wanted {
    /// No waiting screen: this copy isn't screens-only, and its empty screens are black.
    Nothing,
    /// As it is: a phone is joining this moment, and the next code isn't drawn yet.
    Keep,
    Show(WaitingWords),
}

/// What the waiting screen is to be, in the language the app speaks now: in a copy that runs
/// its screens only (`screens_only`), from where Remote Control stands (`door`), the six
/// figures of an attaching (`attach`), the room's name and the modules of the code last shown.
#[cfg(test)]
pub(crate) fn wanted(
    screens_only: bool,
    door: &RoomDoor,
    attach: Option<&str>,
    name: &str,
    last_modules: usize,
) -> Wanted {
    wanted_with(screens_only, door, attach, name, last_modules, code_of)
}

/// As `wanted`, with the code of an address made by `code_of` ([`Kept`] keeps the last one).
fn wanted_with(
    screens_only: bool,
    door: &RoomDoor,
    attach: Option<&str>,
    name: &str,
    last_modules: usize,
    code_of: impl FnOnce(&str) -> Option<WaitingCode>,
) -> Wanted {
    if !screens_only {
        return Wanted::Nothing;
    }
    let notice =
        |headline: &str, line: &str| WaitingState::Notice { headline: headline.to_owned(), line: line.to_owned() };
    let off =
        || notice(t("room.tv.off", "Phone control is off"), t("room.tv.off_line", "Ask the admin to turn it on."));
    let state = match (attach.and_then(figures_shown), door) {
        (Some(figures), _) => WaitingState::Attaching {
            line: t("room.tv.attach", "To connect this room, type this code at the main computer.").to_owned(),
            caption: t("room.tv.code", "Code").to_owned(),
            figures,
            expiry: t("room.tv.expiry", "The code works for 2 minutes.").to_owned(),
        },
        (None, RoomDoor::Off | RoomDoor::HereOnly | RoomDoor::Closed) => off(),
        (None, RoomDoor::NoAddress) => notice(
            t("room.tv.no_network", "No network"),
            t("room.tv.no_network_line", "Check the network connection on the box behind this screen."),
        ),
        (None, RoomDoor::InUse) => return Wanted::Keep,
        (None, RoomDoor::Open(address)) => match code_of(address) {
            Some(code) => WaitingState::Ready {
                code,
                what_to_do: t("room.tv.scan", "Scan to run this screen").to_owned(),
                address: address.clone(),
                wifi: t("room.tv.wifi", "Your phone must be on the church Wi-Fi.").to_owned(),
                warning: browser_warns(address).then(|| {
                    t(
                        "room.tv.warning",
                        "If your phone says the page is not private, choose to continue. That is expected here.",
                    )
                    .to_owned()
                }),
            },
            // An address no code holds can't be scanned: as with no code drawn.
            None => off(),
        },
    };
    // A code shown says itself how many modules it has: `last_modules` is for the screens
    // without one.
    let last_modules = match &state {
        WaitingState::Ready { code, .. } => code.modules(),
        _ => last_modules,
    };
    let lamp = match (&state, door) {
        (WaitingState::Ready { .. }, _) => t("room.tv.lamp_ready", "Ready"),
        (WaitingState::Attaching { .. }, _) => t("room.tv.lamp_connecting", "Connecting"),
        (WaitingState::Notice { .. }, RoomDoor::NoAddress) => t("room.tv.lamp_no_network", "No network"),
        (WaitingState::Notice { .. }, _) => t("room.tv.lamp_off", "Off"),
    };
    Wanted::Show(WaitingWords { name: name.to_owned(), lamp: lamp.to_owned(), state, last_modules, corner: None })
}

/// The room's code as it is typed, from the address a phone opens to join ("K7M2-Q9XW" from
/// `…/join/K7M2-Q9XW`), or nothing.
fn code_typed(address: &str) -> String {
    address.rsplit_once("/join/").map_or_else(String::new, |(_, code)| code.to_owned())
}

/// The waiting screen's words with those of the corner card, which a screen showing something
/// has while a phone may join over it: a room phone is remembered and its hold has lapsed (no
/// screen is sent while a phone holds the room), or what shows is the last picture of a main
/// computer that has gone; and there is a code to scan. With neither
/// (the box run with the password, say), a screen showing something shows nothing of the room.
fn with_corner(mut words: WaitingWords, over: bool) -> WaitingWords {
    if let (true, WaitingState::Ready { address, .. }) = (over, &words.state) {
        words.corner = Some(Box::new(WaitingCorner {
            line: t("room.tv.corner", "Scan to run the screens").to_owned(),
            code: code_typed(address),
        }));
    }
    words
}

/// Who holds the room: its empty screens are black for them, with no waiting screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Holder {
    /// A room phone (`Remote::room_hold`), until it leaves or has been away long enough.
    Phone,
    /// The main computer: it is connected, or its link was lost a short while ago with its
    /// picture still on the screens (`room::follow`).
    Main,
}

impl Holder {
    /// The log's line as the waiting screen is taken off for them.
    fn taken_off(self) -> &'static str {
        match self {
            Holder::Phone => "The waiting screen is off: a phone holds the room.",
            Holder::Main => "The waiting screen is off: the main computer holds the room.",
        }
    }
}

/// All the waiting screen is made from. While it is the same, nothing is made again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Seen {
    pub(crate) door: RoomDoor,
    /// Who holds the room, if anyone ([`Holder`]).
    pub(crate) held: Option<Holder>,
    /// A room phone is remembered (`Remote::room_phone`): once its hold has lapsed, a new phone
    /// may join over what the screens show, and a screen showing something has the code in its
    /// corner ([`with_corner`]).
    /// So it is while the box still shows the last picture of a main computer that has gone.
    pub(crate) over: bool,
    /// The testing aid's figures (`SOFTPRESENTER_ROOM_ATTACH`).
    pub(crate) attach: Option<String>,
    pub(crate) name: String,
    pub(crate) language: crate::i18n::Language,
}

/// What the app keeps of its waiting screen.
#[derive(Default)]
pub(crate) struct Kept {
    /// The words the screens' thread was last sent.
    sent: Option<WaitingWords>,
    /// What they were made from: while a look sees the same, it makes and sends nothing.
    seen: Option<Seen>,
    /// How many modules across the code last shown was.
    last_modules: Option<usize>,
    /// The last address a code was made for, and its code: a code is worked out once.
    code: Option<(String, Option<WaitingCode>)>,
    /// When the state was last looked at: it isn't again before [`LOOK_AGAIN`] has passed,
    /// however often the app's loop turns (every frame, while a video plays).
    looked: Option<Instant>,
    /// The computer's address on the network, and when it was looked for (which opens a
    /// socket): again after [`NETWORK_AGAIN`].
    network: Option<(Instant, Option<IpAddr>)>,
    /// How many times the screens' thread had dropped the waiting screen at the last look
    /// (`Output::waiting_dropped`).
    dropped: u32,
    /// Who the waiting screen was last taken off for, as the log said.
    taken_off_for: Option<Holder>,
}

/// What a look at the waiting screen has to hand: each is asked only when it is needed.
pub(crate) struct Look<Lan, See, Send> {
    /// The computer's address on the network (`remote::lan_address`).
    pub(crate) lan: Lan,
    /// All the screen is made from, given that address.
    pub(crate) see: See,
    /// Sends the screens' thread a new waiting screen, and says whether it went.
    pub(crate) send: Send,
}

impl Kept {
    /// Keeps a waiting screen as [`wanted`] says, sending the screens' thread a new one when
    /// what it is made from has changed (a new room code, another language or name, Remote
    /// Control switched, the network come or gone), and says when to look again.
    ///
    /// Nothing, ever, in a copy with a window of its own (`screens_only` false): nothing is
    /// asked, nothing is sent, and its loop is never woken for this.
    ///
    /// `dropped` is how many times the screens' thread has dropped the waiting screen because
    /// it panicked with nothing else on screen: it is sent again the first time
    /// ([`DROPS_MOST`]), so that a fault somewhere else doesn't leave the TV black for good;
    /// after that it is left off, in case its own picture is the fault, and slides go on being
    /// shown.
    pub(crate) fn look<Lan, See, Send>(
        &mut self,
        screens_only: bool,
        now: Instant,
        dropped: u32,
        look: Look<Lan, See, Send>,
    ) -> Option<Instant>
    where
        Lan: FnOnce() -> Option<IpAddr>,
        See: FnOnce(Option<IpAddr>) -> Seen,
        Send: FnOnce(Option<&WaitingWords>) -> bool,
    {
        if !screens_only {
            return None;
        }
        if let Some(due) = self.looked.map(|looked| looked + LOOK_AGAIN)
            && now < due
        {
            return Some(due);
        }
        self.looked = Some(now);
        let again = Some(now + LOOK_AGAIN);
        if dropped != self.dropped {
            self.dropped = dropped;
            if dropped <= DROPS_MOST {
                (self.sent, self.seen) = (None, None);
            } else {
                crate::applog::problem(
                    "room",
                    "The waiting screen is left off: the screens could not draw with it on, more than once.",
                );
            }
        }
        if self.dropped > DROPS_MOST {
            return again;
        }
        let lan = match self.network {
            Some((at, lan)) if now < at + NETWORK_AGAIN => lan,
            _ => {
                let lan = (look.lan)();
                self.network = Some((now, lan));
                lan
            }
        };
        let seen = (look.see)(lan);
        if self.seen.as_ref() == Some(&seen) {
            return again;
        }
        // Held by a phone or the main computer: the empty screens are black. The waiting screen
        // is taken off once, and comes back by the same road as ever when the hold ends.
        if let Some(holder) = seen.held {
            if self.sent.is_some() {
                if !(look.send)(None) {
                    return again;
                }
                crate::applog::event("room", holder.taken_off());
                self.taken_off_for = Some(holder);
                self.sent = None;
            }
            self.seen = Some(seen);
            return again;
        }
        let code = &mut self.code;
        let code_of = |address: &str| {
            if code.as_ref().is_none_or(|(have, _)| have != address) {
                *code = Some((address.to_owned(), code_of(address)));
            }
            code.as_ref().and_then(|(_, code)| code.clone())
        };
        let last_modules = self.last_modules.unwrap_or(WAITING_MODULES);
        let wanted = crate::i18n::with_language(seen.language, || {
            match wanted_with(screens_only, &seen.door, seen.attach.as_deref(), &seen.name, last_modules, code_of) {
                Wanted::Show(words) => Wanted::Show(with_corner(words, seen.over)),
                other => other,
            }
        });
        match wanted {
            Wanted::Nothing => return None,
            // Looked at again next time: what was seen is not kept.
            Wanted::Keep => return again,
            Wanted::Show(words) if self.sent.as_ref() == Some(&words) => {}
            Wanted::Show(words) => {
                let corner = if words.corner.is_some() { ", and in a corner over what the screens show" } else { "" };
                crate::applog::event("room", &format!("The waiting screen: {}{corner}.", state_said(&words.state)));
                if !(look.send)(Some(&words)) {
                    return again;
                }
                self.last_modules = Some(words.last_modules);
                self.sent = Some(words);
            }
        }
        self.seen = Some(seen);
        again
    }
}

impl crate::App {
    /// Keeps a screens-only copy's waiting screen ([`Kept::look`]), and says when to look
    /// again. Nothing, ever, in a copy with a window of its own.
    pub(crate) fn sync_room_screen(&mut self) -> Option<Instant> {
        let screens_only = crate::screens_only::on();
        // (Not started yet, or closing: looked at again, in a screens-only copy.)
        let later = || screens_only.then(|| Instant::now() + LOOK_AGAIN);
        let Some(running) = self.running.as_ref() else { return later() };
        let Some(output) = running.output.as_ref() else { return later() };
        let remote = &self.remote;
        let look = Look {
            lan: crate::remote::lan_address,
            see: |lan| {
                // A phone that holds the room leaves no code drawn; with none holding it, a
                // box that runs its screens only draws its own, so its TV always has one to
                // scan (after a start, and when a hold ends).
                // A box that follows a main desk is held by it the same way, while the main is
                // connected and for a time once its link is lost without a word
                // (`Follower::holds`); once it has quit or let go, the code is in a corner over
                // its last picture. One whose main is connected while an admin's command has the
                // box's own show on the screens is held too: no new phone joins while the main
                // is in control, as the leaving card says ("use the room's code once it is back
                // on the screen"). A poisoned lock counts as connected (`Remote::main_connected`).
                let now = Instant::now();
                let held = if remote.main_connected() || (output.following() && remote.main_holds(now)) {
                    Some(Holder::Main)
                } else {
                    remote.room_hold(now).map(|_| Holder::Phone)
                };
                if held.is_some() {
                    remote.close_room();
                } else if remote.room_door(lan) == RoomDoor::Closed {
                    let _ = remote.open_room();
                }
                Seen {
                    // What the door is doesn't matter while the room is held.
                    door: if held.is_some() { RoomDoor::Closed } else { remote.room_door(lan) },
                    held,
                    over: remote.room_phone().is_some() || output.following(),
                    // Testing aid: SOFTPRESENTER_ROOM_ATTACH=<six figures> has a screens-only test
                    // copy's waiting screen show them as the code to type at a main computer, which
                    // nothing else shows until attaching is built.
                    attach: crate::testing_aids::var("SOFTPRESENTER_ROOM_ATTACH"),
                    name: name_shown(&running.home_state.room_name),
                    language: crate::i18n::current(),
                }
            },
            send: |words: Option<&WaitingWords>| {
                let waiting = words.map(|words| Arc::new(Waiting::new(words.clone())));
                output.send(crate::output::OutputMsg::Waiting(waiting))
            },
        };
        self.room_screen.look(screens_only, Instant::now(), output.waiting_dropped(), look)
    }
}

/// A waiting screen's state for the log: never the address, which holds the room's code.
fn state_said(state: &WaitingState) -> &'static str {
    match state {
        WaitingState::Ready { warning: Some(_), .. } => {
            "ready, a code to scan (with the line about the browser's warning)"
        }
        WaitingState::Ready { .. } => "ready, a code to scan",
        WaitingState::Attaching { .. } => "attaching (a testing aid's figures)",
        WaitingState::Notice { .. } => "no phone can join (phone control is off, or there is no network)",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};

    fn open(address: &str) -> RoomDoor {
        RoomDoor::Open(address.to_owned())
    }

    #[test]
    fn the_warning_line_is_for_addresses_phones_dont_trust_not_the_boxs_public_name() {
        assert!(browser_warns("https://192.168.1.50:4316/join/K7M2-Q9XW"));
        assert!(browser_warns("https://192.168.1.50/join/K7M2-Q9XW"));
        assert!(browser_warns("https://[fe80::1]:4316/join/K7M2-Q9XW"));
        assert!(browser_warns("https://church-mac.local:4316/join/K7M2-Q9XW"));
        assert!(!browser_warns("https://xu3bkf.r.softpresenter.com/join/K7M2-Q9XW"));
        assert!(!browser_warns("https://xu3bkf.roomsp.app:4316/join/K7M2-Q9XW"));
        assert!(!browser_warns("http://192.168.1.50/join/K7M2-Q9XW"));
    }

    fn shown(door: &RoomDoor, attach: Option<&str>) -> WaitingWords {
        match with_language(Language::English, || wanted(true, door, attach, "Fellowship Hall", WAITING_MODULES)) {
            Wanted::Show(words) => words,
            other => panic!("a screen, not {other:?}"),
        }
    }

    /// The live-safety rule: an empty screen of a copy with a window of its own is black,
    /// whatever Remote Control does. Only a screens-only copy has a waiting screen.
    #[test]
    fn only_a_screens_only_copy_has_a_waiting_screen() {
        let address = "https://192.168.1.20:4316/join/K7M2-Q9XW";
        for door in
            [RoomDoor::Off, RoomDoor::HereOnly, RoomDoor::NoAddress, RoomDoor::Closed, RoomDoor::InUse, open(address)]
        {
            assert_eq!(wanted(false, &door, None, "Hall", WAITING_MODULES), Wanted::Nothing, "{door:?}");
            assert_eq!(wanted(false, &door, Some("482917"), "Hall", WAITING_MODULES), Wanted::Nothing, "{door:?}");
            assert_ne!(wanted(true, &door, Some("482917"), "Hall", WAITING_MODULES), Wanted::Nothing, "{door:?}");
        }
    }

    /// A long one: its code is a version 4 code, not the version 3 one a screen starts from.
    const ADDRESS: &str = "https://192.168.100.200:14316/join/K7M2-Q9XW";

    fn seen(door: RoomDoor) -> Seen {
        Seen { door, held: None, over: false, attach: None, name: "Hall".to_owned(), language: Language::English }
    }

    /// One look, counting what it asked for: the address on the network, what there is to
    /// see, and the screens sent (`went` says whether the screens' thread took it).
    #[derive(Default)]
    struct Counted {
        lan: std::cell::Cell<u32>,
        saw: std::cell::Cell<u32>,
        sent: std::cell::RefCell<Vec<WaitingWords>>,
        /// How many times the waiting screen was taken off.
        cleared: std::cell::Cell<u32>,
    }

    impl Counted {
        fn look(&self, kept: &mut Kept, screens_only: bool, now: Instant, dropped: u32, see: &Seen) -> Option<Instant> {
            let look = Look {
                lan: || {
                    self.lan.set(self.lan.get() + 1);
                    Some(IpAddr::from([192, 168, 1, 20]))
                },
                see: |_| {
                    self.saw.set(self.saw.get() + 1);
                    see.clone()
                },
                send: |words: Option<&WaitingWords>| {
                    match words {
                        Some(words) => self.sent.borrow_mut().push(words.clone()),
                        None => self.cleared.set(self.cleared.get() + 1),
                    }
                    true
                },
            };
            kept.look(screens_only, now, dropped, look)
        }

        fn counts(&self) -> (u32, u32, usize) {
            (self.lan.get(), self.saw.get(), self.sent.borrow().len())
        }
    }

    /// The live-safety rule where the app keeps it: in a copy with a window of its own a look
    /// asks nothing, sends nothing and never asks to be woken, with a room code drawn and all.
    /// (The app hands `look` whether it is screens-only; nothing else decides.)
    #[test]
    fn a_copy_with_a_window_of_its_own_never_looks_and_is_never_sent_a_waiting_screen() {
        let (mut kept, counted, start) = (Kept::default(), Counted::default(), Instant::now());
        for (second, door) in
            [RoomDoor::Off, RoomDoor::Closed, RoomDoor::NoAddress, open(ADDRESS)].into_iter().enumerate()
        {
            let now = start + Duration::from_secs(10 * second as u64);
            assert_eq!(counted.look(&mut kept, false, now, 0, &seen(door)), None);
        }
        assert_eq!(counted.counts(), (0, 0, 0));
        // The same looks in a screens-only copy: each is sent.
        for (second, door) in [RoomDoor::Off, RoomDoor::NoAddress, open(ADDRESS)].into_iter().enumerate() {
            let now = start + Duration::from_secs(10 * second as u64);
            assert_eq!(counted.look(&mut kept, true, now, 0, &seen(door)), Some(now + LOOK_AGAIN));
        }
        assert_eq!(counted.counts(), (3, 3, 3));
    }

    /// A phone that holds the room has the empty screens black: the waiting screen is taken
    /// off once, nothing more is sent while it holds, and the waiting screen is back when the
    /// hold ends.
    #[test]
    fn a_held_room_has_no_waiting_screen_until_the_hold_ends() {
        let (mut kept, counted, start) = (Kept::default(), Counted::default(), Instant::now());
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let ready = seen(open(ADDRESS));
        let held = Seen { held: Some(Holder::Phone), ..seen(RoomDoor::Closed) };
        counted.look(&mut kept, true, at(0), 0, &ready);
        assert_eq!((counted.sent.borrow().len(), counted.cleared.get()), (1, 0));
        for second in 1..5 {
            counted.look(&mut kept, true, at(second), 0, &held);
        }
        assert_eq!((counted.sent.borrow().len(), counted.cleared.get()), (1, 1), "taken off, once");
        counted.look(&mut kept, true, at(5), 0, &ready);
        assert_eq!((counted.sent.borrow().len(), counted.cleared.get()), (2, 1), "back when the hold ends");
        // Held from the start (a phone back before the first look): nothing to take off.
        let (mut kept, counted) = (Kept::default(), Counted::default());
        counted.look(&mut kept, true, at(0), 0, &held);
        assert_eq!((counted.sent.borrow().len(), counted.cleared.get()), (0, 0));
    }

    /// A box that follows the main computer, or whose main is connected, is held by it the same
    /// way, and the log says the main holds the room, not a phone (the line said "a phone" for
    /// both, 16 Dec).
    #[test]
    fn the_main_computer_holds_the_room_in_the_logs_words() {
        let (mut kept, counted, start) = (Kept::default(), Counted::default(), Instant::now());
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        counted.look(&mut kept, true, at(0), 0, &seen(open(ADDRESS)));
        let by_main = Seen { held: Some(Holder::Main), ..seen(RoomDoor::Closed) };
        counted.look(&mut kept, true, at(1), 0, &by_main);
        assert_eq!((counted.sent.borrow().len(), counted.cleared.get()), (1, 1), "taken off, once");
        assert_eq!(kept.taken_off_for, Some(Holder::Main));
        assert_eq!(Holder::Main.taken_off(), "The waiting screen is off: the main computer holds the room.");
        assert_eq!(Holder::Phone.taken_off(), "The waiting screen is off: a phone holds the room.");
    }

    /// A look costs next to nothing while nothing changed: at most one a second, the address
    /// on the network looked for every five seconds, a code worked out once for its address,
    /// and a screen made and sent only when what it is made from changed.
    #[test]
    fn a_look_makes_and_sends_nothing_while_nothing_changed() {
        let (mut kept, counted, start) = (Kept::default(), Counted::default(), Instant::now());
        let ready = seen(open(ADDRESS));
        let at = |tenths: u64| start + Duration::from_millis(100 * tenths);
        assert_eq!(counted.look(&mut kept, true, at(0), 0, &ready), Some(at(10)));
        assert_eq!(counted.counts(), (1, 1, 1));
        let first = counted.sent.borrow()[0].clone();
        assert_eq!(first.last_modules, 33, "the first one sent already says its code's modules");
        // Within the second: not looked at, and due when the second is over.
        assert_eq!(counted.look(&mut kept, true, at(4), 0, &ready), Some(at(10)));
        assert_eq!(counted.counts(), (1, 1, 1));
        // Each second after: seen, the same, nothing sent; the network only after five.
        for second in 1..5 {
            counted.look(&mut kept, true, at(10 * second), 0, &ready);
        }
        assert_eq!(counted.counts(), (1, 5, 1));
        counted.look(&mut kept, true, at(50), 0, &ready);
        assert_eq!(counted.counts(), (2, 6, 1));
        // The code is kept for its address: another name makes a new screen with the same code.
        let code_made = kept.code.clone().expect("a code kept");
        let renamed = Seen { name: "Fellowship Hall".to_owned(), ..ready.clone() };
        counted.look(&mut kept, true, at(60), 0, &renamed);
        assert_eq!(counted.counts().2, 2);
        assert_eq!(kept.code.as_ref(), Some(&code_made));
        let second = counted.sent.borrow()[1].clone();
        let WaitingState::Ready { code, .. } = &second.state else { panic!("ready") };
        assert_eq!(Some(code), code_made.1.as_ref());
        // A phone joining keeps the picture; the next code is sent as soon as it is drawn.
        counted.look(&mut kept, true, at(70), 0, &seen(RoomDoor::InUse));
        assert_eq!(counted.counts().2, 2);
        let next = Seen { door: open("https://192.168.1.20:4316/join/W3HN-8PDR"), ..renamed };
        counted.look(&mut kept, true, at(80), 0, &next);
        assert_eq!(counted.counts().2, 3);
        assert_ne!(kept.code.as_ref(), Some(&code_made));
        // Another language: new words.
        counted.look(&mut kept, true, at(90), 0, &Seen { language: Language::German, ..next });
        let sent = counted.sent.borrow();
        assert!(matches!(&sent[3].state, WaitingState::Ready { what_to_do, .. } if what_to_do.starts_with("Scannen")));
    }

    /// The screens' thread drops the waiting screen when it panics with nothing else on
    /// screen. It is sent again, so a fault elsewhere doesn't leave the TV black for good;
    /// dropped again it is left off, in case its picture is the fault.
    #[test]
    fn a_waiting_screen_the_screens_thread_dropped_is_sent_again_once() {
        let (mut kept, counted, start) = (Kept::default(), Counted::default(), Instant::now());
        let ready = seen(open(ADDRESS));
        let at = |second: u64| start + Duration::from_secs(second);
        counted.look(&mut kept, true, at(0), 0, &ready);
        counted.look(&mut kept, true, at(1), 0, &ready);
        assert_eq!(counted.counts().2, 1);
        for (second, dropped, sent) in [(2, 1, 2), (3, 1, 2), (4, 2, 2), (5, 2, 2), (6, 3, 2)] {
            assert_eq!(counted.look(&mut kept, true, at(second), dropped, &ready), Some(at(second + 1)));
            assert_eq!(counted.counts().2, sent, "after {dropped} drops");
        }
        let sent = counted.sent.borrow();
        assert!(sent.iter().all(|words| *words == sent[0]));
    }

    #[test]
    fn each_state_of_remote_control_has_its_screen() {
        let notice = |door: &RoomDoor| match shown(door, None).state {
            WaitingState::Notice { headline, line } => (headline, line),
            other => panic!("a notice, not {other:?}"),
        };
        let off = ("Phone control is off".to_owned(), "Ask the admin to turn it on.".to_owned());
        assert_eq!(notice(&RoomDoor::Off), off);
        assert_eq!(notice(&RoomDoor::HereOnly), off);
        assert_eq!(notice(&RoomDoor::Closed), off, "no room code is drawn");
        let (headline, line) = notice(&RoomDoor::NoAddress);
        assert_eq!(headline, "No network");
        assert_eq!(line, "Check the network connection on the box behind this screen.");
        // A phone joining this moment: the screen stays as it is until the next code is drawn.
        assert_eq!(wanted(true, &RoomDoor::InUse, None, "Hall", WAITING_MODULES), Wanted::Keep);
        // Ready: the code, what to do, and with https the line about the browser's warning.
        let ready = shown(&open("https://192.168.1.20:4316/join/K7M2-Q9XW"), None);
        assert_eq!(ready.name, "Fellowship Hall");
        let WaitingState::Ready { code, what_to_do, address, wifi, warning } = ready.state else { panic!("ready") };
        assert_eq!(address, "https://192.168.1.20:4316/join/K7M2-Q9XW", "the address the code holds, to type");
        assert_eq!(code.modules(), 29, "an address with a room code is a version 3 code at level M");
        assert_eq!(ready.lamp, "Ready");
        assert_eq!(what_to_do, "Scan to run this screen");
        assert_eq!(wifi, "Your phone must be on the church Wi-Fi.");
        assert!(warning.is_some_and(|line| line.starts_with("If your phone says the page is not private")));
        let plain = shown(&open("http://192.168.1.20:4316/join/K7M2-Q9XW"), None);
        assert!(matches!(plain.state, WaitingState::Ready { warning: None, .. }), "nothing to warn of");
        // Attaching, by the testing aid's six figures only.
        let attaching = shown(&RoomDoor::Off, Some("482917"));
        let WaitingState::Attaching { figures, caption, .. } = attaching.state else { panic!("attaching") };
        assert_eq!((figures.as_str(), caption.as_str()), ("482 917", "Code"));
        for not_figures in ["48291", "4829170", "48291a", ""] {
            assert!(matches!(shown(&RoomDoor::Off, Some(not_figures)).state, WaitingState::Notice { .. }));
        }
    }

    #[test]
    fn a_new_room_code_changes_the_code_drawn() {
        let first = shown(&open("https://192.168.1.20:4316/join/K7M2-Q9XW"), None);
        let again = shown(&open("https://192.168.1.20:4316/join/K7M2-Q9XW"), None);
        let second = shown(&open("https://192.168.1.20:4316/join/W3HN-8PDR"), None);
        assert_eq!(first, again, "the same address: nothing to send");
        assert_ne!(first, second, "a new code: the screens are told");
        let (WaitingState::Ready { code: one, .. }, WaitingState::Ready { code: other, .. }) =
            (&first.state, &second.state)
        else {
            panic!("ready")
        };
        assert_eq!(one.modules(), other.modules());
        assert_ne!(one, other);
        // And the picture drawn differs.
        let drawn = |words: &WaitingWords| {
            let scene = Waiting::new(words.clone()).scene(960, 540);
            sp_render::ProcessorPainter::new().paint(&scene, 960, 540, false, &[]).expect("painted").to_vec()
        };
        assert_eq!(drawn(&first), drawn(&again));
        assert_ne!(drawn(&first), drawn(&second));
    }

    #[test]
    fn the_code_is_the_address_at_level_m_in_the_smallest_version() {
        // 41 letters: the most a version 3 code holds at level M is 42 bytes.
        let short = "https://192.168.1.20:4316/join/abcdefghij";
        assert_eq!((short.len(), code_of(short).expect("a code").modules()), (41, 29));
        // The three corner marks are there: dark corners, a light ring inside each.
        let code = code_of(short).expect("a code");
        for (x, y) in [(0, 0), (28, 0), (0, 28)] {
            assert!(code.dark(x, y));
        }
        assert!(!code.dark(1, 1) && code.dark(2, 2) && !code.dark(7, 7));
        // A room's address by IPv4 is at most 44 letters: version 4.
        let long = "https://192.168.100.200:14316/join/K7M2-Q9XW";
        assert_eq!(code_of(long).expect("a code").modules(), 33);
        assert!(code_of(&"a".repeat(5000)).is_none());
    }

    #[test]
    fn the_words_are_in_the_apps_language() {
        let door = open("https://192.168.1.20:4316/join/K7M2-Q9XW");
        for (language, scan) in [
            (Language::Spanish, "Escanea para manejar esta pantalla"),
            (Language::Russian, "Наведите камеру, чтобы управлять экраном"),
            (Language::Ukrainian, "Наведіть камеру, щоб керувати екраном"),
            (Language::German, "Scannen, um diesen Bildschirm zu steuern"),
        ] {
            let Wanted::Show(words) = with_language(language, || wanted(true, &door, None, "Hall", WAITING_MODULES))
            else {
                panic!("a screen")
            };
            assert!(
                matches!(&words.state, WaitingState::Ready { what_to_do, .. } if what_to_do == scan),
                "{language:?}"
            );
        }
    }

    /// The corner card's line ("Scan to run the screens", the longest in Russian) in every
    /// language the app has, as [`with_corner`] makes it, beside a code of 29 modules and one of
    /// 33: at each size the screens are checked at, 1080p and 720p first, it comes out whole on
    /// at most three lines, inside the column beside the code and above the room's code. And
    /// painted on the processor at 1080p and 720p, as a Raspberry Pi paints it: the line is
    /// drawn, and no ink reaches the card's margin right of the column or the space between the
    /// line and the room's code.
    #[test]
    fn the_corner_cards_line_fits_in_every_language() {
        use sp_render::WaitingPart::{CornerCode, CornerLine};
        let addresses = ["https://192.168.1.20:4316/join/K7M2-Q9XW", ADDRESS];
        let sizes = [(1920, 1080), (1280, 720), (3840, 2160), (1024, 768), (1080, 1920)];
        let mut painter = sp_render::ProcessorPainter::new();
        for (language, address) in Language::ALL.into_iter().flat_map(|language| addresses.map(|at| (language, at))) {
            let words = with_language(language, || with_corner(shown(&open(address), None), true));
            let modules = match &words.state {
                WaitingState::Ready { code, .. } => code.modules(),
                other => panic!("a code to scan, not {other:?}"),
            };
            for (w, h) in sizes {
                let said = format!("{language:?}, {modules} modules, {w}x{h}");
                let laid = sp_render::waiting_corner_laid(&words, w, h).expect("a corner card");
                let text = |part| *laid.texts.iter().find(|text| text.part == part).expect("the card's texts");
                let (line, code) = (text(CornerLine), text(CornerCode));
                let pad = laid.code[0] - laid.card[0];
                let column = [laid.code[2] + pad, laid.card[1], laid.card[2] - pad, laid.card[3]];
                let inside = |text: &sp_render::WaitingText| {
                    text.left >= column[0] - 0.5
                        && text.top >= column[1] - 0.5
                        && text.right <= column[2] + 0.5
                        && text.bottom <= column[3] + 0.5
                };
                println!(
                    "{said}: the line at {:.3}, {} lines, {:.1} px spare",
                    line.size,
                    line.lines,
                    column[2] - line.right
                );
                assert!(
                    line.fits && line.lines <= 3 && inside(&line),
                    "{said}: {line:?} beside the code, in {column:?}"
                );
                assert!(code.fits && inside(&code), "{said}: {code:?}");
                assert!(line.bottom <= code.top, "{said}: the line runs into the room's code");
                if !matches!((w, h), (1920, 1080) | (1280, 720)) {
                    continue;
                }
                let scene = Waiting::new(words.clone()).corner_scene(w, h);
                let pixels = painter.paint(&scene, w, h, false, &[]).expect("painted").to_vec();
                let red = |x: usize, y: usize| pixels[(y * w as usize + x) * 4];
                let span = |from: f64, to: f64| from.ceil() as usize..to.floor() as usize;
                let inked = span(line.top, line.bottom).any(|y| span(line.left, line.right).any(|x| red(x, y) < 100));
                assert!(inked, "{said}: the line is drawn");
                // Right of the column, as far down as the code goes: clear of the card's rounded
                // corners, which are within the code's margin of them.
                for y in span(laid.code[1], laid.code[3]) {
                    for x in span(column[2] + 2.0, laid.card[2] - 2.0) {
                        assert!(red(x, y) > 200, "{said}: ink at ({x}, {y}), in the card's right margin");
                    }
                }
                for y in span(line.bottom + 2.0, code.top - 2.0) {
                    for x in span(column[0], column[2]) {
                        assert!(red(x, y) > 200, "{said}: ink at ({x}, {y}), between the line and the room's code");
                    }
                }
            }
        }
    }

    #[test]
    fn a_rooms_name_is_at_most_forty_letters_and_the_computers_until_it_is_set() {
        assert_eq!(name_typed("  Fellowship Hall \n").as_deref(), Ok("Fellowship Hall"));
        assert_eq!(name_typed("").as_deref(), Ok(""));
        let forty = "Fellowship Hall, Lower Level (South End)";
        assert_eq!((forty.chars().count(), name_typed(forty).as_deref()), (40, Ok(forty)));
        assert!(name_typed(&format!("{forty}!")).is_err());
        assert_eq!(name_typed("Зал молодёжного служения, нижний этаж").map(|name| name.chars().count()), Ok(37));
        assert_eq!(name_shown(" Fellowship Hall "), "Fellowship Hall");
        assert!(!name_shown("").is_empty(), "the computer's name, or the product's");
    }

    /// Paints every screen for the design's check, where `ROOM_TV_PICTURES` names a folder:
    /// each state in English, Russian and German, with a short and a 40-letter name, at
    /// 1920×1080, 3840×2160 and 1024×768, the English ones at 1080×1920 too, all on the
    /// processor's painter. `ready-1920x1080.png` and `attaching-1920x1080.png` are the two the
    /// design has pictures of: the plain Ready screen with a version 3 code, as its mock has.
    #[test]
    #[ignore = "writes pictures: run with ROOM_TV_PICTURES=<folder>"]
    fn pictures_of_every_screen() {
        let Some(folder) = std::env::var_os("ROOM_TV_PICTURES").map(std::path::PathBuf::from) else { return };
        std::fs::create_dir_all(&folder).expect("the folder");
        let mut painter = sp_render::ProcessorPainter::new();
        let mut save = |file: String, words: &WaitingWords, (w, h): (u32, u32)| {
            let scene = Waiting::new(words.clone()).scene(w, h);
            let pixels = painter.paint(&scene, w, h, false, &[]).expect("painted").to_vec();
            let out = std::io::BufWriter::new(std::fs::File::create(folder.join(&file)).expect("a file"));
            let mut png = png::Encoder::new(out, w, h);
            png.set_color(png::ColorType::Rgba);
            png.set_depth(png::BitDepth::Eight);
            png.write_header().and_then(|mut writer| writer.write_image_data(&pixels)).expect("written");
            let laid = sp_render::waiting_laid(words, w, h);
            let sizes: Vec<String> =
                laid.texts.iter().map(|text| format!("{:?} {:.3} x{}", text.part, text.size, text.lines)).collect();
            println!(
                "{file}: {}{}",
                sizes.join(", "),
                if laid.texts.iter().all(|text| text.fits) { "" } else { " CUT" }
            );
        };
        let names = [
            (Language::English, "en", ["Fellowship Hall", "Fellowship Hall, Lower Level (South End)"]),
            (Language::Russian, "ru", ["Малый зал", "Зал молодёжного служения, нижний этаж"]),
            (Language::German, "de", ["Jugendraum", "Gemeinschaftsraum im Untergeschoss (Süd)"]),
        ];
        let (https, http) =
            (open("https://192.168.11.50:4316/join/K7M2-Q9XW"), open("http://192.168.11.50:4316/join/K7M2-Q9XW"));
        let states: [(&str, &RoomDoor, Option<&str>); 5] = [
            ("ready-warning", &https, None),
            ("ready", &http, None),
            ("off", &RoomDoor::Closed, None),
            ("no-network", &RoomDoor::NoAddress, None),
            ("attaching", &RoomDoor::Off, Some("482917")),
        ];
        for (language, code, [short, long]) in names {
            for (length, name) in [("short", short), ("long", long)] {
                for (state, door, attach) in states {
                    let Wanted::Show(words) = with_language(language, || wanted(true, door, attach, name, 33)) else {
                        panic!("a screen")
                    };
                    let mut sizes = vec![(1920, 1080), (3840, 2160), (1024, 768)];
                    if language == Language::English {
                        sizes.push((1080, 1920));
                    }
                    for (w, h) in sizes {
                        save(format!("{state}-{code}-{length}-{w}x{h}.png"), &words, (w, h));
                    }
                }
            }
        }
        // The design's own two pictures: a version 3 code (a 41-letter address) and no warning.
        let like_the_mock = open("http://192.168.1.50:4316/join/K7M2-Q9XW");
        let words = shown(&like_the_mock, None);
        assert!(matches!(&words.state, WaitingState::Ready { code, .. } if code.modules() == 29));
        save("ready-1920x1080.png".to_owned(), &words, (1920, 1080));
        save("attaching-1920x1080.png".to_owned(), &shown(&RoomDoor::Off, Some("482917")), (1920, 1080));
    }
}
