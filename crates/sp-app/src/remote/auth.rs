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
            role,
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

/// Devices forgotten, or Remote Control switched off, here but not in the file, which couldn't be
/// written: it holds now, but a start that read that file would let them in, or listen, again. So
/// it is tried again, and the operator is told.
struct Unsaved {
    /// The devices forgotten.
    ids: Vec<String>,
    /// Remote Control was switched off.
    off: bool,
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

    /// Forgets the devices not seen for [`FORGET_UNUSED_AFTER`]; the ids of those that were
    /// (their pages are for the caller to close).
    pub fn forget_unused(&mut self, now: u64) -> Vec<String> {
        let unused = |device: &Device| now.saturating_sub(device.last_seen) >= FORGET_UNUSED_AFTER;
        let gone: Vec<String> = self.every_device().filter(|d| unused(d)).map(|d| d.id.clone()).collect();
        if !gone.is_empty() {
            self.saved.devices.retain(|device| !unused(device));
            self.saved.paired.retain(|device| !unused(device));
            let _ = self.save();
        }
        gone
    }

    /// Every device remembered: the pages signed in with the password, then the programs paired.
    fn every_device(&self) -> impl Iterator<Item = &Device> {
        self.saved.devices.iter().chain(&self.saved.paired)
    }

    /// Whether a device is still remembered, by its id (it is let in no more once it isn't).
    pub fn remembers(&self, id: &str) -> bool {
        self.every_device().any(|device| device.id == id)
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
            let said = format!("Saved what was forgotten or switched off, after {} failed saves.", unsaved.tries);
            crate::applog::event("remote", &said);
        }
        Ok(())
    }

    /// Writes the store once these devices are forgotten, or Remote Control is switched `off`.
    /// When it can't be written that stays so here, and it is tried again ([`Store::save_again`]).
    fn save_narrowed(&mut self, ids: Vec<String>, off: bool) -> Result<(), String> {
        let Err(problem) = self.save() else { return Ok(()) };
        crate::applog::problem("remote", &format!("Could not save what was forgotten or switched off: {problem}"));
        let now = Instant::now();
        let unsaved = self.unsaved.get_or_insert_with(|| Unsaved {
            ids: Vec::new(),
            off: false,
            problem: String::new(),
            tries: 0,
            again: now,
        });
        unsaved.ids.extend(ids);
        unsaved.off |= off;
        unsaved.problem.clone_from(&problem);
        unsaved.tries += 1;
        unsaved.again = now + crate::writer::retry_after(unsaved.tries);
        Err(problem)
    }

    /// Tries again to save what was forgotten or switched off, if that couldn't be saved.
    pub fn save_again(&mut self) {
        if self.unsaved.is_some() {
            let _ = self.save_narrowed(Vec::new(), false);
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

    /// Notes that Remote Control is switched off, for the next start too. An error when that
    /// couldn't be saved, until it is: asked again, it is saved again.
    pub fn switched_off(&mut self) -> Result<(), String> {
        if !self.saved.on && self.unsaved_off().is_none() {
            return Ok(());
        }
        self.saved.on = false;
        self.save_narrowed(Vec::new(), true)
    }

    /// Notes that Remote Control is on, for the next start too.
    pub fn switched_on(&mut self) {
        if self.saved.on {
            return;
        }
        self.saved.on = true;
        if self.save().is_err()
            && let Some(unsaved) = self.unsaved.as_mut()
        {
            // Off no longer: only what was forgotten is still to be saved.
            unsaved.off = false;
            if unsaved.ids.is_empty() {
                self.unsaved = None;
            }
        }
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
        // One not seen for half a year is let in no more, whether or not it has been forgotten
        // yet (that is done when someone signs in, and every ten minutes).
        found.filter(|device| now_seconds().saturating_sub(device.last_seen) < FORGET_UNUSED_AFTER)
    }

    /// Notes that a device was seen now, from this address.
    pub fn seen(&mut self, id: &str, ip: IpAddr) {
        if let Some(device) = self.saved.devices.iter_mut().chain(&mut self.saved.paired).find(|d| d.id == id) {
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
        self.keep(name, None, ip)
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
    /// cleans it.
    pub fn remember_paired(&mut self, name: &str, pass: Pass, ip: IpAddr) -> Result<(String, String), NotPaired> {
        if pass.wiped != self.wiped {
            return Err(NotPaired::Wiped);
        }
        self.keep(&program_name(name), Some(pass.role), ip).map_err(NotPaired::Failed)
    }

    /// Keeps a new device with a new token, once there is room for it in the two lists
    /// together: a page signed in with the password (`paired` None) as Control, a program in
    /// the role it was paired in. Nothing is kept if the file can't be written.
    fn keep(&mut self, name: &str, paired: Option<Role>, ip: IpAddr) -> Result<(String, String), String> {
        // Devices not seen for half a year go now, so they don't take the places of the rest.
        self.forget_unused(now_seconds());
        if self.saved.devices.len() + self.saved.paired.len() >= MOST_DEVICES {
            return Err(format!(
                "{MOST_DEVICES} devices are remembered already. Forget one in Settings › Phone remote first."
            ));
        }
        let token = random_word(32)?;
        let id = random_word(9)?;
        let now = now_seconds();
        let device = Device {
            id: id.clone(),
            name: name.to_owned(),
            token: token_hash(&token),
            first_seen: now,
            last_seen: now,
            ip: ip.to_string(),
            role: paired.unwrap_or(Role::Control),
        };
        let list = if paired.is_some() { &mut self.saved.paired } else { &mut self.saved.devices };
        list.push(device);
        if let Err(error) = self.save() {
            // Its token is never handed out, so a device kept only here could never come in;
            // and a pairing tried again would keep it twice.
            self.saved.devices.retain(|device| device.id != id);
            self.saved.paired.retain(|device| device.id != id);
            return Err(error);
        }
        Ok((token, id))
    }

    /// Forgets one device, by id; true if it was remembered. It is let in no more from now on,
    /// also when that couldn't be saved (an error, until it is: asked again, it is saved again).
    pub fn forget(&mut self, id: &str) -> Result<bool, String> {
        let count = |saved: &Saved| saved.devices.len() + saved.paired.len();
        let before = count(&self.saved);
        self.saved.devices.retain(|device| device.id != id);
        self.saved.paired.retain(|device| device.id != id);
        let gone = count(&self.saved) != before;
        if gone {
            self.save_narrowed(vec![id.to_owned()], false)?;
        } else if self.unsaved.as_ref().is_some_and(|unsaved| unsaved.ids.iter().any(|unsaved| unsaved == id)) {
            self.save_narrowed(Vec::new(), false)?;
            return Ok(true);
        }
        Ok(gone)
    }

    /// Forgets every device, paired ones too, and every pairing opened before lets nobody in:
    /// from now on, also when that couldn't be saved, as for [`Store::forget`].
    pub fn forget_all(&mut self) -> Result<(), String> {
        self.wiped += 1;
        let ids = self.every_device().map(|device| device.id.clone()).collect();
        self.saved.devices.clear();
        self.saved.paired.clear();
        self.save_narrowed(ids, false)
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

/// Hashes a password for keeping: argon2id with argon2's own default costs (19 MiB, two passes)
/// and a salt of 16 random bytes. Slow on purpose: never on the window's thread.
pub fn hash_password(password: &str) -> Result<String, String> {
    use argon2::password_hash::{PasswordHasher, SaltString};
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

/// A device's name from its browser's user agent: "Safari on an iPad", "Chrome on Windows". Only
/// these few words are kept, never the whole string.
pub fn device_name(agent: &str) -> String {
    let has = |word: &str| agent.contains(word);
    let browser = if has("Edg/") || has("EdgA/") || has("EdgiOS/") {
        "Edge"
    } else if has("OPR/") {
        "Opera"
    } else if has("Firefox/") || has("FxiOS/") {
        "Firefox"
    } else if has("Chrome/") || has("CriOS/") {
        "Chrome"
    } else if has("Safari/") {
        "Safari"
    } else {
        "A browser"
    };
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
        let folder = std::env::temp_dir().join(format!("sp-remote-auth-{name}-{}", std::process::id()));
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
