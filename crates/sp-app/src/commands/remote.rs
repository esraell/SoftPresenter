//! Remote Control's rows on plan and apply (`commands::perform`) that open no port and read no
//! file: the password (`remote password`), devices and pages let go (`remote forget`, `remote
//! disconnect`), pairings opened and closed (`remote pair …`, `remote overlays pair [off]`), the
//! overlays' corner mark taken away (`remote overlays logo off`), and a SoftPresenter Room box
//! let go (`room detach`).
//!
//! A pairing's code is made as it is opened, said once in that reply and kept nowhere else, so a
//! plan of one makes no code, leaves the one open as it is, and says only whom the code would be
//! for. A password is measured, never hashed, and no words, data or `Debug` of a plan hold it.
//! What only a try can tell (a port that can't be opened, a file that can't be read) isn't here:
//! those rows have no plan.

use serde_json::{Value, json};
use sp_model::Uuid;

use super::codes::Code;
use super::perform::{Outcome, Plan, Refusal, Run, Step};
use super::resolve::Parsed;
use super::values::moved;
use crate::control::Reply;
use crate::i18n::{t, tf};
use crate::remote::policy::Role;
use crate::remote::{PairingAsked, Remote, auth, forgotten_unsaved, overlays, pairing_asked};
use crate::room::desk::ROOM_USAGE;
use crate::room::link::Rooms;

/// The rows' two halves.
pub const RUN: Run = Run { plan, apply };

/// What a row changes, all of it found.
#[derive(Clone)]
pub enum Planned {
    /// The password to set, as typed.
    Password(String),
    ForgetAll,
    /// A device, by its id.
    Forget(String),
    /// A page connected, by its number.
    Disconnect(u64),
    /// A pairing opened for a program in this role, or a browser source's (`overlay`).
    Pair {
        role: Role,
        overlay: bool,
    },
    /// The pairing open closed: any, or the one opened for a browser source.
    PairOff {
        overlay: bool,
    },
    LogoOff,
    /// A room's box, by its id, which stays while its name and connection may change.
    Detach {
        id: Uuid,
        name: String,
    },
}

impl std::fmt::Debug for Planned {
    /// Its words alone: never the password.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Planned({})", self.words())
    }
}

impl Planned {
    /// What it would do, for a person.
    pub fn words(&self) -> String {
        match self {
            Planned::Password(_) => t(
                "control.plan.remote.password",
                "Set Remote Control's password: every device is forgotten, and signs in again with it.",
            )
            .to_owned(),
            Planned::ForgetAll => {
                t("control.plan.remote.forget_all", "Forget every device: each signs in again.").to_owned()
            }
            Planned::Forget(id) => {
                tf("control.plan.remote.forget", "Forget the device {id}: it signs in again.", &[("id", id)])
            }
            Planned::Disconnect(page) => tf(
                "control.plan.remote.disconnect",
                "Close the connection of page {page}; its device stays remembered.",
                &[("page", &page.to_string())],
            ),
            Planned::Pair { role, .. } => match role {
                Role::Read => t(
                    "control.plan.remote.pair_read",
                    "Open a pairing for a program that only reads, in place of any open. Its code is made then, and said once.",
                ),
                Role::Main => t(
                    "control.plan.remote.pair_main",
                    "Open a pairing for a main computer to attach with, in place of any open. Its code is made then, and said once.",
                ),
                Role::Control => t(
                    "control.plan.remote.pair_editing",
                    "Open a pairing for a program that runs the show and edits, in place of any open. Its code is made then, and said once.",
                ),
                _ => t(
                    "control.plan.remote.pair",
                    "Open a pairing for a program that runs the show, in place of any open. Its code is made then, and said once.",
                ),
            }
            .to_owned(),
            Planned::PairOff { overlay: false } => {
                t("control.plan.remote.pair_off", "Close the pairing open, if there is one.").to_owned()
            }
            Planned::PairOff { overlay: true } => t(
                "control.plan.remote.overlays_pair_off",
                "Close the pairing opened for an overlay, if there is one.",
            )
            .to_owned(),
            Planned::LogoOff => t(
                "control.plan.remote.logo_off",
                "Take the corner mark's picture away, if one was chosen.",
            )
            .to_owned(),
            Planned::Detach { name, .. } => tf(
                "control.plan.room.detach",
                "Let the room {name} go: it no longer follows this computer's screens.",
                &[("name", name)],
            ),
        }
    }

    /// The same for a program: what it acts on. Never a password or a code.
    pub fn data(&self) -> Value {
        match self {
            Planned::Password(_) | Planned::ForgetAll => json!({"devices": "all"}),
            Planned::Forget(id) => json!({"device": id}),
            Planned::Disconnect(page) => json!({"page": page}),
            Planned::Pair { role, overlay } => json!({"role": role.word(), "overlay": overlay}),
            Planned::PairOff { overlay } => json!({"overlay": overlay}),
            Planned::LogoOff => json!({}),
            Planned::Detach { name, .. } => json!({"room": name}),
        }
    }
}

fn plan(app: &crate::App, parsed: &Parsed) -> Result<Plan, Refusal> {
    find(&app.remote, &app.rooms, parsed).map(|planned| Plan { id: parsed.spec.id, step: Step::Remote(planned) })
}

/// What a row would do, or its refusal, from Remote Control and the rooms as they are.
pub(crate) fn find(remote: &Remote, rooms: &Rooms, parsed: &Parsed) -> Result<Planned, Refusal> {
    let command = parsed.spec.words.first().copied().unwrap_or("remote");
    planned(remote, rooms, parsed).map_err(|refused| match refused {
        Refused::Words(text) => Refusal::of(text, command),
        Refused::Reply(reply) => Refusal(reply),
    })
}

/// No device by this id: said too when it was forgotten since a plan (one unused for long goes by
/// itself).
fn no_device(id: &str) -> String {
    format!("No device {id} is remembered (sp remote lists them).")
}

/// No page by this number: said too when it left since a plan, as pages do by themselves.
fn no_page(page: u64) -> String {
    format!("No page {page} is connected. See Pages connected in sp remote.")
}

/// A refusal in words, or one that has its code.
enum Refused {
    Words(String),
    Reply(Reply),
}

impl From<String> for Refused {
    fn from(text: String) -> Refused {
        Refused::Words(text)
    }
}

impl From<&str> for Refused {
    fn from(text: &str) -> Refused {
        Refused::Words(text.to_owned())
    }
}

/// A row's words read as their handler always read them, with its refusals in its order.
fn planned(remote: &Remote, rooms: &Rooms, parsed: &Parsed) -> Result<Planned, Refused> {
    let words = &parsed.words;
    // The first word after the command and its verb (`remote forget ID`).
    let first = words.get(2);
    Ok(match parsed.spec.id {
        "remote.password" => {
            let password = first.ok_or("Give the password on the standard input: sp remote password")?;
            let password = password.trim_end_matches(['\r', '\n']);
            auth::password_fits(password)?;
            if !remote.has_store() {
                return Err("There is no data folder.".into());
            }
            Planned::Password(password.to_owned())
        }
        "remote.forget" => match first.map(String::as_str) {
            Some("all") => Planned::ForgetAll,
            Some(id) if remote.keeps(id) => Planned::Forget(id.to_owned()),
            Some(id) => return Err(no_device(id).into()),
            None => return Err("remote forget ID|all".into()),
        },
        "remote.disconnect" => {
            let page = first
                .and_then(|word| word.parse::<u64>().ok())
                .ok_or("remote disconnect N   (use the page number listed under Pages connected in sp remote)")?;
            if !remote.pages().iter().any(|open| open.id == page) {
                return Err(no_page(page).into());
            }
            Planned::Disconnect(page)
        }
        "remote.pair" | "remote.pair-read" | "remote.pair-main" | "remote.pair-off" => {
            match pairing_asked(words.get(2..).unwrap_or_default())? {
                PairingAsked::Close => Planned::PairOff { overlay: false },
                PairingAsked::NotBuilt(refused) => return Err(Refused::Reply(*refused)),
                PairingAsked::Open(role) => {
                    remote.may_pair()?;
                    Planned::Pair { role, overlay: false }
                }
            }
        }
        // These words are read as typed, in small letters only.
        id @ ("remote.overlays-pair" | "remote.overlays-pair-off" | "remote.overlays-logo-off") => {
            match words.iter().skip(2).map(String::as_str).collect::<Vec<_>>().as_slice() {
                ["pair"] if id == "remote.overlays-pair" => {
                    remote.overlays_may_pair()?;
                    Planned::Pair { role: Role::Read, overlay: true }
                }
                ["pair", "off"] => Planned::PairOff { overlay: true },
                ["logo", "off"] => Planned::LogoOff,
                _ => return Err(overlays::USAGE.into()),
            }
        }
        "room.detach" => match words.as_slice() {
            [_, verb, which @ ..] if verb == "detach" && !which.is_empty() => {
                let which = which.join(" ");
                let found = rooms.find(&which).map_err(|problem| Refused::Reply(Reply::failed(problem)))?;
                let room = &rooms.links[found].room;
                Planned::Detach { id: room.box_id, name: room.name.clone() }
            }
            _ => return Err(Refused::Reply(Reply::refused(Code::Usage, ROOM_USAGE))),
        },
        other => return Err(format!("{other} has no plan.").into()),
    })
}

fn apply(app: &mut crate::App, plan: Plan, _by: &crate::By) -> Outcome {
    let Step::Remote(planned) = plan.step else {
        return Err(Refusal(Reply::failed(format!("{} isn't one of Remote Control's rows.", plan.id))));
    };
    let refused = |text: String| Refusal::of(text, "remote");
    let status = |app: &crate::App, said: String| app.remote_said(Some(said), false);
    let reply = match planned {
        Planned::Password(password) => {
            // Hashed here: a command typed once when setting up, not while running a service.
            let hash = auth::hash_password(&password).map_err(refused)?;
            app.remote.keep_password(hash).map_err(refused)?;
            status(app, "The password is set; every device signs in again with it.".to_owned())
        }
        Planned::ForgetAll => {
            app.remote.forget_all().map_err(|problem| refused(forgotten_unsaved(&problem)))?;
            status(app, "Forgot every device.".to_owned())
        }
        Planned::Forget(id) => {
            if !app.remote.forget(&id).map_err(|problem| refused(forgotten_unsaved(&problem)))? {
                return Err(refused(no_device(&id)));
            }
            status(app, format!("Forgot the device {id}."))
        }
        Planned::Disconnect(page) => {
            if !app.remote.pages().iter().any(|open| open.id == page) {
                return Err(refused(no_page(page)));
            }
            app.remote.disconnect(page);
            status(app, format!("Disconnected page {page}."))
        }
        Planned::Pair { role, overlay: false } => app.remote.pair_for(role).map_err(refused)?,
        Planned::Pair { overlay: true, .. } => app.overlays_pair_said().map_err(refused)?,
        Planned::PairOff { overlay: false } => app.remote.pair_off(),
        Planned::PairOff { overlay: true } => app.overlays_unpair_said(),
        Planned::LogoOff => app.overlays_logo_off(),
        Planned::Detach { id, name } => {
            let id = id.to_string();
            if app.rooms.find(&id).is_err() {
                return Err(Refusal(moved(&name, "room")));
            }
            app.room_detach(&id)
        }
    };
    if reply.ok { Ok(reply) } else { Err(Refusal(reply)) }
}
