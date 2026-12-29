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
//!   the first command that shows or clears something from the room phone, a page signed in with
//!   the password, or `sp` at the box, while the main isn't connected (opening a playlist, or
//!   preparing, leaves the picture), and every layer of the box's own show is sent again (owner,
//!   16 Dec: "when main shuts down, room should be able to take over").
//! - **While the main is connected** it is in control (owner, 16 Dec: "main should be in control
//!   while its on"). Who asked decides the rest ([`Asker`]):
//!   - a room phone, and any program paired with the box (for buttons, or with editing allowed),
//!     only watches: whatever it sends but reading is refused, in words that say why, and so are
//!     its pictures and videos for the media bin ([`refused_while_main_drives`]);
//!   - an admin, `sp` at the box, an AI assistant set up there or a page signed in with its
//!     password, always acts ("there should be admin override to box even if main is connected"),
//!     by one rule ([`Asker::of_call`], used by `run_control` and `mcp_control`): its command
//!     that changes what the box's own show puts on the screens (compared before and after, by ids
//!     and the slide's words, never by names or places), or clears
//!     a layer, starts a timer, plays or pauses the video, or chooses the main theme or a look,
//!     puts the box's own show back on the screens, and the main's next change takes them again
//!     ([`takes_the_screens`]). Preparing (a song made, a playlist added to) leaves the
//!     main's picture where it is; its commands for the box's screens themselves (identify, stage
//!     screens, a screen's setup) reach them as they are, over the main's picture.
//! - **Nothing of the box's own goes on by itself, or is heard, while it follows** (the
//!   reviewer's finding, 16 Dec, and the owner's rule: while the main is connected, only the main
//!   or an admin decides what the room sees and hears). As the gate shuts
//!   (`App::room_own_show_stands_still`):
//!   - its slide's Go to Next is cancelled, and so what the next slide would do: the slide
//!     doesn't go on once the box's own show is back, until a slide is put up, the same one
//!     again among them (`tick_advance`);
//!   - its media playlist stops going round and its video is paused, so it neither sounds nor
//!     ends and steps on; its announcements go;
//!   - its slide's videos and its media layer's live source aren't heard until its own show is
//!     back;
//!   - its audience switch is put back on, and doesn't switch the screens off while it follows
//!     (`sync_screens`; the main's frame says whether the room sees its picture), so one left off
//!     before the main came doesn't black the room out once an admin's command brings the box's
//!     own show back.
//!
//!   As the main connects (the first state on a new link shuts the gate, `App::room_main_came`),
//!   the audio playing stops, Identify Screens goes off and the stage screens' switch goes on. A
//!   link back with the gate still shut (a blip, or a let go no phone took up) changes none of
//!   them, then or at a later state, unless one of them was used while the main was gone. An
//!   admin's commands then act as ever: sound played, the screens identified or the stage screens
//!   switched off over the main's picture, and what is put up goes on by itself.
//! - **The admin's disconnect** (`sp room main disconnect`): the box stops following and its own
//!   show is back; the main stays paired, is closed with 4423 and refused with 423 until an admin
//!   turns following back on (`sp room main connect`), kept across restarts (`auth::Saved`).
//! - **The main's let go** (`sp room release` at the main): it closes its link with 4411 and
//!   tries no more until "Take control" there; the box keeps its picture and the room phone may
//!   take over, as when the main has gone.
//! - **Who may join once the main has gone** ([`Follower::holds`]): with the main let go or quit,
//!   the room's code is drawn at once, in a corner over its last picture; with its link lost
//!   without a word, after [`MAIN_LOST_FOR`]. The picture stays until the phone that joins shows
//!   something.

use std::time::{Duration, Instant, SystemTime};

use serde_json::json;
use sp_model::{Slide, Uuid};

use super::wire::{Applied, DocKind, Docs, LeftOut, RoomMsg, RoomState, SkippedObjects, doc_hash};
use crate::announcements::Announce;
use crate::commands::catalog::{Area, AtABox, Param};
use crate::commands::codes::Code;
use crate::commands::resolve::{Parsed, resolve};
use crate::control::Reply;
use crate::i18n::{t, tf};
use crate::output::{Frame, OutputMsg, Overlay};
use crate::remote::policy::{Role, Via};

/// How long a box is kept for its main desk once the link is lost without a word (the network, or
/// the computer gone): a hiccup in a service doesn't put a code to scan on the screens. A main
/// that quits or lets go keeps nothing: the room is free at once.
pub const MAIN_LOST_FOR: Duration = Duration::from_secs(10 * 60);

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
    /// The main let go of this room as its link last closed (`sp room release` there): it won't
    /// be back until someone there takes control again.
    pub let_go: bool,
    /// When its link was lost without a word: the room is kept for it for [`MAIN_LOST_FOR`]
    /// ([`Follower::holds`]). `None` while it is connected, and once it quit or let go.
    lost: Option<Instant>,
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
    /// The main said hello on a new link, and the main thread hasn't followed a state since: what
    /// the box's own show left switched for the room is reset as the first one shuts the gate
    /// (`App::room_followed`). Taken with the first state followed, whether it shut the gate or
    /// not, and let go as the box's own show comes back (`left`): a coming is never acted on
    /// after a newer state.
    came: bool,
    /// The main's state refused as one applied already, as it came on its link back (a blip;
    /// `take_state`): taken after all, its coming with it, should the gate open by a command let
    /// in with the main gone while the main said hello (`left` with the main connected). Gone
    /// with a newer state, a new link or a closed one, and an admin's take.
    held: Option<(RoomState, String, SkippedObjects)>,
    /// Something was switched beside the main's last picture while the main was gone (the stage
    /// screens, Identify, the audio): its next state is taken though it was applied already, and
    /// what it finds switched is put back for it.
    beside: bool,
}

impl Follower {
    /// A theme document from the main.
    pub fn take_doc(&mut self, hash: String, kind: DocKind, json: &str) -> Result<SkippedObjects, String> {
        self.docs.insert_keeping(hash, kind, json, &self.applied_docs)
    }

    /// A state from the main, as it came (`text`) and as it was read. Applied unless it is at or
    /// below the one applied in the same epoch (a new epoch, a main started again, is taken
    /// whatever its sequence), or it is that one again with a document it lacked come meanwhile
    /// ([`Follower::fills_in`]). Whether it was applied.
    pub fn take_state(&mut self, state: RoomState, text: &str, skipped: SkippedObjects) -> bool {
        if !self.beside
            && !self.fills_in(text)
            && self.applied.as_ref().is_some_and(|applied| applied.epoch == state.epoch && state.seq <= applied.seq)
        {
            // The first state on a link back is one already applied (a blip; the main sent it
            // again): the main hasn't come to anything new, and its coming is let go (`came`).
            self.came = false;
            self.held = Some((state, text.to_owned(), skipped));
            return false;
        }
        self.held = None;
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

    /// Whether this is the very state applied, sent again after a document it lacked: drawn with
    /// the built-in theme until now, it is drawn again with its own.
    fn fills_in(&self, text: &str) -> bool {
        self.missing.iter().any(|hash| self.docs.has(hash))
            && self.state_hash.as_deref() == Some(doc_hash(text).as_str())
    }

    /// The main said hello on a new link.
    pub fn connect(&mut self, main: MainSeen) {
        self.main = Some(main);
        self.connected = true;
        self.let_go = false;
        self.lost = None;
        self.changed = true;
        self.came = true;
        self.held = None;
    }

    /// Whether the main said hello on a new link since this was last asked (`came`).
    pub fn take_came(&mut self) -> bool {
        std::mem::take(&mut self.came)
    }

    /// Something was switched beside the main's last picture, by a command let in with the main
    /// gone (`beside`). The main may have come back as it ran, its state refused as one applied
    /// already: it is taken after all.
    pub fn switched_beside(&mut self) {
        self.beside = true;
        if let Some((state, text, skipped)) = self.held.take() {
            self.came = true;
            self.take_state(state, &text, skipped);
        }
    }

    /// Whether something was switched beside the main's picture since this was last asked.
    pub fn take_beside(&mut self) -> bool {
        std::mem::take(&mut self.beside)
    }

    /// The main let go of this room: its link closes next.
    pub fn let_go(&mut self) {
        self.let_go = true;
    }

    /// The link closed: said by the main (`goodbye`: it quit, or let go), or lost without a word.
    pub fn disconnect(&mut self, goodbye: bool) {
        if self.connected {
            self.connected = false;
            self.changed = true;
            self.lost = (!goodbye).then(Instant::now);
        }
        self.held = None;
    }

    /// Whether the room is the main's now: it is connected, or its link was lost less than
    /// [`MAIN_LOST_FOR`] ago. No code is drawn then, and no new phone joins; after that any phone
    /// may, over the main's last picture (owner, 16 Dec: "when main shuts down, room should be
    /// able to take over"). A phone remembered already, and an admin, don't wait for it.
    pub fn holds(&self, now: Instant) -> bool {
        self.connected || self.lost.is_some_and(|at| now.saturating_duration_since(at) < MAIN_LOST_FOR)
    }

    /// When the main's link was lost, for the server started again at once in this one's place
    /// ([`Follower::was_lost`]), whose start closes it too.
    pub fn lost_for_restart(&self, now: Instant) -> Option<Instant> {
        if self.connected { Some(now) } else { self.lost }
    }

    /// The main's link was lost as the server before this one stopped, or before.
    pub fn was_lost(&mut self, at: Option<Instant>) {
        self.lost = at;
    }

    /// The box's own show is back on its screens with the main gone (a command then, the main's
    /// detach, the admin's disconnect): what the main sent is applied no more, so the same state
    /// sent again (the link back, the main not started again) is taken, and puts the main's
    /// picture back. A coming not yet acted on is let go (`came`), and a state not yet followed
    /// with it; unless the main is connected again now: it said hello while the command that
    /// opened the gate ran (let in with the main gone), and its coming and its state take the
    /// screens next, the connect steps with them, its state taken after all if it was refused
    /// as applied already (`held`: what the main sends on its link back is the picture the box
    /// kept).
    pub fn left(&mut self) {
        if !self.connected {
            self.came = false;
            self.newest = None;
            self.held = None;
        }
        self.applied = None;
        self.state_hash = None;
        self.words = None;
        self.missing.clear();
        self.left_out.clear();
        self.unknown_objects = 0;
        self.unknown_objects_with_builds = 0;
        self.changed = true;
        if let Some((state, text, skipped)) = self.held.take() {
            self.came = true;
            self.take_state(state, &text, skipped);
        }
    }

    /// The box's own show is back on its screens by the room's admin, with the main connected:
    /// what the main sent stays applied, so the same state sent again (its link back after a
    /// blip) doesn't take the screens back; the main's next change does (`take_state`). A state
    /// not yet followed is let go (the admin's command is the newer), and so is a coming; a
    /// document that state lacked is waited for no more, or its coming would take the screens.
    pub fn set_aside(&mut self) {
        self.came = false;
        self.missing.clear();
        self.newest = None;
        self.held = None;
        self.changed = true;
    }

    /// The main detached itself (`sp room detach` at the desk): it is forgotten here too.
    pub fn detached(&mut self) {
        self.main = None;
        self.connected = false;
        self.lost = None;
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
            "let_go": self.let_go,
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

/// A command meant for what the room sees, by its row ([`AtABox::Shows`]): it takes the screens
/// even when the box's own show had that already (the same slide sent again after the main took the
/// screens back) or had nothing there to clear. (While the box follows, its screens show the main's
/// timers, as the main sent them, and the main's slides in the main's themes and look, and no video
/// is sent: the box's own timer, video, main theme or look is seen only once its own show is back.)
/// Making or changing a timer or a theme is preparing, and leaves the main's picture; so does
/// lining something up (`pick`) or opening a playlist.
fn shows(parsed: &Parsed) -> bool {
    let only_with_show = parsed
        .spec
        .params
        .iter()
        .any(|param| matches!(param, Param::Optional(Param::Flag { word }) if *word == "--show"));
    parsed.spec.at_a_box == AtABox::Shows && (!only_with_show || parsed.words.iter().any(|word| word == "--show"))
}

/// Who sent a command to a box, for the room link's rules (owner, 16 Dec: "commands typed to the
/// box are ignored only if its coming from admin" read as: an admin's always act).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asker {
    /// `sp` at the box, an AI assistant set up there (`sp mcp`, within Settings › AI
    /// assistants' own rules), or a page signed in with its password (Control, not paired).
    Admin,
    /// A phone that joined with the room's code (Room), or any program paired with the box: one
    /// to run the show (Buttons), or one with editing allowed (Control, paired), which may
    /// prepare as an admin's page may once the main has gone, but is never the room's admin.
    Phone,
}

impl Asker {
    /// A page's or a program's, by its device's role and how it came in: only a page signed in
    /// with the password is the room's admin (owner, 16 Dec: programs count like phones), never
    /// a program paired, whatever its role, nor a key of a Stream Deck plugged into the box.
    pub fn of_device(role: Role, via: Via) -> Asker {
        match (role, via) {
            (Role::Control, Via::Password) => Asker::Admin,
            (Role::Control | Role::Room | Role::Buttons | Role::Read | Role::Main, _) => Asker::Phone,
        }
    }

    /// Who asked for the command being carried out: a remote page's or program's
    /// (`remote_call`) is as its device says ([`Asker::of_device`]: its role, and how it came in),
    /// and one with neither known is no admin; anything else came over the box's own socket, from `sp` at the box or an AI assistant set up there (`sp mcp`), and is the room's
    /// admin (owner, 16 Dec: "AI assistants at the box count as admin").
    pub fn of_call(remote_call: bool, remote: Option<(Role, Via)>) -> Asker {
        match (remote_call, remote) {
            (false, _) => Asker::Admin,
            (true, None) => Asker::Phone,
            (true, Some((role, via))) => Asker::of_device(role, via),
        }
    }
}

/// The room link as a command was let in at a box (`App::room_admitted`), what it is carried out
/// by afterwards (`App::room_gate_after_command`): whether the box followed a main, whether the
/// main was connected, and, for a command that doesn't only read at a box a main has sent a
/// picture to, what the box's own show put on its screens before (`App::room_own_show`).
pub struct Admitted {
    pub following: bool,
    pub main_connected: bool,
    pub own_before: Option<serde_json::Value>,
}

/// Whether a command is refused at a box because its main computer is in control: anything but
/// reading, from anyone but an admin, while the main is connected (owner, 16 Dec: the phone only
/// watches). That is more than what takes the screens: the operator's notices (`notices seen`,
/// `clear`, `answer`) change nothing on the screens, but they are the box's, and a phone that
/// only watches leaves them.
pub fn refused_while_main_drives(asker: Asker, args: &[String], main_connected: bool) -> bool {
    asker == Asker::Phone && main_connected && !crate::control::only_reads(args)
}

/// Whether a file a page sends to the media bin (`server::upload`) is refused because the main
/// computer is in control: sending one is adding media, so it goes by the rule `media add` goes
/// by ([`refused_while_main_drives`]): a room phone's is refused (owner, 16 Dec: while the main is
/// in control the phone only watches), the admin's is taken. Once the main is gone or has let go,
/// the phone's is taken again.
pub fn upload_refused_while_main_drives(asker: Asker, main_connected: bool) -> bool {
    refused_while_main_drives(asker, &["media".to_owned(), "add".to_owned()], main_connected)
}

/// What a lock says, or `true` when a thread panicked holding it: each question asked this way is
/// one whose `true` refuses (the main computer connected, so a phone only watches; the main
/// disconnected by the admin, so it isn't let in), so a poisoned lock fails closed.
pub fn or_refused<T>(lock: &std::sync::Mutex<T>, ask: impl FnOnce(&T) -> bool) -> bool {
    lock.lock().map_or(true, |held| ask(&*held))
}

/// Whether a command carried out at a box that follows a main puts the box's own show back on its
/// screens: one meant for what the room sees ([`shows`]), or one that changed what the box's own
/// show puts there (`own_show_changed`); from anyone once the main isn't connected, and from an
/// admin while it is (a phone's, then, was refused). Preparing, or only opening a playlist, leaves
/// the main's last picture. Neither does a live value: programs send those by themselves.
pub fn takes_the_screens(
    asker: Asker,
    args: &[String],
    following: bool,
    main_connected: bool,
    own_show_changed: bool,
) -> bool {
    following && (asker == Asker::Admin || !main_connected) && changes_the_own_show(args, own_show_changed)
}

/// Whether a command is meant for what the room sees, or changed it.
fn changes_the_own_show(args: &[String], own_show_changed: bool) -> bool {
    if crate::control::only_reads(args) {
        return false;
    }
    let parsed = resolve(args);
    let value = parsed.as_ref().is_some_and(|parsed| parsed.spec.area == Area::Values);
    parsed.as_ref().is_some_and(shows) || (own_show_changed && !value)
}

/// The same, or a switch beside the picture ([`AtABox::Beside`]).
fn changes_beside_or_on(args: &[String], own_show_changed: bool) -> bool {
    changes_the_own_show(args, own_show_changed)
        || resolve(args).is_some_and(|parsed| parsed.spec.at_a_box == AtABox::Beside)
}

/// What a room phone is told while the main desk drives the room.
pub fn main_in_control() -> &'static str {
    t("room.follow.main_in_control", "The main computer is in control of this room.")
}

/// A room phone's command refused because the main desk drives the room: the words, and
/// `main_in_control: true` in its data, on which the phone's Clear All and Leave leaves without
/// clearing (the screens are the main's; owner, 16 Dec: Clear All and Leave is how hands change).
pub fn refused_main_in_control() -> Reply {
    let mut refused = Reply::refused(Code::RefusedRole, main_in_control());
    refused.put("main_in_control", json!(true));
    refused
}

impl crate::App {
    /// The server has something from the main desk: the newest state goes to the screens behind
    /// the gate, which shuts as the first comes. Whether the gate shut or opened, or the main's
    /// coming switched Identify or the stage screens (the screens are to be brought in line).
    pub(crate) fn room_followed(&mut self) -> bool {
        let Some(shared) = self.remote.shared().cloned() else { return false };
        let Some(change) = shared.follow.lock().ok().and_then(|mut follow| follow.take_change()) else {
            return false;
        };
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
                self.room_leave_following(false);
            }
            if let Some(running) = self.running.as_ref() {
                running.home_window.request_redraw();
            }
            return forgotten && following;
        };
        let Some(output) = self.running.as_ref().and_then(|running| running.output.as_ref()) else { return false };
        let shut = !output.following();
        if shut {
            // Disconnected from the main by the room's admin: a state that came as its link
            // closed isn't followed, nor kept as applied (the main sends it again when it is let
            // in again).
            if self.remote.main_off() {
                if let Ok(mut follow) = shared.follow.lock() {
                    follow.left();
                }
                return false;
            }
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
        if shut {
            self.room_own_show_stands_still();
        }
        // The first state followed on a new link, shutting the gate: the main has come to the box's
        // own show. One that comes with the gate shut already (the link back after a blip, or
        // after a let go no phone took up, its state the same or newer) finds nothing to reset, unless
        // something was switched beside the picture while the main was gone (`Follower::beside`).
        // Its coming is let go
        // here either way, so it is never acted on at a later state (16 Dec: one whose state was
        // refused as already applied waited for the main's next slide, and undid the admin's
        // switches).
        let (came, beside) =
            shared.follow.lock().map_or((true, true), |mut follow| (follow.take_came(), follow.take_beside()));
        let switched = came && (shut || beside) && self.room_main_came();
        if shut && !self.show.output_enabled() {
            // The box's own audience switch, left off before the main came (by a phone, while
            // it could), goes back on: the main's frame says whether the room sees its picture,
            // and an admin's command that brings the box's own show back later doesn't bring a
            // blacked-out room with it.
            crate::applog::event(
                "room",
                "The room's own audience screens were switched off; switched on again under the main computer's picture.",
            );
            self.apply(vec![sp_engine::Command::SetOutputEnabled(true)]);
        }
        shut || switched
    }

    /// The gate has shut: the box's own show stands behind the main computer's picture, and
    /// nothing of it goes on by itself or is heard there (owner's rule, 16 Dec: while the main is
    /// connected, only the main or an admin decides what the room sees and hears). Its slide's Go
    /// to Next is cancelled (`tick_advance`: it doesn't go on once its own show is back, until a
    /// slide is put up); its media playlist stops going round and its video is paused where it
    /// is, so it neither sounds nor ends and steps on; its announcements go, their round and a
    /// video's sound with them; its slide's videos and its media layer's live source aren't heard
    /// until its own show is back (`sync_slide_video`, `sync_ndi_sound`); its audience-side web
    /// pages close (`sync_web_pages`: a paid VoxLive page among them; its stage layouts' stay) and
    /// open again with its own show. An
    /// admin's command that brings its own show back plays sound as ever (`video play`, say), and
    /// what is put up then goes on by itself as ever.
    fn room_own_show_stands_still(&mut self) {
        if self.show.live_slide().and_then(|(_, slide)| slide.advance).is_some_and(|seconds| seconds > 0.0) {
            crate::applog::event(
                "room",
                "The room's own slide's Go to Next is cancelled under the main computer's picture.",
            );
        }
        self.step_cancelled = self.advance_at();
        // What a slide put up just before queued to do (its actions and macros, run later in the
        // loop) doesn't run under the main's picture either.
        if let Some(running) = self.running.as_mut()
            && !running.home_state.actions_to_run.is_empty()
        {
            running.home_state.actions_to_run.clear();
            crate::applog::event(
                "room",
                "The room's own slide's actions are cancelled under the main computer's picture.",
            );
        }
        self.stop_media_playlist();
        // Its test pattern goes (one a phone left mustn't stand over the main's picture); an
        // admin's put up afterwards shows over it (`output::OverFollowed`).
        if let Some(running) = self.running.as_mut()
            && (running.home_state.test_pattern.take().is_some() | running.home_state.wall_test.take().is_some())
        {
            crate::applog::event("room", "The room's own test pattern is off under the main computer's picture.");
        }
        let paused = self.video.as_mut().is_some_and(|(_, player)| {
            let playing = player.playing();
            if playing {
                player.pause();
            }
            playing
        });
        if paused {
            if let Some(live) = self.running.as_mut().and_then(|running| running.home_state.video_live.as_mut()) {
                live.playing = false;
            }
            crate::applog::event("room", "The room's own video is paused under the main computer's picture.");
        }
        if self.announcing.is_some() {
            crate::applog::event("room", "The room's own announcements are cleared under the main computer's picture.");
            self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Announcements)]);
        }
        self.sync_slide_video();
        self.sync_ndi_sound();
        let pages_before = self.web_pages.len();
        self.sync_web_pages();
        if self.web_pages.len() < pages_before {
            crate::applog::event("room", "The room's own web pages are closed under the main computer's picture.");
        }
    }

    /// The main computer has connected (the first state on a new link shut the gate): what the
    /// room was left with before it came is put back for it (owner's rule, 16 Dec). The audio
    /// playing stops (the main's show governs the room's sound; an admin may play some again as
    /// ever); Identify Screens goes off; the stage screens' switch, left off, goes on (they are on
    /// unless an admin switches them off; an admin's switch reaches them over the main's picture).
    /// Whether a switch of the screens' changed, for them to be brought in line.
    fn room_main_came(&mut self) -> bool {
        if self.player.playing().track.is_some() {
            crate::applog::event("room", "The room's own audio stopped: the main computer connected.");
            self.apply(vec![sp_engine::Command::Clear(sp_engine::Layer::Audio)]);
        }
        let Some(running) = self.running.as_mut() else { return false };
        let state = &mut running.home_state;
        let identified = std::mem::take(&mut state.identify);
        if identified {
            crate::applog::event("room", "Identify Screens is off: the main computer connected.");
        }
        let stage_off = !std::mem::replace(&mut state.stage_on, true);
        if stage_off {
            crate::applog::event(
                "room",
                "The room's stage screens were switched off; switched on again as the main computer connected.",
            );
        }
        identified || stage_off
    }

    /// Whether a command changes the look of a theme an audience screen draws its slides with as
    /// its own (`screen set … theme=`): one of the rows marked so (`Spec::restyles`). That is the
    /// screen's setup, which stays with the admin at a Room box (`commands::policy::refused_by_room_box`),
    /// since it moves or hides the words on the room's screen, the main's among them.
    pub(crate) fn edits_a_screens_own_theme(&self, args: &[String]) -> bool {
        let Some(parsed) = resolve(args).filter(|parsed| parsed.spec.restyles) else { return false };
        // The theme named first (`theme box THEME …`), or after `template` (`object set template
        // THEME …`; an object of a slide, a prop or a stage layout is no theme's).
        let changed = match (parsed.spec.words[0], parsed.rest()) {
            ("version", _) => self.themes_a_version_command_changes(args),
            ("object", [of, theme, ..]) if of.eq_ignore_ascii_case("template") => self.theme_ids_named(theme),
            ("theme", [theme, ..]) => self.theme_ids_named(theme),
            _ => return false,
        };
        self.running.as_ref().is_some_and(|running| {
            running.home_state.screens.iter().any(|screen| {
                screen.kind == crate::screens::Kind::Audience && screen.theme.is_some_and(|id| changed.contains(&id))
            })
        })
    }

    fn theme_ids_named(&self, typed: &str) -> Vec<Uuid> {
        let names: Vec<String> = self.themes.iter().map(|theme| theme.name.clone()).collect();
        crate::control::find("theme", &names, typed).ok().map(|at| self.themes[at].id).into_iter().collect()
    }

    /// Whether this box follows a main computer now: the gate is shut, and its screens show the
    /// main's picture (the main connected, or gone and its last picture kept).
    pub(crate) fn room_following(&self) -> bool {
        self.running.as_ref().and_then(|running| running.output.as_ref()).is_some_and(|output| output.following())
    }

    /// Who asked for the command being carried out now ([`Asker::of_call`]): `run_control` and
    /// `mcp_control` both ask here, so `sp` at the box and an assistant there get one rule.
    pub(crate) fn room_asker(&self) -> Asker {
        Asker::of_call(self.remote_call, self.remote_from)
    }

    /// Whether the main desk is connected and drives this box's screens now (and, failing
    /// closed, when its lock was poisoned: [`or_refused`]).
    pub(crate) fn room_main_in_control(&self) -> bool {
        self.remote.main_connected()
    }

    /// The room link as a command is let in ([`Admitted`]): a remote page's was checked against
    /// the main's connection read then (`remote_main_connected`), and is carried out by it,
    /// though the main may connect while it runs.
    pub(crate) fn room_admitted(&self, args: &[String], asker: Asker) -> Admitted {
        let following = self.room_following();
        let main_connected = self.remote_main_connected.unwrap_or_else(|| self.room_main_in_control());
        let followed = || {
            self.remote.shared().is_some_and(|shared| shared.follow.lock().is_ok_and(|follow| follow.applied.is_some()))
        };
        let own_before = (!(asker == Asker::Phone && main_connected)
            && !crate::control::only_reads(args)
            && (following || followed()))
        .then(|| self.room_own_show());
        Admitted { following, main_connected, own_before }
    }

    /// What the box's own show puts on its screens behind the gate (`OutputHandle::send` drops it
    /// while it follows), to tell whether a command changed it: each thing by its id, and the
    /// slide's words. Never by a name, a number or a place in a playlist: renaming a prop or an
    /// input, or moving a playlist's items, changes nothing people see, and leaves the main's
    /// picture. Identify, the stage screens' switch and layouts and a screen's setup reach the
    /// screens past the gate, and aren't here. (A look is the frame's: the main's frame comes in
    /// the main's look.)
    fn room_own_show(&self) -> serde_json::Value {
        let state = self.running.as_ref().map(|running| &running.home_state);
        let song_id = |at: usize| self.show.presentations().get(at).map(|song| song.id);
        let live = self.show.live_slide().map(|(_, slide)| {
            let values = state.map(|state| state.live_values.shared());
            json!({
                "song": self.show.live().and_then(|at| song_id(at.presentation)),
                "slide": slide.id,
                "words": words_of(slide),
                // As the screens show them, when it follows live values.
                "shown_words": values.as_ref().and_then(|values| crate::links::shown_words(slide, values)),
                "shown_pictures": values.as_ref().and_then(|values| crate::links::shown_pictures(slide, values)),
            })
        });
        let media = self.show.live_media().and_then(|at| self.show.media().get(at));
        let announcing = self.announcing.as_ref().map(|on| {
            let song = match on.what {
                Announce::Song(at) => self.show.presentations().get(at),
                Announce::Media(_) | Announce::MediaPlaylist(_) => None,
            };
            let slide = song.and_then(|song| song.slide(on.at)).map(|(_, slide)| slide.id);
            json!([song.map(|song| song.id), slide, on.item, on.on_slide_screens])
        });
        json!({
            "live": live,
            "media": media.map(|item| item.id),
            // An input tile given another input shows another picture.
            "media_input": media.and_then(sp_model::MediaItem::ndi_source),
            "backdrop": state.and_then(|s| s.backdrop.as_ref().map(|backdrop| (backdrop.id, s.backdrop_missing))),
            "message": state.and_then(|s| s.message_live.as_ref()).map(|(message, _)| message.id),
            "props": state.map(|s| s.props_live.iter().map(|(prop, _)| prop.id).collect::<Vec<_>>()),
            "announcements": announcing,
            "audience_on": self.show.output_enabled(),
            "stage_message": state.and_then(|s| s.stage_message_live.then_some(s.stage_message.as_str())),
        })
    }

    /// After a command carried out at this box (by `asker`, let in as `admitted` says): one that
    /// takes the screens ([`takes_the_screens`]) opens the gate, and the box's own show is sent
    /// again, every layer of it. Judged by the room link as the command was let in: a phone's let
    /// in with the main gone takes the screens though the main said hello as it ran (its state
    /// then takes them back at once, the connect steps with it; `Follower::left`).
    pub(crate) fn room_gate_after_command(&mut self, args: &[String], asker: Asker, admitted: Admitted) {
        if asker == Asker::Phone {
            self.room_hold_gate_for_a_test();
        }
        let Admitted { following, main_connected, own_before } = admitted;
        // Still following: the command itself may have opened the gate (the admin's disconnect).
        let following = following && self.room_following();
        let own_changed = own_before.is_some_and(|before| before != self.room_own_show());
        if !takes_the_screens(asker, args, following, main_connected, own_changed) {
            // Switched beside the main's last picture with the main gone (the stage screens,
            // Identify, the audio): the picture stays, and as the main comes back, even with the
            // state it had, what it finds switched is put back for it (`room_main_came`).
            if following
                && !main_connected
                && resolve(args).is_some_and(|parsed| parsed.spec.at_a_box == AtABox::Beside)
                && let Some(shared) = self.remote.shared()
                && let Ok(mut follow) = shared.follow.lock()
            {
                follow.switched_beside();
                return;
            }
            // The gate open already (an admin's take, with the main connected then, set what the
            // main sent aside), and the box's own show changed with the main gone: what the main
            // sent is applied no more, so its state sent again as it comes back takes the
            // screens, the connect steps with it. With nobody acting while it was gone (a blip),
            // the admin's take stands.
            if !following
                && !main_connected
                && changes_beside_or_on(args, own_changed)
                && !self.room_following()
                && let Some(shared) = self.remote.shared()
                && let Ok(mut follow) = shared.follow.lock()
                && follow.applied.is_some()
            {
                follow.left();
                crate::applog::event(
                    "room",
                    "The room's own show changed with the main computer gone: its picture takes the screens as it comes back.",
                );
            }
            return;
        }
        crate::applog::event(
            "room",
            if main_connected {
                "The room's own show is back on its screens: the room's admin changed it; the main computer's next change takes them again."
            } else {
                "The room's own show is back on its screens: a command changed it, with the main computer gone."
            },
        );
        self.room_leave_following(main_connected);
    }

    /// Testing aid: SOFTPRESENTER_ROOM_HOLD_GATE=<ms>, in a test copy: a room phone's command (or
    /// a paired program's), carried out, waits up to that long before the room's gate is decided
    /// after it, until the main computer has connected and its first state has come (taken, or
    /// refused as applied already): so a test has the main's hello come while a phone's command
    /// runs, let in with the main gone. Said in the log when the main came within it.
    fn room_hold_gate_for_a_test(&self) {
        static HOLD: std::sync::OnceLock<Option<Duration>> = std::sync::OnceLock::new();
        let hold = HOLD.get_or_init(|| {
            crate::testing_aids::var("SOFTPRESENTER_ROOM_HOLD_GATE")
                .and_then(|ms| ms.trim().parse::<u64>().ok())
                .map(|ms| Duration::from_millis(ms.min(10_000)))
        });
        let (Some(hold), Some(shared)) = (*hold, self.remote.shared()) else { return };
        let started = Instant::now();
        while started.elapsed() < hold {
            let came = shared
                .follow
                .lock()
                .is_ok_and(|follow| follow.connected && (follow.newest.is_some() || follow.held.is_some()));
            if came {
                let ms = started.elapsed().as_millis();
                crate::applog::event(
                    "room",
                    &format!("Testing aid: a phone's command held {ms} ms, until the main computer's state came."),
                );
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// The gate opens: every layer of the box's own show goes to the screens again. `set_aside`:
    /// by the room's admin with the main connected, whose re-sent state then doesn't take the
    /// screens back (`Follower::set_aside`); otherwise the main is gone (`Follower::left`).
    pub(crate) fn room_leave_following(&mut self, set_aside: bool) {
        let Some(running) = self.running.as_mut() else { return };
        let Some(output) = running.output.as_ref() else { return };
        output.set_following(false);
        if let Some(shared) = self.remote.shared()
            && let Ok(mut follow) = shared.follow.lock()
        {
            if set_aside {
                follow.set_aside();
            } else {
                follow.left();
            }
        }
        let announcement = self.announcing.as_ref().map(|on| on.shown.clone());
        output.send(OutputMsg::Announcement(announcement));
        running.overlay_sent = None;
        self.backdrop_sent = None;
        self.sync_web_pages();
        self.refresh_output();
        self.sync_overlay();
        self.sync_backdrop();
    }

    /// `status`'s line and part for the room link, at a box: `None` when no main desk has said
    /// hello since Remote Control started.
    pub(crate) fn room_follow_status(&self) -> Option<(String, serde_json::Value)> {
        let shared = self.remote.shared()?;
        let main_off = self.remote.main_off();
        let follow = shared.follow.lock().ok()?;
        let following =
            self.running.as_ref().and_then(|running| running.output.as_ref()).is_some_and(|output| output.following());
        let name = match (&follow.main, self.remote.main_desk()) {
            (Some(main), _) => main.name.clone(),
            (None, Some(paired)) if main_off => paired.name,
            _ => return None,
        };
        let line = if main_off {
            tf(
                "room.follow.status_off",
                "The room's admin disconnected the main computer {name}; this room runs itself until an admin turns following back on.",
                &[("name", &name)],
            )
        } else if follow.connected {
            tf(
                "room.follow.status_connected",
                "The main computer {name} drives this room's screens.",
                &[("name", &name)],
            )
        } else if follow.let_go && following {
            tf(
                "room.follow.status_let_go",
                "The main computer {name} let go of this room; the screens keep its last picture until the room's phone or admin shows something.",
                &[("name", &name)],
            )
        } else if follow.let_go {
            tf("room.follow.status_let_go_own", "The main computer {name} let go of this room.", &[("name", &name)])
        } else {
            tf(
                "room.follow.status_gone",
                "The main computer {name} isn't connected; the screens keep its last picture.",
                &[("name", &name)],
            )
        };
        let mut part = follow.status_json(following);
        part["main"] = json!(name);
        part["main_off"] = json!(main_off);
        Some((line, part))
    }

    /// `room main [disconnect|connect]`, at a box: the main computer paired with it, and the
    /// admin's switch to stop following it (the pairing kept) or follow it again. Refused to
    /// every page but one signed in with the password (`remote::policy`).
    pub(crate) fn ctl_room_main(&mut self, words: &[&str]) -> Reply {
        let Some(main) = self.remote.main_desk() else {
            return Reply::failed(t("room.main.none", "No main computer is paired with this room."));
        };
        let seen = self.remote.shared().and_then(|shared| {
            shared.follow.lock().ok().and_then(|follow| follow.main.as_ref().map(|m| m.name.clone()))
        });
        let name = seen.unwrap_or_else(|| main.name.clone());
        match words {
            [] => {
                let (line, part) = self.room_follow_status().unwrap_or_else(|| {
                    let line = if self.remote.main_off() {
                        tf(
                            "room.follow.status_off",
                            "The room's admin disconnected the main computer {name}; this room runs itself until an admin turns following back on.",
                            &[("name", &name)],
                        )
                    } else {
                        tf(
                            "room.main.paired",
                            "This room is paired with the main computer {name}; it follows it whenever both are on.",
                            &[("name", &name)],
                        )
                    };
                    (line, json!({ "main": name, "main_off": self.remote.main_off(), "connected": false }))
                });
                Reply::with(line, part)
            }
            ["disconnect"] => {
                if let Err(problem) = self.remote.set_main_off(true) {
                    return Reply::failed(problem);
                }
                let following = self
                    .running
                    .as_ref()
                    .and_then(|running| running.output.as_ref())
                    .is_some_and(|output| output.following());
                if following {
                    self.room_leave_following(false);
                }
                crate::applog::event(
                    "room",
                    &format!("The room's admin disconnected this room from the main computer {name}; it stays paired."),
                );
                Reply::with(
                    tf(
                        "room.main.disconnected",
                        "This room no longer follows the main computer {name}, and its own show is on its screens. It stays paired: sp room main connect lets it follow again.",
                        &[("name", &name)],
                    ),
                    json!({ "main": name, "main_off": true }),
                )
            }
            ["connect"] => {
                if let Err(problem) = self.remote.set_main_off(false) {
                    return Reply::failed(problem);
                }
                crate::applog::event(
                    "room",
                    &format!("The room's admin let this room follow the main computer {name} again."),
                );
                Reply::with(
                    tf(
                        "room.main.connected",
                        "This room follows the main computer {name} again as soon as it connects.",
                        &[("name", &name)],
                    ),
                    json!({ "main": name, "main_off": false }),
                )
            }
            _ => Reply::failed(ROOM_MAIN_USAGE),
        }
    }
}

pub const ROOM_MAIN_USAGE: &str = "room main | room main disconnect | room main connect";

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

    /// With the main gone, only what shows or clears something takes the box back from the main's
    /// last picture; opening or preparing leaves it, and so does what programs send by themselves.
    #[test]
    fn with_the_main_gone_only_showing_or_clearing_takes_the_screens() {
        let takes = |line: &str, changed| takes_the_screens(Asker::Phone, &words(line), true, false, changed);
        for line in
            ["next", "go Amazing 2", "message show --text Welcome", "clear all", "prop show Logo", "macro run Start"]
        {
            assert!(takes(line, false), "{line}");
        }
        for line in [
            "playlist open Evening",
            "library open Songs",
            "select Amazing",
            "song new Hymn --words Hi",
            "timer new Kids countdown 5:00",
            "media delete Old --yes",
            "agents stop",
            "stage off",
            "identify on",
            "audio play 1",
            "remote pair --main",
            "mixer mute 1",
            "atem cut",
            "deck page 2",
            "notices seen",
        ] {
            assert!(!takes(line, false), "{line}: nothing shown");
        }
        // Unless it changed what the box's own show puts there: words edited on the slide it has up.
        assert!(takes("slide text Amazing 1 Hello", true));
        // Reading never does, nor a value a program sends each minute.
        for line in
            ["status", "songs", "room", "settings", "version", "version list", "value set fundraiser.raised 15200"]
        {
            assert!(!takes(line, true), "{line}");
        }
    }

    /// Every row is looked at: what each of those that change what is shown or playing does at a
    /// Room box under its main's picture. A new row of that kind fails here until it is decided.
    #[test]
    fn every_live_row_says_what_it_does_at_a_room_box() {
        use crate::commands::catalog::{Access, CATALOG};
        let undecided: Vec<&str> = CATALOG
            .iter()
            .filter(|spec| spec.access == Access::Live && spec.at_a_box == AtABox::Nothing && spec.area != Area::Values)
            .map(|spec| spec.id)
            .collect();
        assert_eq!(
            undecided, LIVE_AND_NOTHING_AT_A_BOX,
            "each: does it show or clear something the room sees (`.shows()`), or act beside the main's picture (`.beside()`)?"
        );
        // Meant for the room though it changes something kept: the backdrop and the main theme.
        let kept: Vec<&str> = CATALOG
            .iter()
            .filter(|spec| spec.at_a_box != AtABox::Nothing && spec.access != Access::Live)
            .map(|spec| spec.id)
            .collect();
        assert_eq!(kept, ["backdrop.set", "backdrop.clear", "theme.main"]);
    }

    /// Rows that change only what the operator's window shows, line something up, set how
    /// something plays, or run other equipment: none changes what the room sees by itself.
    const LIVE_AND_NOTHING_AT_A_BOX: &[&str] = &[
        "pick.slide",
        "pick.step",
        "continuous",
        "video.mute",
        "video.level-set",
        "select",
        "view",
        "audio.stop",
        "audio.volume",
        "audio.mute",
        "audio.shuffle",
        "audio.through",
        "audio.crossfade",
        "audio.loop",
        "voxlive.refresh",
        "canva.stop",
        "mixer.mute",
        "mixer.unmute",
        "mixer.toggle",
        "mixer.level",
        "mixer.pan",
        "mixer.softkey",
        "mixer.scene",
        "atem.cut",
        "atem.auto",
        "atem.program",
        "atem.preview",
        "atem.dsk",
        "atem.dsk-tie",
        "atem.usk",
        "atem.macro-run",
        "atem.macro-stop",
        "atem.stream",
        "atem.record",
        "atem.audio-set",
        "deck.page",
        "library.open",
        "playlist.open",
        "version.keep",
        "view.words",
        "notices.seen",
        "notices.clear",
        "mirror.stop",
    ];

    /// Every row that can change what people see has both answers: the Room box's
    /// ([`Spec::at_a_box`], [`Spec::restyles`]) and the one Hold and Live lock go by
    /// ([`Spec::seen`]). A new one fails here until both are given. What only the computer itself may
    /// send is never asked of Hold.
    ///
    /// [`Spec::at_a_box`]: crate::commands::catalog::Spec::at_a_box
    /// [`Spec::restyles`]: crate::commands::catalog::Spec::restyles
    /// [`Spec::seen`]: crate::commands::catalog::Spec::seen
    #[test]
    fn every_row_that_changes_what_people_see_answers_for_the_room_and_for_hold() {
        use crate::commands::catalog::{Access, CATALOG, Reach, Seen};
        let asked = || CATALOG.iter().filter(|spec| spec.access != Access::Read && spec.reach != Reach::Computer);
        // For Hold, what is put up, deleted or set up always counts; the rest says so.
        let counts = |spec: &crate::commands::catalog::Spec| {
            matches!(spec.access, Access::Live | Access::Remove | Access::Setup) || spec.seen != Some(Seen::Never)
        };
        for spec in asked() {
            let marked = spec.at_a_box != AtABox::Nothing;
            assert!(!marked || counts(spec), "{}: the room sees it, and Hold lets it through", spec.id);
        }
        let ids = |rows: Vec<&crate::commands::catalog::Spec>| rows.iter().map(|spec| spec.id).collect::<Vec<_>>();
        // The two answers differ here: a Room box keeps these for its admin where a screen draws
        // with that theme, and Hold lets them through.
        assert_eq!(ids(asked().filter(|spec| spec.restyles && !counts(spec)).collect()), RESTYLES_AND_PASSES_HOLD);
        // Unmarked for the Room: found by comparing what the box's own show puts up, before and
        // after (`App::room_own_show`). (The `Live` ones: `LIVE_AND_NOTHING_AT_A_BOX`.)
        let compared = |spec: &&crate::commands::catalog::Spec| {
            counts(spec) && spec.access != Access::Live && spec.at_a_box == AtABox::Nothing && !spec.restyles
        };
        assert_eq!(ids(asked().filter(compared).collect()), COMPARED_AT_A_BOX);
    }

    /// A theme's template or version renamed: nothing drawn changes, now or later.
    const RESTYLES_AND_PASSES_HOLD: &[&str] = &["theme.template-rename", "version.rename"];

    /// Rows that count for Hold and don't take a Room box's screens by themselves.
    const COMPARED_AT_A_BOX: &[&str] = &[
        "video.loop",
        "video.end",
        "video.starts-at",
        "video.ends-at",
        "media.set",
        "stage.picture",
        "stage.frame",
        "stage.layout-delete",
        "stage.layout-move",
        "media.delete",
        "media.input.set",
        "media.input.mute",
        "timer.set",
        "timer.delete",
        "value.edit",
        "value.remove",
        "source.remove",
        "source.pause",
        "source.resume",
        "output.remove",
        "output.test",
        "message.set",
        "message.delete",
        "prop.delete",
        "prop.set",
        "prop.set-picture",
        "prop.link",
        "macro.add",
        "macro.remove",
        "macro.delete",
        "macro.step",
        "macro.move",
        "audio.playlist.delete",
        "audio.track.move",
        "audio.track.remove",
        "media-playlist.add",
        "media-playlist.remove",
        "media-playlist.off",
        "media-playlist.on",
        "media-playlist.seconds",
        "media-playlist.item-seconds",
        "media-playlist.announce",
        "media-playlist.delete",
        "voxlive.look-set",
        "voxlive.disconnect",
        "canva.sync",
        "canva.presentation",
        "canva.divider",
        "timelychurch.use-newer",
        "mixer.follow-off",
        "mixer.follow-clear",
        "atem.keyer",
        "atem.dsk-sources",
        "atem.dsk-premultiplied",
        "deck.clear",
        "deck.clear-all",
        "bible.remove",
        "song.new-into",
        "song.delete",
        "playlist.add",
        "playlist.delete",
        "playlist.remove",
        "playlist.move",
        "playlist.header",
        "playlist.media",
        "playlist.media-playlist",
        "playlist.placeholder",
        "playlist.passage",
        "playlist.fill",
        "library.delete",
        "library.remove",
        "song.rename",
        "song.duplicate",
        "song.theme",
        "song.transition",
        "song.info-set",
        "song.words",
        "song.loop",
        "song.steps",
        "song.arrangement.use",
        "song.arrangement.set",
        "song.arrangement.delete",
        "song.arrangement.chorus-after",
        "catalog.use-newer",
        "catalog.remove",
        "songbook.remove",
        "theme.delete",
        "playlist.item-show-with",
        "song.reload",
        "song.reload-all",
        "slide.text",
        "slide.style",
        "slide.frame",
        "slide.add",
        "slide.add-blank",
        "slide.add-media",
        "slide.delete",
        "slide.duplicate",
        "slide.move",
        "slide.group",
        "slide.label",
        "slide.notes",
        "slide.enable",
        "slide.disable",
        "slide.checked",
        "slide.hotkey",
        "slide.transition",
        "slide.go-next",
        "slide.template",
        "slide.media",
        "slide.macro",
        "slide.timer",
        "slide.web-off",
        "slide.link",
        "screen.add",
        "screen.set",
        "screen.voxlive",
        "screen.delete",
        "settings.set",
        "undo",
        "redo",
        "notices.answer",
        "notices.answer-mirror",
        "room.release",
        "room.take",
        "room.detach",
        "room.main-disconnect",
        "room.main-connect",
        "mirror.switch",
    ];

    /// The rows that change how a theme looks, all of them.
    #[test]
    fn the_rows_that_restyle_a_theme_are_all_marked() {
        use crate::commands::catalog::{Access, CATALOG};
        for spec in CATALOG.iter().filter(|spec| spec.access != Access::Read) {
            let id = spec.id;
            let changes = id == "theme.box"
                || id == "theme.link"
                || id.starts_with("theme.template")
                || id.starts_with("object.")
                || matches!(id, "version.add" | "version.rename" | "version.remove");
            assert_eq!(spec.restyles, changes, "{id}");
        }
    }

    /// Something switched beside the main's last picture while it was gone: the main's state is
    /// taken as it comes back, though it is the one applied already.
    #[test]
    fn a_switch_beside_the_picture_has_the_mains_same_state_taken_again() {
        let mut follow = Follower::default();
        assert!(!follow.take_beside());
        follow.switched_beside();
        assert!(follow.beside);
        assert!(follow.take_beside(), "said once");
        assert!(!follow.take_beside());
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
        follow.disconnect(false);
        assert!(!follow.connected && follow.main.is_some(), "gone, still the main");
        follow.detached();
        assert!(follow.main.is_none());
    }

    /// A look (a theme's version) changes the show, by every word the command takes for it.
    #[test]
    fn a_look_changes_the_show_and_listing_or_making_one_does_not() {
        let takes = |line: &str| takes_the_screens(Asker::Phone, &words(line), true, false, false);
        for line in ["version use Evening", "version off", "version usual"] {
            assert!(takes(line), "{line}");
        }
        for line in ["version", "version list", "version add Evening to Built-in"] {
            assert!(!takes(line), "{line}");
        }
    }

    /// Who asked: a page signed in with the password is the room's admin; a room phone, and a
    /// program paired with the box, to run the show or with editing allowed, aren't (the
    /// reviewer's item 5).
    #[test]
    fn the_admin_is_the_password_page_and_never_a_paired_program() {
        assert_eq!(Asker::of_device(Role::Control, Via::Password), Asker::Admin, "the password page");
        assert_eq!(Asker::of_device(Role::Control, Via::Paired), Asker::Phone, "a program with editing allowed");
        assert_eq!(Asker::of_device(Role::Control, Via::Deck), Asker::Phone, "a Stream Deck's key");
        for role in [Role::Room, Role::Buttons, Role::Read, Role::Main] {
            for via in [Via::Password, Via::Paired, Via::Deck] {
                assert_eq!(Asker::of_device(role, via), Asker::Phone, "{role:?} {via:?}");
            }
        }
    }

    /// A lock a thread panicked holding answers what refuses (the main connected, the main
    /// disconnected by the admin), whatever it held.
    #[test]
    fn a_poisoned_lock_fails_closed() {
        let lock = std::sync::Arc::new(std::sync::Mutex::new(false));
        assert!(!or_refused(&lock, |held| *held), "read as it is");
        let holder = lock.clone();
        let _ = std::thread::spawn(move || {
            let _held = holder.lock().unwrap();
            panic!("poisons the lock (expected in this test)");
        })
        .join();
        assert!(lock.is_poisoned());
        assert!(or_refused(&lock, |held| *held), "poisoned: refused");
    }

    /// What the owner gave phones at a Room box on 24 Dec 2026 is held back like their other keys
    /// while the main computer is in control, and theirs again once it is gone.
    #[test]
    fn what_a_phone_shows_and_prepares_at_a_box_waits_while_the_main_drives() {
        for line in [
            "words hide",
            "pick 3",
            "video level 40",
            "video pause --layer announcements",
            "song new Hymn --blank",
            "song loop Hymn on",
            "song steps Hymn at-once",
            "slide add Hymn --blank",
            "slide transition Hymn 2 push left 1",
            "audio playlist use Walk-in",
            "audio track move Prelude to 1",
        ] {
            let args = words(line);
            assert!(refused_while_main_drives(Asker::Phone, &args, true), "{line}");
            assert!(!refused_while_main_drives(Asker::Phone, &args, false), "{line}: the main gone");
            assert!(!refused_while_main_drives(Asker::Admin, &args, true), "{line}: the admin's page");
        }
    }

    /// A file sent to the media bin from a page: a room phone's is refused while the main is in
    /// control, as its `media add` would be; the admin's never is; with the main gone, nobody's.
    #[test]
    fn a_room_phone_sends_no_files_while_the_main_is_in_control() {
        let (phone, program, admin) = (
            Asker::of_device(Role::Room, Via::Paired),
            Asker::of_device(Role::Control, Via::Paired),
            Asker::of_device(Role::Control, Via::Password),
        );
        assert!(upload_refused_while_main_drives(phone, true));
        assert!(upload_refused_while_main_drives(program, true), "a program paired with editing allowed");
        assert!(!upload_refused_while_main_drives(phone, false), "the main gone or let go");
        assert!(!upload_refused_while_main_drives(program, false));
        assert!(!upload_refused_while_main_drives(admin, true), "the admin's page");
        assert!(!upload_refused_while_main_drives(admin, false));
        // The same answer as the rule for the phone's command that adds media.
        for connected in [true, false] {
            for asker in [Asker::Admin, Asker::Phone] {
                assert_eq!(
                    upload_refused_while_main_drives(asker, connected),
                    refused_while_main_drives(asker, &words("media add a.png"), connected),
                    "{asker:?} {connected}"
                );
            }
        }
    }

    /// The command being carried out: over the box's own socket (`sp`, or an AI assistant set up
    /// at the box) it is the admin's, whatever role was left over; from a page, as its role says,
    /// and no admin when none is known.
    #[test]
    fn the_box_socket_is_the_admin_and_a_page_is_its_role() {
        assert_eq!(Asker::of_call(false, None), Asker::Admin, "sp or an assistant at the box");
        assert_eq!(Asker::of_call(false, Some((Role::Room, Via::Paired))), Asker::Admin, "not a page's call");
        assert_eq!(Asker::of_call(true, None), Asker::Phone, "a page, its role unknown");
        assert_eq!(Asker::of_call(true, Some((Role::Control, Via::Password))), Asker::Admin);
        assert_eq!(Asker::of_call(true, Some((Role::Control, Via::Paired))), Asker::Phone, "a paired program");
        for role in [Role::Room, Role::Buttons, Role::Main] {
            assert_eq!(Asker::of_call(true, Some((role, Via::Paired))), Asker::Phone, "{role:?}");
        }
    }

    /// Rule 2 and 3 (owner, 16 Dec): while the main is connected, a room phone's command that
    /// changes the show is refused, the screens' looks, themes, stage and identify among them; an
    /// admin's never is. Once the main has gone, nobody's is.
    #[test]
    fn while_the_main_drives_only_a_phone_is_refused() {
        let changes = [
            "next",
            "show-all",
            "go Amazing 2",
            "clear all",
            "identify on",
            "stage off",
            "stage layout Main Lyrics",
            "stage message show --text Hi",
            "version use Evening",
            "version off",
            "theme use Evening",
            "screen Main voxlive on",
            "audience off",
        ];
        for line in changes {
            let args = words(line);
            assert!(refused_while_main_drives(Asker::Phone, &args, true), "{line}: a phone, the main connected");
            assert!(!refused_while_main_drives(Asker::Admin, &args, true), "{line}: the admin, the main connected");
            assert!(!refused_while_main_drives(Asker::Phone, &args, false), "{line}: a phone, the main gone");
        }
        for line in ["status", "version list", "songs", "room main", "remote status", "notices", "menu"] {
            assert!(!refused_while_main_drives(Asker::Phone, &words(line), true), "{line} only reads");
        }
        // The operator's notices change nothing on the screens, but they are the box's: a phone that only watches
        // leaves them (the reviewer's item 1).
        for line in ["notices seen", "notices clear", "notices answer 3 later"] {
            let args = words(line);
            assert!(refused_while_main_drives(Asker::Phone, &args, true), "{line}: a phone, the main connected");
            assert!(!refused_while_main_drives(Asker::Admin, &args, true), "{line}: the admin");
            assert!(!refused_while_main_drives(Asker::Phone, &args, false), "{line}: the main gone");
        }
    }

    /// What puts the box's own show back over the main's picture: a command that changed what the
    /// box's own show puts on the screens, or one meant for the room (a clear among them); anyone's
    /// once the main has gone, an admin's while it is connected (rule 3). An admin preparing (a song made, a
    /// playlist added to, a picture added) or using the screens themselves (identify, the stage
    /// screens, a screen's setup) changes nothing its own show puts there, and leaves the
    /// main's picture where it is. Not following, nothing does.
    #[test]
    fn what_takes_the_screens_back_from_the_main() {
        for line in ["next", "go Amazing 2", "message show --text Hi", "audience off", "stage message show --text Hi"] {
            let args = words(line);
            assert!(takes_the_screens(Asker::Admin, &args, true, true, true), "{line}: the admin's change shown");
            assert!(!takes_the_screens(Asker::Phone, &args, true, true, true), "{line}: a phone's was refused");
            assert!(takes_the_screens(Asker::Phone, &args, true, false, true), "{line}: a phone, the main gone");
            assert!(takes_the_screens(Asker::Admin, &args, true, false, true), "{line}: the admin, the main gone");
            assert!(!takes_the_screens(Asker::Admin, &args, false, true, true), "{line}: not following");
        }
        // Meant for the room by its shape: taken even when the box's own show had it already (the
        // same slide sent again after the main took the screens back) or nothing to clear.
        for line in [
            "clear all",
            "clear messages",
            "go Amazing 2",
            "next",
            "playlist go 2",
            "media show Blue",
            "message show Parking",
            "prop hide Logo",
            "announce stop",
            "backdrop clear",
            "audience off",
            "bible John 3:16 --show",
            "bible John 3:16 --show --expect JOH.3.16-3.16/kjv:english/verse",
            "timer start Sermon",
            "timer stop Sermon",
            "timer reset Sermon",
            "video play",
            "video pause",
            "video restart",
            "video seek 30",
            "theme main Evening",
            "version use Evening",
            "version off",
            "media next",
            "words show",
            "words hide",
            "show-picked",
            "show-all",
            "hotkey A",
            "next --aim 2",
        ] {
            assert!(takes_the_screens(Asker::Admin, &words(line), true, true, false), "{line}: meant for the room");
            assert!(!takes_the_screens(Asker::Phone, &words(line), true, true, false), "{line}: a phone's was refused");
        }
        assert!(!takes_the_screens(Asker::Admin, &words("bible John 3:16"), true, true, false), "looked up only");
        for line in [
            "song new Hymn --words Hi",
            "playlist add Hymn to Sunday",
            "media add /tmp/a.png",
            "identify on",
            "stage off",
            "stage layout Main Lyrics",
            "screen Main voxlive on",
            "timer new Kids countdown 5:00",
            "timer set Sermon countdown 30:00",
            "theme box Evening Lyrics 1 size=80",
            "theme duplicate Evening",
            "song theme Hymn Evening",
            "video loop on",
            "video mute on",
            "pick 2",
        ] {
            let args = words(line);
            assert!(!takes_the_screens(Asker::Admin, &args, true, true, false), "{line}: nothing of its own shown");
            assert!(!takes_the_screens(Asker::Admin, &args, true, false, false), "{line}: nor with the main gone");
        }
        for line in ["status", "room main disconnect", "remote pair --main", "settings"] {
            assert!(!takes_the_screens(Asker::Admin, &words(line), true, true, false), "{line}");
            assert!(!takes_the_screens(Asker::Phone, &words(line), true, false, false), "{line}");
        }
    }

    /// The main's let go is said until it is back: a new hello clears it.
    #[test]
    fn a_main_that_let_go_is_back_at_its_next_hello() {
        let mut follow = Follower::default();
        let main = || MainSeen {
            id: Uuid::new_v4(),
            name: "Hall Mac".to_owned(),
            device: "d".to_owned(),
            epoch: "one".to_owned(),
            since: SystemTime::now(),
        };
        follow.connect(main());
        follow.let_go();
        follow.disconnect(true);
        assert!(follow.let_go && !follow.connected);
        assert_eq!(follow.status_json(true)["let_go"], true);
        follow.connect(main());
        assert!(!follow.let_go && follow.connected);
    }

    /// The room is kept for the main while it is connected, and for a time once its link is lost
    /// without a word; not at all once it let go or quit, nor before any main came.
    #[test]
    fn the_room_is_kept_for_a_main_lost_without_a_word_and_not_for_one_that_said_so() {
        let main = || MainSeen {
            id: Uuid::new_v4(),
            name: "Hall Mac".to_owned(),
            device: "d".to_owned(),
            epoch: "one".to_owned(),
            since: SystemTime::now(),
        };
        let mut follow = Follower::default();
        assert!(!follow.holds(Instant::now()), "no main yet");
        follow.connect(main());
        assert!(follow.holds(Instant::now() + 2 * MAIN_LOST_FOR), "connected");
        // Lost: kept until the time is up, and a second closing doesn't start it anew.
        let before = Instant::now();
        follow.disconnect(false);
        let after = Instant::now();
        follow.disconnect(true);
        assert!(follow.holds(before + MAIN_LOST_FOR - Duration::from_secs(1)));
        assert!(!follow.holds(after + MAIN_LOST_FOR));
        // Its hello again, and a goodbye: free at once.
        follow.connect(main());
        follow.disconnect(true);
        assert!(!follow.holds(Instant::now()));
        // Detached while its link is lost: nothing is kept for it.
        follow.connect(main());
        follow.disconnect(false);
        follow.detached();
        assert!(!follow.holds(Instant::now()));
        // The server started again under it: kept as for a link lost then.
        follow.connect(main());
        let mut next = Follower::default();
        let now = Instant::now();
        next.was_lost(follow.lost_for_restart(now));
        assert!(next.holds(now) && !next.holds(now + MAIN_LOST_FOR));
    }

    /// Each hello is the main connecting, said once to the main thread (which resets Identify,
    /// the stage screens and the audio then): not again for the states that follow on the same
    /// link, nor for the link closing; again at the next hello; and let go as the box's own show
    /// comes back.
    #[test]
    fn the_main_coming_is_said_once_for_each_hello() {
        let mut follow = Follower::default();
        let main = || MainSeen {
            id: Uuid::new_v4(),
            name: "Hall Mac".to_owned(),
            device: "d".to_owned(),
            epoch: "one".to_owned(),
            since: SystemTime::now(),
        };
        assert!(!follow.take_came(), "no main yet");
        follow.connect(main());
        assert!(follow.take_came());
        assert!(!follow.take_came(), "said once");
        follow.disconnect(false);
        follow.left();
        assert!(!follow.take_came(), "a link closing isn't a coming");
        follow.connect(main());
        assert!(follow.take_came(), "the next hello");
        // A hello whose state isn't followed (refused as already applied) before the box's own
        // show comes back: let go then, never said at a later state.
        follow.connect(main());
        follow.disconnect(false);
        follow.left();
        assert!(!follow.take_came(), "a coming from before the box's own show came back");
    }

    /// A state from the main as the link sends it, numbered `seq`.
    fn a_state(seq: u64) -> (RoomState, String) {
        let mut docs = super::super::wire::ThemeDocs::default();
        let (frame, _) = super::super::wire::FrameWire::from_frame(&super::super::wire::tests::frame(), &mut docs);
        let state = RoomState {
            epoch: "one".to_owned(),
            seq,
            main_ms: 0,
            docs: vec![frame.theme.clone()],
            frame,
            overlay: super::super::wire::OverlayWire::from_overlay(&Overlay::default()),
        };
        let text = serde_json::to_string(&RoomMsg::State(state.clone())).unwrap();
        (state, text)
    }

    fn take(follow: &mut Follower, seq: u64) -> bool {
        let (state, text) = a_state(seq);
        follow.take_state(state, &text, SkippedObjects::default())
    }

    fn seen() -> MainSeen {
        MainSeen {
            id: Uuid::new_v4(),
            name: "Main".to_owned(),
            device: "d".to_owned(),
            epoch: "one".to_owned(),
            since: SystemTime::now(),
        }
    }

    /// A state whose theme hadn't come is drawn without it, and drawn again once the theme and
    /// the same state have come; not for the state alone, another one with its number, nor after
    /// the admin took the screens meanwhile.
    #[test]
    fn a_state_that_lacked_its_theme_is_taken_again_with_it() {
        let mut docs = super::super::wire::ThemeDocs::default();
        let frame = super::super::wire::tests::frame();
        let (wire, doc) = super::super::wire::FrameWire::from_frame(&frame, &mut docs);
        let state = RoomState {
            epoch: "one".to_owned(),
            seq: 4,
            main_ms: 0,
            docs: vec![doc.hash.clone()],
            frame: wire,
            overlay: super::super::wire::OverlayWire::from_overlay(&Overlay::default()),
        };
        let text = serde_json::to_string(&RoomMsg::State(state.clone())).unwrap();
        let again =
            |follow: &mut Follower, text: &str| follow.take_state(state.clone(), text, SkippedObjects::default());
        for admin in [false, true] {
            let mut follow = Follower::default();
            follow.connect(seen());
            assert!(again(&mut follow, &text));
            assert_eq!(follow.missing, std::slice::from_ref(&doc.hash));
            assert!(!again(&mut follow, &text), "without its theme, nothing new");
            if admin {
                follow.set_aside();
            }
            follow.take_doc(doc.hash.clone(), DocKind::Theme, &doc.json).unwrap();
            let _ = follow.take_change();
            assert!(!again(&mut follow, "another state"));
            assert_eq!(again(&mut follow, &text), !admin);
            assert!(follow.missing.is_empty());
            let drawn = follow.take_change().flatten();
            assert_eq!(drawn.map(|drawn| drawn.frame.theme.name.clone()), (!admin).then(|| "Evening songs".to_owned()));
            assert!(!again(&mut follow, &text), "taken once");
        }
    }

    /// An admin's take with the main connected sets what the main sent aside: the same state sent
    /// again on its link back after a blip is refused (no coming either), and the main's next
    /// change is taken. With the main gone, the same state sent again is taken.
    #[test]
    fn an_admins_take_survives_the_mains_link_coming_back() {
        let mut follow = Follower::default();
        follow.connect(seen());
        assert!(take(&mut follow, 1));
        assert!(follow.take_came());
        follow.set_aside();
        assert!(follow.take_change().is_some_and(|newest| newest.is_none()), "nothing to follow");
        follow.disconnect(false);
        follow.connect(seen());
        assert!(!take(&mut follow, 1), "the same state sent again took the screens back");
        assert!(!follow.take_came(), "a link back with the same state is no coming");
        assert!(take(&mut follow, 2), "the main's next change");
        follow.disconnect(false);
        follow.left();
        follow.connect(seen());
        assert!(take(&mut follow, 2), "with the main gone, the same state puts its picture back");
        assert!(follow.take_came());
    }

    /// The gate opened by a command let in with the main gone, though the main said hello as it
    /// ran: its coming and its state stand, and take the screens next. With the main gone they
    /// go.
    #[test]
    fn a_main_connecting_as_a_command_opens_the_gate_still_takes_the_screens() {
        let mut follow = Follower::default();
        follow.connect(seen());
        assert!(take(&mut follow, 1));
        follow.left();
        assert!(follow.take_change().is_some_and(|newest| newest.is_some()), "the main's state is followed next");
        assert!(follow.take_came(), "and its coming acted on");
        assert!(take(&mut follow, 2));
        follow.disconnect(false);
        follow.left();
        assert!(follow.take_change().is_some_and(|newest| newest.is_none()), "a gone main's last state isn't followed");
    }

    /// The same race, the main's state sent again on its link back refused as applied already
    /// before the command opened the gate: taken after all, with its coming. Not once the link
    /// has closed again.
    #[test]
    fn a_main_connecting_as_a_command_opens_the_gate_takes_its_state_sent_again() {
        let mut follow = Follower::default();
        follow.connect(seen());
        assert!(take(&mut follow, 1));
        follow.take_change();
        follow.disconnect(false);
        follow.connect(seen());
        assert!(!take(&mut follow, 1), "sent again on the link back: refused");
        follow.left();
        assert!(follow.take_change().is_some_and(|newest| newest.is_some()), "the main's state is followed next");
        assert!(follow.take_came(), "and its coming acted on");
        assert!(!take(&mut follow, 1), "applied now");
        follow.disconnect(false);
        follow.connect(seen());
        assert!(!take(&mut follow, 1));
        follow.disconnect(false);
        follow.left();
        assert!(follow.take_change().is_some_and(|newest| newest.is_none()), "a gone main's state isn't followed");
    }
}
