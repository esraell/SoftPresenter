//! The mixer against the pretend desk on 127.0.0.1 ([`super::fake`]): connecting, the read on
//! connecting, steps and their read-back, the desk's own changes, who holds the connection,
//! trying again without sending anything again, and the guards. Never a real desk, except the
//! one ignored probe at the end, which only runs when given an address and only sends gets.

use std::time::{Duration, Instant};

use super::fake::{self, Fake, Mode};
use super::{
    Action, By, Connection, Fader, Heard, Origin, Param, Refused, Row, Said, Status, Strip, Timing, Value, command,
};
use crate::mixer::Channel;

/// Quick waits, so each test takes moments.
fn quick() -> Timing {
    Timing {
        connect: Duration::from_secs(1),
        tick: Duration::from_millis(2),
        answer: Duration::from_millis(300),
        pace: Duration::ZERO,
        first_wait: Duration::from_millis(30),
        longest_wait: Duration::from_millis(120),
        stable: Duration::from_secs(30),
        deadline: Duration::from_secs(1),
        check: Duration::from_millis(400),
        heartbeat: None,
        silent: None,
    }
}

fn mixer() -> Connection {
    Connection::with(None, quick())
}

/// Ticks until `what` holds (at most 5 s), keeping what was heard.
fn until(mixer: &mut Connection, seen: &mut Vec<Heard>, what: impl Fn(&Connection) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(5);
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
    let end = Instant::now() + Duration::from_secs(5);
    while Instant::now() < end {
        if what() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

/// Connected to a pretend desk that answers, with mutes allowed.
fn connected(fake: &Fake) -> (Connection, Vec<Heard>) {
    let mut mixer = mixer();
    mixer.settings.allow.mutes = true;
    mixer.connect(Some(&fake.typed())).expect("connect");
    let mut seen = Vec::new();
    assert!(until(&mut mixer, &mut seen, Connection::holds), "connected: {:?}", mixer.status);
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
    assert_eq!(heard.len(), 64, "one get for each of 30 mutes and 34 levels");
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
    let (mut mixer, mut seen) = connected(&fake);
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
    std::thread::sleep(Duration::from_millis(450));
    seen.extend(mixer.tick());
    assert!(
        !mixer.said.iter().any(|said| matches!(said, Said::NotTaken(_) | Said::NoAnswer(_))),
        "the desk took both: {:?}",
        mixer.said
    );
    let gets = fake.desk().heard.iter().filter(|heard| matches!(heard, fake::Heard::Get { .. })).count();
    assert_eq!(gets, 64 + 2, "the read, and one read-back for each step");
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
    assert!(seen.contains(&Heard::Value { param: Param::Mute(ch(5)), value: Value::Mute(true), by: By::Desk }));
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
    let fake = Fake::start(Mode::Answer);
    fake.desk().echo = true;
    let (mut mixer, mut seen) = connected(&fake);
    mixer.arm(true);
    assert!(mixer.act(Action::Mute { strip: ch(2), on: true }, Origin::Person).is_ok());
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.state.muted(ch(2)) == Some(true)));
    std::thread::sleep(Duration::from_millis(50));
    seen.extend(mixer.tick());
    let ch2: Vec<By> = seen
        .iter()
        .filter_map(|heard| match heard {
            Heard::Value { param: Param::Mute(Strip::Input(2)), by, .. } => Some(*by),
            _ => None,
        })
        .collect();
    assert_eq!(ch2.len(), 2, "the echo and the read-back's answer: {ch2:?}");
    assert!(!ch2.contains(&By::Desk));
    // So a rule isn't held off as though the engineer had changed it.
    assert!(mixer.act(Action::Mute { strip: ch(2), on: false }, Origin::Automation { because: None }).is_ok());
}

#[test]
fn a_refused_connection_says_so_and_keeps_trying() {
    let closed = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = closed.local_addr().expect("address").port();
    drop(closed);
    let mut mixer = mixer();
    mixer.connect(Some(&format!("127.0.0.1:{port}"))).expect("connect");
    let mut seen = Vec::new();
    let tries = |seen: &[Heard]| {
        seen.iter().filter(|heard| matches!(heard, Heard::Status { status: Status::Refused, .. })).count()
    };
    let end = Instant::now() + Duration::from_secs(5);
    while tries(&seen) < 3 && Instant::now() < end {
        seen.extend(mixer.tick());
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(tries(&seen) >= 3, "it keeps trying, waiting longer each time");
    assert!(matches!(mixer.status, Status::Refused | Status::Connecting), "{:?}", mixer.status);
    assert!(!mixer.holds());
    assert!(
        !seen.iter().any(|heard| matches!(heard, Heard::Status { status: Status::Connected | Status::Reading, .. }))
    );
    assert_eq!(mixer.values()["mixer"]["connected"], serde_json::json!(false));
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.status == Status::Refused));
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
    // The line drops, and the worker connects again and reads the desk again, while the window
    // hasn't looked yet: it still thinks the first connection is up.
    fake.desk().kick = true;
    assert!(soon(|| {
        let desk = fake.desk();
        desk.connections == 2 && desk.heard.len() == 128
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
    assert!(mixer.follow(2).iter().all(|(_, result)| *result == Err(Refused::NotArmed)));
    mixer.arm(true);
    assert!(mixer.follow(2).iter().all(|(_, result)| result.is_ok()));
    assert!(soon(|| fake.changes().len() == 3));
    assert_eq!(fake.changes(), vec![set(0x00, 0x01, false), set(0x00, 0x00, true), set(0x00, 0x02, true)]);
    assert!(until(&mut mixer, &mut seen, |mixer| mixer.state.muted(ch(2)) == Some(false)));
    assert!(mixer.follow(4).is_empty(), "the wide shot changes nothing");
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

#[test]
fn the_rate_limit_refuses_a_flood() {
    let fake = Fake::start(Mode::Answer);
    let (mut mixer, _) = connected(&fake);
    let now = Instant::now();
    for n in 1..=10 {
        assert!(mixer.act_at(Action::Mute { strip: ch(n), on: true }, Origin::Person, now).is_ok(), "{n}");
    }
    assert_eq!(mixer.act_at(Action::Mute { strip: ch(11), on: true }, Origin::Person, now), Err(Refused::TooMany));
    assert!(
        mixer
            .act_at(Action::Mute { strip: ch(11), on: true }, Origin::Person, now + Duration::from_millis(200))
            .is_ok()
    );
    assert!(soon(|| fake.changes().len() == 11));
}

#[test]
fn the_commands() {
    let fake = Fake::start(Mode::Answer);
    let mut mixer = mixer();
    let words = |text: &str| -> Vec<String> { text.split_whitespace().map(str::to_owned).collect() };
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
    assert!(reply.contains("mixer"));
    let reply = command(&mut mixer, &words("mixer mute ch1")).expect("mute");
    assert_eq!(reply.text, "Muted ch1 (Pastor Mic).");
    command(&mut mixer, &words("mixer unmute ch2")).expect("unmute");
    assert!(command(&mut mixer, &words("mixer scene 3")).is_err(), "a scene needs --yes, and its switch");
    assert!(command(&mut mixer, &words("mixer scene 3 --yes")).expect_err("switched off").contains("allow scenes on"));
    assert!(command(&mut mixer, &words("mixer mute ch99")).is_err());
    assert!(command(&mut mixer, &words("mixer softkey 1")).is_err(), "soft keys are off");
    assert!(soon(|| fake.changes().len() == 2));
    assert_eq!(fake.changes(), vec![set(0x00, 0x00, true), set(0x00, 0x01, false)]);
    let status = command(&mut mixer, &words("mixer status")).expect("status");
    assert!(status.text.starts_with("Mixer: Connected: SoftPresenter holds"), "{}", status.text);
    assert_eq!(status.data["mixer"]["ch1"]["name"], serde_json::json!("Pastor Mic"));
    command(&mut mixer, &words("mixer disconnect --yes")).expect("disconnect");
    assert_eq!(mixer.status, Status::Off);
    assert!(!mixer.holds());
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

/// The probe, run against the pretend desk with the desk's own timing: it sends nothing but the
/// 64 gets, is connected, and lets the desk go.
#[test]
fn the_probe_sends_nothing_but_gets() {
    let fake = Fake::start(Mode::Answer);
    fake.set(0x00, 0x00, 0x00, 0x01); // ch1 muted
    let statuses = look(&fake.typed(), Duration::from_millis(200));
    assert!(statuses.contains(&Status::Connected), "{statuses:?}");
    let heard = fake.desk().heard.clone();
    assert_eq!(heard.len(), 64, "{heard:?}");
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
                Heard::Value { param, value, by } => {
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
