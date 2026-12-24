//! `/api/room`: the attached main desk's link to this box (PROTOCOL.md 3, slice 1).
//!
//! - **Who may.** Only a token from the `main` list ([`auth::List::Main`]), sent as the paired
//!   programs send theirs (the `__Host-sp_device` cookie), with an `Origin` of this box's own
//!   address. No token: 401, before any upgrade. A token of any other role: upgraded, then closed
//!   with [`close::NOT_MAIN`] (4403), so the main can say it needs attaching again.
//! - **One at a time.** A new link from the main replaces the one before (the same main back after
//!   a dropped network, its old socket not yet given up on).
//! - **What it reads.** A `hello` within 10 s (another protocol version: `refused`, then 4426),
//!   then theme documents and states, each at most [`wire::MOST_TEXT_BYTES`]; a larger message, or
//!   one it can't read, closes the link with 4413. Of more than 50 states a second (what a
//!   network that stood still delivers at once) only the newest is applied, as soon as the limit
//!   lets it. States are read here, on the server's thread, into [`Follower`]; the main thread is
//!   only woken.
//! - **Signed out.** Forgetting the main at the box, a new password or Forget All closes the link
//!   with 4401, as it closes a page.

use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Instant, SystemTime};

use axum::body::{Body, Bytes};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Request, State};
use axum::http::{Response, StatusCode};
use sp_model::Uuid;

use super::{
    BEAT_EVERY, Bucket, CONNECTS_A_MINUTE, HELLO_WITHIN, Kick, SILENT_FOR, Shared, auth, close, close_with, finish,
    gate, origin_allowed, plain, say,
};
use crate::room::follow::MainSeen;
use crate::room::wire::{self, MOST_TEXT_BYTES, PainterInfo, RoomMsg, RoomState, SkippedObjects};

/// What a main computer the room's admin disconnected is told (as its link closes, and while it
/// tries again).
const MAIN_OFF_WORDS: &str =
    "The room's admin disconnected this main computer; it follows again once an admin turns that back on.";

/// States a second the box applies, and at most at once: of more, the newest.
pub const STATES_A_SECOND: f64 = 50.0;
/// The largest message the socket takes in at all: past [`MOST_TEXT_BYTES`], the box still reads
/// it whole to close the link with 4413 and say why; past this, the socket gives up on it.
const MOST_SOCKET_BYTES: usize = 2 * MOST_TEXT_BYTES;

/// The main desk's link open now.
pub(super) struct MainLink {
    id: u64,
    device: String,
    kick: Arc<Kick>,
}

/// This box's id for a key's fingerprint.
pub(super) fn box_id_of(fingerprint: &str) -> Uuid {
    crate::room::box_id_of(fingerprint)
}

impl Shared {
    /// Closes the main desk's link, if one is open (and is `device`'s, when one is given).
    pub(super) fn kick_main_link(&self, device: Option<&str>, code: u16) {
        if let Ok(link) = self.main_link.lock()
            && let Some(link) = link.as_ref()
            && device.is_none_or(|device| device == link.device)
        {
            link.kick.kick(code);
        }
    }
}

/// The handler: checks the request, then upgrades it.
pub(super) async fn link(State(shared): State<Arc<Shared>>, request: Request) -> Response<Body> {
    let (mut parts, _) = request.into_parts();
    let gate = match gate(&shared, &parts) {
        Ok(gate) => gate,
        Err(answer) => return *answer,
    };
    let host = gate.host.clone();
    let device = match (&gate.main, &gate.device) {
        (Some((id, _)), _) => id.clone(),
        (None, Some((id, _, _))) => id.clone(),
        (None, None) => return plain(StatusCode::UNAUTHORIZED, &host, "Attach this box to a main computer first."),
    };
    if !origin_allowed(&parts, &host) {
        return plain(StatusCode::FORBIDDEN, &host, "Not from this box's address.");
    }
    // A main the room's admin disconnected stays paired, and is told why it isn't let in.
    if gate.main.is_some() && shared.main_off() {
        return plain(StatusCode::LOCKED, &host, MAIN_OFF_WORDS);
    }
    let may_connect = shared.connects.lock().is_ok_and(|mut connects| {
        if connects.len() > 4 * auth::MOST_DEVICES {
            connects.clear();
        }
        connects.entry(device).or_insert_with(|| Bucket::new(CONNECTS_A_MINUTE / 60.0, 10.0)).take()
    });
    if !may_connect {
        return plain(
            StatusCode::TOO_MANY_REQUESTS,
            &host,
            "This main computer has connected too often; wait a minute.",
        );
    }
    let upgrade = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
        Ok(upgrade) => upgrade,
        Err(rejection) => return finish(axum::response::IntoResponse::into_response(rejection), &host),
    };
    let main = gate.main;
    let ip = gate.ip;
    let response = upgrade
        .max_message_size(MOST_SOCKET_BYTES)
        .max_frame_size(MOST_SOCKET_BYTES)
        .write_buffer_size(64 * 1024)
        .max_write_buffer_size(4 * 1024 * 1024)
        .on_upgrade(move |mut socket| async move {
            match main {
                Some((device, name)) => follow(shared, socket, device, name, ip).await,
                None => {
                    close_with(&mut socket, close::NOT_MAIN, "This device isn't a main computer attached here.").await;
                }
            }
        });
    finish(response, &host)
}

/// Gives the link's place back as it goes, and tells the main thread.
struct Gone {
    shared: Arc<Shared>,
    id: u64,
    /// The main said it goes: it quit, or let go of the room.
    goodbye: bool,
}

impl Drop for Gone {
    fn drop(&mut self) {
        let mine = self.shared.main_link.lock().is_ok_and(|mut link| {
            let mine = link.as_ref().is_some_and(|link| link.id == self.id);
            if mine {
                *link = None;
            }
            mine
        });
        if mine {
            if let Ok(mut follow) = self.shared.follow.lock() {
                follow.disconnect(self.goodbye);
            }
            self.shared.backend.room_changed();
            self.shared.backend.log("The main computer's link closed.");
        }
    }
}

/// The text of the next text message, or `None` once the socket is gone; pings and pongs only
/// count as heard.
async fn next_text(socket: &mut WebSocket) -> Option<Result<String, ()>> {
    loop {
        match socket.recv().await? {
            Ok(Message::Text(text)) => return Some(Ok(text.as_str().to_owned())),
            Ok(Message::Binary(_)) => return Some(Err(())),
            Ok(Message::Ping(_) | Message::Pong(_)) => {}
            Ok(Message::Close(_)) | Err(_) => return None,
        }
    }
}

/// A state as it was read: with its text, and the objects skipped in it.
type StateIn = (RoomState, String, SkippedObjects);

/// Applies a state; the status to answer it with.
fn apply(shared: &Shared, (state, text, skipped): StateIn) -> Option<RoomMsg> {
    let mut follow = shared.follow.lock().ok()?;
    let applied = follow.take_state(state, &text, skipped);
    let status = follow.status();
    drop(follow);
    if applied {
        shared.backend.room_changed();
    }
    Some(status)
}

fn text(message: &RoomMsg) -> Message {
    Message::text(serde_json::to_string(message).unwrap_or_default())
}

/// One link from the main desk: its hello, then its documents and states.
async fn follow(shared: Arc<Shared>, mut socket: WebSocket, device: String, name: String, ip: IpAddr) {
    let kick = Arc::new(Kick::default());
    let id = shared.next_page.fetch_add(1, Ordering::AcqRel);
    let before = shared
        .main_link
        .lock()
        .ok()
        .and_then(|mut link| link.replace(MainLink { id, device: device.clone(), kick: kick.clone() }));
    if let Some(before) = before {
        before.kick.kick(close::DISCONNECTED);
    }
    let mut gone = Gone { shared: shared.clone(), id, goodbye: false };
    // Listed first, then looked at: a main forgotten from here on is closed by the forget's own
    // sign-out; one forgotten since its connection was let in is caught now.
    if !shared.remembered(&device) {
        close_with(&mut socket, close::SIGNED_OUT, "This main computer was forgotten at the box.").await;
        return;
    }
    // Disconnected by the admin since the request was let in: closed as the disconnect closes it.
    if shared.main_off() {
        close_with(&mut socket, close::MAIN_OFF, MAIN_OFF_WORDS).await;
        return;
    }
    let mut closing = shared.closing.subscribe();
    let hello = tokio::select! {
        hello = tokio::time::timeout(HELLO_WITHIN, next_text(&mut socket)) => hello,
        _ = kick.notify.notified() => return,
        _ = closing.changed() => return,
    };
    let Ok(Some(Ok(hello))) = hello else {
        close_with(&mut socket, close::TOO_SLOW, "Say hello first.").await;
        return;
    };
    let (main_id, main_name, epoch) = match RoomMsg::parse(&hello) {
        Ok((RoomMsg::Hello { protocol, main_id, main_name, epoch, .. }, _)) => {
            if protocol != wire::PROTOCOL {
                let why = format!("This box speaks room protocol {}, the main computer {protocol}.", wire::PROTOCOL);
                let _ = say(&mut socket, text(&RoomMsg::Refused { why: why.clone() })).await;
                close_with(&mut socket, close::PROTOCOL, &why).await;
                return;
            }
            (main_id, main_name, epoch)
        }
        _ => {
            close_with(&mut socket, close::TOO_MUCH, "The first message must be a hello.").await;
            return;
        }
    };
    let main_name = auth::program_name(&main_name);
    let applied = shared.follow.lock().ok().and_then(|follow| follow.applied.clone());
    let welcome = RoomMsg::Welcome {
        protocol: wire::PROTOCOL,
        model: sp_model::FORMAT_VERSION,
        app: crate::updates::VERSION.to_owned(),
        box_id: shared.box_id.get().copied().unwrap_or_default(),
        room: shared.room_name(),
        painter: PainterInfo { kind: "vello".to_owned(), version: String::new() },
        applied,
    };
    if !say(&mut socket, text(&welcome)).await {
        return;
    }
    if let Ok(mut follow) = shared.follow.lock() {
        follow.connect(MainSeen {
            id: main_id,
            name: main_name.clone(),
            device: device.clone(),
            epoch,
            since: SystemTime::now(),
        });
    }
    shared.backend.room_changed();
    shared.backend.log(&format!("The main computer {main_name} ({name}, {ip}) connected."));
    let mut states = Bucket::new(STATES_A_SECOND, STATES_A_SECOND);
    // The newest state past the limit, applied (and answered) once the limit lets it, unless a
    // newer one comes first; and whether that was logged on this link.
    let mut held: Option<StateIn> = None;
    let mut said_held = false;
    let mut heard = Instant::now();
    let mut beat = tokio::time::interval(BEAT_EVERY);
    beat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    beat.tick().await;
    loop {
        tokio::select! {
            _ = kick.notify.notified() => {
                let code = kick.code.load(Ordering::Acquire);
                let reason = match code {
                    close::SIGNED_OUT => "This main computer was forgotten at the box.",
                    close::MAIN_OFF => MAIN_OFF_WORDS,
                    _ => "Another link from the main computer took this one's place.",
                };
                close_with(&mut socket, code, reason).await;
                break;
            }
            _ = closing.changed() => {
                close_with(&mut socket, close::SWITCHED_OFF, "Remote Control was switched off.").await;
                break;
            }
            _ = tokio::time::sleep(states.wait()), if held.is_some() => {
                if states.take()
                    && let Some(state) = held.take()
                {
                    let Some(status) = apply(&shared, state) else { break };
                    if !say(&mut socket, text(&status)).await {
                        break;
                    }
                }
            }
            message = socket.recv() => {
                let Some(Ok(message)) = message else { break };
                heard = Instant::now();
                let text_in = match message {
                    Message::Text(text_in) => text_in,
                    Message::Binary(_) => {
                        close_with(&mut socket, close::TOO_MUCH, "This box takes no files yet.").await;
                        break;
                    }
                    Message::Close(frame) => {
                        gone.goodbye = true;
                        // What the main showed last stays on the screens.
                        if let Some(state) = held.take() {
                            let _ = apply(&shared, state);
                        }
                        // The main let go of the room: said in the box's status, and the room
                        // phone may take over, as when the main has gone.
                        if frame.is_some_and(|frame| frame.code == close::LET_GO) {
                            if let Ok(mut follow) = shared.follow.lock() {
                                follow.let_go();
                            }
                            shared.backend.log(&format!("The main computer {main_name} let go of this room."));
                        }
                        break;
                    }
                    Message::Ping(_) | Message::Pong(_) => continue,
                };
                let text_in = text_in.as_str();
                if text_in.len() > MOST_TEXT_BYTES {
                    shared.backend.log(&format!("The main computer sent a message of {} bytes; the link is closed.", text_in.len()));
                    close_with(&mut socket, close::TOO_MUCH, "A message over 1 MiB.").await;
                    break;
                }
                let read = RoomMsg::parse(text_in);
                let reply = match read {
                    Ok((RoomMsg::Doc { hash, kind, json }, _)) => {
                        let took = shared.follow.lock().map_err(|_| String::new()).and_then(|mut follow| follow.take_doc(hash, kind, &json));
                        match took {
                            Ok(_) => None,
                            Err(why) => {
                                shared.backend.log(&format!("A theme from the main computer was refused: {why}"));
                                close_with(&mut socket, close::TOO_MUCH, "A theme document the box can't take.").await;
                                break;
                            }
                        }
                    }
                    Ok((RoomMsg::State(state), skipped)) => {
                        let state = (state, text_in.to_owned(), skipped);
                        if states.take() {
                            // (Newer than one held back.)
                            held = None;
                            let Some(status) = apply(&shared, state) else { break };
                            Some(status)
                        } else {
                            if !std::mem::replace(&mut said_held, true) {
                                shared.backend.log("The main computer sent more than 50 states a second; only the newest are followed.");
                            }
                            held = Some(state);
                            None
                        }
                    }
                    Ok((RoomMsg::Detach, _)) => {
                        if let Ok(mut store) = shared.store.lock() {
                            let _ = store.forget(&device);
                        }
                        if let Ok(mut follow) = shared.follow.lock() {
                            follow.detached();
                        }
                        shared.backend.room_changed();
                        shared.backend.log(&format!("The main computer {main_name} detached itself."));
                        close_with(&mut socket, 1000, "Detached.").await;
                        break;
                    }
                    // Nothing else is the main's to send; passed over, as a newer main's may be.
                    Ok(_) => None,
                    Err(why) => {
                        shared.backend.log(&format!("A message from the main computer was refused: {why}"));
                        close_with(&mut socket, close::TOO_MUCH, "A message the box can't read.").await;
                        break;
                    }
                };
                if let Some(reply) = reply
                    && !say(&mut socket, text(&reply)).await
                {
                    break;
                }
            }
            _ = beat.tick() => {
                if heard.elapsed() > SILENT_FOR {
                    close_with(&mut socket, close::TOO_SLOW, "Nothing heard for too long.").await;
                    break;
                }
                if !say(&mut socket, Message::Ping(Bytes::new())).await {
                    break;
                }
            }
        }
    }
    drop(gone);
}
