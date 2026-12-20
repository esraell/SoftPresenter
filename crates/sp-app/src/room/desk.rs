//! `sp room` at a main desk: attach a SoftPresenter Room box, list the boxes attached, detach
//! one (PROTOCOL.md 8.1, step 8). No window or Settings page yet: that waits for the design.

use std::time::{Duration, Instant};

use serde_json::json;

use super::link::{Address, Attaching, typed_check};
use crate::commands::codes::Code;
use crate::control::Reply;
use crate::i18n::{t, tf};

pub const ROOM_USAGE: &str =
    "room | room attach ADDRESS:PORT --code NNNNNN --check XXXX-XXXX-XXXX-XXXX | room detach NAME";

/// A `room attach` waiting for its answer, with where its reply goes.
pub struct HeldAttach {
    attaching: Attaching,
    send: Box<dyn FnOnce(Reply)>,
    until: Instant,
}

/// How long an attach may take in all before its reply says so.
const ATTACH_WITHIN: Duration = Duration::from_secs(40);

impl crate::App {
    /// `room …`.
    pub(crate) fn ctl_room(&mut self, args: &[String]) -> Reply {
        let words: Vec<&str> = args.iter().skip(1).map(String::as_str).collect();
        match words.as_slice() {
            [] | ["list"] => self.room_list(),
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
            ["detach", which @ ..] if !which.is_empty() => {
                let which = which.join(" ");
                match self.rooms.detach(&which) {
                    Ok((room, connected)) => {
                        if self.rooms.links.is_empty()
                            && let Some(output) = self.running.as_ref().and_then(|running| running.output.as_ref())
                        {
                            output.set_room_tee(None);
                        }
                        let text = if connected {
                            tf(
                                "room.detach.done",
                                "Detached from {name}; the box forgets this computer.",
                                &[("name", &room.name)],
                            )
                        } else {
                            tf(
                                "room.detach.away",
                                "Detached from {name}. The box wasn't connected: forget this computer at the box too (sp remote forget ID, with the ID sp remote lists).",
                                &[("name", &room.name)],
                            )
                        };
                        Reply::with(
                            text,
                            json!({ "name": room.name, "address": room.address, "told_the_box": connected }),
                        )
                    }
                    Err(problem) => Reply::failed(problem),
                }
            }
            _ => Reply::refused(Code::Usage, ROOM_USAGE),
        }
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
            let line = if status.connected {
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
