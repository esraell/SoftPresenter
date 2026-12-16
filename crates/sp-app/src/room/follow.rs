//! The box's side of the room link (PROTOCOL.md 8.1, step 5): what the attached main desk has
//! sent, and how it reaches the screens behind one gate.
//!
//! - **Read on the server's thread.** `/api/room` (`remote::server::room`) parses each message,
//!   checks it and turns a state into the screens' own `Frame` and `Overlay` there, in a
//!   [`Follower`] kept in the server's shared state; the main thread is only woken to hand the
//!   newest of them to the screens. A burst of states leaves one waiting, never a queue.
//! - **The gate.** While the box follows, `OutputHandle::send` drops the layer messages the box's
//!   own show sends (they come from many places), and the main's go through `send_followed`. On
//!   entering, the box's own announcement and backdrop are taken off.
//! - **The main gone.** The box keeps the main's last picture, and the gate stays shut: a timer
//!   tick or a stray refresh from the box's own empty show can't clear it. The gate opens again at
//!   the first command that changes the show from the room phone, a page signed in with the
//!   password, or `sp` at the box, while the main isn't connected, and every layer of the box's
//!   own show is sent again. That is the smallest rule; the owner may want another
//!   (PROTOCOL.md 5.3 leaves taking the room back to an admin).
//! - **While the main is connected** a room phone only watches: its commands that change anything
//!   are refused, in words that say why.

use std::time::SystemTime;

use serde_json::json;
use sp_model::{Slide, Uuid};

use super::wire::{Applied, DocKind, Docs, LeftOut, RoomMsg, RoomState, SkippedObjects, doc_hash};
use crate::control::Reply;
use crate::i18n::{t, tf};
use crate::output::{Frame, OutputMsg, Overlay};

/// The main desk connected, or last connected, to this box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainSeen {
    /// Its own id, from its hello.
    pub id: Uuid,
    /// Its name, from its hello, cleaned as a paired program's is.
    pub name: String,
    /// Its device id in Remote Control's list (to forget it).
    pub device: String,
    /// The epoch of its hello: a new one each time it starts.
    pub epoch: String,
    pub since: SystemTime,
}

/// What the screens are given next: the newest state's frame and overlay.
pub struct Followed {
    pub frame: Frame,
    pub overlay: Overlay,
}

/// What a box holds of its main desk's states, between the server's thread and the main thread.
#[derive(Default)]
pub struct Follower {
    docs: Docs,
    /// The epoch and sequence of the state applied last.
    pub applied: Option<Applied>,
    /// The SHA-256 of that state's message, as it came.
    pub state_hash: Option<String>,
    /// The main desk, while one has said hello since Remote Control started.
    pub main: Option<MainSeen>,
    /// Whether its link is open now.
    pub connected: bool,
    /// The words of the main's slide on screen, for `status`.
    pub words: Option<String>,
    /// Theme documents the state named that hadn't come.
    pub missing: Vec<String>,
    /// What the main's frame has that a box doesn't draw.
    pub left_out: Vec<String>,
    /// Objects of kinds this copy doesn't know, skipped, in the last state.
    pub unknown_objects: u32,
    pub unknown_objects_with_builds: u32,
    /// The theme documents the state applied names: kept when documents are let go.
    applied_docs: Vec<String>,
    /// The newest frame and overlay, until the main thread hands them to the screens.
    newest: Option<Followed>,
    /// Whether the main thread has anything to do: a new state, or the link opened or closed.
    changed: bool,
}

impl Follower {
    /// A theme document from the main.
    pub fn take_doc(&mut self, hash: String, kind: DocKind, json: &str) -> Result<SkippedObjects, String> {
        self.docs.insert_keeping(hash, kind, json, &self.applied_docs)
    }

    /// A state from the main, as it came (`text`) and as it was read. Applied unless it is at or
    /// below the one applied in the same epoch (a new epoch, a main started again, is taken
    /// whatever its sequence). Whether it was applied.
    pub fn take_state(&mut self, state: RoomState, text: &str, skipped: SkippedObjects) -> bool {
        if self.applied.as_ref().is_some_and(|applied| applied.epoch == state.epoch && state.seq <= applied.seq) {
            return false;
        }
        let (frame, missing) = state.frame.to_frame(&self.docs);
        self.words = frame.slide.as_deref().map(words_of);
        self.left_out = state.frame.left_out.iter().map(LeftOut::word).collect();
        self.missing = missing.into_iter().collect();
        self.unknown_objects = skipped.objects;
        self.unknown_objects_with_builds = skipped.with_builds;
        self.applied = Some(Applied { epoch: state.epoch, seq: state.seq });
        self.state_hash = Some(doc_hash(text));
        self.applied_docs = state.docs;
        self.newest = Some(Followed { frame, overlay: state.overlay.into_overlay() });
        self.changed = true;
        true
    }

    /// The main said hello on a new link.
    pub fn connect(&mut self, main: MainSeen) {
        self.main = Some(main);
        self.connected = true;
        self.changed = true;
    }

    /// The link closed.
    pub fn disconnect(&mut self) {
        if self.connected {
            self.connected = false;
            self.changed = true;
        }
    }

    /// The box's own show is back on its screens: what the main sent is applied no more, so the
    /// same state sent again (the link back, the main not started again) is taken, and puts the
    /// main's picture back.
    pub fn left(&mut self) {
        self.applied = None;
        self.state_hash = None;
        self.words = None;
        self.missing.clear();
        self.left_out.clear();
        self.unknown_objects = 0;
        self.unknown_objects_with_builds = 0;
        self.newest = None;
        self.changed = true;
    }

    /// The main detached itself (`sp room detach` at the desk): it is forgotten here too.
    pub fn detached(&mut self) {
        self.main = None;
        self.connected = false;
        self.changed = true;
    }

    /// The status the box sends after each state, and when asked.
    pub fn status(&self) -> RoomMsg {
        RoomMsg::Status {
            applied: self.applied.clone(),
            shown_seq: None,
            state_hash: self.state_hash.clone(),
            unknown_objects: self.unknown_objects,
            unknown_objects_with_builds: self.unknown_objects_with_builds,
            left_out: self.left_out.clone(),
            missing: self.missing.clone(),
        }
    }

    /// What the main thread is to do now, once: the newest frame and overlay (if a state came),
    /// and whether anything changed at all.
    pub fn take_change(&mut self) -> Option<Option<Followed>> {
        if !std::mem::take(&mut self.changed) {
            return None;
        }
        Some(self.newest.take())
    }

    /// `status --json`'s `room` part: who drives this box and what it applied.
    pub fn status_json(&self, following: bool) -> serde_json::Value {
        json!({
            "following": following,
            "connected": self.connected,
            "main": self.main.as_ref().map(|main| main.name.clone()),
            "epoch": self.applied.as_ref().map(|applied| applied.epoch.clone()),
            "applied_seq": self.applied.as_ref().map(|applied| applied.seq),
            "state_hash": self.state_hash,
            "words": self.words,
            "missing": self.missing,
            "left_out": self.left_out,
            "unknown_objects": self.unknown_objects,
        })
    }
}

/// A slide's words as `status` gives them: each text box's lines, with " / " between.
fn words_of(slide: &Slide) -> String {
    slide.texts().into_iter().map(|(_, text)| text.replace('\n', " / ")).collect::<Vec<_>>().join(" / ")
}

/// Whether a command, carried out at a box that follows a main desk that isn't connected, opens
/// the gate: one that changes the show. Reading, Remote Control, the room link, settings and the
/// app's own menu don't.
pub fn opens_the_gate(args: &[String]) -> bool {
    if crate::control::only_reads(args) {
        return false;
    }
    let word = args.first().map(|word| word.to_lowercase()).unwrap_or_default();
    !matches!(
        word.as_str(),
        "room" | "remote" | "settings" | "menu" | "notices" | "reports" | "update" | "front" | "mirror" | "version"
    )
}

/// What a room phone is told while the main desk drives the room.
pub fn main_in_control() -> &'static str {
    t("room.follow.main_in_control", "The main computer has control of this room.")
}

impl crate::App {
    /// The server has something from the main desk: the newest state goes to the screens behind
    /// the gate, which shuts as the first comes.
    pub(crate) fn room_followed(&mut self) {
        let Some(shared) = self.remote.shared().cloned() else { return };
        let Some(change) = shared.follow.lock().ok().and_then(|mut follow| follow.take_change()) else { return };
        let Some(Followed { frame, overlay }) = change else {
            // Detached at the main: the box forgets it, and its own show is back on its screens.
            let forgotten = shared.follow.lock().is_ok_and(|follow| follow.main.is_none());
            let following = self
                .running
                .as_ref()
                .and_then(|running| running.output.as_ref())
                .is_some_and(|output| output.following());
            if forgotten && following {
                crate::applog::event("room", "The main computer detached; the room's own show is back on its screens.");
                self.room_leave_following();
            }
            if let Some(running) = self.running.as_ref() {
                running.home_window.request_redraw();
            }
            return;
        };
        let Some(output) = self.running.as_ref().and_then(|running| running.output.as_ref()) else { return };
        if !output.following() {
            output.set_following(true);
            // What the box's own show had over and under its slides goes: the main's state is
            // the whole picture.
            output.send_followed(OutputMsg::Announcement(None));
            output.send_followed(OutputMsg::Backdrop(None));
            let name = shared.follow.lock().ok().and_then(|follow| follow.main.as_ref().map(|main| main.name.clone()));
            crate::applog::event("room", &format!("Following the main computer {}.", name.unwrap_or_default()));
        }
        output.send_followed(OutputMsg::Show(frame));
        output.send_followed(OutputMsg::Overlay(overlay));
    }

    /// Whether the main desk is connected and drives this box's screens now.
    pub(crate) fn room_main_in_control(&self) -> bool {
        self.remote.shared().is_some_and(|shared| shared.follow.lock().is_ok_and(|follow| follow.connected))
    }

    /// After a command carried out at this box: one that changes the show, while the box follows a
    /// main desk that isn't connected, opens the gate, and the box's own show is sent again, every
    /// layer of it.
    pub(crate) fn room_gate_after_command(&mut self, args: &[String]) {
        let following =
            self.running.as_ref().and_then(|running| running.output.as_ref()).is_some_and(|output| output.following());
        if !following || self.room_main_in_control() || !opens_the_gate(args) {
            return;
        }
        crate::applog::event(
            "room",
            "The room's own show is back on its screens: a command changed it, with the main computer gone.",
        );
        self.room_leave_following();
    }

    /// The gate opens: every layer of the box's own show goes to the screens again.
    pub(crate) fn room_leave_following(&mut self) {
        let Some(running) = self.running.as_mut() else { return };
        let Some(output) = running.output.as_ref() else { return };
        output.set_following(false);
        if let Some(shared) = self.remote.shared()
            && let Ok(mut follow) = shared.follow.lock()
        {
            follow.left();
        }
        let announcement = self.announcing.as_ref().map(|on| on.shown.clone());
        output.send(OutputMsg::Announcement(announcement));
        running.overlay_sent = None;
        self.backdrop_sent = None;
        self.refresh_output();
        self.sync_overlay();
        self.sync_backdrop();
    }

    /// `status`'s line and part for the room link, at a box: `None` when no main desk has said
    /// hello since Remote Control started.
    pub(crate) fn room_follow_status(&self) -> Option<(String, serde_json::Value)> {
        let shared = self.remote.shared()?;
        let follow = shared.follow.lock().ok()?;
        let main = follow.main.as_ref()?;
        let following =
            self.running.as_ref().and_then(|running| running.output.as_ref()).is_some_and(|output| output.following());
        let line = if follow.connected {
            tf(
                "room.follow.status_connected",
                "The main computer {name} drives this room's screens.",
                &[("name", &main.name)],
            )
        } else {
            tf(
                "room.follow.status_gone",
                "The main computer {name} isn't connected; the screens keep its last picture.",
                &[("name", &main.name)],
            )
        };
        Some((line, follow.status_json(following)))
    }
}

/// `status`'s reply with the room link's part added (at a box a main desk has said hello to).
pub fn with_room_status(mut reply: Reply, status: Option<(String, serde_json::Value)>) -> Reply {
    if let Some((line, part)) = status {
        reply.text.push('\n');
        reply.text.push_str(&line);
        reply.data["room"] = part;
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> {
        line.split(' ').map(str::to_owned).collect()
    }

    /// What a room phone may no longer do while the main computer is connected, and what takes
    /// the box back from the main's last picture once it has gone: a command that changes the
    /// show. Reading, and the box's own settings, do neither.
    #[test]
    fn only_a_command_that_changes_the_show_opens_the_gate() {
        for line in ["next", "go Amazing 2", "message show --text Welcome", "clear all", "prop show Logo"] {
            assert!(opens_the_gate(&words(line)), "{line}");
        }
        for line in ["status", "songs", "room", "room attach 1.2.3.4:443", "remote pair --main", "settings", "version"]
        {
            assert!(!opens_the_gate(&words(line)), "{line}");
        }
    }

    /// The main is in control while its link is connected, and not once it has gone.
    #[test]
    fn the_main_is_in_control_only_while_connected() {
        let mut follow = Follower::default();
        let main = MainSeen {
            id: Uuid::new_v4(),
            name: "Hall Mac".to_owned(),
            device: "d".to_owned(),
            epoch: "one".to_owned(),
            since: SystemTime::now(),
        };
        follow.connect(main);
        assert!(follow.connected);
        follow.disconnect();
        assert!(!follow.connected && follow.main.is_some(), "gone, still the main");
        follow.detached();
        assert!(follow.main.is_none());
    }
}
