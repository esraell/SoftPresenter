//! The mixer against the pretend desk on 127.0.0.1 ([`super::fake`]): connecting, the read on
//! connecting, steps and their read-back, the desk's own changes, who holds the connection,
//! trying again without sending anything again, and the guards. Never a real desk, except the
//! one ignored probe at the end, which only runs when given an address and only sends gets.

use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

use super::fake::{self, Fake, Mode};
use super::worker::{BytesWaiting, HEARD_MOST, Input, Told};
use super::{
    Action, By, Connection, Fader, Heard, Origin, Param, Refused, Row, Said, Status, Strip, Timing, Value, command,
};
use crate::mixer::Channel;

/// How soon the pretend desk is asked for everything again after a scene.
pub(crate) const QUICK_SCENE: &[Duration] = &[Duration::from_millis(100), Duration::from_millis(300)];
/// Quick read-backs: the pretend desk takes a step 40 ms after it hears it.
pub(crate) const QUICK_CONFIRM: &[Duration] =
    &[Duration::from_millis(100), Duration::from_millis(200), Duration::from_millis(400)];

/// Quick waits, so each test takes moments.
fn quick() -> Timing {
    Timing {
        connect: Duration::from_secs(1),
        answer: Duration::from_millis(300),
        late: Duration::from_secs(5),
        pace: Duration::ZERO,
        first_wait: Duration::from_millis(30),
        longest_wait: Duration::from_millis(120),
        stable: Duration::from_secs(30),
        deadline: Duration::from_secs(1),
        check: Duration::from_millis(400),
        confirm: QUICK_CONFIRM,
        scene: QUICK_SCENE,
        heartbeat: None,
        silent: None,
    }
}

fn mixer() -> Connection {
    Connection::with(None, quick())
}

/// How long a state that is sure to come is waited for: only so that a fault ends the test. (On a busy
/// computer reading the desk alone has taken over five seconds.)
const COMES_WITHIN: Duration = Duration::from_secs(60);

/// Ticks until `what` holds (at most [`COMES_WITHIN`]), keeping what was heard.
fn until(mixer: &mut Connection, seen: &mut Vec<Heard>, what: impl Fn(&Connection) -> bool) -> bool {
    let end = Instant::now() + COMES_WITHIN;
    while Instant::now() < end {
        seen.extend(mixer.tick());
        if what(mixer) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

fn soon(what: impl Fn() -> bool) -> bool {
    let end = Instant::now() + COMES_WITHIN;
    while Instant::now() < end {
        if what() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

/// Connected to a pretend desk that answers, with mutes allowed, and read until every value is
/// sure.
fn connected(fake: &Fake) -> (Connection, Vec<Heard>) {
    let mut mixer = mixer();
    mixer.settings.allow.mutes = true;
    mixer.connect(Some(&fake.typed())).expect("connect");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, Connection::read_through), "connected: {:?}", mixer.status);
    (mixer, seen)
}

fn ch(n: u8) -> Strip {
    Strip::Input(n)
}

fn set(msb: u8, lsb: u8, on: bool) -> fake::Heard {
    fake::Heard::Set { msb, lsb, coarse: 0, fine: u8::from(on) }
}

#[test]
fn connecting_reads_every_mute_and_level_and_sends_nothing_else() {
    let fake = Fake::start(Mode::Answer);
    fake.set(0x00, 0x00, 0x00, 0x01); // ch1 muted
    fake.set(0x40, 0x01, 0x2E, 0x40); // ch2 at −20 dB in the main mix
    fake.set(0x00, 0x44, 0x00, 0x01); // Main LR muted
    let (mixer, seen) = connected(&fake);
    let heard = fake.desk().heard.clone();
    assert_eq!(heard.len(), 3 * 64, "one get for each of 30 mutes and 34 levels, and each again twice");
    assert_eq!((&heard[..64], &heard[..64]), (&heard[64..128], &heard[128..]), "each once in a reading");
    assert!(heard.iter().all(|heard| matches!(heard, fake::Heard::Get { .. })), "only gets: {heard:?}");
    assert_eq!(heard[0], fake::Heard::Get { msb: 0x00, lsb: 0x00 }, "ch1's mute first");
    assert!(!heard.contains(&fake::Heard::Get { msb: 0x04, lsb: 0x00 }), "a mute group's state can't be read");
    assert_eq!(mixer.state.muted(ch(1)), Some(true));
    assert_eq!(mixer.state.muted(ch(2)), Some(false));
    assert_eq!(mixer.state.muted(Strip::Main), Some(true));
    assert_eq!(mixer.state.level(Fader::of(ch(2))), Some(-20.0));
    assert_eq!(mixer.state.muted(Strip::MuteGroup(1)), None, "unknown, never \"off\"");
    // Reading came before connected, and connected only once everything was read.
    let statuses: Vec<Status> = seen
        .iter()
        .filter_map(|heard| match heard {
            Heard::Status { status, .. } => Some(*status),
            _ => None,
        })
        .collect();
    assert_eq!(statuses, vec![Status::Connecting, Status::Reading, Status::Connected]);
    let snapshot = seen.iter().position(|heard| matches!(heard, Heard::Snapshot(_)));
    let ready = seen.iter().position(|heard| matches!(heard, Heard::Status { status: Status::Connected, .. }));
    assert!(snapshot < ready);
}

#[test]
fn nothing_is_sent_while_the_desk_is_being_read() {
    let fake = Fake::start(Mode::Answer);
    let mut mixer = Connection::with(None, Timing { pace: Duration::from_millis(10), ..quick() });
    mixer.settings.allow.mutes = true;
    mixer.connect(Some(&fake.typed())).expect("connect");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.status == Status::Reading));
    let unmute = Action::Mute { strip: ch(1), on: false };
    assert_eq!(mixer.act(unmute, Origin::Person), Err(Refused::NotConnected(Status::Reading)));
    assert!(until(&mut mixer, &mut seen, Connection::holds));
    assert!(fake.changes().is_empty(), "the step refused while reading is never sent later");
}

#[test]
fn mutes_and_unmutes_reach_the_desk_and_are_read_back() {
    let fake = Fake::start(Mode::Answer);
    // Taken as it is heard, and its answer waited for however long it takes: else it is asked for again.
    fake.desk().takes = Duration::ZERO;
    let mut mixer = Connection::with(None, Timing { answer: COMES_WITHIN, check: COMES_WITHIN, ..quick() });
    mixer.settings.allow.mutes = true;
    mixer.connect(Some(&fake.typed())).expect("connect");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, Connection::read_through), "connected: {:?}", mixer.status);
    let gets = || fake.desk().heard.iter().filter(|heard| matches!(heard, fake::Heard::Get { .. })).count();
    let read = gets();
    assert_eq!(
        mixer.act(Action::Mute { strip: ch(1), on: true }, Origin::Person),
        Ok(Action::Mute { strip: ch(1), on: true })
    );
    assert_eq!(
        mixer.act(Action::Mute { strip: ch(3), on: false }, Origin::Person),
        Ok(Action::Mute { strip: ch(3), on: false })
    );
    assert!(soon(|| fake.changes().len() == 2));
    assert_eq!(fake.changes(), vec![set(0x00, 0x00, true), set(0x00, 0x02, false)]);
    // Each step is asked for again, and the answer kept.
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.state.muted(ch(1)) == Some(true)));
    assert!(soon(|| gets() >= read + 2), "each read back");
    assert!(always(&mut mixer, &mut seen, Duration::from_millis(450), |_| true));
    assert!(
        !mixer.said.iter().any(|said| matches!(said, Said::NotTaken(_) | Said::NoAnswer(_))),
        "the desk took both: {:?}",
        mixer.said
    );
    assert_eq!(gets(), read + 2, "one read-back for each step");
    assert!(!fake.desk().heard.iter().any(|heard| matches!(heard, fake::Heard::Garbage(_))));
}

#[test]
fn a_step_the_desk_doesnt_take_is_said_and_never_sent_again() {
    let fake = Fake::start(Mode::Answer);
    fake.set(0x00, 0x03, 0x00, 0x01); // ch4 muted
    let (mut mixer, mut seen) = connected(&fake);
    fake.desk().deaf = true;
    mixer.said.clear();
    assert!(mixer.act(Action::Mute { strip: ch(4), on: false }, Origin::Person).is_ok());
    assert!(until(&mut mixer, &mut seen, |mixer| !mixer.said.is_empty()));
    assert_eq!(mixer.said, vec![Said::NotTaken(Param::Mute(ch(4)))]);
    assert_eq!(mixer.state.muted(ch(4)), Some(true), "what the desk said, not what was sent");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(fake.changes().len(), 1, "never sent again");
}

#[test]
fn the_desks_own_changes_are_known_and_never_written_back() {
    let fake = Fake::start(Mode::Answer);
    let (mut mixer, mut seen) = connected(&fake);
    mixer.settings.names.insert(ch(5), "Pastor".to_owned());
    fake.change(0x00, 0x04, 0x00, 0x01); // ch5 muted on the desk
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.state.muted(ch(5)) == Some(true)));
    assert!(seen.contains(&Heard::Value { param: Param::Mute(ch(5)), raw: 1, value: Value::Mute(true), by: By::Desk }));
    let values = mixer.values();
    assert_eq!(values["mixer"]["ch5"]["muted"], serde_json::json!(true));
    assert_eq!(values["mixer"]["ch5"]["name"], serde_json::json!("Pastor"));
    assert_eq!(values["mixer"]["connected"], serde_json::json!(true));
    fake.change(0x40, 0x04, 0x3E, 0x00); // ch5 to −10 dB
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.state.level(Fader::of(ch(5))) == Some(-10.0)));
    assert_eq!(mixer.values()["mixer"]["ch5"]["level_db"], serde_json::json!(-10.0));
    std::thread::sleep(Duration::from_millis(50));
    assert!(fake.changes().is_empty(), "nothing but gets ever went to the desk: {:?}", fake.changes());
    // A rule doesn't undo it for a while: the engineer wins.
    mixer.arm(true);
    assert!(matches!(
        mixer.act(Action::Mute { strip: ch(5), on: false }, Origin::Automation { because: None }),
        Err(Refused::DeskWins { .. })
    ));
}

#[test]
fn a_desk_that_says_a_step_back_is_known_as_us() {
    // A step said back is known as ours for a second, and is to come before the step is read back: that is asked
    // for after as long, and not again however long its answer takes.
    const APART: &[Duration] = &[Duration::from_secs(1), Duration::from_millis(200), Duration::from_millis(400)];
    let fake = Fake::start(Mode::Answer);
    fake.desk().echo = true;
    let mut mixer =
        Connection::with(None, Timing { confirm: APART, answer: COMES_WITHIN, check: COMES_WITHIN, ..quick() });
    mixer.settings.allow.mutes = true;
    mixer.connect(Some(&fake.typed())).expect("connect");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, Connection::read_through), "connected: {:?}", mixer.status);
    seen.clear();
    mixer.arm(true);
    assert!(mixer.act(Action::Mute { strip: ch(2), on: true }, Origin::Person).is_ok());
    let ch2 = |seen: &[Heard]| -> Vec<By> {
        seen.iter()
            .filter_map(|heard| match heard {
                Heard::Value { param: Param::Mute(Strip::Input(2)), by, .. } => Some(*by),
                _ => None,
            })
            .collect()
    };
    let end = Instant::now() + COMES_WITHIN;
    while !ch2(&seen).contains(&By::Answer) && Instant::now() < end {
        seen.extend(mixer.tick());
        std::thread::sleep(Duration::from_millis(2));
    }
    // Nothing comes after it.
    assert!(always(&mut mixer, &mut seen, Duration::from_millis(250), |_| true));
    // What was sent, the echo, and the read-back's answer.
    assert_eq!(ch2(&seen), vec![By::Us, By::Us, By::Answer]);
    // So a rule isn't held off as though the engineer had changed it.
    assert!(mixer.act(Action::Mute { strip: ch(2), on: false }, Origin::Automation { because: None }).is_ok());
}

/// What the window shows for an input's mute, as a page and Companion are told it.
fn shown_muted(mixer: &Connection, n: u64) -> serde_json::Value {
    mixer.part()["channels"]
        .as_array()
        .and_then(|channels| channels.iter().find(|channel| channel["n"] == n))
        .map(|channel| channel["muted"].clone())
        .unwrap_or(serde_json::Value::Null)
}

/// Ticks for a while, keeping what was heard, and says whether `what` held at every tick.
fn always(
    mixer: &mut Connection,
    seen: &mut Vec<Heard>,
    how_long: Duration,
    what: impl Fn(&Connection) -> bool,
) -> bool {
    let end = Instant::now() + how_long;
    while Instant::now() < end {
        seen.extend(mixer.tick());
        if !what(mixer) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    true
}

/// 18 Dec, the studio: ch3 muted, `mixer unmute 3`, and the desk unmuted it, yet SoftPresenter
/// said "muted" a second later and from then on; then `mixer mute 3`, and it said "on". The desk
/// takes a set a moment after it hears it, answers a get sent right after the set with the old
/// value, and never says a set made over MIDI back. What is shown must end at what the desk has.
#[test]
fn after_our_own_mute_the_state_ends_at_what_the_desk_has() {
    let fake = Fake::start(Mode::Answer);
    fake.set(0x00, 0x02, 0x00, 0x01); // ch3 muted
    let (mut mixer, mut seen) = connected(&fake);
    assert_eq!(shown_muted(&mixer, 3), serde_json::json!(true));
    mixer.said.clear();
    command(&mut mixer, &words("mixer unmute 3")).expect("unmute");
    assert!(soon(|| fake.desk().values.get(&(0x00, 0x02)) == Some(&(0x00, 0x00))), "the desk took it");
    // From a moment after the step, and for as long as nothing changes, it says what the desk has.
    assert!(
        until(&mut mixer, &mut seen, |mixer| shown_muted(mixer, 3) == serde_json::json!(false)),
        "unmuted on the desk, shown {}",
        shown_muted(&mixer, 3)
    );
    assert!(
        always(&mut mixer, &mut seen, Duration::from_millis(1500), |mixer| shown_muted(mixer, 3)
            == serde_json::json!(false)),
        "unmuted on the desk, shown {} a while later",
        shown_muted(&mixer, 3)
    );
    command(&mut mixer, &words("mixer mute 3")).expect("mute");
    assert!(until(&mut mixer, &mut seen, |mixer| shown_muted(mixer, 3) == serde_json::json!(true)));
    assert!(
        always(&mut mixer, &mut seen, Duration::from_millis(1500), |mixer| shown_muted(mixer, 3)
            == serde_json::json!(true)),
        "muted on the desk, shown {} a while later",
        shown_muted(&mixer, 3)
    );
    assert_eq!(fake.desk().values.get(&(0x00, 0x02)), Some(&(0x00, 0x01)));
    assert!(
        !mixer.said.iter().any(|said| matches!(said, Said::NotTaken(_) | Said::NoAnswer(_))),
        "the desk took both: {:?}",
        mixer.said
    );
}

/// The follow rule's test on the studio's silent ch15 and ch16 (18 Dec): input 1 unmutes ch16 and
/// mutes ch15, input 2 the other way round. The desk followed every cut at once; SoftPresenter
/// said the opposite of what it had sent, every time. Cuts a second apart, as a person makes them.
#[test]
fn the_follow_rule_shows_what_it_sent_after_each_cut() {
    let fake = Fake::start(Mode::Answer);
    fake.set(0x00, 0x0E, 0x00, 0x01); // ch15 muted
    fake.set(0x00, 0x0F, 0x00, 0x01); // ch16 muted
    let (mut mixer, mut seen) = connected(&fake);
    let mic = |n| Channel::new(ch(n)).expect("channel");
    mixer.settings.follow = vec![Row::program(1, &[mic(16)], &[mic(15)]), Row::program(2, &[mic(15)], &[mic(16)])];
    mixer.arm(true);
    for (cut, program) in [1u16, 2, 1, 2].into_iter().enumerate() {
        assert!(mixer.follow(program).expect("room").iter().all(|(_, result)| result.is_ok()), "cut {cut}");
        let (on, off) = if program == 1 { (16, 15) } else { (15, 16) };
        let after = |mixer: &Connection| {
            shown_muted(mixer, on) == serde_json::json!(false) && shown_muted(mixer, off) == serde_json::json!(true)
        };
        assert!(until(&mut mixer, &mut seen, after), "cut {cut} to input {program}");
        assert!(
            always(&mut mixer, &mut seen, Duration::from_millis(900), after),
            "cut {cut} to input {program}: ch{on} shown {}, ch{off} shown {}",
            shown_muted(&mixer, on),
            shown_muted(&mixer, off)
        );
    }
    let desk = fake.desk();
    assert_eq!((desk.values.get(&(0x00, 0x0E)), desk.values.get(&(0x00, 0x0F))), (Some(&(0, 0)), Some(&(0, 1))));
}

/// The read on connecting keys each answer by the number inside it, so an answer that comes late
/// (while the next value is asked for), one never sent, and answers in MIDI's shortest form
/// (running status, the MSB left out) each land on their own channel.
#[test]
fn the_read_on_connecting_puts_each_answer_on_its_own_channel() {
    let fake = Fake::start(Mode::Answer);
    {
        let mut desk = fake.desk();
        desk.compact = true;
        desk.never_answers = vec![(0x00, 0x07), (0x00, 0x09)]; // ch8 and ch10, linked
        desk.late = vec![((0x00, 0x03), Duration::from_millis(150)), ((0x40, 0x05), Duration::from_millis(150))];
    }
    // The studio's desk as the owner saw it: ch1, ch2, ch4, ch5 and ch7 muted, levels apart.
    for lsb in [0x00, 0x01, 0x03, 0x04, 0x06] {
        fake.set(0x00, lsb, 0x00, 0x01);
    }
    for n in 0..16u8 {
        fake.set(0x40, n, 0x20 + n, 0x00);
    }
    let mut mixer = Connection::with(None, Timing { answer: Duration::from_millis(100), ..quick() });
    mixer.connect(Some(&fake.typed())).expect("connect");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, Connection::holds));
    // The late answers come after the read has moved on.
    assert!(until(&mut mixer, &mut seen, |mixer| {
        mixer.state.muted(ch(4)).is_some() && mixer.state.level_raw(Fader::of(ch(6))).is_some()
    }));
    for n in 1..=16u8 {
        let muted = mixer.state.muted(ch(n));
        match n {
            8 | 10 => assert_eq!(muted, None, "ch{n} never answered"),
            1 | 2 | 4 | 5 | 7 => assert_eq!(muted, Some(true), "ch{n}"),
            _ => assert_eq!(muted, Some(false), "ch{n}"),
        }
        let raw = mixer.state.level_raw(Fader::of(ch(n)));
        assert_eq!(raw, Some(u16::from(0x20 + n - 1) << 7), "ch{n}'s level");
    }
}

/// A value read on one connection is never kept into the next: the desk may have changed since,
/// and one it doesn't answer for on the new connection is not known.
#[test]
fn a_new_connection_keeps_nothing_from_the_last() {
    let fake = Fake::start(Mode::Answer);
    fake.set(0x00, 0x04, 0x00, 0x01); // ch5 muted
    let (mut mixer, mut seen) = connected(&fake);
    assert_eq!(mixer.state.muted(ch(5)), Some(true));
    fake.desk().never_answers = vec![(0x00, 0x04)];
    fake.desk().kick = true;
    let snapshots = |seen: &[Heard]| seen.iter().filter(|heard| matches!(heard, Heard::Snapshot(_))).count();
    let end = Instant::now() + Duration::from_secs(5);
    while snapshots(&seen) < 2 && Instant::now() < end {
        seen.extend(mixer.tick());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(snapshots(&seen), 2, "read again on the second connection");
    assert!(until(&mut mixer, &mut seen, Connection::holds));
    assert_eq!(mixer.state.muted(ch(5)), None, "not answered on this connection, so not known");
    assert_eq!(shown_muted(&mixer, 5), serde_json::Value::Null);
}

/// Two steps on one channel, the second before the desk has answered for the first: what is
/// shown ends at the second, and the first's answer (from before) is passed over.
#[test]
fn two_quick_steps_on_one_channel_end_at_the_second() {
    let fake = Fake::start(Mode::Answer);
    let (mut mixer, mut seen) = connected(&fake);
    for on in [true, false, true] {
        assert!(mixer.act(Action::Mute { strip: ch(6), on }, Origin::Person).is_ok());
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(soon(|| fake.desk().values.get(&(0x00, 0x05)) == Some(&(0x00, 0x01))));
    assert!(always(&mut mixer, &mut seen, Duration::from_millis(1200), |mixer| mixer.state.muted(ch(6)) == Some(true)));
    assert!(!mixer.said.iter().any(|said| matches!(said, Said::NotTaken(_))), "{:?}", mixer.said);
}

/// A step SoftPresenter itself just sent is not the engineer's: a rule's next step on the same
/// channel isn't held off as though it were.
#[test]
fn our_own_step_never_holds_off_a_rule() {
    let fake = Fake::start(Mode::Answer);
    let (mut mixer, mut seen) = connected(&fake);
    mixer.arm(true);
    assert!(mixer.act(Action::Mute { strip: ch(2), on: true }, Origin::Person).is_ok());
    assert!(always(&mut mixer, &mut seen, Duration::from_millis(400), |_| true));
    assert!(!seen.iter().any(|heard| matches!(heard, Heard::Value { by: By::Desk, .. })), "{seen:?}");
    assert_eq!(
        mixer.act(Action::Mute { strip: ch(2), on: false }, Origin::Automation { because: None }).map(|_| ()),
        Ok(())
    );
}

/// The desk's own change while a step is being read back ends the read-back: it is the desk's
/// value, and is shown.
#[test]
fn the_desks_change_during_a_read_back_wins() {
    let fake = Fake::start(Mode::Answer);
    let (mut mixer, mut seen) = connected(&fake);
    fake.desk().takes = Duration::from_millis(5);
    assert!(mixer.act(Action::Mute { strip: ch(9), on: true }, Origin::Person).is_ok());
    std::thread::sleep(Duration::from_millis(20));
    fake.change(0x00, 0x08, 0x00, 0x00); // unmuted on the desk at once
    assert!(always(&mut mixer, &mut seen, Duration::from_millis(900), |_| true));
    assert_eq!(mixer.state.muted(ch(9)), Some(false), "the engineer's change");
    assert!(!mixer.said.iter().any(|said| matches!(said, Said::NotTaken(_))), "{:?}", mixer.said);
}

/// What the worker found waits for the window in the order it was said; past `HEARD_MOST`, what
/// newer news makes old is let go, so it never passes that, the newest of each value wins, and
/// nothing is lost to something older.
#[test]
fn what_waits_for_the_window_never_passes_its_most_and_the_newest_wins() {
    let said_by = |n: u8, on: bool, by: By| Heard::Value {
        param: Param::Mute(ch(n)),
        raw: u16::from(on),
        value: Value::Mute(on),
        by,
    };
    let mute = |n: u8, on: bool| said_by(n, on, By::Desk);
    // Below the most: everything, as it was said.
    let told = Told::default();
    let said = vec![Heard::Status { status: Status::Connecting, epoch: 0 }, mute(1, true), mute(1, false)];
    for heard in said.clone() {
        told.say(heard);
    }
    assert_eq!(told.take(), said);
    assert_eq!(told.take(), vec![], "taken once");

    // A flood.
    told.say(Heard::Status { status: Status::Reading, epoch: 1 });
    told.say(mute(9, true));
    told.say(Heard::Snapshot(super::State::default()));
    told.say(Heard::Status { status: Status::Connected, epoch: 1 });
    // The engineer mutes ch10, then our own step on it is said back: both stay (the guard that
    // lets the desk win needs the first), ours last.
    told.say(said_by(10, true, By::Desk));
    told.say(said_by(10, false, By::Us));
    let mut newest = [None; 9];
    let mut dropped = 0;
    for round in 0..3 * HEARD_MOST {
        let (n, on) = ((round % 8) as u8 + 1, round % 3 == 0);
        told.say(mute(n, on));
        newest[usize::from(n)] = Some(on);
        if round % 100 == 0 {
            told.say(Heard::Dropped(1));
            told.say(Heard::NotTaken(Param::Mute(ch(1))));
            dropped += 1;
        }
        assert!(told.count() < HEARD_MOST, "{} wait after {round} values", told.count());
    }
    let heard = told.take();
    for n in 1..=8u8 {
        let values: Vec<&Heard> = heard
            .iter()
            .filter(|heard| matches!(heard, Heard::Value { param, .. } if *param == Param::Mute(ch(n))))
            .collect();
        let on = newest[usize::from(n)].expect("said");
        assert_eq!(values.last(), Some(&&mute(n, on)), "ch{n}'s newest value");
    }
    let ch10: Vec<&Heard> = heard
        .iter()
        .filter(|heard| matches!(heard, Heard::Value { param, .. } if *param == Param::Mute(ch(10))))
        .collect();
    assert_eq!(ch10, vec![&said_by(10, true, By::Desk), &said_by(10, false, By::Us)]);
    assert!(heard.contains(&Heard::Snapshot(super::State::default())), "the snapshot stays");
    assert!(!heard.contains(&mute(9, true)), "a value said before the snapshot, which holds it, goes");
    let statuses: Vec<&Heard> = heard.iter().filter(|heard| matches!(heard, Heard::Status { .. })).collect();
    assert_eq!(statuses.last(), Some(&&Heard::Status { status: Status::Connected, epoch: 1 }), "the newest");
    let counted: usize = heard.iter().map(|heard| if let Heard::Dropped(count) = heard { *count } else { 0 }).sum();
    assert_eq!(counted, dropped, "steps dropped are counted together, none lost");
    assert!(heard.len() < HEARD_MOST);
}

/// A desk that floods the connection never piles up what waits: its bytes wait for the worker up
/// to the most allowed (the network holds the desk back meanwhile, and nothing it sent is lost),
/// what the worker found waits for the window up to `HEARD_MOST`, and its newest values win.
#[test]
fn a_desk_that_floods_the_connection_never_piles_up_and_its_newest_values_win() {
    let fake = Fake::start(Mode::Answer);
    let mut mixer = mixer();
    let most = 4096;
    mixer.set_bytes_most(most);
    mixer.connect(Some(&fake.typed())).expect("connect");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, Connection::read_through));
    // Three times the most, twelve bytes each: ch1–ch8 muted and unmuted in turn, the window not
    // reading meanwhile. Then the last change of each: odd channels muted, even ones not.
    for round in 0..3 * HEARD_MOST {
        fake.change(0x00, (round % 8) as u8, 0x00, u8::from(round % 3 == 0));
    }
    for n in 1..=8u8 {
        fake.change(0x00, n - 1, 0x00, n % 2);
    }
    // The window not reading for a while: what waits stays within its bounds.
    let end = Instant::now() + Duration::from_millis(300);
    while Instant::now() < end {
        let (heard, bytes) = mixer.waiting();
        assert!(heard < HEARD_MOST, "{heard} wait for the window");
        assert!(bytes < most + 4096, "{bytes} bytes wait for the worker");
        std::thread::sleep(Duration::from_millis(1));
    }
    // Then read: the desk's newest value of each.
    let newest = |mixer: &Connection| (1..=8u8).all(|n| mixer.state.muted(ch(n)) == Some(n % 2 == 1));
    assert!(until(&mut mixer, &mut seen, newest), "{:?}", mixer.state);
    assert!(mixer.holds(), "still connected: {:?}", mixer.status);
}

/// The thread reading the desk waits while the most of its bytes wait for the worker, until the
/// worker takes some, or the connection ends.
#[test]
fn the_desks_bytes_wait_for_the_worker_only_up_to_their_most() {
    let waiting = BytesWaiting::default();
    let ended = AtomicBool::new(false);
    waiting.read(4096);
    assert!(waiting.room(8192, &ended), "room");
    waiting.read(4096);
    let worker = waiting.clone();
    let asked = Instant::now();
    let taker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        worker.took(&Input::Bytes { epoch: 1, bytes: vec![0; 4096] });
    });
    assert!(waiting.room(8192, &ended), "room once the worker took some");
    assert!(asked.elapsed() >= Duration::from_millis(25), "waited for it");
    let _ = taker.join();
    assert_eq!(waiting.now(), 4096);
    waiting.read(4096);
    ended.store(true, std::sync::atomic::Ordering::SeqCst);
    assert!(!waiting.room(8192, &ended), "the connection ended: no more waiting");
}

/// Left alone with a desk connected, the worker sleeps: it wakes for a step, for what the desk
/// sends, or a time it keeps, and never on a clock of its own. Before 18 Dec it woke every
/// `tick` (100 times a second on a desk), all day.
#[test]
fn left_alone_the_worker_sleeps() {
    let fake = Fake::start(Mode::Answer);
    let (mut mixer, mut seen) = connected(&fake);
    std::thread::sleep(Duration::from_millis(100));
    seen.extend(mixer.tick());
    let before = mixer.wakes();
    std::thread::sleep(Duration::from_secs(1));
    let woke = mixer.wakes() - before;
    // The bound leaves room for a slow machine; the old worker woke 500 times with these waits.
    assert!(woke <= 10, "woke {woke} times in an idle second");
    seen.clear();
    seen.extend(mixer.tick());
    assert_eq!(seen, vec![], "nothing heard");

    // With the desk's heartbeat, each 5 s: a get, its answer read, and the worker's two wakes.
    let fake = Fake::start(Mode::Answer);
    let mut mixer = Connection::with(
        None,
        Timing { heartbeat: Some(Duration::from_millis(250)), silent: Some(Duration::from_secs(16)), ..quick() },
    );
    mixer.connect(Some(&fake.typed())).expect("connect");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, Connection::read_through));
    let before = mixer.wakes();
    std::thread::sleep(Duration::from_secs(1));
    let woke = mixer.wakes() - before;
    // Four heartbeats: each a timer wake, then the answer read and handed over (two wakes).
    assert!((4..=40).contains(&woke), "woke {woke} times in a second with four heartbeats");
}

/// A stereo-linked pair (ch7+8, ch9+10 and out1+2 on the studio's desk): the desk answers for the
/// first only, so a step for the second goes to the first, once; status shows the pair as one;
/// the part shows the second as the first.
#[test]
fn a_stereo_linked_pair_is_one_channel() {
    let fake = Fake::start(Mode::Answer);
    fake.desk().never_answers = vec![(0x00, 0x07), (0x00, 0x09), (0x00, 0x46)]; // ch8, ch10, out2
    fake.set(0x00, 0x06, 0x00, 0x01); // ch7 muted
    let (mut mixer, mut seen) = connected(&fake);
    let status = command(&mut mixer, &words("mixer status")).expect("status");
    assert!(status.text.contains("Not read: ch8, ch10, out2"), "{}", status.text);
    assert!(status.text.contains("sp mixer link ch7"), "{}", status.text);
    assert_eq!(shown_muted(&mixer, 8), serde_json::Value::Null);

    let reply = command(&mut mixer, &words("mixer link 8")).expect("link");
    assert_eq!(reply.text, "Stereo-linked: ch7+8. A step for a pair's second channel is sent to its first.");
    command(&mut mixer, &words("mixer link 9")).expect("link");
    command(&mut mixer, &words("mixer link out1")).expect("link");
    assert!(command(&mut mixer, &words("mixer link main")).is_err());
    assert_eq!(mixer.settings.links, vec![ch(7), ch(9), Strip::Out(1)]);

    let status = command(&mut mixer, &words("mixer status")).expect("status");
    assert!(status.text.contains("ch7+8  muted"), "{}", status.text);
    assert!(status.text.contains("out1+2"), "{}", status.text);
    assert!(!status.text.contains("Not read"), "{}", status.text);
    assert!(!status.text.lines().any(|line| line.trim_start().starts_with("ch8 ")), "{}", status.text);
    // The part keeps one entry per input; the second shows the first's mute.
    assert_eq!(shown_muted(&mixer, 8), serde_json::json!(true));
    assert_eq!(mixer.part()["channels"].as_array().map(Vec::len), Some(16));

    // `mixer unmute 8` and `mixer unmute 7 8` each send one step, to ch7.
    let reply = command(&mut mixer, &words("mixer unmute 8")).expect("unmute");
    assert_eq!(reply.text, "Sent the unmute for ch7+8; the mixer hasn't confirmed it.");
    assert!(soon(|| fake.changes() == vec![set(0x00, 0x06, false)]));
    let reply = command(&mut mixer, &words("mixer mute 7 8 10")).expect("mute");
    assert_eq!(reply.text, "Sent the mute for ch7+8, ch9+10; the mixer hasn't confirmed it.");
    assert!(soon(|| fake.changes().len() == 3));
    assert_eq!(fake.changes()[1..], [set(0x00, 0x06, true), set(0x00, 0x08, true)]);
    assert!(until(&mut mixer, &mut seen, |mixer| shown_muted(mixer, 8) == serde_json::json!(true)
        && shown_muted(mixer, 10) == serde_json::json!(true)));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(fake.changes().len(), 3, "nothing to ch8 or ch10: {:?}", fake.changes());

    command(&mut mixer, &words("mixer link 7 off")).expect("off");
    assert_eq!(mixer.settings.links, vec![ch(9), Strip::Out(1)]);
    // Kept with the settings.
    let reply = command(&mut mixer, &words("mixer link")).expect("list");
    assert_eq!(reply.data["links"], serde_json::json!(["ch9", "out1"]));
}

#[test]
fn a_refused_connection_says_so_and_keeps_trying() {
    let port = crate::test_ports::free();
    // Windows asks a closed port again for about two seconds before it says that it was refused, so a
    // try has as long as for a real desk: one cut short is told as no answer.
    let mut mixer = Connection::with(None, Timing { connect: Timing::DESK.connect, ..quick() });
    mixer.connect(Some(&format!("127.0.0.1:{port}"))).expect("connect");
    let mut seen = Vec::new();
    let tries = |seen: &[Heard]| {
        seen.iter().filter(|heard| matches!(heard, Heard::Status { status: Status::Refused, .. })).count()
    };
    // (Long enough for three such tries on a busy computer.)
    let end = Instant::now() + Duration::from_secs(60);
    while tries(&seen) < 3 && Instant::now() < end {
        seen.extend(mixer.tick());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(tries(&seen) >= 3, "it keeps trying: {:?}", mixer.status);
    assert!(matches!(mixer.status, Status::Refused | Status::Connecting), "{:?}", mixer.status);
    assert!(!mixer.holds());
    assert!(
        !seen.iter().any(|heard| matches!(heard, Heard::Status { status: Status::Connected | Status::Reading, .. }))
    );
    assert_eq!(mixer.values()["mixer"]["connected"], serde_json::json!(false));
    while mixer.status != Status::Refused {
        assert!(Instant::now() < end, "{:?}", mixer.status);
        seen.extend(mixer.tick());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(mixer.values()["mixer"]["status"], serde_json::json!("refused"));
    let reply = command(&mut mixer, &["mixer".to_owned()]).expect("status");
    assert!(reply.text.contains("refused the connection") && reply.text.contains("Companion"), "{}", reply.text);
}

#[test]
fn a_connection_closed_at_once_is_taken_by_another_program() {
    let fake = Fake::start(Mode::CloseAtOnce);
    let mut mixer = mixer();
    mixer.connect(Some(&fake.typed())).expect("connect");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.status == Status::Taken));
    assert!(soon(|| fake.desk().connections >= 3), "it keeps trying");
    seen.extend(mixer.tick());
    assert!(!seen.iter().any(|heard| matches!(heard, Heard::Status { status: Status::Connected, .. })));
    assert!(Status::Taken.english().contains("another program holds"));
    // Freed (Companion lets go), it connects and reads.
    fake.desk().mode = Mode::Answer;
    assert!(until(&mut mixer, &mut seen, Connection::holds));
}

#[test]
fn a_connection_never_answered_is_not_connected() {
    let fake = Fake::start(Mode::Silent);
    let mut mixer = mixer();
    mixer.settings.allow.mutes = true;
    mixer.connect(Some(&fake.typed())).expect("connect");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.status == Status::Silent));
    assert_eq!(
        mixer.act(Action::Mute { strip: ch(1), on: true }, Origin::Person),
        Err(Refused::NotConnected(Status::Silent))
    );
    assert!(!seen.iter().any(|heard| matches!(heard, Heard::Status { status: Status::Connected, .. })));
    assert!(fake.changes().is_empty());
}

#[test]
fn nothing_is_sent_again_after_a_reconnect() {
    let fake = Fake::start(Mode::Answer);
    let (mut mixer, _) = connected(&fake);
    let read = fake.desk().heard.len();
    // The line drops, and the worker connects again and reads the desk again, while the window
    // hasn't looked yet: it still thinks the first connection is up.
    fake.desk().kick = true;
    assert!(soon(|| {
        let desk = fake.desk();
        desk.connections == 2 && desk.heard.len() >= read + 64
    }));
    std::thread::sleep(Duration::from_millis(20));
    // A step asked for on the first connection...
    assert!(mixer.act(Action::Mute { strip: ch(1), on: true }, Origin::Person).is_ok());
    let mut seen = Vec::new();
    // ...is dropped and said, never sent on the second.
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.said.iter().any(|said| matches!(said, Said::Dropped(_)))));
    std::thread::sleep(Duration::from_millis(50));
    assert!(fake.changes().is_empty(), "{:?}", fake.changes());
    // A step asked for on the second goes.
    assert!(until(&mut mixer, &mut seen, Connection::holds));
    assert!(mixer.act(Action::Mute { strip: ch(1), on: true }, Origin::Person).is_ok());
    assert!(soon(|| fake.changes() == vec![set(0x00, 0x00, true)]));
}

#[test]
fn a_lost_connection_refuses_steps_rather_than_keeping_them() {
    let fake = Fake::start(Mode::Answer);
    let (mut mixer, mut seen) = connected(&fake);
    fake.desk().mode = Mode::CloseAtOnce;
    fake.desk().kick = true;
    assert!(until(&mut mixer, &mut seen, |mixer| !mixer.holds()));
    let step = Action::Mute { strip: ch(1), on: true };
    assert!(matches!(mixer.act(step, Origin::Person), Err(Refused::NotConnected(_))));
    fake.desk().mode = Mode::Answer;
    assert!(until(&mut mixer, &mut seen, Connection::holds));
    std::thread::sleep(Duration::from_millis(50));
    assert!(fake.changes().is_empty(), "the refused step was never kept to send later");
}

#[test]
fn the_follow_rule_against_the_desk() {
    let fake = Fake::start(Mode::Answer);
    let (mut mixer, mut seen) = connected(&fake);
    let mic = |n| Channel::new(ch(n)).expect("channel");
    mixer.settings.follow = vec![
        Row::program(1, &[mic(1)], &[mic(2), mic(3)]),
        Row::program(2, &[mic(2)], &[mic(1), mic(3)]),
        Row::program(3, &[mic(3)], &[mic(1), mic(2)]),
    ];
    // Off until mixer automations are on.
    assert!(mixer.follow(2).expect("room").iter().all(|(_, result)| *result == Err(Refused::NotArmed)));
    mixer.arm(true);
    assert!(mixer.follow(2).expect("room").iter().all(|(_, result)| result.is_ok()));
    assert!(soon(|| fake.changes().len() == 3));
    assert_eq!(fake.changes(), vec![set(0x00, 0x01, false), set(0x00, 0x00, true), set(0x00, 0x02, true)]);
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.state.muted(ch(2)) == Some(false)));
    assert!(mixer.follow(4).expect("room").is_empty(), "the wide shot changes nothing");
}

#[test]
fn the_guards_against_the_desk() {
    let fake = Fake::start(Mode::Answer);
    fake.set(0x00, 0x00, 0x00, 0x01); // ch1 muted
    let (mut mixer, _) = connected(&fake);
    mixer.settings.allow.scenes = true;
    mixer.arm(true);
    let auto = Origin::Automation { because: None };
    assert_eq!(mixer.act(Action::ToggleMute(ch(1)), auto), Err(Refused::NotExplicit));
    assert_eq!(mixer.act(Action::Scene(3), auto), Err(Refused::SceneByItself));
    assert_eq!(mixer.act(Action::Mute { strip: Strip::Main, on: false }, auto), Err(Refused::MainLr));
    // Levels are switched off.
    assert!(matches!(
        mixer.act(Action::Level { fader: Fader::of(ch(1)), to: super::LevelTo::Db(-5.0) }, Origin::Person),
        Err(Refused::SwitchedOff(_))
    ));
    // A person's toggle is sent as the explicit opposite of what was read.
    assert_eq!(mixer.act(Action::ToggleMute(ch(1)), Origin::Person), Ok(Action::Mute { strip: ch(1), on: false }));
    // A person's scene, with its switch on.
    assert_eq!(mixer.act(Action::Scene(3), Origin::Person), Ok(Action::Scene(3)));
    assert!(soon(|| fake.changes().len() == 2));
    assert_eq!(fake.changes(), vec![set(0x00, 0x00, false), fake::Heard::Scene { program: 2 }]);
    assert!(
        !fake.desk().heard.iter().any(|heard| matches!(heard, fake::Heard::Up { .. } | fake::Heard::Down { .. })),
        "no toggle ever reached the desk"
    );
}

/// "Up" pressed again and again stops at the ceiling: each press is a level the desk is sent and
/// asked for again, counted from the one before it, however fast they come.
#[test]
fn steps_up_never_pass_the_ceiling() {
    let fake = Fake::start(Mode::Answer);
    let raw = super::cq::level_value(-3.0);
    fake.set(0x40, 0x00, (raw >> 7) as u8, (raw & 0x7F) as u8);
    let (mut mixer, mut seen) = connected(&fake);
    mixer.settings.allow.levels = true;
    let fader = Fader::of(ch(1));
    let up = Action::Level { fader, to: super::LevelTo::Up };
    let sent: Vec<_> = (0..20).map(|_| mixer.act(up, Origin::Person)).collect();
    let at = |db| Ok(Action::Level { fader, to: super::LevelTo::Db(db) });
    assert_eq!(sent[..3], [at(-2.0), at(-1.0), at(0.0)]);
    assert!(sent[3..].iter().all(|step| *step == Err(Refused::Ceiling { db: 0.0 })), "{sent:?}");
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.state.level(fader) == Some(0.0)));
    assert!(soon(|| fake.changes().len() == 3));
    assert!(fake.changes().iter().all(|heard| matches!(heard, fake::Heard::Set { msb: 0x40, lsb: 0x00, .. })));
    // The engineer's own move is what the next press counts from.
    let raw = super::cq::level_value(-20.0);
    fake.change(0x40, 0x00, (raw >> 7) as u8, (raw & 0x7F) as u8);
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.state.level(fader) == Some(-20.0)));
    assert_eq!(mixer.act(up, Origin::Person), at(-19.0));
}

/// A scene brings its own mutes, and the desk says none of them: they are read again, so that
/// what is shown, and what a toggle turns round, is what the desk has.
#[test]
fn after_a_scene_the_mutes_are_read_again() {
    let fake = Fake::start(Mode::Answer);
    fake.set(0x00, 0x00, 0x00, 0x01); // ch1 muted
    fake.desk().scenes.insert(2, vec![((0x00, 0x00), (0x00, 0x00)), ((0x00, 0x01), (0x00, 0x01))]);
    let (mut mixer, mut seen) = connected(&fake);
    mixer.settings.allow.scenes = true;
    mixer.settings.allow.levels = true;
    assert_eq!((mixer.muted(ch(1)), mixer.muted(ch(2))), (Some(true), Some(false)));
    mixer.act(Action::Mute { strip: ch(3), on: true }, Origin::Person).expect("a mute just before it");
    mixer.act(Action::Scene(3), Origin::Person).expect("the scene");
    // Until they are read, a toggle could only turn round what was before the scene.
    assert_eq!(mixer.act(Action::ToggleMute(ch(1)), Origin::Person), Err(Refused::AfterScene));
    assert_eq!(
        mixer.act(Action::Level { fader: Fader::of(ch(1)), to: super::LevelTo::Up }, Origin::Person),
        Err(Refused::AfterScene)
    );
    assert!(
        until(&mut mixer, &mut seen, |mixer| (mixer.muted(ch(1)), mixer.muted(ch(2))) == (Some(false), Some(true))),
        "as the scene has them: {:?}",
        (mixer.muted(ch(1)), mixer.muted(ch(2)))
    );
    assert_eq!(
        fake.changes(),
        vec![set(0x00, 0x02, true), fake::Heard::Scene { program: 2 }],
        "only asked, nothing sent back"
    );
    assert_eq!(
        mixer.act(Action::ToggleMute(ch(1)), Origin::Person),
        Ok(Action::Mute { strip: ch(1), on: true }),
        "a toggle turns round what the desk has"
    );
}

/// A desk slow to take a scene answers the first reading with the level from before it: no step
/// counts from that, as "down" from -3 dB would throw a fader the scene put at -20 up to -4. Once
/// it was read the second time, steps go again. A soft key may do what a scene does.
#[test]
fn no_step_counts_from_a_level_read_before_the_desk_has_taken_a_scene() {
    // Long enough between the two readings for a slow computer to look in between.
    const APART: &[Duration] = &[Duration::from_millis(100), Duration::from_secs(2)];
    let low = super::cq::level_value(-20.0);
    let brings = vec![((0x40, 0x00), ((low >> 7) as u8, (low & 0x7F) as u8))];
    for by in [Action::Scene(3), Action::SoftKey { key: 1, press: super::Key::Tap }] {
        let fake = Fake::start(Mode::Answer);
        let raw = super::cq::level_value(-3.0);
        fake.set(0x40, 0x00, (raw >> 7) as u8, (raw & 0x7F) as u8);
        fake.desk().slow_scenes = true;
        fake.desk().scenes.insert(2, brings.clone());
        fake.desk().soft_keys.insert(0x30, brings.clone());
        let mut mixer = Connection::with(None, Timing { scene: APART, ..quick() });
        let mut seen = Vec::new();
        mixer.connect(Some(&fake.typed())).expect("connect");
        assert!(until(&mut mixer, &mut seen, Connection::holds), "{:?}", mixer.status);
        (mixer.settings.allow.scenes, mixer.settings.allow.soft_keys) = (true, true);
        mixer.settings.allow.levels = true;
        let fader = Fader::of(ch(1));
        let step = |to| Action::Level { fader, to };
        let (up, down) = (step(super::LevelTo::Up), step(super::LevelTo::Down));
        let read = mixer.desk_word(Param::Level(fader)).0;
        mixer.act(by, Origin::Person).expect("sent");
        let neither = |mixer: &mut Connection, when: &str| {
            for step in [up, down] {
                assert_eq!(mixer.act(step, Origin::Person), Err(Refused::AfterScene), "{by:?}, {when}");
            }
        };
        neither(&mut mixer, "at once");
        assert!(until(&mut mixer, &mut seen, |mixer| mixer.desk_word(Param::Level(fader)).0 > read), "{by:?}");
        assert_eq!(mixer.level(fader), Some(-3.0), "{by:?}: read as it was before");
        neither(&mut mixer, "read once");
        assert!(until(&mut mixer, &mut seen, |mixer| mixer.settled(fader)), "{by:?}: read again");
        assert_eq!(mixer.level(fader), Some(-20.0), "{by:?}");
        assert_eq!(mixer.act(down, Origin::Person), Ok(step(super::LevelTo::Db(-21.0))), "{by:?}");
        assert!(soon(|| fake.changes().iter().any(|heard| matches!(heard, fake::Heard::Set { .. }))));
        let sets = fake.changes().iter().filter(|heard| matches!(heard, fake::Heard::Set { .. })).count();
        assert_eq!(sets, 1, "{by:?}: {:?}", fake.changes());
    }
}

/// The pretend desk's two bytes for a level.
fn level_bytes(db: f32) -> (u8, u8) {
    let raw = super::cq::level_value(db);
    ((raw >> 7) as u8, (raw & 0x7F) as u8)
}

/// A channel's level to an output isn't asked for on connecting. Once it is known, it is asked for
/// again after a scene like the rest, so that steps on it go again a few seconds later.
#[test]
fn after_a_scene_a_level_to_an_output_is_read_again_too() {
    let fake = Fake::start(Mode::Answer);
    let send = (0x40, 0x44); // ch1 to out1
    fake.desk().slow_scenes = true;
    fake.desk().scenes.insert(2, vec![(send, level_bytes(-20.0))]);
    let (mut mixer, mut seen) = connected(&fake);
    (mixer.settings.allow.scenes, mixer.settings.allow.levels) = (true, true);
    let fader = Fader::Send { from: ch(1), to: super::Bus::Out(1) };
    let down = Action::Level { fader, to: super::LevelTo::Down };
    let (coarse, fine) = level_bytes(-3.0);
    fake.change(send.0, send.1, coarse, fine);
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.settled(fader)), "moved at the desk: known");
    mixer.act(Action::Scene(3), Origin::Person).expect("the scene");
    assert_eq!(mixer.act(down, Origin::Person), Err(Refused::AfterScene));
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.settled(fader)), "read again");
    assert_eq!(mixer.level(fader), Some(-20.0));
    assert_eq!(
        mixer.act(down, Origin::Person),
        Ok(Action::Level { fader, to: super::LevelTo::Db(-21.0) }),
        "from what the scene left"
    );
}

/// A level the desk says for the first time just after a scene is in doubt like the others: one it
/// didn't answer for as the connection opened, and one to an output moved at the desk meanwhile,
/// which is asked for again though it isn't on connecting.
#[test]
fn a_level_first_heard_just_after_a_scene_waits_for_the_second_reading() {
    // Room for the reading on connecting before the first, and between the two for a slow computer.
    const APART: &[Duration] = &[Duration::from_secs(1), Duration::from_secs(3)];
    let fake = Fake::start(Mode::Answer);
    let (main, send) = ((0x40, 0x00), (0x40, 0x44)); // ch1 to the main mix, and to out1
    let (coarse, fine) = level_bytes(-3.0);
    fake.set(main.0, main.1, coarse, fine);
    {
        let mut desk = fake.desk();
        desk.slow_scenes = true;
        desk.scenes.insert(2, vec![(main, level_bytes(-20.0))]);
        desk.never_answers = vec![main];
    }
    let mut mixer = Connection::with(None, Timing { answer: Duration::from_millis(100), scene: APART, ..quick() });
    (mixer.settings.allow.scenes, mixer.settings.allow.levels) = (true, true);
    let mut seen = Vec::new();
    mixer.connect(Some(&fake.typed())).expect("connect");
    assert!(until(&mut mixer, &mut seen, Connection::holds), "{:?}", mixer.status);
    let to_main = Fader::of(ch(1));
    let to_out = Fader::Send { from: ch(1), to: super::Bus::Out(1) };
    assert_eq!((mixer.level(to_main), mixer.level(to_out)), (None, None), "not heard on connecting");
    mixer.act(Action::Scene(3), Origin::Person).expect("the scene");
    fake.desk().never_answers.clear();
    fake.change(send.0, send.1, coarse, fine);
    let down = |fader| Action::Level { fader, to: super::LevelTo::Down };
    for fader in [to_out, to_main] {
        assert!(until(&mut mixer, &mut seen, |mixer| mixer.level(fader) == Some(-3.0)), "{fader:?}: heard");
        assert_eq!(mixer.act(down(fader), Origin::Person), Err(Refused::AfterScene), "{fader:?}");
    }
    for (fader, db) in [(to_main, -21.0), (to_out, -4.0)] {
        assert!(until(&mut mixer, &mut seen, |mixer| mixer.settled(fader)), "{fader:?}: read again");
        let sent = Action::Level { fader, to: super::LevelTo::Db(db) };
        assert_eq!(mixer.act(down(fader), Origin::Person), Ok(sent), "{fader:?}");
    }
}

/// The desk held up just after a scene: its answer to the first reading, from before the scene,
/// comes only once the level could be settled, after the get was given up on, whether or not the
/// second reading was asked for by then. It settles nothing: no step counts from it.
#[test]
fn an_answer_from_before_a_scene_that_comes_very_late_settles_nothing() {
    const APART: &[Duration] = &[Duration::from_millis(200), Duration::from_millis(1500)];
    for held_up in [Duration::from_millis(2000), Duration::from_millis(1400)] {
        let fake = Fake::start(Mode::Answer);
        let main = (0x40, 0x00);
        let (coarse, fine) = level_bytes(-3.0);
        fake.set(main.0, main.1, coarse, fine);
        fake.desk().slow_scenes = true;
        fake.desk().scenes.insert(2, vec![(main, level_bytes(-20.0))]);
        // Given up on after 400 ms.
        let mut mixer = Connection::with(None, Timing { answer: Duration::from_millis(100), scene: APART, ..quick() });
        (mixer.settings.allow.scenes, mixer.settings.allow.levels) = (true, true);
        let mut seen = Vec::new();
        mixer.connect(Some(&fake.typed())).expect("connect");
        assert!(until(&mut mixer, &mut seen, Connection::read_through), "{:?}", mixer.status);
        let fader = Fader::of(ch(1));
        let down = Action::Level { fader, to: super::LevelTo::Down };
        fake.desk().late = vec![(main, held_up)];
        let read = mixer.desk_word(Param::Level(fader)).0;
        mixer.act(Action::Scene(3), Origin::Person).expect("the scene");
        assert!(until(&mut mixer, &mut seen, |mixer| mixer.desk_word(Param::Level(fader)).0 > read), "{held_up:?}");
        assert_eq!(mixer.level(fader), Some(-3.0), "{held_up:?}: from before the scene");
        assert_eq!(mixer.act(down, Origin::Person), Err(Refused::AfterScene), "{held_up:?}");
        assert!(until(&mut mixer, &mut seen, |mixer| mixer.settled(fader)), "{held_up:?}");
        assert_eq!(mixer.level(fader), Some(-20.0), "{held_up:?}");
        let sent = Action::Level { fader, to: super::LevelTo::Db(-21.0) };
        assert_eq!(mixer.act(down, Origin::Person), Ok(sent), "{held_up:?}");
    }
}

/// A slow desk isn't taken for the engineer: its answer to a reading after a scene comes after the
/// get was given up on, with the mute it had, and the rules still move that mic. A mute changed at
/// the desk is still the engineer's, and left alone.
#[test]
fn a_slow_desks_answer_is_not_the_engineers_hand() {
    const APART: &[Duration] = &[Duration::from_millis(200), Duration::from_millis(400)];
    let fake = Fake::start(Mode::Answer);
    let mic = (0x00, 0x00); // ch1's mute
    fake.set(mic.0, mic.1, 0x00, 0x01);
    // Given up on after 400 ms.
    let mut mixer = Connection::with(None, Timing { answer: Duration::from_millis(100), scene: APART, ..quick() });
    (mixer.settings.allow.scenes, mixer.settings.allow.mutes) = (true, true);
    let mut seen = Vec::new();
    mixer.connect(Some(&fake.typed())).expect("connect");
    assert!(until(&mut mixer, &mut seen, Connection::read_through), "{:?}", mixer.status);
    mixer.arm(true);
    fake.desk().late = vec![(mic, Duration::from_millis(1200))];
    let read = mixer.desk_word(Param::Mute(ch(1))).0;
    mixer.act(Action::Scene(3), Origin::Person).expect("the scene");
    // Both readings' answers.
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.desk_word(Param::Mute(ch(1))).0 >= read + 2));
    let by_rule = |mixer: &mut Connection, n: u8, on: bool| {
        mixer.act(Action::Mute { strip: ch(n), on }, Origin::Automation { because: None }).map(|_| ())
    };
    assert_eq!(by_rule(&mut mixer, 1, false), Ok(()), "nobody touched it");
    fake.change(0x00, 0x01, 0x00, 0x01);
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.muted(ch(2)) == Some(true)));
    assert!(matches!(by_rule(&mut mixer, 2, false), Err(Refused::DeskWins { .. })), "the engineer's");
}

/// A slow desk's scene: the first reading is from before it, the second brings its mutes. They are
/// the scene's, not the engineer's, so a camera's rule still moves those mics.
#[test]
fn a_slow_scenes_own_mutes_are_no_hand() {
    let fake = Fake::start(Mode::Answer);
    let mic = |n: u8| (0x00, n - 1);
    fake.set(0x00, 0x00, 0x00, 0x01); // ch1 muted, ch2 open
    fake.desk().slow_scenes = true;
    fake.desk().scenes.insert(2, vec![(mic(1), (0x00, 0x00)), (mic(2), (0x00, 0x01))]);
    // Never given up on, however slow the computer is.
    let mut mixer = Connection::with(None, Timing { answer: Duration::from_secs(5), ..quick() });
    (mixer.settings.allow.scenes, mixer.settings.allow.mutes) = (true, true);
    let mut seen = Vec::new();
    mixer.connect(Some(&fake.typed())).expect("connect");
    let all_read = |fake: &Fake| fake.desk().heard.len() == 3 * 64;
    assert!(until(&mut mixer, &mut seen, |mixer| all_read(&fake) && mixer.read_through()), "{:?}", mixer.status);
    mixer.arm(true);
    seen.clear();
    mixer.act(Action::Scene(3), Origin::Person).expect("the scene");
    let brought = |mixer: &Connection| mixer.muted(ch(1)) == Some(false) && mixer.muted(ch(2)) == Some(true);
    assert!(until(&mut mixer, &mut seen, brought), "what the scene brings");
    let old = Heard::Value { param: Param::Mute(ch(1)), raw: 1, value: Value::Mute(true), by: By::Answer };
    assert!(seen.contains(&old), "read once as it was before: {seen:?}");
    for step in [Action::Mute { strip: ch(1), on: true }, Action::Mute { strip: ch(2), on: false }] {
        assert_eq!(mixer.act(step, Origin::Automation { because: None }), Ok(step));
    }
}

/// A mic the desk didn't answer for in time on connecting, and does since: once it has said the same
/// twice, a slow scene's mute of it is the scene's like any other's.
#[test]
fn a_mic_only_answered_for_late_on_connecting_is_no_hand_after_a_slow_scene() {
    // A reading every second, for longer than any computer takes to connect: they are counted from when the
    // connection was opened, and those due by the time the desk has been read all go before the mic answers.
    const APART: &[Duration] = &{
        let mut every = [Duration::ZERO; 30];
        let mut at = 0;
        while at < every.len() {
            every[at] = Duration::from_secs(at as u64 + 1);
            at += 1;
        }
        every
    };
    let fake = Fake::start(Mode::Answer);
    let mic = (0x00, 0x01); // ch2's mute
    fake.set(mic.0, mic.1, 0x00, 0x01);
    {
        let mut desk = fake.desk();
        desk.never_answers = vec![mic];
        desk.slow_scenes = true;
        desk.scenes.insert(2, vec![(mic, (0x00, 0x00))]);
    }
    let mut mixer = Connection::with(None, Timing { answer: Duration::from_secs(1), scene: APART, ..quick() });
    (mixer.settings.allow.scenes, mixer.settings.allow.mutes) = (true, true);
    // Its first answer may be a hand: over by the time the scene is read.
    mixer.settings.desk_wins_seconds = 2;
    let mut seen = Vec::new();
    mixer.connect(Some(&fake.typed())).expect("connect");
    assert!(until(&mut mixer, &mut seen, Connection::holds), "{:?}", mixer.status);
    mixer.arm(true);
    assert_eq!(mixer.muted(ch(2)), None, "not answered for");
    fake.desk().never_answers.clear();
    let twice = |mixer: &Connection| mixer.desk_word(Param::Mute(ch(2))).0 >= 2;
    assert!(until(&mut mixer, &mut seen, twice), "said twice");
    assert_eq!(mixer.muted(ch(2)), Some(true), "the same");
    mixer.act(Action::Scene(3), Origin::Person).expect("the scene");
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.muted(ch(2)) == Some(false)), "what the scene brings");
    let shut = Action::Mute { strip: ch(2), on: true };
    assert_eq!(mixer.act(shut, Origin::Automation { because: None }), Ok(shut));
}

/// The engineer opens a mic the desk does answer for, slowly, while its mute is being asked for: what
/// he did is taken for the answer, and the answer itself, coming after it, for his hand. He wins.
#[test]
fn a_hand_on_a_mic_answered_for_slowly_wins_once_the_answer_is_there() {
    // One reading after a scene, so one get.
    const ONCE: &[Duration] = &[Duration::from_millis(100)];
    let fake = Fake::start(Mode::Answer);
    let mic = (0x00, 0x00); // ch1's mute
    fake.set(mic.0, mic.1, 0x00, 0x01);
    // Never given up on.
    let mut mixer = Connection::with(None, Timing { answer: Duration::from_secs(5), scene: ONCE, ..quick() });
    (mixer.settings.allow.scenes, mixer.settings.allow.mutes) = (true, true);
    let mut seen = Vec::new();
    mixer.connect(Some(&fake.typed())).expect("connect");
    assert!(until(&mut mixer, &mut seen, Connection::read_through), "{:?}", mixer.status);
    mixer.arm(true);
    // The pretend desk answers with what it has when it is asked, so it has the hand's by then.
    fake.set(mic.0, mic.1, 0x00, 0x00);
    fake.desk().late = vec![(mic, Duration::from_millis(800))];
    let get = fake::Heard::Get { msb: mic.0, lsb: mic.1 };
    let gets = || fake.desk().heard.iter().filter(|heard| **heard == get).count();
    let (asked, read) = (gets(), mixer.desk_word(Param::Mute(ch(1))).0);
    mixer.act(Action::Scene(3), Origin::Person).expect("the scene");
    assert!(soon(|| gets() > asked), "asked for");
    fake.change(mic.0, mic.1, 0x00, 0x00);
    let both = |mixer: &Connection| mixer.desk_word(Param::Mute(ch(1))).0 >= read + 2;
    assert!(until(&mut mixer, &mut seen, both), "the hand, and the answer");
    assert_eq!(mixer.muted(ch(1)), Some(false));
    let shut = mixer.act(Action::Mute { strip: ch(1), on: true }, Origin::Automation { because: None });
    assert!(matches!(shut, Err(Refused::DeskWins { .. })), "{shut:?}");
}

/// The engineer opens a mic while its mute is just being asked for, and the desk doesn't answer that
/// (it never does for some): what he did looks like the answer, and a rule still leaves his mic alone.
#[test]
fn a_hand_on_a_mic_just_being_asked_for_wins() {
    let fake = Fake::start(Mode::Answer);
    let mic = (0x00, 0x01); // ch2's mute
    fake.set(mic.0, mic.1, 0x00, 0x01);
    fake.desk().never_answers = vec![mic];
    let mut mixer = mixer();
    mixer.settings.allow.mutes = true;
    let mut seen = Vec::new();
    mixer.connect(Some(&fake.typed())).expect("connect");
    assert!(until(&mut mixer, &mut seen, Connection::holds), "{:?}", mixer.status);
    mixer.arm(true);
    // On connecting, and again since: that one is still open.
    let get = fake::Heard::Get { msb: mic.0, lsb: mic.1 };
    assert!(soon(|| fake.desk().heard.iter().filter(|heard| **heard == get).count() >= 2), "asked for again");
    fake.change(mic.0, mic.1, 0x00, 0x00);
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.muted(ch(2)) == Some(false)), "opened by hand");
    let shut = mixer.act(Action::Mute { strip: ch(2), on: true }, Origin::Automation { because: None });
    assert!(matches!(shut, Err(Refused::DeskWins { .. })), "{shut:?}");
    assert_eq!(fake.changes(), vec![], "nothing is sent");
}

/// The engineer opens a mic while the desk is still being read, after it was read as muted: his, though
/// nothing is known from before to tell it by.
#[test]
fn a_mic_opened_by_hand_while_the_desk_is_being_read_stays_open() {
    let fake = Fake::start(Mode::Answer);
    fake.set(0x00, 0x00, 0x00, 0x01); // ch1 muted
    // More than a second to read them all.
    let mut mixer = Connection::with(None, Timing { pace: Duration::from_millis(20), ..quick() });
    mixer.settings.allow.mutes = true;
    let mut seen = Vec::new();
    mixer.connect(Some(&fake.typed())).expect("connect");
    assert!(soon(|| fake.desk().heard.len() >= 3), "ch1 is read, and others after it");
    fake.change(0x00, 0x00, 0x00, 0x00);
    assert!(until(&mut mixer, &mut seen, Connection::holds), "{:?}", mixer.status);
    mixer.arm(true);
    assert_eq!(mixer.muted(ch(1)), Some(false), "as it was left");
    let shut = mixer.act(Action::Mute { strip: ch(1), on: true }, Origin::Automation { because: None });
    assert!(matches!(shut, Err(Refused::DeskWins { .. })), "{shut:?}");
    assert_eq!(fake.changes(), vec![], "nothing is sent");
}

/// A rule shuts a mic the desk never answers for, and the engineer opens it again at once, while the
/// mute is being read back: that isn't the desk being slow to take the mute, and he wins.
#[test]
fn a_mic_opened_again_while_its_mute_is_read_back_stays_open() {
    let fake = Fake::start(Mode::Answer);
    let mic = (0x00, 0x01); // ch2's mute
    fake.desk().never_answers = vec![mic];
    // Nothing asked for again after connecting: the only get open is the read-back's.
    let mut mixer = Connection::with(None, Timing { scene: &[], ..quick() });
    mixer.settings.allow.mutes = true;
    let mut seen = Vec::new();
    mixer.connect(Some(&fake.typed())).expect("connect");
    assert!(until(&mut mixer, &mut seen, Connection::holds), "{:?}", mixer.status);
    mixer.arm(true);
    let shut = |mixer: &mut Connection| {
        mixer.act(Action::Mute { strip: ch(2), on: true }, Origin::Automation { because: None }).map(|_| ())
    };
    assert_eq!(shut(&mut mixer), Ok(()), "nobody touched it");
    let get = fake::Heard::Get { msb: mic.0, lsb: mic.1 };
    assert!(soon(|| fake.desk().heard.iter().filter(|heard| **heard == get).count() >= 2), "read back");
    fake.change(mic.0, mic.1, 0x00, 0x00);
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.muted(ch(2)) == Some(false)), "opened by hand");
    assert!(matches!(shut(&mut mixer), Err(Refused::DeskWins { .. })), "the engineer's");
    assert_eq!(fake.changes(), vec![set(mic.0, mic.1, true)], "the rule's first mute only");
}

/// A connection opened just after a scene, whichever way: the line dropped, the desk was let go and
/// taken again by hand, or the app was started again (which knows of no scene, as when one was
/// recalled at the desk while nobody was connected). What is read may still be from before it, so
/// it is read again, and no step or toggle counts from it until then.
#[test]
fn a_connection_opened_just_after_a_scene_is_read_again_before_a_step_counts() {
    const APART: &[Duration] = &[Duration::from_secs(1), Duration::from_secs(2)];
    let (high, low) = (super::cq::level_value(-3.0), super::cq::level_value(-20.0));
    // What connecting reads: 30 mutes and 34 levels.
    const READ: usize = 64;
    let open = |fake: &Fake| {
        let mut mixer = Connection::with(None, Timing { scene: APART, ..quick() });
        mixer.settings.allow = super::Allow { mutes: true, levels: true, scenes: true, ..Default::default() };
        mixer.connect(Some(&fake.typed())).expect("connect");
        mixer
    };
    for way in ["the line dropped", "by hand", "started again"] {
        let fake = Fake::start(Mode::Answer);
        fake.set(0x40, 0x00, (high >> 7) as u8, (high & 0x7F) as u8);
        fake.desk().slow_scenes = true;
        // What is asked for again isn't answered until the steps were tried, however long that takes: the
        // second time the desk has the scene's level.
        fake.desk().answers = Some(READ);
        fake.desk().scenes.insert(2, vec![((0x40, 0x00), ((low >> 7) as u8, (low & 0x7F) as u8))]);
        let mut mixer = open(&fake);
        let mut seen = Vec::new();
        assert!(until(&mut mixer, &mut seen, Connection::holds), "{way}: {:?}", mixer.status);
        mixer.act(Action::Scene(3), Origin::Person).expect("sent");
        assert!(soon(|| !fake.changes().is_empty()));
        match way {
            "the line dropped" => {
                fake.desk().kick = true;
                // (The next look finds the line lost, however quickly there is another.)
                assert!(soon(|| fake.desk().connections == 2));
            }
            "by hand" => {
                mixer.disconnect();
                mixer.connect(None).expect("the address kept");
            }
            _ => {
                drop(mixer);
                mixer = open(&fake);
            }
        }
        assert!(until(&mut mixer, &mut seen, Connection::holds), "{way}: {:?}", mixer.status);
        let fader = Fader::of(ch(1));
        let step = |to| Action::Level { fader, to };
        assert_eq!(mixer.level(fader), Some(-3.0), "{way}: read as it was before the scene");
        for action in [step(super::LevelTo::Up), step(super::LevelTo::Down), Action::ToggleMute(ch(1))] {
            assert_eq!(mixer.act(action, Origin::Person), Err(Refused::AfterScene), "{way}: {action:?}");
        }
        fake.desk().answers = None;
        assert!(until(&mut mixer, &mut seen, |mixer| mixer.settled(fader)), "{way}");
        assert_eq!(mixer.act(step(super::LevelTo::Down), Origin::Person), Ok(step(super::LevelTo::Db(-21.0))), "{way}");
        assert!(mixer.act(Action::ToggleMute(ch(1)), Origin::Person).is_ok(), "{way}");
    }
}

/// A step that waited too long is dropped, and the desk is asked what it has: a step up counts
/// from that, not from the level never sent.
#[test]
fn a_step_dropped_is_not_what_the_next_one_counts_from() {
    let fake = Fake::start(Mode::Answer);
    let raw = super::cq::level_value(-20.0);
    fake.set(0x40, 0x00, (raw >> 7) as u8, (raw & 0x7F) as u8);
    let (mut mixer, mut seen) = connected(&fake);
    mixer.settings.allow.levels = true;
    let fader = Fader::of(ch(1));
    let step = |to| Action::Level { fader, to };
    let long_ago = Instant::now().checked_sub(Duration::from_secs(5)).expect("a computer on for five seconds");
    mixer.act_at(step(super::LevelTo::Db(-6.0)), Origin::Person, long_ago).expect("handed over");
    let dropped = |mixer: &Connection| mixer.said.contains(&Said::Dropped(1));
    assert!(until(&mut mixer, &mut seen, |mixer| dropped(mixer) && mixer.settled(fader)));
    assert_eq!(mixer.level(fader), Some(-20.0));
    assert_eq!(mixer.act(step(super::LevelTo::Up), Origin::Person), Ok(step(super::LevelTo::Db(-19.0))));
    assert!(soon(|| fake.changes().len() == 1), "{:?}", fake.changes());
}

/// A level set exactly just after a scene goes, and once it is read back the steps count from it.
#[test]
fn an_exact_level_just_after_a_scene_goes_and_steps_follow_once_it_is_read() {
    let fake = Fake::start(Mode::Answer);
    let (mut mixer, mut seen) = connected(&fake);
    (mixer.settings.allow.scenes, mixer.settings.allow.levels) = (true, true);
    let fader = Fader::of(ch(1));
    let step = |to| Action::Level { fader, to };
    mixer.act(Action::Scene(3), Origin::Person).expect("the scene");
    mixer.act(step(super::LevelTo::Db(-20.0)), Origin::Person).expect("an exact level");
    assert_eq!(mixer.act(step(super::LevelTo::Down), Origin::Person), Err(Refused::AfterScene));
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.settled(fader)));
    assert_eq!(mixer.act(step(super::LevelTo::Down), Origin::Person), Ok(step(super::LevelTo::Db(-21.0))));
}

#[test]
fn the_rate_limit_refuses_a_flood() {
    let fake = Fake::start(Mode::Answer);
    let (mut mixer, _) = connected(&fake);
    let now = Instant::now();
    for n in 1..=16 {
        assert!(mixer.act_at(Action::Mute { strip: ch(n), on: true }, Origin::Person, now).is_ok(), "{n}");
    }
    let one_more = Action::Mute { strip: Strip::Usb, on: true };
    assert_eq!(mixer.act_at(one_more, Origin::Person, now), Err(Refused::TooMany));
    assert!(mixer.act_at(one_more, Origin::Person, now + Duration::from_millis(200)).is_ok());
    assert!(soon(|| fake.changes().len() == 17));
}

#[test]
fn the_commands() {
    let fake = Fake::start(Mode::Answer);
    let mut mixer = mixer();
    assert!(command(&mut mixer, &words("mixer connect")).is_err(), "which mixer?");
    assert!(command(&mut mixer, &words("mixer connect 8.8.8.8")).is_err(), "only the studio's network");
    command(&mut mixer, &words(&format!("mixer connect {}", fake.typed()))).expect("connect");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, Connection::holds));
    let refused = command(&mut mixer, &words("mixer mute ch1")).expect_err("mutes are off");
    assert!(refused.contains("sp mixer allow mutes on"), "{refused}");
    command(&mut mixer, &words("mixer allow mutes on")).expect("allow");
    command(&mut mixer, &words("mixer name ch1 Pastor Mic")).expect("name");
    let reply = command(&mut mixer, &words("mixer mute pastor mic")).expect_err("a name with a space is one word only");
    assert!(reply.contains("No such channel: pastor"), "{reply}");
    let reply = command(&mut mixer, &words("mixer mute ch1")).expect("mute");
    assert_eq!(reply.text, "Sent the mute for ch1 (Pastor Mic); the mixer hasn't confirmed it.");
    command(&mut mixer, &words("mixer unmute ch2")).expect("unmute");
    assert!(command(&mut mixer, &words("mixer scene 3")).is_err(), "a scene needs --yes, and its switch");
    assert!(command(&mut mixer, &words("mixer scene 3 --yes")).expect_err("switched off").contains("allow scenes on"));
    assert!(command(&mut mixer, &words("mixer mute ch99")).is_err());
    assert!(command(&mut mixer, &words("mixer softkey 1")).is_err(), "soft keys are off");
    assert!(soon(|| fake.changes().len() == 2));
    assert_eq!(fake.changes(), vec![set(0x00, 0x00, true), set(0x00, 0x01, false)]);
    let status = command(&mut mixer, &words("mixer status")).expect("status");
    assert!(status.text.starts_with("Mixer: Connected: SoftPresenter holds"), "{}", status.text);
    assert_eq!(status.data["channels"][0]["name"], serde_json::json!("Pastor Mic"));
    command(&mut mixer, &words("mixer disconnect --yes")).expect("disconnect");
    assert_eq!(mixer.status, Status::Off);
    assert!(!mixer.holds());
}

/// A name that means another strip in a command is refused, with the reason: the number or the
/// strip's own word would win, and of two alike only one could be reached.
#[test]
fn a_name_never_means_another_strip() {
    let mut mixer = mixer();
    command(&mut mixer, &words("mixer name 1 Pastor")).expect("name");
    for taken in
        ["3", "03", "120", "ch3", "CH3", "in2", "main", "LR", "usb", "bluetooth", "out1", "mg2", "dca1", "fxin1"]
    {
        let said = command(&mut mixer, &words(&format!("mixer name 1 {taken}"))).expect_err(taken);
        assert!(said.starts_with(&format!("{taken} can't be a name")), "{said}");
    }
    for word in ["mute", "Unmute", "open", "close"] {
        let said = command(&mut mixer, &words(&format!("mixer name 1 {word}"))).expect_err(word);
        assert!(said.contains("the camera rows' own"), "{said}");
    }
    let said = command(&mut mixer, &words("mixer name 2 pastor")).expect_err("another's name");
    assert!(said.starts_with("ch1 is called Pastor already"), "{said}");
    assert_eq!(
        mixer.settings.names,
        std::collections::BTreeMap::from([(ch(1), "Pastor".to_owned())]),
        "a name refused changes nothing"
    );
    // Its own again, in other letters, and names that only look alike.
    for (strip, name) in [("1", "PASTOR"), ("2", "Pastor 2"), ("3", "Main vocal"), ("4", "Channel4"), ("main", "House")]
    {
        command(&mut mixer, &words(&format!("mixer name {strip} {name}"))).expect(name);
    }
    // Taken off, the name is free.
    command(&mut mixer, &words("mixer name 1")).expect("off");
    command(&mut mixer, &words("mixer name 5 Pastor")).expect("free");
    // A file kept before names were checked may have two alike.
    mixer.settings.names.insert(ch(6), "pastor".to_owned());
    let said = command(&mut mixer, &words("mixer follow 1 unmute Pastor")).expect_err("which?");
    assert!(said.starts_with("ch5 and ch6 are both called pastor"), "{said}");
    assert!(mixer.settings.follow.is_empty());
}

fn words(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

/// What a paired device is promised (the Companion module's contract): a channel by its number
/// alone, several channels in one command, and `mixer status` in the shape of the `mixer` part.
#[test]
fn a_paired_devices_commands_and_the_part_it_is_sent() {
    let fake = Fake::start(Mode::Answer);
    fake.set(0x00, 0x00, 0x00, 0x01); // ch1 muted
    fake.set(0x00, 0x01, 0x00, 0x01); // ch2 muted
    fake.set(0x40, 0x00, 0x62, 0x00); // ch1 to main at 0 dB
    let mut mixer = mixer();
    // Before any desk is set up.
    let none = command(&mut mixer, &words("mixer status")).expect("status");
    assert!(none.text.starts_with("No mixer is set up."), "{}", none.text);
    assert_eq!(none.data["connected"], serde_json::json!(false));
    assert_eq!(none.data["holder"], serde_json::Value::Null);
    assert_eq!(none.data["channels"], serde_json::json!([]));
    command(&mut mixer, &words("mixer allow mutes on")).expect("allow");
    let refused = command(&mut mixer, &words("mixer mute 1")).expect_err("no desk");
    assert!(refused.contains("isn't connected"), "{refused}");

    command(&mut mixer, &words(&format!("mixer connect {}", fake.typed()))).expect("connect");
    command(&mut mixer, &words("mixer name 2 Guest")).expect("name");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, Connection::holds));

    let status = command(&mut mixer, &words("mixer status")).expect("status");
    let part = mixer.part();
    for key in ["connected", "holder", "status", "automations", "channels"] {
        assert_eq!(status.data[key], part[key], "{key}: sp mixer's data is the part");
    }
    assert_eq!(part["connected"], serde_json::json!(true));
    assert_eq!(part["holder"], serde_json::json!("SoftPresenter"));
    let channels = part["channels"].as_array().expect("channels");
    assert_eq!(channels.len(), 16, "the desk's sixteen inputs: {channels:?}");
    assert_eq!(channels[0], serde_json::json!({"n": 1, "name": null, "muted": true, "level_db": 0.0}));
    assert_eq!(channels[1], serde_json::json!({"n": 2, "name": "Guest", "muted": true, "level_db": null}));
    assert_eq!(channels[2]["muted"], serde_json::json!(false));
    assert_eq!(
        status.data["strips"][0]["level_raw"],
        serde_json::json!(0x62 << 7),
        "the desk's own bits beside the dB"
    );
    assert!(!part.to_string().contains("127.0.0.1"), "never the desk's address: {part}");

    // A number alone is the input; several go in one command, each once.
    let reply = command(&mut mixer, &words("mixer unmute 1 2 ch2")).expect("unmute");
    assert_eq!(reply.text, "Sent the unmute for ch1, ch2 (Guest); the mixer hasn't confirmed it.");
    assert_eq!(reply.data["strips"], serde_json::json!(["ch1", "ch2"]));
    let reply = command(&mut mixer, &words("mixer mute 3 4 5 6 7 Guest")).expect("six in one command");
    assert_eq!(reply.text, "Sent the mute for ch3, ch4, ch5, ch6, ch7, ch2 (Guest); the mixer hasn't confirmed it.");
    assert!(soon(|| fake.changes().len() == 8));
    let mut expected = vec![set(0x00, 0x00, false), set(0x00, 0x01, false)];
    expected.extend([2, 3, 4, 5, 6, 1].map(|lsb| set(0x00, lsb, true)));
    assert_eq!(fake.changes(), expected);
    // Read back together: the part says what the desk has, once it has answered.
    let muted = |mixer: &Connection| -> Vec<bool> {
        mixer.part()["channels"].as_array().expect("channels").iter().take(7).map(|c| c["muted"] == true).collect()
    };
    assert!(
        until(&mut mixer, &mut seen, |mixer| muted(mixer) == [false, true, true, true, true, true, true]),
        "{:?}",
        muted(&mixer)
    );

    // All or none: one word that names nothing, or one strip the desk hasn't, and nothing is sent.
    assert!(command(&mut mixer, &words("mixer unmute 1 2 nobody")).is_err());
    assert!(command(&mut mixer, &words("mixer unmute 1 2 ch40")).is_err());
    assert!(command(&mut mixer, &words("mixer mute")).is_err());
    assert!(command(&mut mixer, &words("mixer mute 0")).is_err());
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(fake.changes().len(), 8, "nothing of a refused command reached the desk");

    // Let go: nothing is shown as a mute any more.
    command(&mut mixer, &words("mixer disconnect --yes")).expect("disconnect");
    let part = mixer.part();
    assert_eq!(
        (part["connected"].clone(), part["channels"].clone()),
        (serde_json::json!(false), serde_json::json!([]))
    );
}

#[test]
fn several_steps_go_together_or_not_at_all() {
    let fake = Fake::start(Mode::Answer);
    let (mut mixer, _) = connected(&fake);
    let now = Instant::now();
    let all: Vec<Action> = (1..=16).map(|n| Action::Mute { strip: ch(n), on: true }).collect();
    assert_eq!(mixer.act_all_at(&all, Origin::Person, now).map(|sent| sent.len()), Ok(16), "every input in one press");
    // The rate limit has no room for sixteen more at once: none of them is sent.
    assert_eq!(mixer.act_all_at(&all, Origin::Person, now), Err(Refused::TooMany));
    // One step the guards refuse stops them all.
    let mixed = [Action::Mute { strip: ch(1), on: false }, Action::Scene(2)];
    let later = now + Duration::from_secs(5);
    assert!(matches!(mixer.act_all_at(&mixed, Origin::Person, later), Err(Refused::SwitchedOff(_))));
    assert!(soon(|| fake.changes().len() == 16));
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(fake.changes().len(), 16, "{:?}", fake.changes());
}

/// The studio's desk never answered for ch8, ch10 and out2 (18 Dec): reading still ends, the
/// connection is held, and those channels are left out, never shown with a mute nobody read.
#[test]
fn a_channel_that_never_answers_is_left_out_and_holds_nothing_up() {
    let fake = Fake::start(Mode::Answer);
    fake.desk().never_answers = vec![(0x00, 0x07), (0x00, 0x09)]; // ch8 and ch10's mutes
    let mut mixer = Connection::with(None, Timing { answer: Duration::from_millis(40), ..quick() });
    mixer.settings.allow.mutes = true;
    mixer.connect(Some(&fake.typed())).expect("connect");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, Connection::holds), "connected all the same: {:?}", mixer.status);
    let part = mixer.part();
    let numbers: Vec<u64> =
        part["channels"].as_array().expect("channels").iter().filter_map(|c| c["n"].as_u64()).collect();
    assert_eq!(numbers, [1, 2, 3, 4, 5, 6, 7, 9, 11, 12, 13, 14, 15, 16]);
    assert!(part["channels"].as_array().expect("channels").iter().all(|c| c["muted"].is_boolean()));
    // It can still be sent a mute, and the others go with it.
    command(&mut mixer, &words("mixer mute 7 8")).expect("mute");
    assert!(soon(|| fake.changes().len() == 2));
}

/// Settings that couldn't be saved hold until the app quits: the save says so, for the reply
/// (`not_saved`), which doesn't say they stay, until they are saved.
#[test]
fn a_change_that_couldnt_be_saved_says_so_for_its_reply() {
    let dir = crate::test_folder::folder().join(format!("sp-mixer-not-saved-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_file(&dir);
    let mut mixer = Connection::at(Some(dir.join(super::store::FILE)), quick(), Some("here".to_owned()));
    // A file where the folder goes: nothing can be written there.
    std::fs::write(&dir, "in the way").unwrap();
    let on = command(&mut mixer, &words("mixer automation on")).expect("made");
    assert!(on.ok && mixer.armed);
    let saved = |mixer: &Connection| mixer.saver().expect("a file").wait_tried();
    let problem = saved(&mixer).expect_err("nothing can be written there");
    assert!(problem.starts_with("Could not save the mixer's settings"), "{problem}");
    assert!(on.text.ends_with("Once this is saved, they are on again when SoftPresenter starts."), "{}", on.text);
    std::fs::remove_file(&dir).unwrap();
    command(&mut mixer, &words("mixer name 1 Pulpit")).expect("made");
    assert_eq!(saved(&mixer), Ok(()), "saved now, with what wasn't");
    let again = Connection::at(Some(dir.join(super::store::FILE)), quick(), Some("here".to_owned()));
    assert!(again.armed);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_follow_rule_is_set_by_commands_and_kept() {
    let dir = crate::test_folder::folder().join(format!("sp-mixer-follow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let file = dir.join(super::store::FILE);
    let mut mixer = Connection::at(Some(file.clone()), quick(), Some("here".to_owned()));
    assert!(!mixer.armed && mixer.settings.follow.is_empty(), "off until set");
    let none = command(&mut mixer, &words("mixer follow")).expect("follow");
    assert!(none.text.contains("no cameras") && none.text.contains("automations are off"), "{}", none.text);
    command(&mut mixer, &words("mixer follow 1 unmute 1 mute 2 3")).expect("camera 1");
    command(&mut mixer, &words("mixer follow 2 unmute ch2 mute 1 3")).expect("camera 2");
    command(&mut mixer, &words("mixer follow 3 mute 1")).expect("camera 3");
    command(&mut mixer, &words("mixer follow 3 unmute 3 mute 1 2")).expect("camera 3 again replaces its row");
    let mic = |n: u8| Channel::new(ch(n)).expect("a channel");
    assert_eq!(
        mixer.settings.follow,
        vec![
            Row::program(1, &[mic(1)], &[mic(2), mic(3)]),
            Row::program(2, &[mic(2)], &[mic(1), mic(3)]),
            Row::program(3, &[mic(3)], &[mic(1), mic(2)]),
        ]
    );
    for wrong in [
        "mixer follow 1 unmute main",
        "mixer follow 1 mute out1",
        "mixer follow 1 unmute dca1",
        "mixer follow 1 1 2",
        "mixer follow 1 unmute 1 mute 1",
        "mixer follow 1 unmute",
        "mixer follow camera unmute 1",
    ] {
        assert!(command(&mut mixer, &words(wrong)).is_err(), "{wrong}");
    }
    assert_eq!(mixer.settings.follow.len(), 3, "a row refused changes nothing");
    command(&mut mixer, &words("mixer follow 3 off")).expect("camera 3 off");
    command(&mut mixer, &words("mixer automation on")).expect("on");
    let shown = command(&mut mixer, &words("mixer follow")).expect("follow");
    assert!(shown.text.contains("Input 1 on program unmutes ch1 and mutes ch2, ch3."), "{}", shown.text);
    assert!(shown.text.contains("mutes aren't allowed"), "{}", shown.text);
    // Kept: the rows and the switch come back with the app; nothing else was turned on.
    mixer.saver().expect("a file").wait();
    let again = Connection::at(Some(file.clone()), quick(), Some("here".to_owned()));
    assert_eq!(again.settings.follow.len(), 2);
    assert!(again.armed, "automations come back as they were left");
    assert!(!again.settings.allow.mutes && !again.settings.connect);
    command(&mut mixer, &words("mixer automation off")).expect("off");
    command(&mut mixer, &words("mixer follow clear")).expect("clear");
    mixer.saver().expect("a file").wait();
    let again = Connection::at(Some(file), quick(), Some("here".to_owned()));
    assert!(!again.armed && again.settings.follow.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn disconnecting_lets_the_desk_go_for_another_program() {
    let fake = Fake::start(Mode::Answer);
    let (mut mixer, _) = connected(&fake);
    mixer.disconnect();
    assert!(!mixer.running());
    // The pretend desk takes a new connection (as Companion's would be).
    let other = std::net::TcpStream::connect(fake.address).expect("another program connects");
    assert!(soon(|| fake.desk().connections == 2));
    drop(other);
}

/// A read-only look at a real desk, for the first session with the owner: connects, reads every
/// mute and level (gets only), prints them and lets go. Sends nothing else: every switch is off
/// and nothing is asked of it. Runs only when asked by name, with the desk's address:
/// `SP_MIXER_PROBE=ADDRESS cargo test -p sp-app --bin softpresenter mixer::tests::probe -- --ignored --nocapture`
#[test]
#[ignore = "talks to a real desk; only with SP_MIXER_PROBE set, off air, with the owner's word"]
fn probe() {
    let Ok(address) = std::env::var("SP_MIXER_PROBE") else {
        println!("SP_MIXER_PROBE isn't set: nothing done.");
        return;
    };
    look(&address, Duration::from_secs(10));
}

/// The probe, run against the pretend desk with the desk's own timing: it sends nothing but
/// gets, is connected, and lets the desk go.
#[test]
fn the_probe_sends_nothing_but_gets() {
    let fake = Fake::start(Mode::Answer);
    fake.set(0x00, 0x00, 0x00, 0x01); // ch1 muted
    let statuses = look(&fake.typed(), Duration::from_millis(200));
    assert!(statuses.contains(&Status::Connected), "{statuses:?}");
    let heard = fake.desk().heard.clone();
    assert!(heard.len() >= 64, "{heard:?}");
    assert!(heard.iter().all(|heard| matches!(heard, fake::Heard::Get { .. })), "only gets: {heard:?}");
    let other = std::net::TcpStream::connect(fake.address).expect("another program connects");
    assert!(soon(|| fake.desk().connections == 2), "it let the desk go");
    drop(other);
}

/// Connects with nothing allowed and the desk's timing (no heartbeat), prints the statuses, the
/// status reply and what the desk says for `listen`, then disconnects. Returns the statuses.
fn look(address: &str, listen: Duration) -> Vec<Status> {
    let mut mixer = Connection::with(None, Timing { heartbeat: None, silent: None, ..Timing::DESK });
    assert_eq!(mixer.settings.allow, super::Allow::default(), "nothing allowed");
    assert!(!mixer.armed, "automations off");
    mixer.connect(Some(address)).expect("an address on this network");
    let started = Instant::now();
    let mut statuses = Vec::new();
    while started.elapsed() < Duration::from_secs(20) && !mixer.holds() {
        for heard in mixer.tick() {
            if let Heard::Status { status, .. } = heard
                && statuses.last() != Some(&status)
            {
                println!("{:>6} ms  {}", started.elapsed().as_millis(), status.english());
                statuses.push(status);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    println!("{}", command(&mut mixer, &["mixer".to_owned()]).map(|reply| reply.text).unwrap_or_default());
    // Watch for a while, to see the desk's own changes (move a fader or press a mute).
    let watch = Instant::now();
    while mixer.holds() && watch.elapsed() < listen {
        for heard in mixer.tick() {
            match heard {
                Heard::Value { param, value, by, .. } => {
                    println!("{} {} ({by:?})", param.key(), super::connection::value_words(value));
                }
                Heard::Status { status, .. } => {
                    println!("{:>6} ms  {}", started.elapsed().as_millis(), status.english());
                    statuses.push(status);
                }
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    mixer.disconnect();
    statuses
}

/// Measures, on Linux, how often the mixer's threads are woken in ten idle seconds with a desk's
/// waits, from the kernel's count of each thread's context switches (18 Dec: the Room build on
/// the Pi used about 11% of a core with the desk connected). Run with
/// `cargo test -- --ignored --nocapture mixer::tests::idle_wakes_measured_on_linux`.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "a measurement, ten seconds long"]
fn idle_wakes_measured_on_linux() {
    let switches = || -> u64 {
        let mut total = 0;
        for task in std::fs::read_dir("/proc/self/task").expect("tasks").flatten() {
            // Only the worker and its reader: a thread not named takes its maker's name (here
            // the test's, which starts with "mixer" too), as the pretend desk's do.
            let comm = std::fs::read_to_string(task.path().join("comm")).unwrap_or_default();
            if !matches!(comm.trim(), "mixer" | "mixer-read") {
                continue;
            }
            let status = std::fs::read_to_string(task.path().join("status")).unwrap_or_default();
            total += status
                .lines()
                .filter(|line| line.contains("ctxt_switches"))
                .filter_map(|line| line.split_whitespace().last()?.parse::<u64>().ok())
                .sum::<u64>();
        }
        total
    };
    let fake = Fake::start(Mode::Answer);
    let mut mixer = Connection::with(None, Timing::DESK);
    mixer.connect(Some(&fake.typed())).expect("connect");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, Connection::holds));
    // Past the second reading, six seconds after the connection opened.
    std::thread::sleep(Duration::from_secs(8));
    let before = switches();
    std::thread::sleep(Duration::from_secs(10));
    let after = switches();
    eprintln!("MEASURED: the mixer's threads were switched in {} times in 10 idle seconds", after - before);
}

/// Each of the desk's setup commands on plan and apply (`commands::settings::studio`): the plan
/// changes nothing kept, opens no connection and leaves every write switch off; carried out, it
/// says and keeps what the command does; and one made before what it changes moved is refused.
#[test]
fn a_plan_of_the_desks_setup_changes_nothing_and_does_what_the_command_does() {
    use crate::commands::settings::studio::{apply_desk, plan_desk};
    crate::i18n::with_language(crate::i18n::Language::English, || {
        let (mut planned, mut commanded) = (mixer(), mixer());
        for typed in [
            "mixer allow mutes on",
            "mixer allow scenes off",
            "mixer ceiling -6",
            "mixer automation on",
            "mixer automation off",
            "mixer follow 1 unmute 1 2 mute 3",
            "mixer follow 2 unmute 3",
            "mixer follow 1 mute 1",
            "mixer follow 1 off",
            "mixer follow clear",
            "mixer name 1 Pastor",
            "mixer name 1",
            "mixer link 7",
            "mixer link out1",
            "mixer link 7 off",
            "mixer disconnect",
            "mixer disconnect --yes",
            // Refused, as the command refuses them.
            "mixer connect",
            "mixer connect 8.8.8.8",
            "mixer allow everything on",
            "mixer ceiling 40",
            "mixer automation maybe",
            "mixer follow 1",
            "mixer link main",
            "mixer name nowhere Pastor",
        ] {
            let before = (planned.settings.clone(), planned.armed);
            let plan = plan_desk(&planned, &words(typed));
            assert_eq!((planned.settings.clone(), planned.armed), before, "{typed}: the plan changed nothing");
            let done = match plan {
                Ok(plan) => {
                    assert!(plan.words().ends_with('.'), "{typed}: {}", plan.words());
                    apply_desk(&mut planned, plan).map_err(|refusal| refusal.0.text)
                }
                Err(why) => Err(why),
            };
            let was = command(&mut commanded, &words(typed));
            assert_eq!(
                done.map(|reply| (reply.text, reply.data)),
                was.map(|reply| (reply.text, reply.data)),
                "{typed}"
            );
            assert_eq!((&planned.settings, planned.armed), (&commanded.settings, commanded.armed), "{typed}");
            assert!(!planned.running(), "{typed}: no connection is opened");
        }

        let plan = plan_desk(&planned, &words("mixer ceiling -10")).expect("a plan");
        planned.settings.ceiling_db = -3.0;
        let refused = apply_desk(&mut planned, plan).expect_err("stale").0;
        assert_eq!((refused.code.as_deref(), planned.settings.ceiling_db), (Some("changed"), -3.0));
    });
}

/// An assistant links and parts no pair a camera's row names one of (the row would open another
/// microphone than the one it was given), as it sets no such row; a person does, and any other
/// pair is an assistant's to link.
#[test]
fn an_assistant_moves_no_microphone_a_cameras_row_names() {
    let mut desk = mixer();
    let planned = |desk: &Connection, typed: &str, assistant: bool| {
        let parsed = crate::commands::resolve::resolve(&words(typed)).unwrap_or_else(|| panic!("{typed}"));
        crate::commands::settings::desk(desk, &parsed, assistant)
    };
    let pairs = ["mixer link 1", "mixer link 2 off", "mixer link 7", "mixer link 8"];
    for typed in pairs {
        assert!(planned(&desk, typed, true).is_ok(), "{typed}: no rule");
    }
    command(&mut desk, &words("mixer follow 1 unmute 2 mute 8")).expect("a person's rule");
    for typed in pairs {
        assert!(planned(&desk, typed, false).is_ok(), "{typed}: a person");
        let refused = planned(&desk, typed, true).err().unwrap_or_else(|| panic!("{typed}: an assistant"));
        assert_eq!(refused.0.code.as_deref(), Some("refused_assistant"), "{typed}");
        assert_eq!(refused.0.text, crate::mcp::OPENS_A_MIC, "{typed}");
    }
    for typed in ["mixer link 3", "mixer link out1", "mixer name 2 Pastor", "mixer follow 1 off"] {
        assert!(planned(&desk, typed, true).is_ok(), "{typed}: names neither");
    }
    assert_eq!(desk.settings.follow.len(), 1, "a plan changes nothing: the person's rule stays");
}

/// `mixer connect` planned connects to nothing, says no address that wasn't typed, and leaves
/// every write switch off; carried out, it connects.
#[test]
fn a_plan_to_connect_the_desk_connects_only_when_it_is_carried_out() {
    use crate::commands::settings::studio::{apply_desk, plan_desk};
    let fake = Fake::start(Mode::Answer);
    let mut mixer = mixer();
    let plan = plan_desk(&mixer, &words(&format!("mixer connect {}", fake.typed()))).expect("a plan");
    assert!(!mixer.running() && mixer.settings.address.is_empty(), "the plan opened nothing and kept nothing");
    apply_desk(&mut mixer, plan).map_err(|refusal| refusal.0.text).expect("connecting");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, Connection::holds), "connected: {:?}", mixer.status);
    assert_eq!(mixer.settings.allow, Default::default(), "every write switch is still off");
    assert!(fake.changes().is_empty(), "nothing was set on the desk");

    let plan = plan_desk(&mixer, &words("mixer connect")).expect("a plan");
    let said = format!("{} {}", plan.words(), plan.data());
    assert!(!said.contains("127.0.0.1"), "the address kept isn't said: {said}");
}
