//! Signing in to Remote Control: the password, the devices remembered, and the guard that
//! slows down guessing.
//!
//! - The password is kept only as an argon2id hash with a random salt (the PHC string argon2
//!   writes), never as itself, and is never logged.
//! - A device that signs in is given a long random token from the system's random source, as a
//!   cookie; only the token's SHA-256 is kept, with the device's name (from its browser), when
//!   it was first and last seen, and from which address.
//! - A program (a button panel's module or plugin) is let in instead by a pairing the operator
//!   opens: a one-time code of six figures, for two minutes, that five wrong codes close. It is
//!   kept as a device is, in a list of its own (which a build from before pairing drops), in
//!   the role chosen when the pairing was opened, with the name it gave itself cleaned and cut.
//!   A pairing opened before every device was last forgotten lets nobody in, whenever its code
//!   is typed.
//! - A room phone is let in by scanning the room's code: eight random letters (about 40 bits)
//!   that work once, safe only with the guard beside them ([`RoomGuard`]: ten wrong codes from
//!   everywhere draw a new code and pause joining), and only while nothing is on the audience
//!   screens (the server asks the app). It is kept in a list of its own (which a build from
//!   before rooms drops), as Room whatever the file says; the last phone to scan takes the
//!   place of the one before, and one not used for twelve hours is forgotten.
//! - Forgetting a device forgets its token; a new password forgets every device.
//! - Wrong passwords from an address are answered more and more slowly, then not at all for a
//!   while; so are wrong passwords from everywhere together, past a limit a minute.

use std::collections::HashMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use serde::{Deserialize, Serialize};

use super::policy::Role;
use crate::i18n::{t, tf, tg};

/// The shortest password Settings takes.
pub const SHORTEST_PASSWORD: usize = 10;
/// The longest: more is refused before it is hashed.
pub const LONGEST_PASSWORD: usize = 256;
/// The most devices remembered at once; one more must wait until one is forgotten.
pub const MOST_DEVICES: usize = 50;
/// A device not seen for this long is forgotten (it signs in again with the password).
pub const FORGET_UNUSED_AFTER: u64 = 180 * 24 * 60 * 60;
/// A room phone not seen for this long is forgotten (it scans the room's code again): a phone
/// left behind after a service doesn't run the room's screens the next day.
pub const ROOM_FORGET_UNUSED_AFTER: u64 = 12 * 60 * 60;

/// What is kept in `remote/settings.json`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Saved {
    /// Switched on: listens again when the app next opens.
    #[serde(default)]
    pub on: bool,
    #[serde(default = "default_port")]
    pub port: u16,
    /// Listens on this computer only (127.0.0.1), for a remote that runs on it: other devices
    /// can't connect (`sp remote listen this-computer`). Left out of the file while false, so a
    /// file from before reads as every network; a SoftPresenter from before reads past it, and
    /// listens on every network.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub this_computer_only: bool,
    /// The password's argon2id hash (a PHC string), once one is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    /// The saved password was seen, when someone signed in with it, to be shorter than
    /// [`SHORTEST_PASSWORD`] (one saved before that was asked for): Settings asks for a new one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub password_short: bool,
    /// The pages signed in with the password: Control, every one.
    #[serde(default)]
    pub devices: Vec<Device>,
    /// The programs let in by a pairing code, each in the role chosen for it. Kept apart from
    /// `devices` so that a SoftPresenter from before pairing, which knows no roles, passes over
    /// them and drops them when it writes the file, instead of letting them in as Control. One
    /// kept without a role is Buttons ([`paired_devices`]).
    #[serde(default, deserialize_with = "paired_devices")]
    pub paired: Vec<Device>,
    /// The room phone, let in by scanning the room's code: at most one, the last to scan, and
    /// Room whatever the file says ([`room_devices`]). Kept apart so that a SoftPresenter from
    /// before rooms, which knows no Room role, passes over it and drops it when it writes the
    /// file, instead of failing to read the file at all. Left out of the file while empty.
    #[serde(default, deserialize_with = "room_devices", skip_serializing_if = "Vec::is_empty")]
    pub room: Vec<Device>,
    /// The main desk attached to this box (`sp remote pair --main`, then `sp room attach` at the
    /// desk): at most one, the last to attach, and Main whatever the file says
    /// ([`main_devices`]). Kept apart, as the room phone is, so that a SoftPresenter from before
    /// the Main role passes over it (and drops it when it writes the file) instead of failing to
    /// read the file at all and starting with Remote Control off. Left out of the file while
    /// empty.
    #[serde(default, deserialize_with = "main_devices", skip_serializing_if = "Vec::is_empty")]
    pub main: Vec<Device>,
    /// The room's admin disconnected this box from its main computer (`sp room main
    /// disconnect`): the main stays paired, but isn't let in on `/api/room` until an admin
    /// turns following back on. Kept across restarts, so a box started again doesn't follow by
    /// itself. A new main attached, or the main forgotten, takes it off. Left out of the file
    /// while false, so a SoftPresenter from before reads the file as it did.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub main_off: bool,
    /// The programs paired to read (`sp remote pair --read`): overlays, dashboards, confidence
    /// screens. Read every one, whatever the file says ([`read_devices`]). Kept apart, as the
    /// room phone is, so that a SoftPresenter from before the Read role passes over them (and
    /// drops them when it writes the file) instead of failing to read the file at all. Left out
    /// of the file while empty.
    #[serde(default, deserialize_with = "read_devices", skip_serializing_if = "Vec::is_empty")]
    pub read: Vec<Device>,
}

/// The programs paired to read as the file keeps them: Read every one, whatever role the file
/// gives (a file put together by hand can't make one more).
fn read_devices<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Device>, D::Error> {
    kept_with_role(deserializer, Role::Read)
}

/// The main desks as the file keeps them: Main every one, whatever role the file gives, and at
/// most the last.
fn main_devices<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Device>, D::Error> {
    let mut kept = kept_with_role(deserializer, Role::Main)?;
    let last = kept.pop();
    Ok(last.into_iter().collect())
}

/// Devices as a list that holds one role keeps them: each given `role`, whatever the file says.
fn kept_with_role<'de, D: serde::Deserializer<'de>>(deserializer: D, role: Role) -> Result<Vec<Device>, D::Error> {
    /// A [`Device`] as kept in such a list: its role, if the file gives one, is passed over.
    #[derive(Deserialize)]
    struct Kept {
        id: String,
        name: String,
        token: String,
        first_seen: u64,
        last_seen: u64,
        ip: String,
    }
    let kept = Vec::<Kept>::deserialize(deserializer)?;
    // Every field by name, so a field added to `Device` is added here too or doesn't build.
    Ok(kept
        .into_iter()
        .map(|Kept { id, name, token, first_seen, last_seen, ip }| Device {
            id,
            name,
            token,
            first_seen,
            last_seen,
            ip,
            role,
        })
        .collect())
}

/// The room phones as the file keeps them: Room every one, whatever role the file gives (a file
/// put together by hand can't make a room phone more).
fn room_devices<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Device>, D::Error> {
    kept_with_role(deserializer, Role::Room)
}

/// The paired devices as the file keeps them: a program kept with no role (a file put together
/// by hand, or by another tool) is let in as Buttons, the role that keeps nothing, never as the
/// Control a page signed in with the password is given ([`Device::role`]). Read here, in the
/// one place where the list is known, so that every device read stays a plain [`Device`] with a
/// [`Role`], and no place that reads one can forget which list it came from.
fn paired_devices<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Vec<Device>, D::Error> {
    /// A [`Device`] as kept in `paired`, its role Buttons when it has none.
    #[derive(Deserialize)]
    struct Kept {
        id: String,
        name: String,
        token: String,
        first_seen: u64,
        last_seen: u64,
        ip: String,
        #[serde(default = "buttons")]
        role: Role,
    }
    fn buttons() -> Role {
        Role::Buttons
    }
    let kept = Vec::<Kept>::deserialize(deserializer)?;
    // Every field by name, so a field added to `Device` is added here too or doesn't build.
    Ok(kept
        .into_iter()
        .map(|Kept { id, name, token, first_seen, last_seen, ip, role }| Device {
            id,
            name,
            token,
            first_seen,
            last_seen,
            ip,
            // A main desk is kept only in `main`: one listed here is let in as Buttons.
            role: if role == Role::Main { Role::Buttons } else { role },
        })
        .collect())
}

/// The port Remote Control listens on unless another is chosen.
pub const DEFAULT_PORT: u16 = 4316;

fn default_port() -> u16 {
    DEFAULT_PORT
}

/// A device that signed in, and is let in again without the password until it is forgotten.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Device {
    /// A short random id, to name it in Settings and in the log (never the token).
    pub id: String,
    /// What it is, from its browser: "Safari on an iPad".
    pub name: String,
    /// The SHA-256 of its token, in hex.
    pub token: String,
    /// Seconds since 1970.
    pub first_seen: u64,
    pub last_seen: u64,
    /// The address it last came from.
    pub ip: String,
    /// What it may do: Control for a page signed in with the password (in `devices`), the role
    /// chosen when the pairing was opened for a program (in `paired`). A file from before roles
    /// has none, and every device then had signed in with the password: Control. A paired one
    /// kept without it is Buttons ([`paired_devices`]). Always written, so a paired device is
    /// never kept without it.
    #[serde(default)]
    pub role: Role,
}

impl Device {
    /// Whether it hasn't been seen for long enough, `now`, to be forgotten: twelve hours for a
    /// room phone, half a year for any other but a main computer, never: attached once, it is
    /// let in until another is attached, it is forgotten, or the password changes.
    pub fn unused(&self, now: u64) -> bool {
        if self.role == Role::Main {
            return false;
        }
        let after = if self.role == Role::Room { ROOM_FORGET_UNUSED_AFTER } else { FORGET_UNUSED_AFTER };
        now.saturating_sub(self.last_seen) >= after
    }
}

/// Which list a new device goes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum List {
    /// A page signed in with the password: Control.
    SignedIn,
    /// A program paired, in the role its pairing was opened in.
    Paired(Role),
    /// The room phone, in place of the one before.
    Room,
    /// The main desk, in place of the one before.
    Main,
    /// A program paired to read.
    Read,
}

/// The settings and devices, kept in a folder only this user may enter.
pub struct Store {
    folder: PathBuf,
    pub saved: Saved,
    /// Devices seen since the file was last written: written at most once a minute for that.
    seen_unsaved: bool,
    last_written: Instant,
    /// How many times every device has been forgotten at once (a new password, Forget All) since
    /// the store was read. A pairing notes it when it opens, and a program whose code was right
    /// is kept only if it hasn't moved since: a code read out before the devices were forgotten
    /// lets nobody in after.
    wiped: u64,
    /// What was forgotten or switched off while the file couldn't be written, until it is.
    unsaved: Option<Unsaved>,
}

/// Devices forgotten, or Remote Control switched off or on, here but not in the file, which couldn't
/// be written: it holds now, but a start that read that file would let them in, or listen, again, or
/// not listen. So it is tried again, and the operator is told.
struct Unsaved {
    /// The devices forgotten.
    ids: Vec<String>,
    /// Remote Control was switched off, and is on in the file.
    off: bool,
    /// Remote Control was switched on, and is off in the file.
    on: bool,
    /// Why the last try failed.
    problem: String,
    tries: u32,
    again: Instant,
}

impl Store {
    /// Reads the store from `folder` (made, and kept private, if it isn't there). A file that
    /// can't be read is left alone and a fresh store used: Remote Control off, no password.
    pub fn open(folder: &Path) -> Store {
        let saved = std::fs::read(folder.join("settings.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Saved>(&bytes).ok())
            .unwrap_or_else(|| Saved { port: DEFAULT_PORT, ..Saved::default() });
        let mut store = Store {
            folder: folder.to_owned(),
            saved,
            seen_unsaved: false,
            last_written: Instant::now(),
            wiped: 0,
            unsaved: None,
        };
        store.forget_unused(now_seconds());
        store
    }

    /// Whether nothing was ever kept here: no password set, and Remote Control never switched on
    /// or off. A file there that can't be read, or asked after, counts as kept.
    pub fn never_kept(&self) -> bool {
        std::fs::symlink_metadata(self.folder.join("settings.json"))
            .is_err_and(|problem| problem.kind() == std::io::ErrorKind::NotFound)
    }

    /// Forgets the devices not seen for [`FORGET_UNUSED_AFTER`] (a room phone for
    /// [`ROOM_FORGET_UNUSED_AFTER`]); the ids of those that were (their pages are for the
    /// caller to close).
    pub fn forget_unused(&mut self, now: u64) -> Vec<String> {
        let gone: Vec<String> = self.every_device().filter(|d| d.unused(now)).map(|d| d.id.clone()).collect();
        if !gone.is_empty() {
            self.saved.devices.retain(|device| !device.unused(now));
            self.saved.paired.retain(|device| !device.unused(now));
            self.saved.room.retain(|device| !device.unused(now));
            self.saved.main.retain(|device| !device.unused(now));
            self.saved.read.retain(|device| !device.unused(now));
            let _ = self.save();
        }
        gone
    }

    /// Every device remembered: the pages signed in with the password, the programs paired, the
    /// room phone, the main desk, then the programs paired to read.
    fn every_device(&self) -> impl Iterator<Item = &Device> {
        self.saved
            .devices
            .iter()
            .chain(&self.saved.paired)
            .chain(&self.saved.room)
            .chain(&self.saved.main)
            .chain(&self.saved.read)
    }

    /// How many devices are remembered, in every list together.
    fn count(&self) -> usize {
        self.saved.devices.len()
            + self.saved.paired.len()
            + self.saved.room.len()
            + self.saved.main.len()
            + self.saved.read.len()
    }

    /// Whether a device is kept by this id, however long it has been unused.
    pub fn keeps(&self, id: &str) -> bool {
        self.every_device().any(|device| device.id == id)
    }

    /// Whether a device is still remembered, by its id, and not unused for so long that it is to
    /// be forgotten (it is let in no more once it isn't).
    pub fn remembers(&self, id: &str) -> bool {
        let now = now_seconds();
        self.every_device().any(|device| device.id == id && !device.unused(now))
    }

    /// The room phone, if one is remembered.
    pub fn room_phone(&self) -> Option<&Device> {
        self.saved.room.first()
    }

    /// The main computer paired with this box, if one is.
    pub fn main_desk(&self) -> Option<&Device> {
        self.saved.main.first()
    }

    /// Whether the room's admin disconnected this box from its main computer (a main is paired,
    /// and isn't let in until an admin turns following back on).
    pub fn main_off(&self) -> bool {
        self.saved.main_off && !self.saved.main.is_empty()
    }

    /// Disconnects this box from its main computer, or lets it follow again, kept at once. The
    /// pairing stays as it is. Refused when no main is paired, or the file can't be written.
    pub fn set_main_off(&mut self, off: bool) -> Result<(), String> {
        if self.saved.main.is_empty() {
            return Err(t("room.main.none", "No main computer is paired with this room.").to_owned());
        }
        let before = self.saved.main_off;
        self.saved.main_off = off;
        if let Err(error) = self.save() {
            self.saved.main_off = before;
            return Err(error);
        }
        Ok(())
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Writes the store now.
    pub fn save(&mut self) -> Result<(), String> {
        let text = serde_json::to_vec_pretty(&self.saved).map_err(|e| e.to_string())?;
        write_private(&self.folder, "settings.json", &text)?;
        self.seen_unsaved = false;
        self.last_written = Instant::now();
        if let Some(unsaved) = self.unsaved.take() {
            let said = format!("Saved what was forgotten or switched, after {} failed saves.", unsaved.tries);
            crate::applog::event("remote", &said);
        }
        Ok(())
    }

    /// Writes the store once these devices are forgotten, or Remote Control is switched off or on.
    /// When it can't be written that stays so here, and it is tried again ([`Store::save_again`]).
    fn save_or_again(&mut self, ids: Vec<String>, switched: Option<bool>) -> Result<(), String> {
        let Err(problem) = self.save() else { return Ok(()) };
        crate::applog::problem("remote", &format!("Could not save what was forgotten or switched: {problem}"));
        let now = Instant::now();
        let unsaved = self.unsaved.get_or_insert_with(|| Unsaved {
            ids: Vec::new(),
            off: false,
            on: false,
            problem: String::new(),
            tries: 0,
            again: now,
        });
        unsaved.ids.extend(ids);
        if let Some(on) = switched {
            (unsaved.on, unsaved.off) = (on, !on);
        }
        unsaved.problem.clone_from(&problem);
        unsaved.tries += 1;
        unsaved.again = now + crate::writer::retry_after(unsaved.tries);
        Err(problem)
    }

    /// Tries again to save what was forgotten or switched, if that couldn't be saved.
    pub fn save_again(&mut self) {
        if self.unsaved.is_some() {
            let _ = self.save_or_again(Vec::new(), None);
        }
    }

    /// Why devices forgotten here are still in the file, if they are.
    pub fn unsaved_forgotten(&self) -> Option<&str> {
        self.unsaved.as_ref().filter(|unsaved| !unsaved.ids.is_empty()).map(|unsaved| unsaved.problem.as_str())
    }

    /// Why Remote Control, switched off here, is still on in the file, if it is.
    pub fn unsaved_off(&self) -> Option<&str> {
        self.unsaved.as_ref().filter(|unsaved| unsaved.off).map(|unsaved| unsaved.problem.as_str())
    }

    /// Why Remote Control, switched on here, is still off in the file, if it is.
    pub fn unsaved_on(&self) -> Option<&str> {
        self.unsaved.as_ref().filter(|unsaved| unsaved.on).map(|unsaved| unsaved.problem.as_str())
    }

    /// Notes that Remote Control is switched off, for the next start too. An error when that
    /// couldn't be saved, until it is: asked again, it is saved again.
    pub fn switched_off(&mut self) -> Result<(), String> {
        // Kept though it is off already where nothing is kept yet: a room box switches itself on
        // until somebody has chosen (`Remote::wanted_on`).
        if !self.never_kept() && ((!self.saved.on && self.unsaved_off().is_none()) || self.switched_back(false)) {
            return Ok(());
        }
        self.saved.on = false;
        self.save_or_again(Vec::new(), Some(false))
    }

    /// Notes that Remote Control is on, for the next start too. When that can't be saved it is tried
    /// again ([`Store::unsaved_on`]).
    pub fn switched_on(&mut self) {
        if self.saved.on || (!self.never_kept() && self.switched_back(true)) {
            return;
        }
        self.saved.on = true;
        let _ = self.save_or_again(Vec::new(), Some(true));
    }

    /// Switched back to what the file still has, as the switch before couldn't be saved: only what
    /// was forgotten is still to be saved. False, with nothing done, when it isn't so.
    fn switched_back(&mut self, on: bool) -> bool {
        let Some(unsaved) = self.unsaved.as_mut().filter(|unsaved| if on { unsaved.off } else { unsaved.on }) else {
            return false;
        };
        (unsaved.off, unsaved.on) = (false, false);
        if unsaved.ids.is_empty() {
            self.unsaved = None;
        }
        self.saved.on = on;
        true
    }

    /// Whether what couldn't be saved is to be saved again now: true once for each wait, as the try
    /// is made on another thread.
    pub fn save_again_due(&mut self, now: Instant) -> bool {
        let Some(unsaved) = self.unsaved.as_mut().filter(|unsaved| unsaved.again <= now) else { return false };
        unsaved.again = now + crate::writer::RETRY_MOST;
        true
    }

    /// Whether a device was seen and the file hasn't been written for a minute.
    pub fn seen_due(&self) -> bool {
        self.seen_unsaved && self.last_written.elapsed() >= Duration::from_secs(60)
    }

    /// Writes the store if `seen_due`.
    pub fn save_seen(&mut self) {
        if self.seen_due() {
            let _ = self.save();
        }
    }

    /// The device a token belongs to, if one does. Every device's hash, in both lists, is
    /// compared in full, in time that doesn't depend on where they differ.
    pub fn device_of(&self, token: &str) -> Option<&Device> {
        let wanted = token_hash(token);
        let mut found = None;
        for device in self.every_device() {
            if same(device.token.as_bytes(), wanted.as_bytes()) {
                found = Some(device);
            }
        }
        // One not seen for half a year (a room phone for twelve hours) is let in no more,
        // whether or not it has been forgotten yet (that is done when someone signs in, and
        // every ten minutes).
        found.filter(|device| !device.unused(now_seconds()))
    }

    /// How a device came in, by its id: signed in with the password (the pages' own list), or
    /// paired (every other list).
    pub fn via(&self, id: &str) -> super::policy::Via {
        if self.saved.devices.iter().any(|device| device.id == id) {
            super::policy::Via::Password
        } else {
            super::policy::Via::Paired
        }
    }

    /// Notes that a device was seen now, from this address.
    pub fn seen(&mut self, id: &str, ip: IpAddr) {
        let mut every = self
            .saved
            .devices
            .iter_mut()
            .chain(&mut self.saved.paired)
            .chain(&mut self.saved.room)
            .chain(&mut self.saved.main)
            .chain(&mut self.saved.read);
        if let Some(device) = every.find(|d| d.id == id) {
            device.last_seen = now_seconds();
            device.ip = ip.to_string();
            self.seen_unsaved = true;
        }
    }

    /// Remembers a device that just signed in with the password kept as `verified` (refused if
    /// the password has changed since it was checked); returns its token (for its cookie) and
    /// its id.
    pub fn remember(&mut self, name: &str, ip: IpAddr, verified: &str) -> Result<(String, String), String> {
        if self.saved.password.as_deref() != Some(verified) {
            return Err("The password changed a moment ago: sign in with the new one.".to_owned());
        }
        self.keep(name, List::SignedIn, ip)
    }

    /// How many times every device has been forgotten at once since the store was read, for a
    /// pairing to note when it opens.
    pub fn wiped(&self) -> u64 {
        self.wiped
    }

    /// Remembers a program that has just typed the right code of a pairing, in the list of
    /// paired devices, in the role the pairing was opened in (which only the pairing's [`Pass`]
    /// carries); returns its token and its id, as [`Store::remember`] does. The code was the
    /// proof, so no password is asked for; but a pairing opened before every device was last
    /// forgotten lets nobody in. Its name, which it chose itself, is kept as [`program_name`]
    /// cleans it. A pairing opened for a main desk keeps it as the main desk, in place of the one
    /// before (whose link is for the caller to close).
    pub fn remember_paired(&mut self, name: &str, pass: Pass, ip: IpAddr) -> Result<(String, String), NotPaired> {
        if pass.wiped != self.wiped {
            return Err(NotPaired::Wiped);
        }
        let list = match pass.role {
            Role::Main => List::Main,
            Role::Read => List::Read,
            role => List::Paired(role),
        };
        self.keep(&program_name(name), list, ip).map_err(NotPaired::Failed)
    }

    /// Remembers the phone that has just scanned the room's code, as Room, in place of the room
    /// phone before (the last to scan is the one): its token, its id and the ids of the phones
    /// it took the place of (their pages are for the caller to close). The code was the proof,
    /// so no password is asked for; but a code drawn before every device was last forgotten lets
    /// nobody in. Nothing changes if it can't be kept.
    pub fn remember_room(&mut self, name: &str, pass: RoomPass, ip: IpAddr) -> Result<Joined, NotPaired> {
        if pass.wiped != self.wiped {
            return Err(NotPaired::Wiped);
        }
        let before: Vec<String> = self.saved.room.iter().map(|device| device.id.clone()).collect();
        let (token, id) = self.keep(name, List::Room, ip).map_err(NotPaired::Failed)?;
        Ok(Joined { token, id, replaced: before })
    }

    /// Forgets the room phone, if one is remembered: its id.
    pub fn forget_room(&mut self) -> Option<String> {
        let id = self.saved.room.first()?.id.clone();
        // One that couldn't be saved is refused all the same, and saved later.
        let _ = self.forget(&id);
        Some(id)
    }

    /// Keeps a new device with a new token, once there is room for it in the three lists
    /// together: a page signed in with the password as Control, a program in the role it was
    /// paired in, the room phone as Room in place of the one before. Nothing is kept, and
    /// nothing taken out, if the file can't be written.
    fn keep(&mut self, name: &str, list: List, ip: IpAddr) -> Result<(String, String), String> {
        // Devices not seen for half a year go now, so they don't take the places of the rest.
        self.forget_unused(now_seconds());
        // The room phone before gives its place to the new one, and the main desk before too.
        let before = match list {
            List::Room => std::mem::take(&mut self.saved.room),
            List::Main => std::mem::take(&mut self.saved.main),
            _ => Vec::new(),
        };
        let put_back = |saved: &mut Saved, before: Vec<Device>| match list {
            List::Main => saved.main.extend(before),
            _ => saved.room.extend(before),
        };
        if self.count() >= MOST_DEVICES {
            put_back(&mut self.saved, before);
            return Err(format!(
                "{MOST_DEVICES} devices are remembered already. Forget one in Settings › Phone remote first."
            ));
        }
        let made = random_word(32).and_then(|token| Ok((token, random_word(9)?)));
        let (token, id) = match made {
            Ok(made) => made,
            Err(error) => {
                put_back(&mut self.saved, before);
                return Err(error);
            }
        };
        let now = now_seconds();
        let role = match list {
            List::SignedIn => Role::Control,
            List::Paired(role) => role,
            List::Room => Role::Room,
            List::Main => Role::Main,
            List::Read => Role::Read,
        };
        let device = Device {
            id: id.clone(),
            name: name.to_owned(),
            token: token_hash(&token),
            first_seen: now,
            last_seen: now,
            ip: ip.to_string(),
            role,
        };
        // A main attached by the admin is followed: an admin's disconnect of the one before
        // doesn't carry over to it.
        let off_before = self.saved.main_off;
        if list == List::Main {
            self.saved.main_off = false;
        }
        match list {
            List::SignedIn => self.saved.devices.push(device),
            List::Paired(_) => self.saved.paired.push(device),
            List::Room => self.saved.room.push(device),
            List::Main => self.saved.main.push(device),
            List::Read => self.saved.read.push(device),
        }
        if let Err(error) = self.save() {
            // Its token is never handed out, so a device kept only here could never come in;
            // and a pairing tried again would keep it twice.
            self.saved.devices.retain(|device| device.id != id);
            self.saved.paired.retain(|device| device.id != id);
            self.saved.room.retain(|device| device.id != id);
            self.saved.main.retain(|device| device.id != id);
            self.saved.read.retain(|device| device.id != id);
            put_back(&mut self.saved, before);
            self.saved.main_off = off_before;
            return Err(error);
        }
        Ok((token, id))
    }

    /// Forgets one device, by id; true if it was remembered. It is let in no more from now on,
    /// also when that couldn't be saved (an error, until it is: asked again, it is saved again).
    pub fn forget(&mut self, id: &str) -> Result<bool, String> {
        let before = self.count();
        self.saved.devices.retain(|device| device.id != id);
        self.saved.paired.retain(|device| device.id != id);
        self.saved.room.retain(|device| device.id != id);
        self.saved.main.retain(|device| device.id != id);
        self.saved.read.retain(|device| device.id != id);
        let gone = self.count() != before;
        if self.saved.main.is_empty() {
            self.saved.main_off = false;
        }
        if gone {
            self.save_or_again(vec![id.to_owned()], None)?;
        } else if self.unsaved.as_ref().is_some_and(|unsaved| unsaved.ids.iter().any(|unsaved| unsaved == id)) {
            self.save_or_again(Vec::new(), None)?;
            return Ok(true);
        }
        Ok(gone)
    }

    /// Forgets every device, paired ones and the room phone too, and every pairing opened (and
    /// room code drawn) before lets nobody in: from now on, also when that couldn't be saved, as
    /// for [`Store::forget`].
    pub fn forget_all(&mut self) -> Result<(), String> {
        self.wiped += 1;
        let ids = self.every_device().map(|device| device.id.clone()).collect();
        self.saved.devices.clear();
        self.saved.paired.clear();
        self.saved.room.clear();
        self.saved.main.clear();
        self.saved.main_off = false;
        self.saved.read.clear();
        self.save_or_again(ids, None)
    }

    /// Notes, when someone has just signed in with the password kept as `verified`, whether it
    /// is shorter than [`SHORTEST_PASSWORD`]: the hash can't say, so this is when it can be told.
    pub fn note_password_length(&mut self, verified: &str, typed_chars: usize) {
        let short = typed_chars < SHORTEST_PASSWORD;
        if self.saved.password.as_deref() == Some(verified) && self.saved.password_short != short {
            self.saved.password_short = short;
            let _ = self.save();
        }
    }

    /// Sets a new password (already hashed, and so at least [`SHORTEST_PASSWORD`] long): every
    /// device, paired ones too, is forgotten with the old one, and every pairing opened before
    /// lets nobody in. When the file can't be written nothing changes: the password before and
    /// its devices stay, here as in the file.
    pub fn set_password(&mut self, hash: String) -> Result<(), String> {
        let before = (self.saved.clone(), self.wiped);
        self.wiped += 1;
        self.saved.password = Some(hash);
        self.saved.password_short = false;
        self.saved.devices.clear();
        self.saved.paired.clear();
        self.saved.room.clear();
        self.saved.main.clear();
        self.saved.main_off = false;
        self.saved.read.clear();
        self.save().inspect_err(|_| (self.saved, self.wiped) = before)
    }
}

/// Writes a file in a private folder, readable by this user only, all at once: a reader never
/// sees half of it.
pub fn write_private(folder: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    crate::private_folder::keep_private(folder)?;
    let target = folder.join(name);
    let partial = folder.join(format!(".{name}.partial"));
    let _ = std::fs::remove_file(&partial);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let written = (|| {
        use std::io::Write;
        let mut file = options.open(&partial)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        std::fs::rename(&partial, &target)
    })();
    written.map_err(|e| {
        let _ = std::fs::remove_file(&partial);
        tf(
            "remote.not_written",
            "Could not write {file}: {error}",
            &[("file", &target.display().to_string()), ("error", &e.to_string())],
        )
    })
}

/// Seconds since 1970.
pub fn now_seconds() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The system's random bytes, `count` of them, as a word for a cookie or an id (URL-safe
/// base64, no padding).
pub fn random_word(count: usize) -> Result<String, String> {
    let mut bytes = vec![0u8; count];
    aws_lc_rs::rand::SecureRandom::fill(&aws_lc_rs::rand::SystemRandom::new(), &mut bytes)
        .map_err(|_| t("remote.no_random", "The system's random source didn't answer.").to_owned())?;
    Ok(base64url(&bytes))
}

fn base64url(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len() * 4 / 3 + 2);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for at in 0..=chunk.len() {
            out.push(ALPHABET[(n >> (18 - 6 * at)) as usize & 63] as char);
        }
    }
    out
}

/// A token's SHA-256, in hex.
pub fn token_hash(token: &str) -> String {
    hex(aws_lc_rs::digest::digest(&aws_lc_rs::digest::SHA256, token.as_bytes()).as_ref())
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Whether two byte strings are the same, in time that depends only on their lengths.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |diff, (x, y)| diff | (x ^ y)) == 0
}

/// Whether a password may be set, saying why not: too short, or too long. Quick: nothing is hashed.
pub fn password_fits(password: &str) -> Result<(), String> {
    let chars = password.chars().count();
    if chars < SHORTEST_PASSWORD {
        return Err(tf(
            "remote.password.needs",
            "A password needs at least {n} letters, figures or signs.",
            &[("n", &SHORTEST_PASSWORD.to_string())],
        ));
    }
    if chars > LONGEST_PASSWORD {
        return Err(tf(
            "remote.password.longest",
            "A password may be at most {n} long.",
            &[("n", &LONGEST_PASSWORD.to_string())],
        ));
    }
    Ok(())
}

/// Hashes a password for keeping: argon2id with argon2's own default costs (19 MiB, two passes)
/// and a salt of 16 random bytes. Slow on purpose: never on the window's thread.
pub fn hash_password(password: &str) -> Result<String, String> {
    use argon2::password_hash::{PasswordHasher, SaltString};
    password_fits(password)?;
    let mut salt = [0u8; 16];
    aws_lc_rs::rand::SecureRandom::fill(&aws_lc_rs::rand::SystemRandom::new(), &mut salt)
        .map_err(|_| t("remote.no_random", "The system's random source didn't answer.").to_owned())?;
    let salt = SaltString::encode_b64(&salt).map_err(|e| e.to_string())?;
    argon2::Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|e| e.to_string())
}

/// Whether a password is the one kept as `hash`. Slow on purpose, as `hash_password` is.
pub fn password_is(hash: &str, password: &str) -> bool {
    use argon2::password_hash::{PasswordHash, PasswordVerifier};
    if password.len() > LONGEST_PASSWORD * 4 {
        return false;
    }
    PasswordHash::new(hash)
        .is_ok_and(|parsed| argon2::Argon2::default().verify_password(password.as_bytes(), &parsed).is_ok())
}

/// The browser a user agent names, if it names one we know.
fn browser_named(agent: &str) -> Option<&'static str> {
    let has = |word: &str| agent.contains(word);
    if has("Edg/") || has("EdgA/") || has("EdgiOS/") {
        Some("Edge")
    } else if has("OPR/") {
        Some("Opera")
    } else if has("Firefox/") || has("FxiOS/") {
        Some("Firefox")
    } else if has("Chrome/") || has("CriOS/") {
        Some("Chrome")
    } else if has("Safari/") {
        Some("Safari")
    } else {
        None
    }
}

/// Whether a user agent is that of a page shown inside another app on an iPhone or iPad (a code
/// scanner's, say), which keeps its cookies apart from Safari's: it names the device but no
/// browser. A guess to help people with, never a check: anyone can send any user agent. An iPad
/// that calls itself a Mac isn't seen, nor an app that calls itself Safari.
pub fn inside_another_app(agent: &str) -> bool {
    (agent.contains("iPhone") || agent.contains("iPad")) && browser_named(agent).is_none()
}

/// A device's name from its browser's user agent: "Safari on an iPad", "Chrome on Windows". Only
/// these few words are kept, never the whole string.
pub fn device_name(agent: &str) -> String {
    let has = |word: &str| agent.contains(word);
    let browser = browser_named(agent).unwrap_or("A browser");
    let system = if has("iPad") {
        Some("an iPad")
    } else if has("iPhone") {
        Some("an iPhone")
    } else if has("Android") {
        Some("Android")
    } else if has("Windows") {
        Some("Windows")
    } else if has("CrOS") {
        Some("a Chromebook")
    } else if has("Macintosh") || has("Mac OS X") {
        Some("a Mac")
    } else if has("Linux") {
        Some("Linux")
    } else {
        None
    };
    match system {
        Some(system) => format!("{browser} on {system}"),
        None => browser.to_owned(),
    }
}

/// The figures in a pairing code.
pub const PAIRING_DIGITS: usize = 6;
/// How long a pairing code works once it is opened.
pub const PAIRING_LASTS: Duration = Duration::from_secs(120);
/// Wrong codes, from everywhere together, that close a pairing.
pub const PAIRING_WRONG_CLOSES: u32 = 5;

/// Every code there is (1,000,000), and the random numbers below which each comes up equally
/// often (4,294 numbers each): a number drawn from there up is drawn again, as taking its
/// remainder would make the lower codes likelier.
const CODES: u32 = 10u32.pow(PAIRING_DIGITS as u32);
const CODES_DRAWN_BELOW: u32 = u32::MAX / CODES * CODES;
// Whole runs of every code below it, and fewer numbers than one more run from it up.
const _: () = assert!(CODES_DRAWN_BELOW.is_multiple_of(CODES) && u32::MAX - CODES_DRAWN_BELOW < CODES);

/// A pairing the operator opened, for a program (a button panel's module or plugin) to be
/// remembered in the role chosen: its code works once, for [`PAIRING_LASTS`], and closes after
/// [`PAIRING_WRONG_CLOSES`] wrong codes. Never copied, so a pairing spent stays spent; nor is
/// its code printed with it.
pub struct Pairing {
    code: String,
    role: Role,
    /// The store's [`Store::wiped`] when it was opened.
    wiped: u64,
    opened: Instant,
    wrong: u32,
    spent: bool,
}

/// What the right code gives: the role the pairing was opened in, and when it was opened as the
/// store counts the times every device was forgotten. Made only by a pairing, so a program is
/// always kept in the role chosen at the computer, never one it asked for.
#[derive(Debug, PartialEq, Eq)]
pub struct Pass {
    role: Role,
    wiped: u64,
}

impl Pass {
    pub fn role(&self) -> Role {
        self.role
    }
}

/// Why a program that typed the right code wasn't remembered.
#[derive(Debug, PartialEq, Eq)]
pub enum NotPaired {
    /// Every device was forgotten (a new password, Forget All) after its pairing was opened:
    /// that pairing lets nobody in.
    Wiped,
    /// No room for another device, or the file couldn't be written: in words.
    Failed(String),
}

/// What a code typed for a pairing gets.
#[derive(Debug, PartialEq, Eq)]
pub enum PairTry {
    /// The code: the program may be remembered, as the pass says. The pairing is spent.
    Right(Pass),
    /// Not the code; `closed` when it was the last wrong one the pairing takes.
    Wrong { closed: bool },
    /// The pairing has run out, has been used, or has closed after too many wrong codes.
    RunOut,
}

impl Pairing {
    /// Opens a pairing for `role`, with a new code from the system's random source, noting the
    /// store's [`Store::wiped`] as it is now.
    pub fn open(role: Role, wiped: u64, now: Instant) -> Result<Pairing, String> {
        Ok(Pairing { code: pairing_code()?, role, wiped, opened: now, wrong: 0, spent: false })
    }

    /// The code, for the operator to read out to the program.
    pub fn code(&self) -> &str {
        &self.code
    }

    pub fn role(&self) -> Role {
        self.role
    }

    /// How long the code still works; `None` once it has run out, been used or closed.
    pub fn left(&self, now: Instant) -> Option<Duration> {
        if self.spent || self.wrong >= PAIRING_WRONG_CLOSES {
            return None;
        }
        (self.opened + PAIRING_LASTS)
            .checked_duration_since(now)
            .filter(|left| !left.is_zero())
            .map(|left| left.min(PAIRING_LASTS))
    }

    /// A code typed for this pairing. Only the six figures themselves are right: nothing is
    /// trimmed or read as a number, and they are compared in time that doesn't depend on where
    /// they differ. The right code spends the pairing, so the same code at the same moment gets
    /// [`PairTry::RunOut`].
    pub fn try_code(&mut self, typed: &str, now: Instant) -> PairTry {
        if self.left(now).is_none() {
            return PairTry::RunOut;
        }
        if same(typed.as_bytes(), self.code.as_bytes()) {
            self.spent = true;
            return PairTry::Right(Pass { role: self.role, wiped: self.wiped });
        }
        self.wrong = self.wrong.saturating_add(1);
        PairTry::Wrong { closed: self.wrong >= PAIRING_WRONG_CLOSES }
    }

    /// The program that typed the right code couldn't be remembered (too many devices, or the
    /// file couldn't be written): its code works again for the time it has left. Wrong codes
    /// stay counted.
    pub fn unspend(&mut self) {
        self.spent = false;
    }
}

impl std::fmt::Debug for Pairing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Pairing")
            .field("role", &self.role)
            .field("wiped", &self.wiped)
            .field("wrong", &self.wrong)
            .field("spent", &self.spent)
            .finish_non_exhaustive()
    }
}

/// The letters and figures a room's code is drawn from: none that is read as another (no 0 or
/// O, no 1, I or L).
pub const ROOM_CODE_ALPHABET: &[u8; 31] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";

/// How many of them a room's code has (about 40 bits): short enough to type from the TV.
pub const ROOM_CODE_LETTERS: usize = 8;

/// A room code as it is shown and compared, from one as it was typed or scanned: in capitals,
/// without spaces, with its one hyphen in the middle ("k7m2q9xw" and "K7M2-Q9XW" are the same
/// code). Anything that isn't such a code comes back as it was, less its hyphens and spaces.
pub fn room_code_typed(typed: &str) -> String {
    let bare: String =
        typed.chars().filter(|c| *c != '-' && !c.is_whitespace()).map(|c| c.to_ascii_uppercase()).collect();
    if bare.len() == ROOM_CODE_LETTERS && bare.is_ascii() {
        format!("{}-{}", &bare[..ROOM_CODE_LETTERS / 2], &bare[ROOM_CODE_LETTERS / 2..])
    } else {
        bare
    }
}

/// Wrong room codes from everywhere together before a new code is drawn and every join is
/// refused for a while; wrong room codes a minute from one address before that address is
/// refused for longer. A code of 40 bits is safe only with these: at ten guesses for each code
/// drawn, and a wait after them, guessing one takes longer than anyone has.
pub const ROOM_WRONG_MOST: u32 = 10;
pub const ROOM_REFUSED_FOR: Duration = Duration::from_secs(30);
pub const ROOM_ADDRESS_MOST: usize = 10;
pub const ROOM_ADDRESS_REFUSED_FOR: Duration = Duration::from_secs(5 * 60);

/// Counts wrong room codes ([`ROOM_WRONG_MOST`] and the constants beside it). It keeps no
/// code and no guess, only when wrong ones came and from where.
#[derive(Default)]
pub struct RoomGuard {
    /// Wrong codes from everywhere since the code was drawn, or since a phone joined.
    wrong: u32,
    /// Until when every join is refused.
    refused_until: Option<Instant>,
    /// For each address: when its wrong codes of the last minute came, and until when it is
    /// refused.
    addresses: HashMap<IpAddr, (std::collections::VecDeque<Instant>, Option<Instant>)>,
}

impl RoomGuard {
    /// How long a join from an address is refused for, before its code is even looked at.
    pub fn wait(&self, ip: IpAddr, now: Instant) -> Option<Duration> {
        let own = self.addresses.get(&ip).and_then(|(_, until)| *until);
        [self.refused_until, own].into_iter().flatten().filter(|until| *until > now).map(|until| until - now).max()
    }

    /// A wrong code came from an address. `true` when it was one too many from everywhere: the
    /// room's code must be drawn anew, and every join is refused for a while.
    #[must_use]
    pub fn wrong(&mut self, ip: IpAddr, now: Instant) -> bool {
        let minute = Duration::from_secs(60);
        // Addresses neither refused nor heard from this minute are forgotten, and with too many
        // kept (each wrong code could come from an address of its own) all that aren't refused.
        let kept = |(tries, until): &(std::collections::VecDeque<Instant>, Option<Instant>)| {
            until.is_some_and(|until| until > now)
                || tries.back().is_some_and(|last| now.saturating_duration_since(*last) < minute)
        };
        self.addresses.retain(|_, of| kept(of));
        if self.addresses.len() >= MOST_ADDRESSES {
            self.addresses.retain(|_, (_, until)| until.is_some_and(|until| until > now));
        }
        let (tries, until) = self.addresses.entry(ip).or_default();
        while tries.front().is_some_and(|first| now.saturating_duration_since(*first) >= minute) {
            tries.pop_front();
        }
        tries.push_back(now);
        if tries.len() >= ROOM_ADDRESS_MOST {
            tries.clear();
            *until = Some(now + ROOM_ADDRESS_REFUSED_FOR);
        }
        self.wrong += 1;
        if self.wrong < ROOM_WRONG_MOST {
            return false;
        }
        self.wrong = 0;
        self.refused_until = Some(now + ROOM_REFUSED_FOR);
        true
    }

    /// A phone joined with the right code: the count from everywhere starts again.
    pub fn right(&mut self) {
        self.wrong = 0;
    }
}

/// A new room code as it is shown ("K7M2-Q9XW"), each letter as likely as any other.
fn room_code() -> Result<String, String> {
    let random = aws_lc_rs::rand::SystemRandom::new();
    let mut letters = String::with_capacity(ROOM_CODE_LETTERS);
    // Bytes of 248 and over are drawn again (248 is 8 times 31), so no letter is likelier.
    for _ in 0..1000 {
        let mut bytes = [0u8; 16];
        aws_lc_rs::rand::SecureRandom::fill(&random, &mut bytes)
            .map_err(|_| t("remote.no_random", "The system's random source didn't answer.").to_owned())?;
        for byte in bytes.into_iter().filter(|byte| *byte < 248) {
            letters.push(ROOM_CODE_ALPHABET[usize::from(byte) % ROOM_CODE_ALPHABET.len()] as char);
            if letters.len() == ROOM_CODE_LETTERS {
                return Ok(room_code_typed(&letters));
            }
        }
    }
    Err(t("remote.no_random", "The system's random source didn't answer.").to_owned())
}

/// The room's code, drawn at the computer (`sp remote room open`) for a phone to scan: it works
/// once, then a new one is drawn; it works only while nothing is on the audience screens (the
/// server asks the app as the phone joins). It doesn't run out. It has eight letters of 31,
/// about 40 random bits: too few to be safe alone, and safe only with [`RoomGuard`]. Ten wrong
/// codes from everywhere draw a new code and refuse every join for half a minute
/// ([`ROOM_WRONG_MOST`], [`ROOM_REFUSED_FOR`]), and an address with ten in a minute is refused
/// for five ([`ROOM_ADDRESS_MOST`]), so whoever guesses has ten tries at each code. Never
/// copied, nor printed with it.
pub struct RoomCode {
    code: String,
    /// The store's [`Store::wiped`] when it was drawn.
    wiped: u64,
    spent: bool,
}

/// What the room's code gives: when it was drawn, as the store counts the times every device was
/// forgotten. Made only by a room code.
#[derive(Debug, PartialEq, Eq)]
pub struct RoomPass {
    wiped: u64,
}

/// A room phone just kept: its token (for its cookie), its id, and the ids of the room phones it
/// took the place of.
#[derive(Debug)]
pub struct Joined {
    pub token: String,
    pub id: String,
    pub replaced: Vec<String>,
}

impl RoomCode {
    /// Draws a room code from the system's random source, noting the store's [`Store::wiped`]
    /// as it is now.
    pub fn draw(wiped: u64) -> Result<RoomCode, String> {
        Ok(RoomCode { code: room_code()?, wiped, spent: false })
    }

    /// The code, for the address the phone opens.
    pub fn code(&self) -> &str {
        &self.code
    }

    /// Whether a phone has used it (and is being kept, or was).
    pub fn spent(&self) -> bool {
        self.spent
    }

    /// A code sent for the room: right only if it is the code itself, unspent, compared in time
    /// that doesn't depend on where they differ. The right code spends it, so the same code at
    /// the same moment is wrong for the second.
    pub fn try_code(&mut self, typed: &str) -> Option<RoomPass> {
        if self.spent || !same(room_code_typed(typed).as_bytes(), self.code.as_bytes()) {
            return None;
        }
        self.spent = true;
        Some(RoomPass { wiped: self.wiped })
    }

    /// The phone that sent the right code wasn't let in (the screens were in use, there was no
    /// room for another device, or the file couldn't be written): the code works again.
    pub fn unspend(&mut self) {
        self.spent = false;
    }

    /// A new code in this one's place, drawn as it was (it lets nobody in if every device was
    /// forgotten since this one was drawn).
    pub fn redrawn(&self) -> Result<RoomCode, String> {
        RoomCode::draw(self.wiped)
    }
}

impl std::fmt::Debug for RoomCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomCode").field("wiped", &self.wiped).field("spent", &self.spent).finish_non_exhaustive()
    }
}

/// A new pairing code: [`PAIRING_DIGITS`] figures, each code as likely as any other.
fn pairing_code() -> Result<String, String> {
    let random = aws_lc_rs::rand::SystemRandom::new();
    // About one number in 4,440 is drawn again; a thousand in a row is a broken random source.
    for _ in 0..1000 {
        let mut bytes = [0u8; 4];
        aws_lc_rs::rand::SecureRandom::fill(&random, &mut bytes)
            .map_err(|_| t("remote.no_random", "The system's random source didn't answer.").to_owned())?;
        if let Some(code) = code_of(u32::from_be_bytes(bytes)) {
            return Ok(code);
        }
    }
    Err(t("remote.no_random", "The system's random source didn't answer.").to_owned())
}

/// The code a random number makes: its remainder by a million, in six figures; `None` from
/// [`CODES_DRAWN_BELOW`] up, where the lower codes would come up once more than the rest.
fn code_of(drawn: u32) -> Option<String> {
    (drawn < CODES_DRAWN_BELOW).then(|| format!("{:0width$}", drawn % CODES, width = PAIRING_DIGITS))
}

/// The most characters a program's name keeps.
const LONGEST_PROGRAM_NAME: usize = 60;

/// A name a program gave itself when it paired ("Companion on studio-pc"), made fit to keep,
/// show and log: control characters, the characters that turn text around and the ones that
/// show nothing ([`unseen`]) become spaces, each run of spaces one, and it is cut at 60
/// characters. A name left with nothing in it is "A paired device".
pub fn program_name(asked: &str) -> String {
    let spaced: String = asked.chars().map(|c| if c.is_control() || unseen(c) { ' ' } else { c }).collect();
    let joined = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let cut: String = joined.chars().take(LONGEST_PROGRAM_NAME).collect();
    match cut.trim_end() {
        "" => tg("remote.paired.unnamed", "A paired device").to_owned(),
        name => name.to_owned(),
    }
}

/// The characters a name may not keep, though they are no control characters: the ones that
/// turn text around (U+202A–U+202E, U+2066–U+2069), and the ones that show nothing, which
/// could make two names that look alike differ (a soft hyphen, the marks of a direction,
/// zero-width spaces and joiners, invisible operators, the byte-order mark, interlinear
/// annotation, tags).
fn unseen(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{61c}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{206a}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{e0001}'
            | '\u{e0020}'..='\u{e007f}'
    )
}

/// Wrong passwords from one address, and how long it must wait.
#[derive(Clone, Copy, Debug)]
struct Tries {
    wrong: u32,
    wait_until: Instant,
    last: Instant,
}

/// Slows down guessing. The first few wrong passwords from an address are answered at once;
/// then each must wait twice as long as the one before (1 s, 2 s, 4 s… up to a minute); ten in
/// a row shut the address out for a quarter of an hour. Past 30 wrong passwords a minute from
/// everywhere together, every address waits out the rest of that minute. A right password
/// clears its address.
pub struct Guard {
    tries: HashMap<IpAddr, Tries>,
    /// Wrong passwords from everywhere in the minute that began then.
    minute: (Instant, u32),
    /// Wrong passwords from everywhere lately (one less for each half minute without one), and
    /// when the last came: past a few, every sign-in waits, longer the more there are.
    everyone: (f64, Instant),
    /// When the wrong passwords of the last hour came, for Settings and the status line.
    lately: std::collections::VecDeque<Instant>,
}

/// Wrong passwords answered at once before waits begin.
const FREE_TRIES: u32 = 3;
/// Wrong passwords in a row that shut an address out.
const SHUT_OUT_AFTER: u32 = 10;
const SHUT_OUT_FOR: Duration = Duration::from_secs(15 * 60);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// Wrong passwords a minute from everywhere together.
const MOST_A_MINUTE: u32 = 30;
/// Addresses remembered at once; the one heard from longest ago goes first.
const MOST_ADDRESSES: usize = 1024;
/// Wrong passwords from everywhere, lately, before every sign-in waits; and the longest wait
/// that grows to.
const EVERYONE_FREE: f64 = 10.0;
const EVERYONE_LONGEST: Duration = Duration::from_secs(120);

impl Default for Guard {
    fn default() -> Guard {
        Guard {
            tries: HashMap::new(),
            minute: (Instant::now(), 0),
            everyone: (0.0, Instant::now()),
            lately: std::collections::VecDeque::new(),
        }
    }
}

impl Guard {
    /// How long an address must wait before its password is even looked at; `None` when it may
    /// try now.
    pub fn wait(&self, ip: IpAddr, now: Instant) -> Option<Duration> {
        let minute = (self.minute.1 >= MOST_A_MINUTE && now < self.minute.0 + Duration::from_secs(60))
            .then(|| self.minute.0 + Duration::from_secs(60) - now);
        let own = self.tries.get(&ip).filter(|t| t.wait_until > now).map(|t| t.wait_until - now);
        let (_, last) = self.everyone;
        let everyone =
            Some(last + everyone_wait(self.everyone_now(now))).filter(|until| *until > now).map(|until| until - now);
        [own, minute, everyone].into_iter().flatten().max()
    }

    /// Wrong passwords from everywhere lately, as of `now`.
    fn everyone_now(&self, now: Instant) -> f64 {
        let (count, last) = self.everyone;
        (count - now.saturating_duration_since(last).as_secs_f64() / 30.0).max(0.0)
    }

    /// Wrong passwords in the hour before `now`.
    pub fn wrong_lately(&self, now: Instant) -> usize {
        self.lately.iter().filter(|at| now.saturating_duration_since(**at) < Duration::from_secs(3600)).count()
    }

    /// A wrong password from an address: returns how long it must now wait, if at all.
    pub fn wrong(&mut self, ip: IpAddr, now: Instant) -> Option<Duration> {
        if now >= self.minute.0 + Duration::from_secs(60) {
            self.minute = (now, 0);
        }
        self.minute.1 += 1;
        self.everyone = (self.everyone_now(now) + 1.0, now);
        self.lately.push_back(now);
        while self.lately.front().is_some_and(|at| now.saturating_duration_since(*at) >= Duration::from_secs(3600)) {
            self.lately.pop_front();
        }
        if self.lately.len() > 10_000 {
            self.lately.pop_front();
        }
        if !self.tries.contains_key(&ip) && self.tries.len() >= MOST_ADDRESSES {
            let oldest = self.tries.iter().min_by_key(|(_, t)| t.last).map(|(ip, _)| *ip);
            if let Some(oldest) = oldest {
                self.tries.remove(&oldest);
            }
        }
        let tries = self.tries.entry(ip).or_insert(Tries { wrong: 0, wait_until: now, last: now });
        tries.wrong += 1;
        tries.last = now;
        let wait = if tries.wrong >= SHUT_OUT_AFTER {
            SHUT_OUT_FOR
        } else if tries.wrong > FREE_TRIES {
            Duration::from_secs(1u64 << (tries.wrong - FREE_TRIES - 1).min(6)).min(LONGEST_WAIT)
        } else {
            Duration::ZERO
        };
        tries.wait_until = now + wait;
        self.wait(ip, now)
    }

    /// The right password from an address: it starts afresh.
    pub fn right(&mut self, ip: IpAddr) {
        self.tries.remove(&ip);
    }
}

/// How long every sign-in waits after the last wrong password, for so many lately from
/// everywhere: nothing up to [`EVERYONE_FREE`], then 1 s, doubling every five more, up to
/// [`EVERYONE_LONGEST`].
fn everyone_wait(lately: f64) -> Duration {
    if lately <= EVERYONE_FREE {
        return Duration::ZERO;
    }
    let doublings = ((lately - EVERYONE_FREE) / 5.0).floor().min(10.0);
    Duration::from_secs_f64(2f64.powf(doublings)).min(EVERYONE_LONGEST)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the right code of a pairing opened in `role`, as `store` is now, gives.
    fn pass(store: &Store, role: Role) -> Pass {
        Pass { role, wiped: store.wiped() }
    }

    /// The right code's answer from a pairing opened in `role` before anything was forgotten.
    fn right(role: Role) -> PairTry {
        PairTry::Right(Pass { role, wiped: 0 })
    }

    fn folder(name: &str) -> PathBuf {
        let folder = crate::test_folder::folder().join(format!("sp-remote-auth-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    #[test]
    fn a_password_is_kept_only_as_a_salted_argon2id_hash() {
        let hash = hash_password("correct horse").expect("hashed");
        assert!(hash.starts_with("$argon2id$"), "{hash}");
        assert!(!hash.contains("correct horse"));
        assert!(password_is(&hash, "correct horse"));
        assert!(!password_is(&hash, "correct hors"));
        assert!(!password_is("not a hash", "correct horse"));
        // The same password twice has two salts, so two hashes.
        assert_ne!(hash, hash_password("correct horse").expect("hashed"));
        assert!(hash_password("short").is_err());
        assert!(hash_password("nine char").is_err(), "at least ten");
        assert!(hash_password("ten chars!").is_ok());
        assert!(hash_password(&"x".repeat(LONGEST_PASSWORD + 1)).is_err());
    }

    #[test]
    fn a_device_is_found_by_its_token_and_forgotten_with_it_or_a_new_password() {
        let folder = folder("devices");
        let ip: IpAddr = "192.168.1.20".parse().unwrap();
        let mut store = Store::open(&folder);
        assert_eq!(store.saved.port, DEFAULT_PORT);
        let first = hash_password("first password").expect("hashed");
        store.set_password(first.clone()).expect("set");
        let (token, id) = store.remember("Safari on an iPad", ip, &first).expect("remembered");
        assert!(token.len() >= 43, "a 256-bit token: {token}");
        assert_eq!(store.device_of(&token).map(|d| d.id.clone()), Some(id.clone()));
        assert!(store.device_of("a token nobody was given").is_none());
        // Only the token's hash is written down.
        let written = std::fs::read_to_string(folder.join("settings.json")).expect("written");
        assert!(!written.contains(&token));
        assert!(written.contains(&token_hash(&token)));
        // Read again, it still lets the device in.
        let mut again = Store::open(&folder);
        assert!(again.device_of(&token).is_some());
        assert_eq!(again.forget(&id), Ok(true));
        assert!(again.device_of(&token).is_none());
        // A new password forgets every device.
        let (token, _) = again.remember("Chrome on Windows", ip, &first).expect("remembered");
        let second = hash_password("another password").expect("hashed");
        again.set_password(second.clone()).expect("set");
        assert!(again.device_of(&token).is_none());
        // A sign-in checked against the old password, finishing after the change, is refused.
        assert!(again.remember("Chrome on Windows", ip, &first).is_err());
        assert!(again.remember("Chrome on Windows", ip, &second).is_ok());
        again.forget_all().expect("saved");
        assert!(Store::open(&folder).saved.devices.is_empty());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(folder.join("settings.json")).expect("there").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
            let mode = std::fs::metadata(&folder).expect("there").permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn wrong_passwords_wait_longer_and_longer_then_shut_the_address_out() {
        let mut guard = Guard::default();
        let ip: IpAddr = "10.0.0.5".parse().unwrap();
        let other: IpAddr = "10.0.0.6".parse().unwrap();
        let now = Instant::now();
        assert_eq!(guard.wait(ip, now), None);
        for _ in 0..FREE_TRIES {
            assert_eq!(guard.wrong(ip, now), None);
        }
        assert_eq!(guard.wrong(ip, now), Some(Duration::from_secs(1)));
        assert_eq!(guard.wrong(ip, now), Some(Duration::from_secs(2)));
        assert_eq!(guard.wrong(ip, now), Some(Duration::from_secs(4)));
        assert_eq!(guard.wait(other, now), None, "another address is not held up");
        for _ in 0..(SHUT_OUT_AFTER - FREE_TRIES - 3) {
            guard.wrong(ip, now);
        }
        assert_eq!(guard.wait(ip, now), Some(SHUT_OUT_FOR));
        assert_eq!(guard.wait(ip, now + SHUT_OUT_FOR), None);
        guard.right(ip);
        assert_eq!(guard.wait(ip, now), None);
    }

    #[test]
    fn too_many_wrong_passwords_from_everywhere_hold_everyone_for_the_minute() {
        let mut guard = Guard::default();
        let now = Instant::now();
        for n in 0..MOST_A_MINUTE {
            guard.wrong(IpAddr::from([10, 0, (n / 200) as u8, (n % 200) as u8]), now);
        }
        let newcomer: IpAddr = "10.9.9.9".parse().unwrap();
        assert!(guard.wait(newcomer, now + Duration::from_secs(1)).is_some());
        assert_eq!(guard.wait(newcomer, now + Duration::from_secs(61)), None);
    }

    #[test]
    fn wrong_passwords_from_everywhere_slow_every_sign_in_more_and_more() {
        let mut guard = Guard::default();
        let now = Instant::now();
        let fresh: IpAddr = "10.9.9.9".parse().unwrap();
        // Two wrong ones from each of many addresses (none waits on its own account).
        let mut n = 0u32;
        let mut wrong = |guard: &mut Guard, times: u32| {
            for _ in 0..times {
                n += 1;
                guard.wrong(IpAddr::from([10, 1, (n / 2 / 200) as u8, (n / 2 % 200) as u8]), now);
            }
        };
        wrong(&mut guard, 10);
        assert_eq!(guard.wait(fresh, now), None, "a few are let be");
        wrong(&mut guard, 1);
        assert_eq!(guard.wait(fresh, now), Some(Duration::from_secs(1)));
        wrong(&mut guard, 5);
        assert_eq!(guard.wait(fresh, now), Some(Duration::from_secs(2)));
        wrong(&mut guard, 5);
        assert_eq!(guard.wait(fresh, now), Some(Duration::from_secs(4)));
        // Quiet for a while, it eases off.
        assert_eq!(guard.wait(fresh, now + Duration::from_secs(600)), None);
        assert_eq!(guard.wrong_lately(now), 21);
        assert_eq!(guard.wrong_lately(now + Duration::from_secs(3601)), 0);
        assert_eq!(everyone_wait(1000.0), EVERYONE_LONGEST);
    }

    #[test]
    fn a_saved_password_that_is_too_short_is_noted_when_it_is_typed() {
        let folder = folder("short");
        let mut store = Store::open(&folder);
        let hash = hash_password("a long password").expect("hashed");
        store.set_password(hash.clone()).expect("set");
        assert!(!store.saved.password_short, "a password set now is long enough");
        // One saved before a shortest length was asked for can only be told when it is typed.
        store.note_password_length(&hash, 6);
        assert!(store.saved.password_short);
        assert!(Store::open(&folder).saved.password_short, "kept");
        store.note_password_length("another hash", 20);
        assert!(store.saved.password_short, "only the password kept is noted");
        store.set_password(hash_password("a better password").expect("hashed")).expect("set");
        assert!(!store.saved.password_short, "a new password clears it");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_device_unused_for_half_a_year_is_forgotten() {
        let folder = folder("unused");
        let ip: IpAddr = "192.168.1.30".parse().unwrap();
        let mut store = Store::open(&folder);
        let hash = hash_password("a long password").expect("hashed");
        store.set_password(hash.clone()).expect("set");
        let (old, _) = store.remember("Safari on an iPad", ip, &hash).expect("remembered");
        let (recent, _) = store.remember("Chrome on Windows", ip, &hash).expect("remembered");
        let now = now_seconds();
        let old_id = store.saved.devices[0].id.clone();
        store.saved.devices[0].last_seen = now - FORGET_UNUSED_AFTER - 1;
        // Not let in even before it is forgotten.
        assert!(store.device_of(&old).is_none());
        assert!(store.device_of(&recent).is_some());
        assert_eq!(store.forget_unused(now), vec![old_id]);
        assert_eq!(store.saved.devices.len(), 1);
        assert!(store.forget_unused(now).is_empty());
        // Signing in forgets them too, so they don't take the places of the rest.
        let (_, _) = store.remember("Firefox on Linux", ip, &hash).expect("remembered");
        store.saved.devices[0].last_seen = now - FORGET_UNUSED_AFTER - 1;
        let stale_id = store.saved.devices[0].id.clone();
        store.remember("Edge on Windows", ip, &hash).expect("remembered");
        assert!(store.saved.devices.iter().all(|d| d.id != stale_id));
        assert_eq!(store.saved.devices.len(), 2);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_guard_remembers_a_bounded_number_of_addresses() {
        let mut guard = Guard::default();
        let now = Instant::now();
        for n in 0..(MOST_ADDRESSES as u32 + 10) {
            guard.wrong(IpAddr::from(n.to_be_bytes()), now + Duration::from_millis(u64::from(n)));
        }
        assert_eq!(guard.tries.len(), MOST_ADDRESSES);
    }

    #[test]
    fn a_device_is_named_by_its_browser_and_system_only() {
        let ipad = "Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1";
        assert_eq!(device_name(ipad), "Safari on an iPad");
        let chrome = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36";
        assert_eq!(device_name(chrome), "Chrome on Windows");
        let edge =
            "Mozilla/5.0 (Windows NT 10.0) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36 Edg/120.0";
        assert_eq!(device_name(edge), "Edge on Windows");
        assert_eq!(device_name("<script>alert(1)</script>"), "A browser");
    }

    #[test]
    fn random_words_are_url_safe_and_differ() {
        let a = random_word(32).expect("random");
        let b = random_word(32).expect("random");
        assert_ne!(a, b);
        assert_eq!(a.len(), 43);
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'));
        assert_eq!(base64url(b"hi"), "aGk");
        assert_eq!(base64url(b"any carnal pleas"), "YW55IGNhcm5hbCBwbGVhcw");
    }

    fn six_digits(code: &str) -> bool {
        code.len() == PAIRING_DIGITS && code.bytes().all(|b| b.is_ascii_digit())
    }

    /// A six-digit code that isn't `code`.
    fn another_code(code: &str) -> String {
        let last = code.as_bytes()[PAIRING_DIGITS - 1] - b'0';
        format!("{}{}", &code[..PAIRING_DIGITS - 1], (last + 1) % 10)
    }

    #[test]
    fn a_pairing_code_is_six_digits_and_works_once_within_two_minutes() {
        let t0 = Instant::now();
        let mut pairing = Pairing::open(Role::Buttons, 0, t0).expect("opened");
        let code = pairing.code().to_owned();
        assert!(six_digits(&code), "{code}");
        assert_eq!(pairing.role(), Role::Buttons);
        assert_eq!(pairing.left(t0), Some(PAIRING_LASTS));
        assert_eq!(pairing.try_code(&code, t0 + Duration::from_secs(119)), right(Role::Buttons));
        // A used pairing is spent: the same code again is too late.
        assert_eq!(pairing.try_code(&code, t0 + Duration::from_secs(119)), PairTry::RunOut);
        assert_eq!(pairing.left(t0 + Duration::from_secs(119)), None);
        // One never used runs out after two minutes.
        let mut fresh = Pairing::open(Role::Buttons, 0, t0).expect("opened");
        let code = fresh.code().to_owned();
        assert_eq!(fresh.left(t0 + Duration::from_secs(119)), Some(Duration::from_secs(1)));
        assert_eq!(fresh.left(t0 + PAIRING_LASTS), None, "two minutes to the instant is over");
        assert_eq!(fresh.try_code(&code, t0 + Duration::from_secs(121)), PairTry::RunOut);
        assert_eq!(fresh.left(t0 + Duration::from_secs(121)), None);
        // Asked about a moment before it opened, it still has only its two minutes.
        let later = Pairing::open(Role::Control, 0, t0 + Duration::from_secs(10)).expect("opened");
        assert_eq!(later.left(t0), Some(PAIRING_LASTS));
        // Its code is never printed with it.
        assert!(!format!("{fresh:?}").contains(&code), "{fresh:?}");
    }

    #[test]
    fn five_wrong_codes_close_the_pairing() {
        let t0 = Instant::now();
        let mut pairing = Pairing::open(Role::Control, 0, t0).expect("opened");
        let code = pairing.code().to_owned();
        // Anything but the six figures themselves is wrong: nothing is trimmed or read as a number.
        let wrong = [another_code(&code), format!(" {code}"), code[..PAIRING_DIGITS - 1].to_owned(), String::new()];
        assert_eq!(wrong.len() as u32, PAIRING_WRONG_CLOSES - 1);
        for typed in &wrong {
            assert_eq!(pairing.try_code(typed, t0), PairTry::Wrong { closed: false }, "{typed:?}");
        }
        assert_eq!(pairing.try_code(&format!("{code}\n"), t0), PairTry::Wrong { closed: true });
        assert_eq!(pairing.try_code(&code, t0), PairTry::RunOut, "closed, the right code is too late");
        assert_eq!(pairing.left(t0), None);
    }

    #[test]
    fn a_spent_pairing_works_again_only_when_unspent_in_time() {
        let t0 = Instant::now();
        let mut pairing = Pairing::open(Role::Buttons, 0, t0).expect("opened");
        let code = pairing.code().to_owned();
        assert_eq!(pairing.try_code(&another_code(&code), t0), PairTry::Wrong { closed: false });
        assert_eq!(pairing.try_code(&code, t0), right(Role::Buttons));
        // The device couldn't be remembered: the same code works again, its wrong codes still counted.
        pairing.unspend();
        assert_eq!(pairing.left(t0), Some(PAIRING_LASTS));
        for _ in 2..PAIRING_WRONG_CLOSES {
            assert_eq!(pairing.try_code(&another_code(&code), t0), PairTry::Wrong { closed: false });
        }
        assert_eq!(pairing.try_code(&code, t0), right(Role::Buttons));
        // Unspent, a closed one stays closed and one run out stays run out.
        pairing.unspend();
        assert_eq!(pairing.try_code(&another_code(&code), t0), PairTry::Wrong { closed: true });
        pairing.unspend();
        assert_eq!(pairing.try_code(&code, t0), PairTry::RunOut);
        let mut late = Pairing::open(Role::Buttons, 0, t0).expect("opened");
        let code = late.code().to_owned();
        assert_eq!(late.try_code(&code, t0 + Duration::from_secs(60)), right(Role::Buttons));
        late.unspend();
        assert_eq!(late.try_code(&code, t0 + PAIRING_LASTS), PairTry::RunOut);
    }

    #[test]
    fn codes_are_spread_over_every_six_digit_number() {
        // Numbers drawn from 4,294,000,000 up are drawn again, so each code has 4,294 numbers.
        assert_eq!(CODES_DRAWN_BELOW, 4_294_000_000);
        assert_eq!(code_of(0).as_deref(), Some("000000"));
        assert_eq!(code_of(42).as_deref(), Some("000042"));
        assert_eq!(code_of(4_293_999_999).as_deref(), Some("999999"));
        assert_eq!(code_of(4_294_000_000), None);
        assert_eq!(code_of(u32::MAX), None);
        let now = Instant::now();
        let codes: Vec<String> =
            (0..2000).map(|_| Pairing::open(Role::Buttons, 0, now).expect("opened").code().to_owned()).collect();
        assert!(codes.iter().all(|code| six_digits(code)), "{codes:?}");
        let distinct: std::collections::HashSet<&String> = codes.iter().collect();
        assert!(distinct.len() >= 1990, "only {} distinct", distinct.len());
        let firsts: std::collections::HashSet<u8> = codes.iter().map(|code| code.as_bytes()[0]).collect();
        assert_eq!(firsts.len(), 10, "first figures {firsts:?}");
    }

    #[test]
    fn a_paired_device_is_kept_with_its_role_and_only_its_tokens_hash() {
        let folder = folder("paired");
        let ip: IpAddr = "192.168.1.40".parse().unwrap();
        let mut store = Store::open(&folder);
        let (token, id) =
            store.remember_paired("Companion on studio-pc", pass(&store, Role::Buttons), ip).expect("remembered");
        assert!(token.len() >= 43, "a 256-bit token: {token}");
        // Kept in a list of its own, apart from the pages signed in with the password.
        assert!(store.saved.devices.is_empty());
        let device = store.saved.paired.iter().find(|d| d.id == id).expect("kept");
        assert_eq!(device.role, Role::Buttons);
        assert_eq!(device.name, "Companion on studio-pc");
        assert_ne!(device.token, token);
        assert_eq!(device.token, token_hash(&token));
        assert_eq!(store.device_of(&token).map(|d| d.id.clone()), Some(id.clone()));
        assert!(store.remembers(&id));
        let written = std::fs::read_to_string(folder.join("settings.json")).expect("written");
        assert!(!written.contains(&token));
        let file: serde_json::Value = serde_json::from_str(&written).expect("JSON");
        assert_eq!(file["paired"][0]["id"], id.as_str(), "{written}");
        assert_eq!(file["paired"][0]["role"], "buttons", "{written}");
        assert_eq!(file["devices"], serde_json::json!([]), "{written}");
        let again = Store::open(&folder);
        assert_eq!(again.device_of(&token).map(|d| d.role), Some(Role::Buttons));
        // A device signed in with the password is Control, and says so in the file too.
        let hash = hash_password("a long password").expect("hashed");
        store.set_password(hash.clone()).expect("set");
        let (page, page_id) = store.remember("Safari on an iPad", ip, &hash).expect("remembered");
        assert_eq!(store.device_of(&page).map(|d| d.role), Some(Role::Control));
        assert!(store.saved.devices.iter().any(|d| d.id == page_id));
        let written = std::fs::read_to_string(folder.join("settings.json")).expect("written");
        assert!(written.contains(r#""role": "control""#), "{written}");
        // The name is kept cleaned, whoever asked.
        let (odd, _) = store.remember_paired("Deck\u{202e}one\n", pass(&store, Role::Control), ip).expect("remembered");
        assert_eq!(store.device_of(&odd).map(|d| d.name.clone()), Some("Deck one".to_owned()));
        let _ = std::fs::remove_dir_all(&folder);
    }

    fn a_device(id: &str, ip: IpAddr, role: Role) -> Device {
        let now = now_seconds();
        Device {
            id: id.to_owned(),
            name: "Safari on an iPad".to_owned(),
            token: token_hash(&format!("token of {id}")),
            first_seen: now,
            last_seen: now,
            ip: ip.to_string(),
            role,
        }
    }

    #[test]
    fn a_paired_device_takes_a_place_as_any_device_does() {
        let folder = folder("paired-full");
        let ip: IpAddr = "192.168.1.41".parse().unwrap();
        let mut store = Store::open(&folder);
        let hash = hash_password("a long password").expect("hashed");
        store.set_password(hash.clone()).expect("set");
        // The two lists together hold the 50 places.
        for n in 0..30 {
            store.saved.devices.push(a_device(&format!("d{n}"), ip, Role::Control));
        }
        for n in 0..(MOST_DEVICES - 30) {
            store.saved.paired.push(a_device(&format!("p{n}"), ip, Role::Buttons));
        }
        let Err(NotPaired::Failed(full)) =
            store.remember_paired("Companion on studio-pc", pass(&store, Role::Buttons), ip)
        else {
            panic!("full")
        };
        assert!(full.contains("devices are remembered already"), "{full}");
        let full = store.remember("Chrome on Windows", ip, &hash).expect_err("full");
        assert!(full.contains("devices are remembered already"), "{full}");
        assert_eq!(store.saved.devices.len() + store.saved.paired.len(), MOST_DEVICES);
        // One not seen for half a year makes room, in either list.
        store.saved.paired[0].last_seen = now_seconds() - FORGET_UNUSED_AFTER - 1;
        let (token, _) =
            store.remember_paired("Companion on studio-pc", pass(&store, Role::Buttons), ip).expect("remembered");
        assert!(store.device_of(&token).is_some());
        assert!(store.saved.paired.iter().all(|d| d.id != "p0"));
        store.saved.paired[0].last_seen = now_seconds() - FORGET_UNUSED_AFTER - 1;
        let (page, _) = store.remember("Chrome on Windows", ip, &hash).expect("remembered");
        assert!(store.device_of(&page).is_some());
        assert_eq!(store.saved.devices.len(), 31);
        assert_eq!(store.saved.devices.len() + store.saved.paired.len(), MOST_DEVICES);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn forgetting_reaches_paired_devices() {
        let folder = folder("paired-forget");
        let ip: IpAddr = "192.168.1.44".parse().unwrap();
        let later: IpAddr = "192.168.1.45".parse().unwrap();
        let mut store = Store::open(&folder);
        let (one, one_id) =
            store.remember_paired("Companion on studio-pc", pass(&store, Role::Buttons), ip).expect("remembered");
        let (two, two_id) =
            store.remember_paired("Stream Deck plugin", pass(&store, Role::Control), ip).expect("remembered");
        let (three, three_id) =
            store.remember_paired("Bitfocus Companion", pass(&store, Role::Buttons), ip).expect("remembered");
        // Seen, it is noted as any device is.
        store.seen(&two_id, later);
        assert_eq!(store.device_of(&two).map(|d| d.ip.clone()), Some(later.to_string()));
        // Forgotten by its id, here and in the file.
        assert_eq!(store.forget(&one_id), Ok(true));
        assert!(store.device_of(&one).is_none());
        assert!(!store.remembers(&one_id));
        assert!(Store::open(&folder).device_of(&one).is_none());
        assert_eq!(store.forget(&one_id), Ok(false), "already forgotten");
        // Not seen for half a year: not let in, then forgotten.
        let now = now_seconds();
        store.saved.paired.iter_mut().find(|d| d.id == three_id).expect("there").last_seen =
            now - FORGET_UNUSED_AFTER - 1;
        assert!(store.device_of(&three).is_none());
        assert_eq!(store.forget_unused(now), vec![three_id.clone()]);
        assert!(!store.remembers(&three_id));
        // Forget All forgets the paired ones too.
        assert!(store.remembers(&two_id));
        store.forget_all().expect("saved");
        assert!(store.device_of(&two).is_none());
        assert!(Store::open(&folder).saved.paired.is_empty());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn an_older_build_drops_paired_devices_instead_of_letting_them_in() {
        // What a build from before pairing knows of the file: no roles and no paired list. Serde
        // passes over what it doesn't know, and that build writes back only what it knows.
        #[derive(Serialize, Deserialize)]
        struct Before {
            #[serde(default)]
            on: bool,
            #[serde(default = "default_port")]
            port: u16,
            #[serde(default, skip_serializing_if = "Option::is_none")]
            password: Option<String>,
            #[serde(default)]
            devices: Vec<BeforeDevice>,
        }
        #[derive(Serialize, Deserialize)]
        struct BeforeDevice {
            id: String,
            name: String,
            token: String,
            first_seen: u64,
            last_seen: u64,
            ip: String,
        }
        let folder = folder("older-build");
        let ip: IpAddr = "192.168.1.46".parse().unwrap();
        let mut store = Store::open(&folder);
        let hash = hash_password("a long password").expect("hashed");
        store.set_password(hash.clone()).expect("set");
        let (page, _) = store.remember("Safari on an iPad", ip, &hash).expect("remembered");
        let (program, _) =
            store.remember_paired("Companion on studio-pc", pass(&store, Role::Buttons), ip).expect("remembered");
        let written = std::fs::read(folder.join("settings.json")).expect("written");
        let before: Before = serde_json::from_slice(&written).expect("an older build reads it");
        // That build lets in only the page: the program's token is nowhere it looks.
        let hashes: Vec<&str> = before.devices.iter().map(|d| d.token.as_str()).collect();
        assert_eq!(hashes, vec![token_hash(&page).as_str()]);
        // It saves, and this build reads its file: nothing paired is left, and the page is Control.
        std::fs::write(folder.join("settings.json"), serde_json::to_vec_pretty(&before).expect("JSON"))
            .expect("written");
        let after = Store::open(&folder);
        assert!(after.saved.paired.is_empty());
        assert!(after.device_of(&program).is_none());
        assert_eq!(after.device_of(&page).map(|d| d.role), Some(Role::Control));
        let _ = std::fs::remove_dir_all(&folder);
    }

    fn room_pass(store: &Store) -> RoomPass {
        RoomCode::draw(store.wiped()).expect("drawn").try_code_of_itself()
    }

    impl RoomCode {
        /// The code tried with itself: the pass a phone that scanned it would get.
        fn try_code_of_itself(mut self) -> RoomPass {
            let code = self.code.clone();
            self.try_code(&code).expect("right")
        }
    }

    #[test]
    fn a_room_code_is_eight_unmistakable_letters_and_works_once() {
        let mut code = RoomCode::draw(0).expect("drawn");
        let typed = code.code().to_owned();
        // Shown as K7M2-Q9XW: eight from the alphabet, a hyphen in the middle.
        assert_eq!((typed.len(), typed.as_bytes()[4]), (9, b'-'), "its shape");
        let letters = typed.replace('-', "");
        assert_eq!(letters.len(), ROOM_CODE_LETTERS);
        assert!(letters.bytes().all(|b| ROOM_CODE_ALPHABET.contains(&b)), "only the alphabet's letters");
        for unclear in *b"01ILO" {
            assert!(!ROOM_CODE_ALPHABET.contains(&unclear));
        }
        // Many drawn: all differ here (a repeat among 500 of 31^8 is a broken source), and
        // every letter of the alphabet turns up.
        let drawn: Vec<String> = (0..500).map(|_| RoomCode::draw(0).expect("drawn").code().to_owned()).collect();
        let different: std::collections::HashSet<&String> = drawn.iter().collect();
        assert_eq!(different.len(), drawn.len());
        for letter in ROOM_CODE_ALPHABET {
            assert!(drawn.iter().any(|code| code.bytes().any(|b| b == *letter)), "{}", *letter as char);
        }
        // A wrong code: a part of it, one letter changed, nothing.
        let last = if typed.ends_with('2') { '3' } else { '2' };
        for wrong in [typed[..8].to_owned(), format!("{}{last}", &typed[..8]), String::new()] {
            assert_eq!(code.try_code(&wrong), None);
        }
        assert!(!code.spent(), "wrong codes don't spend it");
        assert_eq!(code.try_code(&typed), Some(RoomPass { wiped: 0 }));
        assert!(code.spent());
        assert_eq!(code.try_code(&typed), None, "it works once");
        // Given back when the phone wasn't let in, it works again, once.
        code.unspend();
        assert!(code.try_code(&typed).is_some());
        assert_eq!(code.try_code(&typed), None);
        // Its code is never printed with it.
        assert!(!format!("{code:?}").contains(&typed));
    }

    #[test]
    fn a_room_code_is_taken_in_any_case_with_or_without_its_hyphen() {
        assert_eq!(room_code_typed("k7m2q9xw"), "K7M2-Q9XW");
        assert_eq!(room_code_typed("K7M2-Q9XW"), "K7M2-Q9XW");
        assert_eq!(room_code_typed(" k7m2 - q9xw\n"), "K7M2-Q9XW");
        // What isn't a code is left without a hyphen, never cut in the middle of a letter.
        assert_eq!(room_code_typed("k7m2"), "K7M2");
        assert_eq!(room_code_typed("пароль12"), "пароль12");
        for typed in [
            |code: &str| code.to_lowercase(),
            |code: &str| code.replace('-', ""),
            |code: &str| format!(" {} ", code.to_lowercase().replace('-', " ")),
        ] {
            let mut code = RoomCode::draw(0).expect("drawn");
            let as_typed = typed(code.code());
            assert!(code.try_code(&as_typed).is_some(), "typed another way");
        }
    }

    #[test]
    fn ten_wrong_room_codes_from_everywhere_ask_for_a_new_code_and_refuse_every_join_for_half_a_minute() {
        let t0 = Instant::now();
        let mut guard = RoomGuard::default();
        let address = |n: u8| IpAddr::from([192, 168, 1, n]);
        // Each from an address of its own, so no address has too many.
        for n in 1..ROOM_WRONG_MOST as u8 {
            assert!(!guard.wrong(address(n), t0), "the {n}th");
            assert_eq!(guard.wait(address(n), t0), None);
        }
        assert!(guard.wrong(address(100), t0), "the tenth: a new code");
        // Everyone waits, also an address never heard from.
        assert_eq!(guard.wait(address(200), t0), Some(ROOM_REFUSED_FOR));
        assert_eq!(guard.wait(address(200), t0 + ROOM_REFUSED_FOR), None);
        // The count starts again for the new code, and a phone that joins clears it.
        let t1 = t0 + Duration::from_secs(120);
        for n in 1..ROOM_WRONG_MOST as u8 {
            assert!(!guard.wrong(address(n), t1));
        }
        guard.right();
        assert!(!guard.wrong(address(50), t1), "counted from nothing after a join");
    }

    #[test]
    fn ten_wrong_room_codes_a_minute_from_one_address_refuse_it_for_five_minutes() {
        let t0 = Instant::now();
        let mut guard = RoomGuard::default();
        let (one, other) = (IpAddr::from([192, 168, 1, 7]), IpAddr::from([192, 168, 1, 8]));
        // Nine in a minute are let be; spread over more than a minute, more are.
        let mut forced = 0;
        for n in 0..9u64 {
            forced += u32::from(guard.wrong(one, t0 + Duration::from_secs(n * 7)));
            guard.right();
        }
        assert_eq!((forced, guard.wait(one, t0 + Duration::from_secs(63))), (0, None));
        for n in 0..9u64 {
            let _ = guard.wrong(one, t0 + Duration::from_secs(70 + n * 7));
            guard.right();
        }
        assert_eq!(guard.wait(one, t0 + Duration::from_secs(140)), None, "never ten within a minute");
        // Ten within a minute: refused for five minutes, and nobody else is.
        let t1 = t0 + Duration::from_secs(600);
        for _ in 0..ROOM_ADDRESS_MOST {
            let _ = guard.wrong(one, t1);
            guard.right();
        }
        assert_eq!(guard.wait(one, t1), Some(ROOM_ADDRESS_REFUSED_FOR));
        assert_eq!(guard.wait(other, t1), None);
        assert_eq!(guard.wait(one, t1 + ROOM_ADDRESS_REFUSED_FOR), None);
        // So one device forces one new code, then is out: it can't keep forcing them.
        let mut guard = RoomGuard::default();
        let forced = (0..ROOM_ADDRESS_MOST).filter(|_| guard.wrong(one, t1)).count();
        assert_eq!(forced, 1);
        assert!(guard.wait(one, t1 + ROOM_REFUSED_FOR + Duration::from_secs(1)).is_some(), "still out after the 30 s");
        assert_eq!(guard.wait(other, t1 + ROOM_REFUSED_FOR), None);
    }

    #[test]
    fn the_last_phone_to_scan_is_the_room_phone() {
        let folder = folder("room-last");
        let ip: IpAddr = "192.168.1.50".parse().unwrap();
        let mut store = Store::open(&folder);
        let hash = hash_password("a long password").expect("hashed");
        store.set_password(hash.clone()).expect("set");
        let (page, _) = store.remember("Safari on an iPad", ip, &hash).expect("remembered");
        let first = store.remember_room("Safari on an iPhone", room_pass(&store), ip).expect("joined");
        assert!(first.replaced.is_empty());
        assert_eq!(store.device_of(&first.token).map(|d| d.role), Some(Role::Room));
        let second = store.remember_room("Chrome on Android", room_pass(&store), ip).expect("joined");
        assert_eq!(second.replaced, std::slice::from_ref(&first.id));
        assert!(store.device_of(&first.token).is_none(), "the first phone is let in no more");
        assert!(!store.remembers(&first.id));
        assert_eq!(store.room_phone().map(|d| d.id.as_str()), Some(second.id.as_str()));
        assert_eq!(store.saved.room.len(), 1);
        // The pages signed in with the password are left as they are.
        assert_eq!(store.device_of(&page).map(|d| d.role), Some(Role::Control));
        // Read again from the file, it is Room still, and only its token's hash is kept.
        let again = Store::open(&folder);
        assert_eq!(again.device_of(&second.token).map(|d| d.role), Some(Role::Room));
        let written = std::fs::read_to_string(folder.join("settings.json")).expect("written");
        assert!(!written.contains(&second.token));
        // Released at the computer, it is forgotten.
        assert_eq!(store.forget_room(), Some(second.id.clone()));
        assert!(store.device_of(&second.token).is_none());
        assert_eq!(store.forget_room(), None);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_room_phone_unused_for_twelve_hours_is_forgotten() {
        let folder = folder("room-unused");
        let ip: IpAddr = "192.168.1.51".parse().unwrap();
        let mut store = Store::open(&folder);
        let hash = hash_password("a long password").expect("hashed");
        store.set_password(hash.clone()).expect("set");
        let (page, _) = store.remember("Safari on an iPad", ip, &hash).expect("remembered");
        let joined = store.remember_room("Safari on an iPhone", room_pass(&store), ip).expect("joined");
        let now = now_seconds();
        // Eleven hours on, it is let in still, and a page signed in with the password too.
        store.saved.room[0].last_seen = now - 11 * 60 * 60;
        store.saved.devices[0].last_seen = now - ROOM_FORGET_UNUSED_AFTER - 1;
        assert!(store.device_of(&joined.token).is_some());
        assert!(store.remembers(&joined.id));
        assert!(store.forget_unused(now).is_empty());
        // Twelve hours on, it is let in no more, even before it is forgotten.
        store.saved.room[0].last_seen = now - ROOM_FORGET_UNUSED_AFTER - 1;
        assert!(store.device_of(&joined.token).is_none());
        assert!(!store.remembers(&joined.id));
        assert_eq!(store.forget_unused(now), vec![joined.id.clone()]);
        assert!(store.saved.room.is_empty());
        assert!(store.device_of(&page).is_some(), "half a year for a page");
        // Seen, it is used: a phone running the room keeps its place.
        let again = store.remember_room("Safari on an iPhone", room_pass(&store), ip).expect("joined");
        store.saved.room[0].last_seen = now - ROOM_FORGET_UNUSED_AFTER - 1;
        store.seen(&again.id, ip);
        assert!(store.device_of(&again.token).is_some());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_main_computer_is_never_forgotten_for_being_away() {
        let folder = folder("main-unused");
        let ip: IpAddr = "192.168.1.52".parse().unwrap();
        let mut store = Store::open(&folder);
        let (token, id) =
            store.remember_paired("SoftPresenter on hall-mac", pass(&store, Role::Main), ip).expect("remembered");
        let now = now_seconds();
        // Switched off for longer than a page is kept: attached once, it is let in still.
        store.saved.main[0].last_seen = now - FORGET_UNUSED_AFTER - 1;
        assert!(store.forget_unused(now).is_empty());
        assert_eq!(store.device_of(&token).map(|d| d.role), Some(Role::Main));
        assert!(store.remembers(&id));
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Rule 1 and 4 (owner, 16 Dec): the main stays paired until it is removed at the box; the
    /// admin's disconnect keeps it paired and is kept across a restart, and only a new main
    /// attached, the main forgotten, every device forgotten or a new password takes it off.
    #[test]
    fn the_admins_disconnect_keeps_the_main_paired_until_it_is_removed() {
        let folder = folder("main-off");
        let ip: IpAddr = "192.168.1.52".parse().unwrap();
        let mut store = Store::open(&folder);
        assert!(store.set_main_off(true).is_err(), "no main paired");
        let (token, id) =
            store.remember_paired("SoftPresenter on hall-mac", pass(&store, Role::Main), ip).expect("remembered");
        assert!(!store.main_off());
        store.set_main_off(true).expect("kept");
        assert!(store.main_off());
        // Paired still: its token is known, and the box started again remembers both.
        assert_eq!(store.device_of(&token).map(|d| d.role), Some(Role::Main));
        let again = Store::open(&folder);
        assert!(again.main_off(), "kept across a restart");
        assert_eq!(again.main_desk().map(|main| main.id.clone()), Some(id.clone()));
        store.set_main_off(false).expect("kept");
        assert!(!Store::open(&folder).main_off());
        // Left out of the file while false.
        let text = std::fs::read_to_string(folder.join("settings.json")).expect("written");
        assert!(!text.contains("main_off"), "{text}");
        // A new main attached is followed.
        store.set_main_off(true).expect("kept");
        let (_, second) =
            store.remember_paired("SoftPresenter on desk-mac", pass(&store, Role::Main), ip).expect("remembered");
        assert!(!store.main_off());
        // The main forgotten takes it off.
        store.set_main_off(true).expect("kept");
        assert!(store.forget(&second).expect("kept"));
        assert!(!store.saved.main_off && !store.main_off());
        // Every device forgotten, and a new password, too.
        store.remember_paired("SoftPresenter on hall-mac", pass(&store, Role::Main), ip).expect("remembered");
        store.set_main_off(true).expect("kept");
        store.forget_all().expect("kept");
        assert!(!store.saved.main_off);
        store.remember_paired("SoftPresenter on hall-mac", pass(&store, Role::Main), ip).expect("remembered");
        store.set_main_off(true).expect("kept");
        store.set_password(hash_password("a long password").expect("hashed")).expect("set");
        assert!(!store.saved.main_off);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_room_phone_is_room_whatever_the_file_says_and_an_older_build_drops_it() {
        let folder = folder("room-file");
        let ip: IpAddr = "192.168.1.52".parse().unwrap();
        let mut store = Store::open(&folder);
        let hash = hash_password("a long password").expect("hashed");
        store.set_password(hash.clone()).expect("set");
        let (page, _) = store.remember("Safari on an iPad", ip, &hash).expect("remembered");
        let joined = store.remember_room("Safari on an iPhone", room_pass(&store), ip).expect("joined");
        // A file put together by hand, giving the room phone Control: it is Room still.
        let mut value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(folder.join("settings.json")).expect("written")).expect("JSON");
        value["room"][0]["role"] = "control".into();
        std::fs::write(folder.join("settings.json"), value.to_string()).expect("written");
        assert_eq!(Store::open(&folder).device_of(&joined.token).map(|d| d.role), Some(Role::Room));
        // A role no build knows there doesn't stop the file being read.
        value["room"][0]["role"] = "someday".into();
        std::fs::write(folder.join("settings.json"), value.to_string()).expect("written");
        let read = Store::open(&folder);
        assert_eq!(read.saved.password.as_deref(), Some(hash.as_str()), "the file was read");
        assert_eq!(read.device_of(&joined.token).map(|d| d.role), Some(Role::Room));
        // A build from before rooms reads the file (its fields as they were), and lets in only
        // the page: in its `paired` list, a role it didn't know would have made the whole file
        // unreadable, and Remote Control would have started again with no password.
        #[derive(Deserialize)]
        struct Before {
            password: Option<String>,
            devices: Vec<Device>,
            #[serde(default, deserialize_with = "paired_devices")]
            paired: Vec<Device>,
        }
        let before: Before = serde_json::from_value(value).expect("an older build reads it");
        assert_eq!(before.password.as_deref(), Some(hash.as_str()));
        assert!(before.paired.is_empty());
        let hashes: Vec<&str> = before.devices.iter().map(|d| d.token.as_str()).collect();
        assert_eq!(hashes, vec![token_hash(&page).as_str()]);
        // No room phone, no `room` in the file.
        let mut store = Store::open(&folder);
        store.forget_room();
        let written = std::fs::read_to_string(folder.join("settings.json")).expect("written");
        assert!(!written.contains("\"room\""), "{written}");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_program_paired_to_read_is_kept_apart_as_read_and_an_older_build_drops_it() {
        let folder = folder("read-file");
        let ip: IpAddr = "192.168.1.53".parse().unwrap();
        let mut store = Store::open(&folder);
        let hash = hash_password("a long password").expect("hashed");
        store.set_password(hash.clone()).expect("set");
        let (page, _) = store.remember("Safari on an iPad", ip, &hash).expect("remembered");
        let (token, id) = store.remember_paired("Overlay", pass(&store, Role::Read), ip).expect("paired");
        assert_eq!(store.saved.read.len(), 1);
        assert!(store.saved.paired.is_empty());
        assert_eq!(store.device_of(&token).map(|d| (d.id.as_str(), d.role)), Some((id.as_str(), Role::Read)));
        // Kept in the file, and read back as it was.
        assert_eq!(Store::open(&folder).device_of(&token).map(|d| d.role), Some(Role::Read));
        // A file put together by hand, giving it Control: it is Read still.
        let mut value: serde_json::Value =
            serde_json::from_slice(&std::fs::read(folder.join("settings.json")).expect("written")).expect("JSON");
        value["read"][0]["role"] = "control".into();
        std::fs::write(folder.join("settings.json"), value.to_string()).expect("written");
        assert_eq!(Store::open(&folder).device_of(&token).map(|d| d.role), Some(Role::Read));
        // A build from before the Read role reads the file and lets in only the page.
        #[derive(Deserialize)]
        struct Before {
            password: Option<String>,
            devices: Vec<Device>,
            #[serde(default, deserialize_with = "paired_devices")]
            paired: Vec<Device>,
        }
        let before: Before = serde_json::from_value(value).expect("an older build reads it");
        assert_eq!(before.password.as_deref(), Some(hash.as_str()));
        assert!(before.paired.is_empty());
        assert_eq!(before.devices.iter().map(|d| d.token.as_str()).collect::<Vec<_>>(), [token_hash(&page).as_str()]);
        // Forgotten by id, and with every device; no `read` in the file once there is none.
        let mut store = Store::open(&folder);
        assert!(store.forget(&id) == Ok(true));
        assert!(store.device_of(&token).is_none());
        let (again, _) = store.remember_paired("Overlay", pass(&store, Role::Read), ip).expect("paired");
        store.forget_all().expect("saved");
        assert!(store.device_of(&again).is_none());
        let written = std::fs::read_to_string(folder.join("settings.json")).expect("written");
        assert!(!written.contains("\"read\""), "{written}");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_room_code_drawn_before_every_device_was_forgotten_lets_nobody_in() {
        let folder = folder("room-wiped");
        let ip: IpAddr = "192.168.1.53".parse().unwrap();
        let mut store = Store::open(&folder);
        store.set_password(hash_password("a long password").expect("hashed")).expect("set");
        let mut code = RoomCode::draw(store.wiped()).expect("drawn");
        let typed = code.code().to_owned();
        store.forget_all().expect("saved");
        let pass = code.try_code(&typed).expect("right");
        assert_eq!(store.remember_room("Safari on an iPhone", pass, ip).unwrap_err(), NotPaired::Wiped);
        assert!(store.saved.room.is_empty());
        // Forget All and a new password forget the room phone too.
        let joined = store.remember_room("Safari on an iPhone", room_pass(&store), ip).expect("joined");
        store.forget_all().expect("saved");
        assert!(store.device_of(&joined.token).is_none());
        let joined = store.remember_room("Safari on an iPhone", room_pass(&store), ip).expect("joined");
        store.set_password(hash_password("another long password").expect("hashed")).expect("set");
        assert!(store.device_of(&joined.token).is_none());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_room_phone_takes_a_place_and_the_one_before_keeps_it_if_the_new_one_cant_be_kept() {
        let folder = folder("room-full");
        let ip: IpAddr = "192.168.1.54".parse().unwrap();
        let mut store = Store::open(&folder);
        store.set_password(hash_password("a long password").expect("hashed")).expect("set");
        let first = store.remember_room("Safari on an iPhone", room_pass(&store), ip).expect("joined");
        // The room phone before gives its place, so a full list still takes the new one.
        for at in 0..MOST_DEVICES - 1 {
            store.saved.devices.push(a_device(&format!("page{at}"), ip, Role::Control));
        }
        let second = store.remember_room("Chrome on Android", room_pass(&store), ip).expect("joined");
        assert_eq!(second.replaced, std::slice::from_ref(&first.id));
        // A file that can't be written keeps nothing new, and the room phone before stays.
        let in_the_way = folder.join(".settings.json.partial");
        std::fs::create_dir(&in_the_way).expect("made");
        assert!(matches!(store.remember_room("Firefox on Linux", room_pass(&store), ip), Err(NotPaired::Failed(_))));
        assert_eq!(store.room_phone().map(|d| d.id.as_str()), Some(second.id.as_str()));
        assert!(store.device_of(&second.token).is_some());
        std::fs::remove_dir(&in_the_way).expect("removed");
        // With no place left (no room phone to give one), it is refused, and nothing changes.
        store.forget_room();
        store.saved.devices.push(a_device("page-last", ip, Role::Control));
        assert!(matches!(store.remember_room("Firefox on Linux", room_pass(&store), ip), Err(NotPaired::Failed(_))));
        assert!(store.saved.room.is_empty());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_device_the_file_cant_take_is_not_kept() {
        let folder = folder("unwritten");
        let ip: IpAddr = "192.168.1.43".parse().unwrap();
        let mut store = Store::open(&folder);
        let hash = hash_password("a long password").expect("hashed");
        store.set_password(hash.clone()).expect("set");
        // A folder where the file's new copy is written first: every write fails.
        let in_the_way = folder.join(".settings.json.partial");
        std::fs::create_dir(&in_the_way).expect("made");
        assert!(store.remember_paired("Companion on studio-pc", pass(&store, Role::Buttons), ip).is_err());
        assert!(store.remember("Safari on an iPad", ip, &hash).is_err());
        assert!(store.saved.devices.is_empty(), "kept with a token nobody was given");
        assert!(store.saved.paired.is_empty(), "kept with a token nobody was given");
        // Tried again once the file can be written, it is kept once.
        std::fs::remove_dir(&in_the_way).expect("removed");
        let (token, _) =
            store.remember_paired("Companion on studio-pc", pass(&store, Role::Buttons), ip).expect("remembered");
        assert_eq!(store.saved.paired.len(), 1);
        assert!(store.saved.devices.is_empty());
        assert!(Store::open(&folder).device_of(&token).is_some());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A device forgotten while the file can't be written: refused at once, and once the file
    /// can be written again, a start doesn't remember it either.
    #[test]
    fn a_device_forgotten_while_the_file_cant_be_written_is_forgotten_there_too() {
        let ip: IpAddr = "192.168.1.44".parse().unwrap();
        for all in [false, true] {
            let folder = folder(if all { "unsaved-all" } else { "unsaved-one" });
            let mut store = Store::open(&folder);
            let hash = hash_password("a long password").expect("hashed");
            store.set_password(hash.clone()).expect("set");
            let (page, page_id) = store.remember("Safari on an iPad", ip, &hash).expect("remembered");
            let (program, _) = store.remember_paired("Companion", pass(&store, Role::Buttons), ip).expect("remembered");
            let in_the_way = folder.join(".settings.json.partial");
            std::fs::create_dir(&in_the_way).expect("made");
            let forgotten = if all { store.forget_all() } else { store.forget(&page_id).map(|_| ()) };
            assert!(forgotten.is_err(), "not said");
            assert!(store.device_of(&page).is_none(), "let in after it was forgotten");
            assert_eq!(store.device_of(&program).is_none(), all);
            assert!(store.unsaved_forgotten().is_some());
            // Asked again, it isn't said to be a device nobody knows: it is still in the file.
            assert!(store.forget(&page_id).is_err());
            assert_eq!(store.forget("no such device"), Ok(false));
            // Tried again when its wait is up, once each time.
            assert!(!store.save_again_due(Instant::now()));
            let later = Instant::now() + crate::writer::RETRY_MOST;
            assert!(store.save_again_due(later));
            assert!(!store.save_again_due(later));
            store.save_again();
            assert!(store.unsaved_forgotten().is_some());
            assert!(Store::open(&folder).device_of(&page).is_some(), "the file still has it");
            std::fs::remove_dir(&in_the_way).expect("removed");
            store.save_again();
            assert!(store.unsaved_forgotten().is_none());
            let again = Store::open(&folder);
            assert!(again.device_of(&page).is_none(), "remembered again after a start");
            assert_eq!(again.device_of(&program).is_none(), all);
            let _ = std::fs::remove_dir_all(&folder);
        }
    }

    /// Switched off where nothing was ever kept, off already or on with that not saved: kept, so
    /// that a room box doesn't switch itself on at the next start.
    #[test]
    fn switched_off_is_kept_where_nothing_was_kept_before() {
        let folder = folder("off-first");
        let mut store = Store::open(&folder);
        assert!(store.never_kept());
        assert_eq!(store.switched_off(), Ok(()));
        assert!(!store.never_kept() && !Store::open(&folder).saved.on);
        let _ = std::fs::remove_dir_all(&folder);
        let mut store = Store::open(&folder);
        let in_the_way = folder.join(".settings.json.partial");
        std::fs::create_dir_all(&in_the_way).expect("made");
        store.switched_on();
        assert!(store.unsaved_on().is_some());
        assert!(store.switched_off().is_err(), "not said");
        assert!(store.unsaved_off().is_some() && store.unsaved_on().is_none());
        store.switched_on();
        assert!(store.unsaved_on().is_some() && store.unsaved_off().is_none(), "the file has neither");
        assert!(store.switched_off().is_err());
        std::fs::remove_dir(&in_the_way).expect("removed");
        store.save_again();
        assert!(!store.never_kept() && !Store::open(&folder).saved.on);
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Switched off while the file can't be written: a start listens again until it can be, so it
    /// is an error each time it is asked, and saved again; switched on again meanwhile, nothing is
    /// left to save.
    #[test]
    fn switched_off_while_the_file_cant_be_written_is_off_there_too() {
        let folder = folder("unsaved-off");
        let mut store = Store::open(&folder);
        store.set_password(hash_password("a long password").expect("hashed")).expect("set");
        assert_eq!(store.switched_off(), Ok(()), "off already");
        store.switched_on();
        assert!(Store::open(&folder).saved.on);
        let in_the_way = folder.join(".settings.json.partial");
        std::fs::create_dir(&in_the_way).expect("made");
        for _ in 0..2 {
            assert!(store.switched_off().is_err(), "not said");
            assert!(!store.saved.on);
            assert!(store.unsaved_off().is_some() && store.unsaved_forgotten().is_none());
        }
        store.switched_on();
        assert!(store.saved.on && store.unsaved_off().is_none());
        assert!(!store.save_again_due(Instant::now() + 2 * crate::writer::RETRY_MOST), "nothing left to save");
        assert!(store.switched_off().is_err());
        assert!(Store::open(&folder).saved.on, "the file still has it on");
        std::fs::remove_dir(&in_the_way).expect("removed");
        store.save_again();
        assert!(store.unsaved_off().is_none());
        assert!(!Store::open(&folder).saved.on, "on again after a start");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// Switched on while the file can't be written: kept to be saved again until it is, so a start has
    /// it on too; switched off again meanwhile, nothing is left to save, as the file has it off.
    #[test]
    fn switched_on_while_the_file_cant_be_written_is_saved_later() {
        let folder = folder("unsaved-on");
        let mut store = Store::open(&folder);
        store.set_password(hash_password("a long password").expect("hashed")).expect("set");
        let in_the_way = folder.join(".settings.json.partial");
        std::fs::create_dir(&in_the_way).expect("made");
        store.switched_on();
        assert!(store.saved.on && store.unsaved_on().is_some() && store.unsaved_off().is_none());
        let later = Instant::now() + 2 * crate::writer::RETRY_MOST;
        assert!(store.save_again_due(later), "tried again");
        assert!(!Store::open(&folder).saved.on, "the file still has it off");
        assert_eq!(store.switched_off(), Ok(()), "as the file has it");
        assert!(!store.saved.on && store.unsaved_on().is_none());
        assert!(!store.save_again_due(later), "nothing left to save");
        store.switched_on();
        std::fs::remove_dir(&in_the_way).expect("removed");
        store.save_again();
        assert!(store.unsaved_on().is_none());
        assert!(Store::open(&folder).saved.on, "off after a start");
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A new password that can't be saved changes nothing, as the error says: the password
    /// before and its devices are in force, here and after a start.
    #[test]
    fn a_new_password_that_cant_be_saved_changes_nothing() {
        let folder = folder("unsaved-password");
        let ip: IpAddr = "192.168.1.45".parse().unwrap();
        let mut store = Store::open(&folder);
        let hash = hash_password("a long password").expect("hashed");
        store.set_password(hash.clone()).expect("set");
        let (page, _) = store.remember("Safari on an iPad", ip, &hash).expect("remembered");
        let in_the_way = folder.join(".settings.json.partial");
        std::fs::create_dir(&in_the_way).expect("made");
        assert!(store.set_password(hash_password("another password").expect("hashed")).is_err());
        assert_eq!(store.saved.password.as_deref(), Some(hash.as_str()));
        assert!(store.device_of(&page).is_some());
        std::fs::remove_dir(&in_the_way).expect("removed");
        store.save().expect("saved");
        let again = Store::open(&folder);
        assert_eq!(again.saved.password.as_deref(), Some(hash.as_str()));
        assert!(again.device_of(&page).is_some());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_device_saved_before_roles_is_control() {
        let folder = folder("before-roles");
        std::fs::create_dir_all(&folder).expect("made");
        let now = now_seconds();
        let device = |role: &str| {
            format!(
                r#"{{"id": "old1", "name": "Safari on an iPad", "token": "{}", "first_seen": {now}, "last_seen": {now}, "ip": "192.168.1.20"{role}}}"#,
                token_hash("an old token")
            )
        };
        let file = |role: &str| format!(r#"{{"on": true, "port": 4316, "devices": [{}]}}"#, device(role));
        std::fs::write(folder.join("settings.json"), file("")).expect("written");
        let store = Store::open(&folder);
        assert!(store.saved.on);
        assert_eq!(store.device_of("an old token").map(|d| d.role), Some(Role::Control));
        assert!(store.saved.paired.is_empty(), "a file from before pairing has nothing paired");
        // A role this copy doesn't know makes the file unreadable: a fresh store, as for any such file.
        std::fs::write(folder.join("settings.json"), file(r#", "role": "admin""#)).expect("written");
        let store = Store::open(&folder);
        assert!(!store.saved.on);
        assert!(store.saved.devices.is_empty());
        let _ = std::fs::remove_dir_all(&folder);
    }

    /// A device kept with no role (a file put together by hand or by another tool) is let in as
    /// the list it is in says: a page signed in with the password as Control, as every one is,
    /// and a paired program as Buttons, the role that keeps nothing, never as Control.
    #[test]
    fn a_device_kept_without_a_role_is_control_signed_in_and_buttons_paired() {
        let folder = folder("no-roles");
        std::fs::create_dir_all(&folder).expect("made");
        let now = now_seconds();
        let device = |id: &str, token: &str, role: &str| {
            format!(
                r#"{{"id": "{id}", "name": "{id}", "token": "{}", "first_seen": {now}, "last_seen": {now}, "ip": "192.168.1.20"{role}}}"#,
                token_hash(token)
            )
        };
        let file = |page: &str, program: &str| {
            format!(r#"{{"on": true, "port": 4316, "devices": [{page}], "paired": [{program}]}}"#)
        };
        let page = device("page", "a page", "");
        std::fs::write(folder.join("settings.json"), file(&page, &device("deck", "a deck", ""))).expect("written");
        let store = Store::open(&folder);
        assert!(store.saved.on, "the file was read");
        assert_eq!(store.device_of("a page").map(|d| d.role), Some(Role::Control));
        assert_eq!(store.device_of("a deck").map(|d| d.role), Some(Role::Buttons));
        // A program paired with editing allowed stays so.
        let editing = device("deck", "a deck", r#", "role": "control""#);
        std::fs::write(folder.join("settings.json"), file(&page, &editing)).expect("written");
        assert_eq!(Store::open(&folder).device_of("a deck").map(|d| d.role), Some(Role::Control));
        // And a role this copy doesn't know, in either list, makes the file unreadable.
        let unknown = device("deck", "a deck", r#", "role": "admin""#);
        std::fs::write(folder.join("settings.json"), file(&page, &unknown)).expect("written");
        let store = Store::open(&folder);
        assert!(!store.saved.on && store.saved.devices.is_empty() && store.saved.paired.is_empty());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_new_password_forgets_paired_devices_too() {
        let folder = folder("paired-password");
        let ip: IpAddr = "192.168.1.42".parse().unwrap();
        let mut store = Store::open(&folder);
        store.set_password(hash_password("first password").expect("hashed")).expect("set");
        let (buttons, _) =
            store.remember_paired("Companion on studio-pc", pass(&store, Role::Buttons), ip).expect("remembered");
        let (control, _) =
            store.remember_paired("Stream Deck plugin", pass(&store, Role::Control), ip).expect("remembered");
        assert!(store.device_of(&buttons).is_some() && store.device_of(&control).is_some());
        store.set_password(hash_password("second password").expect("hashed")).expect("set");
        assert!(store.device_of(&buttons).is_none());
        assert!(store.device_of(&control).is_none());
        assert!(Store::open(&folder).saved.paired.is_empty());
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_pairing_opened_before_every_device_was_forgotten_lets_nobody_in() {
        let folder = folder("paired-wiped");
        let ip: IpAddr = "192.168.1.47".parse().unwrap();
        let mut store = Store::open(&folder);
        let t0 = Instant::now();
        let open = |store: &Store, role: Role| Pairing::open(role, store.wiped(), t0).expect("opened");
        let right = |pairing: &mut Pairing| {
            let code = pairing.code().to_owned();
            let PairTry::Right(pass) = pairing.try_code(&code, t0) else { panic!("the right code") };
            pass
        };
        // Forget All after the pairing opened: its right code keeps nothing.
        let mut pairing = open(&store, Role::Buttons);
        store.forget_all().expect("saved");
        let late = right(&mut pairing);
        assert_eq!(late.role(), Role::Buttons);
        assert_eq!(store.remember_paired("Companion on studio-pc", late, ip), Err(NotPaired::Wiped));
        assert!(store.saved.paired.is_empty());
        // Nor after a new password.
        let mut pairing = open(&store, Role::Control);
        store.set_password(hash_password("a long password").expect("hashed")).expect("set");
        assert_eq!(store.remember_paired("Stream Deck plugin", right(&mut pairing), ip), Err(NotPaired::Wiped));
        assert!(store.saved.paired.is_empty());
        // One opened since is let in; forgetting one device, or those unused, forgets no pairing.
        let (mut first, mut second) = (open(&store, Role::Buttons), open(&store, Role::Control));
        let (_, id) = store.remember_paired("Companion on studio-pc", right(&mut first), ip).expect("remembered");
        assert_eq!(store.forget(&id), Ok(true));
        store.forget_unused(now_seconds());
        let (_, id) = store.remember_paired("Stream Deck plugin", right(&mut second), ip).expect("remembered");
        assert_eq!(
            store.saved.paired.iter().map(|d| (d.id.clone(), d.role)).collect::<Vec<_>>(),
            [(id, Role::Control)]
        );
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_programs_name_is_cleaned_and_cut() {
        use crate::i18n::{Language, with_language};
        assert_eq!(program_name("Companion\u{202e}evil\n\t on  pc"), "Companion evil on pc");
        assert_eq!(program_name(&"x".repeat(10_000)).chars().count(), 60);
        // Every character that turns text around goes, and every control character.
        let turning: String = ('\u{202a}'..='\u{202e}').chain('\u{2066}'..='\u{2069}').collect();
        assert_eq!(program_name(&format!("a{turning}b\u{0}c\u{1b}[31md\u{7f}e\u{85}f")), "a b c [31md e f");
        // So does every character that shows nothing, which could make two names that look
        // alike differ: a zero-width space and a soft hyphen inside a name, and each of the rest.
        assert_eq!(program_name("Stream\u{200b}Deck soft\u{ad}ware"), "Stream Deck soft ware");
        let unseen: Vec<char> = ['\u{ad}', '\u{61c}', '\u{180e}', '\u{feff}', '\u{e0001}']
            .into_iter()
            .chain('\u{200b}'..='\u{200f}')
            .chain('\u{2060}'..='\u{2064}')
            .chain('\u{206a}'..='\u{206f}')
            .chain('\u{fff9}'..='\u{fffb}')
            .chain('\u{e0020}'..='\u{e007f}')
            .collect();
        assert_eq!(unseen.len(), 5 + 5 + 5 + 6 + 3 + 96);
        for c in unseen {
            assert_eq!(program_name(&format!("a{c}b")), "a b", "U+{:04X}", u32::from(c));
        }
        // Cut by characters, never bytes, and with no space left at the end.
        assert_eq!(program_name(&"é".repeat(100)), "é".repeat(60));
        assert_eq!(program_name(&format!("{} more", "y".repeat(59))), "y".repeat(59));
        assert_eq!(program_name("  Companion on studio-pc  "), "Companion on studio-pc");
        assert_eq!(with_language(Language::English, || program_name("  ")), "A paired device");
        assert_eq!(with_language(Language::English, || program_name("\u{202e}\n\u{2069}")), "A paired device");
        assert_eq!(with_language(Language::Spanish, || program_name("")), "Un dispositivo emparejado");
        // Cleaned once, it stays as it is.
        let once = program_name("Companion\u{202e}evil\n\t on  pc");
        assert_eq!(program_name(&once), once);
    }
}
