//! One conversation with a switcher, with no socket and no clock of its own: datagrams and the
//! time go in, datagrams to send and what happened come out. The thread in `client` drives it;
//! the tests drive it with made-up times, so none of them sleeps.
//!
//! - **Hello:** a hello with an id of ours; the switcher answers accepted (`0x02`) or no room
//!   (`0x03`); we acknowledge, again until its state comes (it may wait for that and say nothing),
//!   and take the session id its packets then carry.
//! - **Packets** that ask for it are acknowledged (within a few milliseconds, or at once after
//!   16), handed on in order, kept when they come early and acknowledged again when they come
//!   twice.
//! - **Ours** are sent again when no acknowledgement comes, and after too many tries the
//!   conversation starts over.
//! - **Nothing heard** for five seconds starts it over too. The switcher talks by itself, so
//!   the client sends no pings.
//! - **Starting over** waits longer each time (1 s doubling to 30 s), and much longer when the
//!   switcher said it has no room (30 s doubling to 5 min): a switcher's few slots are shared
//!   with its own software and with button panels, so it is never hammered.
//! - **Goodbye** is said three times when leaving, and to the old session before every new
//!   hello, so no dead session holds a slot.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::wire::{self, Header};

/// Every wait, so the tests can make them short.
#[derive(Clone, Copy, Debug)]
pub struct Timing {
    /// One of our packets is sent again after this long with no acknowledgement.
    pub resend_after: Duration,
    /// How many times, before starting over.
    pub resend_tries: u32,
    /// Nothing heard for this long: starting over.
    pub silence: Duration,
    /// The first wait between hellos, doubling up to `retry_longest`.
    pub retry_first: Duration,
    pub retry_longest: Duration,
    /// The same, after the switcher said it has no room.
    pub refused_first: Duration,
    pub refused_longest: Duration,
    /// A packet is acknowledged within this long.
    pub ack_within: Duration,
}

impl Default for Timing {
    fn default() -> Timing {
        Timing {
            resend_after: Duration::from_millis(60),
            resend_tries: 10,
            silence: Duration::from_secs(5),
            retry_first: Duration::from_secs(1),
            retry_longest: Duration::from_secs(30),
            refused_first: Duration::from_secs(30),
            refused_longest: Duration::from_secs(300),
            ack_within: Duration::from_millis(5),
        }
    }
}

/// Packets acknowledged at once when this many wait.
const ACK_AT_ONCE: u32 = 16;
/// The switcher's "accepted" is acknowledged again this often while nothing has come after it, and
/// this many times at most.
const ACCEPTED_AGAIN: (Duration, u32) = (Duration::from_millis(200), 10);
/// How far ahead of its turn a packet may come and be kept.
const EARLY_KEPT: u16 = 256;
/// How many of our packets may wait for their acknowledgement.
const IN_FLIGHT_MOST: usize = 64;

/// What happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// The switcher accepted us; its state follows.
    Opened,
    /// The commands of one packet, in order.
    Commands(Vec<u8>),
    /// The conversation was lost and starts over.
    Lost(Lost),
    /// The switcher has no room for another client.
    Refused,
}

/// Why a conversation was lost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lost {
    Silence,
    /// A packet before others never came.
    Stalled,
    /// One of ours was never acknowledged.
    NotAcknowledged,
    /// The switcher asked for a packet we no longer have.
    AskedToRestart,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// Waiting until the next hello is due.
    Waiting,
    /// A hello was sent.
    Hello,
    Open,
    /// Goodbye was said.
    Closed,
}

struct InFlight {
    id: u16,
    bytes: Vec<u8>,
    sent: Instant,
    tries: u32,
}

pub struct Session {
    timing: Timing,
    phase: Phase,
    /// The id our next hello carries.
    hello_id: u16,
    /// The id the hello on its way carried.
    said_hello_as: u16,
    /// The session id the switcher gave, once one of its packets carried it.
    session: Option<u16>,
    /// While nothing has come after "accepted": its packet's id, when it is acknowledged again, and
    /// how many times more.
    accepted: Option<(u16, Instant, u32)>,
    next_id: u16,
    last_received: u16,
    early: BTreeMap<u16, Vec<u8>>,
    stalled_since: Option<Instant>,
    in_flight: Vec<InFlight>,
    last_heard: Instant,
    ack_due: Option<Instant>,
    waiting_for_ack: u32,
    attempts: u32,
    refusals: u32,
    next_hello: Instant,
    to_send: Vec<Vec<u8>>,
}

impl Session {
    /// A conversation that says hello at the first [`Session::tick`]. `seed` makes the hello's
    /// id; each later hello takes the next one.
    pub fn new(timing: Timing, seed: u16, now: Instant) -> Session {
        Session {
            timing,
            phase: Phase::Waiting,
            hello_id: seed & 0x7fff,
            said_hello_as: 0,
            session: None,
            accepted: None,
            next_id: 1,
            last_received: 0,
            early: BTreeMap::new(),
            stalled_since: None,
            in_flight: Vec::new(),
            last_heard: now,
            ack_due: None,
            waiting_for_ack: 0,
            attempts: 0,
            refusals: 0,
            next_hello: now,
            to_send: Vec::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.phase == Phase::Open
    }

    /// The datagrams to put on the wire now, in order.
    pub fn take_datagrams(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.to_send)
    }

    /// The id our packets carry: the switcher's once it gave one, the hello's until then.
    fn our_session(&self) -> u16 {
        self.session.unwrap_or(self.said_hello_as)
    }

    /// Says goodbye to the session there is, three times (one may be lost).
    fn say_goodbye(&mut self) {
        if self.phase == Phase::Open {
            let goodbye = wire::greeting(self.our_session(), wire::STATUS_GOODBYE);
            self.to_send.extend([goodbye.clone(), goodbye.clone(), goodbye]);
        }
        self.session = None;
    }

    /// Leaves: goodbye, and nothing more is sent or read.
    pub fn goodbye(&mut self) {
        self.say_goodbye();
        self.phase = Phase::Closed;
        self.accepted = None;
        self.in_flight.clear();
        self.early.clear();
    }

    fn forget(&mut self) {
        self.accepted = None;
        self.next_id = 1;
        self.last_received = 0;
        self.early.clear();
        self.stalled_since = None;
        self.in_flight.clear();
        self.ack_due = None;
        self.waiting_for_ack = 0;
    }

    fn wait_after(first: Duration, longest: Duration, times: u32) -> Duration {
        first.saturating_mul(1u32 << times.min(16)).min(longest)
    }

    fn say_hello(&mut self, now: Instant) {
        self.say_goodbye();
        self.forget();
        self.said_hello_as = self.hello_id;
        self.hello_id = (self.hello_id + 1) & 0x7fff;
        self.to_send.push(wire::greeting(self.said_hello_as, wire::STATUS_HELLO));
        self.phase = Phase::Hello;
        let wait = if self.refusals > 0 {
            Session::wait_after(self.timing.refused_first, self.timing.refused_longest, self.refusals - 1)
        } else {
            Session::wait_after(self.timing.retry_first, self.timing.retry_longest, self.attempts)
        };
        self.attempts = (self.attempts + 1).min(30);
        self.next_hello = now + wait;
    }

    /// The conversation is lost: goodbye to it, and a new hello at once (the waits grow only
    /// while hellos go unanswered).
    fn lost(&mut self, why: Lost, now: Instant, out: &mut Vec<Out>) {
        out.push(Out::Lost(why));
        self.say_hello(now);
    }

    /// Sends commands in a packet the switcher must acknowledge. `false` when the conversation
    /// isn't open, too much already waits, or the payload is too long.
    pub fn send(&mut self, payload: &[u8], now: Instant) -> bool {
        if self.phase != Phase::Open || self.in_flight.len() >= IN_FLIGHT_MOST {
            return false;
        }
        let id = self.next_id;
        let header = Header { flags: wire::ACK_REQUEST, session: self.our_session(), acked: 0, resend_from: 0, id };
        let Some(bytes) = wire::datagram(header, payload) else { return false };
        self.next_id = (self.next_id + 1) % wire::MAX_ID;
        self.to_send.push(bytes.clone());
        self.in_flight.push(InFlight { id, bytes, sent: now, tries: 0 });
        true
    }

    fn ack_now(&mut self) {
        self.to_send.push(wire::ack(self.our_session(), self.last_received));
        self.ack_due = None;
        self.waiting_for_ack = 0;
    }

    fn ack_soon(&mut self, now: Instant) {
        self.waiting_for_ack += 1;
        if self.waiting_for_ack >= ACK_AT_ONCE {
            self.ack_now();
        } else if self.ack_due.is_none() {
            self.ack_due = Some(now + self.timing.ack_within);
        }
    }

    fn resend_from(&mut self, from: u16, now: Instant) -> bool {
        let Some(at) = self.in_flight.iter().position(|packet| packet.id == from) else { return false };
        for packet in &mut self.in_flight[at..] {
            packet.sent = now;
            packet.tries += 1;
            let mut bytes = packet.bytes.clone();
            bytes[0] |= wire::RESEND << 3;
            self.to_send.push(bytes);
        }
        true
    }

    /// A datagram came from the switcher.
    pub fn received(&mut self, datagram: &[u8], now: Instant) -> Vec<Out> {
        let mut out = Vec::new();
        let Some((header, payload)) = wire::read(datagram) else { return out };
        match self.phase {
            Phase::Waiting | Phase::Closed => {}
            Phase::Hello => self.answered(header, payload, now, &mut out),
            Phase::Open => self.packet(header, payload, now, &mut out),
        }
        out
    }

    fn answered(&mut self, header: Header, payload: &[u8], now: Instant, out: &mut Vec<Out>) {
        if header.flags & wire::HELLO == 0 || header.session != self.said_hello_as {
            return;
        }
        match payload.first().copied() {
            Some(wire::STATUS_FULL) => {
                self.refusals = (self.refusals + 1).min(30);
                self.phase = Phase::Waiting;
                self.next_hello = now
                    + Session::wait_after(self.timing.refused_first, self.timing.refused_longest, self.refusals - 1);
                out.push(Out::Refused);
            }
            // "Start again", as some read it: the next hello comes when it is due.
            Some(wire::STATUS_GOODBYE) => self.phase = Phase::Waiting,
            // Accepted. A status no source names is taken as accepted too, as the client the
            // button panels are built on takes every answer.
            _ => {
                self.phase = Phase::Open;
                self.attempts = 0;
                self.refusals = 0;
                self.last_heard = now;
                self.last_received = header.id % wire::MAX_ID;
                self.to_send.push(wire::ack(self.said_hello_as, header.id));
                self.accepted = Some((header.id, now + ACCEPTED_AGAIN.0, ACCEPTED_AGAIN.1));
                out.push(Out::Opened);
            }
        }
    }

    fn packet(&mut self, header: Header, payload: &[u8], now: Instant, out: &mut Vec<Out>) {
        if header.flags & wire::HELLO != 0 {
            // The answer to our hello again: our acknowledgement was lost.
            if header.session == self.said_hello_as && self.session.is_none() {
                self.last_heard = now;
                self.to_send.push(wire::ack(self.said_hello_as, header.id));
            }
            return;
        }
        match self.session {
            Some(session) if session != header.session => return,
            Some(_) => {}
            None if header.session == self.said_hello_as => {}
            None => self.session = Some(header.session),
        }
        self.accepted = None;
        self.last_heard = now;
        if header.flags & wire::RESEND_REQUEST != 0 && !self.resend_from(header.resend_from % wire::MAX_ID, now) {
            self.lost(Lost::AskedToRestart, now, out);
            return;
        }
        if header.flags & wire::ACK != 0 {
            self.in_flight.retain(|packet| !wire::covers(header.acked, packet.id));
        }
        if header.flags & wire::ACK_REQUEST == 0 || header.id >= wire::MAX_ID {
            return;
        }
        let ahead = (header.id + wire::MAX_ID - self.last_received) % wire::MAX_ID;
        if ahead == 1 {
            self.last_received = header.id;
            if !payload.is_empty() {
                out.push(Out::Commands(payload.to_vec()));
            }
            let mut caught_up = false;
            while let Some(kept) = self.early.remove(&((self.last_received + 1) % wire::MAX_ID)) {
                self.last_received = (self.last_received + 1) % wire::MAX_ID;
                caught_up = true;
                if !kept.is_empty() {
                    out.push(Out::Commands(kept));
                }
            }
            self.stalled_since = (!self.early.is_empty()).then_some(now);
            if caught_up {
                self.ack_now();
            } else {
                self.ack_soon(now);
            }
        } else if ahead > 1 && ahead <= EARLY_KEPT {
            if self.early.is_empty() {
                self.stalled_since = Some(now);
            }
            self.early.entry(header.id).or_insert_with(|| payload.to_vec());
        } else {
            // One we have already: acknowledged again, so the switcher stops sending it.
            self.ack_soon(now);
        }
    }

    /// The time has moved on: hellos, acknowledgements and resends that are due.
    pub fn tick(&mut self, now: Instant) -> Vec<Out> {
        let mut out = Vec::new();
        match self.phase {
            Phase::Closed => {}
            Phase::Waiting | Phase::Hello => {
                if now >= self.next_hello {
                    self.say_hello(now);
                }
            }
            Phase::Open => {
                if self.ack_due.is_some_and(|due| now >= due) {
                    self.ack_now();
                }
                if let Some((id, due, left)) = self.accepted
                    && now >= due
                {
                    self.to_send.push(wire::ack(self.said_hello_as, id));
                    self.accepted = (left > 1).then_some((id, now + ACCEPTED_AGAIN.0, left - 1));
                }
                let silence = self.timing.silence;
                let overdue = |since: Instant| now.saturating_duration_since(since) >= silence;
                let late = self
                    .in_flight
                    .iter()
                    .find(|packet| now.saturating_duration_since(packet.sent) >= self.timing.resend_after)
                    .map(|packet| (packet.id, packet.tries));
                if overdue(self.last_heard) {
                    self.lost(Lost::Silence, now, &mut out);
                } else if self.stalled_since.is_some_and(overdue) {
                    self.lost(Lost::Stalled, now, &mut out);
                } else if let Some((id, tries)) = late {
                    if tries >= self.timing.resend_tries {
                        self.lost(Lost::NotAcknowledged, now, &mut out);
                    } else {
                        self.resend_from(id, now);
                    }
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HELLO_ID: u16 = 0x1234;
    const GIVEN: u16 = 0x8001;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    fn accepted() -> Vec<u8> {
        wire::greeting(HELLO_ID, wire::STATUS_ACCEPTED)
    }

    fn data(id: u16, payload: &[u8]) -> Vec<u8> {
        let header = Header { flags: wire::ACK_REQUEST, session: GIVEN, acked: 0, resend_from: 0, id };
        wire::datagram(header, payload).unwrap()
    }

    fn acked(id: u16) -> Vec<u8> {
        wire::ack(GIVEN, id)
    }

    fn open(start: Instant) -> Session {
        let mut session = Session::new(Timing::default(), HELLO_ID, start);
        assert!(session.tick(start).is_empty());
        assert_eq!(session.take_datagrams(), [wire::greeting(HELLO_ID, wire::STATUS_HELLO)]);
        assert_eq!(session.received(&accepted(), start), [Out::Opened]);
        assert_eq!(session.take_datagrams(), [wire::ack(HELLO_ID, 0)]);
        session
    }

    #[test]
    fn hello_is_answered_acknowledged_and_the_switchers_session_id_taken() {
        let start = Instant::now();
        let mut session = open(start);
        let mode = wire::command(b"VidM", &[8, 0, 0, 0]);
        assert_eq!(session.received(&data(1, &mode), start), [Out::Commands(mode)]);
        assert!(session.take_datagrams().is_empty(), "the acknowledgement waits a few milliseconds");
        session.tick(start + ms(5));
        assert_eq!(session.take_datagrams(), [wire::ack(GIVEN, 1)]);
        // Another session's packet is not ours.
        let mut other = data(2, &[]);
        other[3] = 0x09;
        assert!(session.received(&other, start).is_empty());
        session.tick(start + ms(50));
        assert!(session.take_datagrams().is_empty());
    }

    /// The acknowledgement of "accepted" got lost, and the switcher sends nothing until it has it:
    /// it is said again until the state comes, a few times at most, and no longer after that.
    #[test]
    fn accepted_is_acknowledged_again_until_the_state_comes() {
        let start = Instant::now();
        let mut session = open(start);
        session.tick(start + ms(199));
        assert!(session.take_datagrams().is_empty(), "the state may be on its way");
        for time in 1..=3 {
            assert!(session.tick(start + ms(200 * time)).is_empty());
            assert_eq!(session.take_datagrams(), [wire::ack(HELLO_ID, 0)], "time {time}");
        }
        session.received(&data(1, &[]), start + ms(610));
        session.tick(start + ms(615));
        assert_eq!(session.take_datagrams(), [wire::ack(GIVEN, 1)]);
        session.tick(start + ms(2000));
        assert!(session.take_datagrams().is_empty(), "the state came");

        // It never comes: ten times, then nothing until the silence ends the conversation.
        let mut session = open(start);
        let mut said = 0;
        for time in 1..=490 {
            assert!(session.tick(start + ms(10 * time)).is_empty());
            said += session.take_datagrams().len();
        }
        assert_eq!(said, 10);
        assert_eq!(session.tick(start + ms(5000)), [Out::Lost(Lost::Silence)]);
        session.take_datagrams();
        // The new hello isn't answered yet: nothing of the old conversation is said.
        session.tick(start + ms(5300));
        assert!(session.take_datagrams().is_empty());
    }

    #[test]
    fn a_lost_hello_is_said_again_and_the_waits_double_up_to_thirty_seconds() {
        let start = Instant::now();
        let mut session = Session::new(Timing::default(), HELLO_ID, start);
        let mut at = start;
        let mut waits = Vec::new();
        session.tick(at);
        assert_eq!(session.take_datagrams().len(), 1);
        for _ in 0..7 {
            let before = at;
            loop {
                at += ms(500);
                session.tick(at);
                let sent = session.take_datagrams();
                if !sent.is_empty() {
                    assert_eq!(sent.len(), 1, "no session was ever open, so no goodbye is owed");
                    break;
                }
            }
            waits.push((at - before).as_secs());
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30]);
        assert_eq!(session.received(&wire::greeting(HELLO_ID + 7, wire::STATUS_ACCEPTED), at), [Out::Opened]);
    }

    #[test]
    fn a_full_switcher_is_left_alone_for_a_long_time() {
        let start = Instant::now();
        let mut session = Session::new(Timing::default(), HELLO_ID, start);
        session.tick(start);
        session.take_datagrams();
        assert_eq!(session.received(&wire::greeting(HELLO_ID, wire::STATUS_FULL), start), [Out::Refused]);
        assert!(session.take_datagrams().is_empty(), "no acknowledgement, no goodbye: there is no session");
        session.tick(start + Duration::from_secs(29));
        assert!(session.take_datagrams().is_empty(), "nothing for thirty seconds");
        session.tick(start + Duration::from_secs(30));
        assert_eq!(session.take_datagrams(), [wire::greeting(HELLO_ID + 1, wire::STATUS_HELLO)]);
        let again = start + Duration::from_secs(30);
        assert_eq!(session.received(&wire::greeting(HELLO_ID + 1, wire::STATUS_FULL), again), [Out::Refused]);
        session.tick(again + Duration::from_secs(59));
        assert!(session.take_datagrams().is_empty(), "then a minute");
        session.tick(again + Duration::from_secs(60));
        assert_eq!(session.take_datagrams().len(), 1);
    }

    #[test]
    fn packets_out_of_order_are_handed_on_in_order_and_one_seen_twice_is_acknowledged_again() {
        let start = Instant::now();
        let mut session = open(start);
        assert!(session.received(&data(2, b"\0\x08\0\0twoo"), start).is_empty());
        assert!(session.received(&data(3, b"\0\x08\0\0thre"), start).is_empty());
        assert!(session.take_datagrams().is_empty());
        assert_eq!(
            session.received(&data(1, b"\0\x08\0\0onee"), start),
            [
                Out::Commands(b"\0\x08\0\0onee".to_vec()),
                Out::Commands(b"\0\x08\0\0twoo".to_vec()),
                Out::Commands(b"\0\x08\0\0thre".to_vec())
            ]
        );
        assert_eq!(session.take_datagrams(), [wire::ack(GIVEN, 3)], "at once, so the switcher stops resending");
        assert!(session.received(&data(2, b"\0\x08\0\0twoo"), start).is_empty());
        session.tick(start + ms(5));
        assert_eq!(session.take_datagrams(), [wire::ack(GIVEN, 3)]);
    }

    #[test]
    fn sixteen_packets_are_acknowledged_at_once() {
        let start = Instant::now();
        let mut session = open(start);
        for id in 1..=15 {
            session.received(&data(id, &[]), start);
        }
        assert!(session.take_datagrams().is_empty());
        session.received(&data(16, &[]), start);
        assert_eq!(session.take_datagrams(), [wire::ack(GIVEN, 16)]);
    }

    #[test]
    fn our_packet_is_sent_again_until_acknowledged_then_the_conversation_starts_over() {
        let start = Instant::now();
        let mut session = open(start);
        session.received(&data(1, &[]), start);
        session.tick(start + ms(5));
        session.take_datagrams();
        let request = wire::command(b"SRDR", &[]);
        assert!(session.send(&request, start + ms(5)));
        let sent = session.take_datagrams();
        assert_eq!(sent, [[&[0x08, 0x14, 0x80, 0x01, 0, 0, 0, 0, 0, 0, 0, 1][..], &request[..]].concat()]);
        session.tick(start + ms(40));
        assert!(session.take_datagrams().is_empty());
        session.tick(start + ms(70));
        let again = session.take_datagrams();
        assert_eq!(again.len(), 1);
        assert_eq!(again[0][0], 0x08 | (wire::RESEND << 3), "marked as sent again");
        assert_eq!(again[0][1..], sent[0][1..]);
        // Acknowledged: nothing more is sent.
        session.received(&acked(1), start + ms(80));
        session.tick(start + ms(500));
        assert!(session.take_datagrams().is_empty());

        // One never acknowledged: ten more tries, then goodbye and a new hello.
        assert!(session.send(&request, start + ms(500)));
        session.take_datagrams();
        let mut at = start + ms(500);
        let mut tries = 0;
        let lost = loop {
            at += ms(60);
            // The switcher still talks, so this isn't silence.
            session.received(&data(2 + tries, &[]), at);
            let out = session.tick(at);
            if !out.is_empty() {
                break out;
            }
            tries += 1;
            assert!(tries < 50);
        };
        assert_eq!(lost, [Out::Lost(Lost::NotAcknowledged)]);
        assert_eq!(tries, 10);
        let sent = session.take_datagrams();
        let goodbye = wire::greeting(GIVEN, wire::STATUS_GOODBYE);
        assert!(sent.ends_with(&[
            goodbye.clone(),
            goodbye.clone(),
            goodbye,
            wire::greeting(HELLO_ID + 1, wire::STATUS_HELLO)
        ]));
    }

    #[test]
    fn a_resend_asked_for_is_sent_and_one_we_no_longer_have_starts_over() {
        let start = Instant::now();
        let mut session = open(start);
        session.received(&data(1, &[]), start);
        assert!(session.send(&wire::command(b"SRDR", &[]), start));
        assert!(session.send(&wire::command(b"RMDR", &[]), start));
        session.take_datagrams();
        let ask = |from: u16| {
            let header = Header { flags: wire::RESEND_REQUEST, session: GIVEN, acked: 0, resend_from: from, id: 0 };
            wire::datagram(header, &[]).unwrap()
        };
        assert!(session.received(&ask(1), start).is_empty());
        assert_eq!(session.take_datagrams().len(), 2);
        assert_eq!(session.received(&ask(900), start), [Out::Lost(Lost::AskedToRestart)]);
    }

    #[test]
    fn five_seconds_of_silence_says_goodbye_and_hello_again() {
        let start = Instant::now();
        let mut session = open(start);
        session.received(&data(1, &[]), start);
        session.tick(start + ms(5));
        session.take_datagrams();
        assert!(session.tick(start + ms(4990)).is_empty());
        assert_eq!(session.tick(start + ms(5010)), [Out::Lost(Lost::Silence)]);
        let goodbye = wire::greeting(GIVEN, wire::STATUS_GOODBYE);
        assert_eq!(
            session.take_datagrams(),
            [goodbye.clone(), goodbye.clone(), goodbye, wire::greeting(HELLO_ID + 1, wire::STATUS_HELLO)]
        );
        assert!(!session.is_open());
        assert!(!session.send(&wire::command(b"SRDR", &[]), start), "nothing is sent while it isn't open");
    }

    #[test]
    fn a_packet_that_never_comes_starts_over_even_while_others_do() {
        let start = Instant::now();
        let mut session = open(start);
        let mut at = start;
        let mut out = Vec::new();
        for id in 2..200 {
            at += ms(40);
            session.received(&data(id, &[]), at);
            out = session.tick(at);
            if !out.is_empty() {
                break;
            }
        }
        assert_eq!(out, [Out::Lost(Lost::Stalled)]);
        assert!(at - start >= Duration::from_secs(5) && at - start < Duration::from_secs(6));
    }

    #[test]
    fn ids_wrap_at_fifteen_bits() {
        let start = Instant::now();
        let mut session = open(start);
        session.received(&data(1, &[]), start);
        session.last_received = wire::MAX_ID - 2;
        assert_eq!(session.received(&data(wire::MAX_ID - 1, b"\0\x08\0\0last"), start).len(), 1);
        assert_eq!(session.received(&data(0, b"\0\x08\0\0zero"), start).len(), 1);
        assert_eq!(session.received(&data(1, b"\0\x08\0\0onee"), start).len(), 1);
        session.next_id = wire::MAX_ID - 1;
        assert!(session.send(&[], start));
        assert!(session.send(&[], start));
        assert_eq!(session.in_flight.iter().map(|packet| packet.id).collect::<Vec<_>>(), [wire::MAX_ID - 1, 0]);
        session.received(&acked(0), start);
        assert!(session.in_flight.is_empty());
    }

    #[test]
    fn goodbye_is_said_three_times_and_then_nothing() {
        let start = Instant::now();
        let mut session = open(start);
        session.received(&data(1, &[]), start);
        session.take_datagrams();
        session.goodbye();
        let goodbye = wire::greeting(GIVEN, wire::STATUS_GOODBYE);
        assert_eq!(session.take_datagrams(), [goodbye.clone(), goodbye.clone(), goodbye]);
        session.tick(start + Duration::from_secs(60));
        session.received(&data(2, &[]), start);
        assert!(session.take_datagrams().is_empty());
    }

    #[test]
    fn rubbish_is_dropped() {
        let start = Instant::now();
        let mut session = open(start);
        let odd_id = [0x08, 0x0c, 0x80, 0x01, 0, 0, 0, 0, 0, 0, 0xff, 0xff];
        for rubbish in [&[][..], &[0xff; 11], &[0xff; 12], &odd_id, &[0; 3000]] {
            assert!(session.received(rubbish, start).is_empty());
        }
        assert!(session.is_open());
    }
}
