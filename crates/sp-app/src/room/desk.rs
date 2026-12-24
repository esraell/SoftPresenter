//! `sp room` at a main desk: attach a SoftPresenter Room box, list the boxes attached, let go of
//! one and take control of it again, detach one (PROTOCOL.md 8.1, step 8). At a box, `sp room
//! main` and its admin's disconnect (`room::follow`). No window or Settings page yet: that waits
//! for the design.

use std::time::{Duration, Instant};

use serde_json::json;

use super::link::{Address, Attaching, Taking, typed_check};
use crate::commands::codes::Code;
use crate::control::Reply;
use crate::i18n::{t, tf};

pub const ROOM_USAGE: &str = "room | room attach ADDRESS:PORT --code NNNNNN --check XXXX-XXXX-XXXX-XXXX | room release NAME | room take NAME | room detach NAME | room main [disconnect|connect]";

/// A `room attach` waiting for its answer, with where its reply goes.
pub struct HeldAttach {
    attaching: Attaching,
    send: Box<dyn FnOnce(Reply)>,
    until: Instant,
}

/// How long an attach may take in all before its reply says so.
const ATTACH_WITHIN: Duration = Duration::from_secs(40);

impl crate::App {
    /// `room [list]` and `room attach …` (`room detach NAME` is carried out by plan and apply:
    /// `commands::remote`).
    pub(crate) fn ctl_room(&mut self, args: &[String]) -> Reply {
        let words: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
        match words.as_slice() {
            [] | ["list"] => self.room_list(),
            // At a box: its main computer.
            ["main", rest @ ..] => self.ctl_room_main(rest),
            ["release", which @ ..] if !which.is_empty() => {
                let which = which.join(" ");
                match self.rooms.release(&which) {
                    Ok(Some((room, _))) => {
                        crate::applog::event("room", &format!("Let go of the room at {}.", room.address));
                        Reply::with(
                            tf(
                                "room.release.done",
                                "Let go of {name}: it keeps the picture it has, and the room's phone may run it. sp room take {name} takes control again.",
                                &[("name", &room.name)],
                            ),
                            json!({ "name": room.name, "address": room.address, "let_go": true }),
                        )
                    }
                    Ok(None) => Reply::failed(tf(
                        "room.release.already",
                        "This computer has let go of {which} already.",
                        &[("which", &which)],
                    )),
                    Err(problem) => Reply::failed(problem),
                }
            }
            ["take", which @ ..] if !which.is_empty() => {
                let which = which.join(" ");
                match self.rooms.take(&which) {
                    Ok((room, Taking::Again)) => {
                        crate::applog::event("room", &format!("Took control of the room at {} again.", room.address));
                        self.room_tee_on();
                        Reply::with(
                            tf(
                                "room.take.done",
                                "Taking control of {name}: it follows this computer's screens as soon as it connects.",
                                &[("name", &room.name)],
                            ),
                            json!({ "name": room.name, "address": room.address, "let_go": false }),
                        )
                    }
                    Ok((_, Taking::Connected)) => Reply::failed(tf(
                        "room.take.already",
                        "This computer is in control of {which} already.",
                        &[("which", &which)],
                    )),
                    // Not in control yet, and nothing to start: said with why.
                    Ok((room, Taking::Trying(problem))) => Reply::failed(
                        tf(
                            "room.take.trying",
                            "{name} isn't connected: this computer keeps trying, and takes control as soon as it is. {problem}",
                            &[("name", &room.name), ("problem", problem.as_deref().unwrap_or(""))],
                        )
                        .trim_end(),
                    ),
                    Err(problem) => Reply::failed(problem),
                }
            }
            ["attach", address, rest @ ..] => {
                let mut code = None;
                let mut check = None;
                let mut rest = rest.iter();
                while let Some(word) = rest.next() {
                    match *word {
                        "--code" => code = rest.next(),
                        "--check" => check = rest.next(),
                        _ => return Reply::refused(Code::Usage, ROOM_USAGE),
                    }
                }
                // The command's words written wrong: `usage`.
                let (Some(code), Some(check)) = (code, check) else { return Reply::refused(Code::Usage, ROOM_USAGE) };
                let address = match Address::parse(address) {
                    Ok(address) => address,
                    Err(problem) => return Reply::refused(Code::Usage, problem),
                };
                if code.len() != 6 || !code.chars().all(|c| c.is_ascii_digit()) {
                    return Reply::refused(
                        Code::Usage,
                        t("room.attach.code", "The code is the 6 figures shown at the box."),
                    );
                }
                let check = match typed_check(check) {
                    Ok(check) => check,
                    Err(_) => {
                        return Reply::refused(
                            Code::Usage,
                            t(
                                "room.attach.check",
                                "The key check is the 16 figures shown at the box, as 3FA2-0B1C-9D4E-77AA.",
                            ),
                        );
                    }
                };
                match super::link::start_attach(address.clone(), (*code).to_owned(), check) {
                    Ok(attaching) => {
                        self.room_attach_due = Some(attaching);
                        Reply::done(tf(
                            "room.attach.started",
                            "Attaching to {address}…",
                            &[("address", &address.to_string())],
                        ))
                    }
                    Err(problem) => Reply::failed(problem),
                }
            }
            _ => Reply::refused(Code::Usage, ROOM_USAGE),
        }
    }

    /// `room detach NAME`: a box let go (`commands::remote`); one connected is told to forget
    /// this computer.
    pub(crate) fn room_detach(&mut self, which: &str) -> Reply {
        let (room, connected) = match self.rooms.detach(which) {
            Ok(detached) => detached,
            Err(problem) => return Reply::failed(problem),
        };
        if self.rooms.links.is_empty()
            && let Some(output) = self.running.as_ref().and_then(|running| running.output.as_ref())
        {
            output.set_room_tee(None);
        }
        let text = if connected {
            tf("room.detach.done", "Detached from {name}; the box forgets this computer.", &[("name", &room.name)])
        } else {
            tf(
                "room.detach.away",
                "Detached from {name}. The box wasn't connected: forget this computer at the box too (sp remote forget ID, with the ID sp remote lists).",
                &[("name", &room.name)],
            )
        };
        Reply::with(text, json!({ "name": room.name, "address": room.address, "told_the_box": connected }))
    }

    /// `room`: each box attached, whether it is connected, and what it last applied.
    fn room_list(&mut self) -> Reply {
        self.rooms.keep_names();
        if self.rooms.links.is_empty() {
            return Reply::with(
                t("room.list.none", "No room is attached. Attach one with sp room attach."),
                json!({ "rooms": [] }),
            );
        }
        let epoch = self.rooms.tee().ok().map(|tee| tee.epoch().to_owned());
        let mut lines = Vec::new();
        let mut rooms = Vec::new();
        for link in &self.rooms.links {
            let status = link.status();
            let name = status.room.clone().unwrap_or_else(|| link.room.name.clone());
            let line = if status.let_go {
                tf(
                    "room.list.let_go",
                    "{name} ({address}): let go; the room runs itself. sp room take {name} takes control again.",
                    &[("name", &name), ("address", &link.room.address)],
                )
            } else if status.connected {
                tf(
                    "room.list.connected",
                    "{name} ({address}): connected.",
                    &[("name", &name), ("address", &link.room.address)],
                )
            } else {
                tf(
                    "room.list.away",
                    "{name} ({address}): not connected. {problem}",
                    &[
                        ("name", &name),
                        ("address", &link.room.address),
                        ("problem", status.problem.as_deref().unwrap_or("")),
                    ],
                )
            };
            lines.push(line.trim_end().to_owned());
            rooms.push(json!({
                "name": name,
                "address": link.room.address,
                "box_id": link.room.box_id,
                "connected": status.connected,
                "stopped": status.stopped,
                "let_go": status.let_go,
                "admin_off": status.admin_off,
                "epoch": epoch,
                "sent_seq": status.sent_seq,
                "state_hash": status.sent_hash,
                "box": {
                    "applied_seq": status.applied.as_ref().map(|applied| applied.seq),
                    "epoch": status.applied.as_ref().map(|applied| applied.epoch.clone()),
                    "state_hash": status.box_hash,
                    "missing": status.missing,
                    "left_out": status.left_out,
                    "unknown_objects": status.unknown_objects,
                },
                "problem": status.problem,
            }));
        }
        Reply::with(lines.join("\n"), json!({ "rooms": rooms }))
    }

    /// Holds a `room attach`'s reply until the attach has its answer.
    pub(crate) fn hold_room_attach(&mut self, attaching: Attaching, send: impl FnOnce(Reply) + 'static) {
        self.held_room_attach.push(HeldAttach {
            attaching,
            send: Box::new(send),
            until: Instant::now() + ATTACH_WITHIN,
        });
    }

    /// The boxes kept, linked once the screens' thread is there; the attaches waiting, answered.
    /// When to look again.
    pub(crate) fn tick_rooms(&mut self, quitting: bool) -> Option<Instant> {
        if !self.rooms.started && !quitting {
            let output = self.running.as_ref().and_then(|running| running.output.as_ref());
            if output.is_some() {
                let tee = self.rooms.start();
                if tee.is_some() {
                    self.room_tee_on();
                }
            }
        }
        if self.held_room_attach.is_empty() {
            return None;
        }
        let now = Instant::now();
        for held in std::mem::take(&mut self.held_room_attach) {
            let answer = match held.attaching.answer.try_recv() {
                Ok(answer) => answer,
                Err(std::sync::mpsc::TryRecvError::Empty) if !quitting && now < held.until => {
                    self.held_room_attach.push(held);
                    continue;
                }
                Err(_) => Err(t("room.attach.stopped", "The attach didn't finish.").to_owned()),
            };
            let reply = match answer {
                Ok(attached) => {
                    let (address, box_id, fingerprint) =
                        (attached.room.address.clone(), attached.room.box_id, attached.room.fingerprint.clone());
                    match self.rooms.keep(attached) {
                        Ok(()) => {
                            crate::applog::event("room", &format!("Attached to the room at {address}."));
                            self.room_tee_on();
                            Reply::with(
                                tf(
                                    "room.attach.done",
                                    "Attached to the room at {address}. It follows this computer's screens while both are on.",
                                    &[("address", &address)],
                                ),
                                json!({ "address": address, "box_id": box_id, "fingerprint": fingerprint }),
                            )
                        }
                        Err(problem) => Reply::failed(problem),
                    }
                }
                Err(problem) => Reply::failed(problem),
            };
            (held.send)(reply);
        }
        (!self.held_room_attach.is_empty()).then(|| now + Duration::from_millis(50))
    }

    /// The screens' handle hands what it shows to the boxes, and they are sent it all now.
    fn room_tee_on(&mut self) {
        let Ok(tee) = self.rooms.tee() else { return };
        let Some(running) = self.running.as_mut() else { return };
        let Some(output) = running.output.as_ref() else { return };
        output.set_room_tee(Some(tee));
        running.overlay_sent = None;
        self.refresh_output();
        self.sync_overlay();
    }
}
