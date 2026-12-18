//! The connection against the pretend switcher on this computer (`fake`): never a real one.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::action::tests::{all_on, every_action};
use super::client::Client;
use super::fake::{self, Fake};
use super::session::Timing;
use super::state::{RecordState, StreamState};
use super::*;

/// Short waits, so a lost hello or a switcher gone away is noticed in a moment.
fn quick() -> Timing {
    Timing {
        resend_after: Duration::from_millis(30),
        resend_tries: 10,
        silence: Duration::from_millis(1500),
        retry_first: Duration::from_millis(50),
        retry_longest: Duration::from_millis(200),
        refused_first: Duration::from_secs(2),
        refused_longest: Duration::from_secs(4),
        ack_within: Duration::from_millis(5),
    }
}

fn wait(what: &str, mut until: impl FnMut() -> bool) {
    let began = Instant::now();
    while !until() {
        assert!(began.elapsed() < Duration::from_secs(20), "waited too long for {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn quiet() -> Log {
    Arc::new(|_: &str| {})
}

fn connected(fake: &Fake, switches: Switches) -> Client {
    let client = Client::start(fake.address, switches, quick(), quiet()).unwrap();
    wait("the connection", || client.status() == Status::Connected);
    client
}

#[test]
fn it_connects_through_lost_packets_and_reads_the_whole_state() {
    let fake = Fake::start(fake::studio(1));
    {
        let mut inner = fake.inner();
        inner.drop_hellos = 1;
        inner.drop_every = 2;
    }
    let client = connected(&fake, Switches::default());
    {
        let inner = fake.inner();
        assert!(inner.hellos >= 2, "the lost hello was said again");
        // The hello, as the open clients send it (its id aside).
        let hello = &inner.seen[0];
        assert_eq!(hello[..2], [0x10, 0x14]);
        assert_eq!(hello[4..], [0, 0, 0, 0, 0, 0x3a, 0, 0, 0x01, 0, 0, 0, 0, 0, 0, 0]);
        // The answer is acknowledged with twelve bytes under the hello's own id.
        let at = inner.seen.iter().position(|datagram| datagram[0] == 0x80).unwrap();
        let (answered, ack) = (&inner.seen[at - 1], &inner.seen[at]);
        assert_eq!(ack[..], [0x80, 0x0c, answered[2], answered[3], 0, 0, 0, 0, 0, 0, 0, 0]);
        assert!(inner.received.is_empty(), "nothing was asked of it");
    }
    assert_eq!(client.events(), [Event::Connected], "reading the state for the first time changes nothing");

    let state = client.known().state;
    assert_eq!(state.version, Some((2, 30)));
    assert_eq!((state.product.as_str(), state.model), ("ATEM Mini Extreme ISO", Some(0x11)));
    assert_eq!(state.video_mode, Some(8));
    assert_eq!(state.supported_modes, [4, 5, 8, 9, 10, 13, 27]);
    assert_eq!(state.auto_mode, Some(state::AutoMode { enabled: true, detected: true }));
    let mix = &state.mix_effects[&0];
    assert_eq!((mix.program, mix.preview, mix.in_transition, mix.frames_left), (Some(1), Some(2), false, 25));
    assert_eq!(mix.keyers[&0], state::UpstreamKeyer { on_air: false, kind: 0, fly: false, fill: 3010, key: 3011 });
    assert_eq!(state.tally[&1], state::Tally { program: true, preview: false });
    assert_eq!(state.tally[&2], state::Tally { program: false, preview: true });
    assert_eq!(
        state.downstream_keyers[&0],
        state::DownstreamKeyer {
            fill: 7,
            key: 8,
            tie: false,
            rate: 12,
            premultiplied: true,
            clip: 500,
            gain: 700,
            invert: false,
            masked: false,
            on_air: false,
            in_transition: false,
            auto: false,
            frames_left: 12,
        }
    );
    assert_eq!((state.downstream_keyers[&1].fill, state.downstream_keyers[&1].premultiplied), (3010, false));
    assert_eq!(state.inputs.len(), 10);
    assert_eq!(state.inputs[&7], state::Input { name: "SP Fill".to_owned(), short: "SPF".to_owned() });
    assert_eq!(state.input_name(3010), "Media Player 1");
    assert_eq!(state.macros[&4].name, "Open the show");
    assert!(!state.macro_run.running);
    let streaming = state.streaming.as_ref().unwrap();
    assert_eq!((streaming.state, streaming.bitrate, streaming.cache_used), (StreamState::Idle, 6_000_000, 3));
    assert_eq!(streaming.service, "YouTube");
    let recording = state.recording.as_ref().unwrap();
    assert_eq!((recording.state, recording.error), (RecordState::Idle, state::RecordError::None));
    assert_eq!((recording.seconds_left, recording.iso), (Some(12_000), Some(true)));
    assert_eq!(recording.disks[&1].name, "Studio SSD");

    // The checks, on what it read.
    let format = checks::format_match(&state);
    let film = checks::OutputMode { width: 1920, height: 1080, rate: (24000, 1001), interlaced: false };
    assert!(format.agrees_with(&film));
    assert!(format.warning().is_some(), "the switcher chooses its standard by itself");
    let wanted = KeyerWanted { keyer: 0, fill: 7, key: 8, premultiplied: true };
    assert_eq!(checks::keyer_check(&state, &wanted), []);
    assert!(!checks::on_air(&state, 7).is_on());
}

#[test]
fn what_changes_on_the_switcher_comes_out_as_events() {
    let fake = Fake::start(fake::studio(1));
    let client = connected(&fake, Switches::default());
    assert_eq!(client.events(), [Event::Connected]);
    let mut events = Vec::new();
    let until = |wanted: usize, events: &mut Vec<Event>| {
        wait("the events", || {
            events.extend(client.events());
            events.len() >= wanted
        });
    };

    fake.push(&[fake::program(0, 2), fake::tally(&[(1, false, false), (2, true, true)])]);
    until(3, &mut events);
    assert_eq!(
        events,
        [
            Event::Program { me: 0, input: 2 },
            Event::Tally { input: 1, program: false, preview: false },
            Event::Tally { input: 2, program: true, preview: true },
        ]
    );
    events.clear();

    // The time and a command it doesn't know change nothing.
    fake.push(&[wire::command(b"Zzzz", &[9; 8]), fake::program(0, 2)]);
    fake.push(&[fake::transition(0, true, 20, 100)]);
    fake.push(&[fake::transition(0, true, 10, 5000)]);
    fake.push(&[fake::transition(0, false, 25, 0)]);
    until(2, &mut events);
    assert_eq!(events, [Event::Transition { me: 0, running: true }, Event::Transition { me: 0, running: false }]);
    events.clear();

    fake.push(&[fake::dsk_state(0, true, false, 12)]);
    fake.push(&[fake::dsk_sources(0, 3010, 8)]);
    fake.push(&[fake::upstream_on_air(0, 0, true)]);
    fake.push(&[fake::macro_run(true, 4)]);
    fake.push(&[fake::video_mode(13)]);
    until(5, &mut events);
    assert_eq!(
        events,
        [
            Event::DownstreamOnAir { keyer: 0, on_air: true },
            Event::DownstreamSetup { keyer: 0 },
            Event::UpstreamOnAir { me: 0, keyer: 0, on_air: true },
            Event::MacroRunning { index: Some(4), running: true },
            Event::VideoMode { mode: 13 },
        ]
    );
    assert!(Trigger::Dsk { keyer: 0, on: true }.fires(&events[0]));
    events.clear();
    let state = client.known().state;
    assert_eq!(checks::on_air(&state, 3010).downstream, [0]);
    let wanted = KeyerWanted { keyer: 0, fill: 7, key: 8, premultiplied: true };
    assert_eq!(checks::keyer_check(&state, &wanted), [KeyerProblem::Fill { wanted: 7, found: 3010 }]);

    // The stream starts: an event, and the duration is asked for (the one thing a connection
    // that only reads asks).
    fake.push(&[fake::stream_state(2)]);
    fake.push(&[fake::stream_state(4)]);
    fake.push(&[fake::record_state(3, 11_000)]);
    until(3, &mut events);
    assert_eq!(
        events,
        [
            Event::Streaming { was: StreamState::Idle, now: StreamState::Connecting },
            Event::Streaming { was: StreamState::Connecting, now: StreamState::Streaming },
            Event::Recording { was: RecordState::Idle, now: RecordState::Recording },
        ]
    );
    assert!(Trigger::StreamStarted.fires(&events[1]));
    wait("the durations to be asked for", || {
        let names = fake.inner().names();
        names.contains(&"SRDR".to_owned()) && names.contains(&"RMDR".to_owned())
    });
    fake.push(&[wire::command(b"SRST", &[1, 2, 3, 4, 0, 0, 0, 0])]);
    wait("the duration", || client.known().state.streaming.is_some_and(|streaming| streaming.duration.is_some()));
    let duration = client.known().state.streaming.unwrap().duration.unwrap();
    assert_eq!((duration.hours, duration.minutes, duration.seconds), (1, 2, 3));
    assert!(fake.inner().names().iter().all(|name| name == "SRDR" || name == "RMDR"));
}

#[test]
fn a_switcher_that_goes_away_is_found_again_and_only_real_changes_are_told() {
    let fake = Fake::start(fake::studio(1));
    let client = connected(&fake, Switches::default());
    assert_eq!(client.events(), [Event::Connected]);

    fake.set_gone(true);
    wait("the loss to be noticed", || client.status() != Status::Connected);
    assert_eq!(client.events(), [Event::Disconnected]);
    assert_eq!(client.known().state.mix_effects[&0].program, Some(1), "what it last said is kept");

    // It comes back just as it was: connected, and nothing else is told.
    fake.set_gone(false);
    wait("the connection again", || client.status() == Status::Connected);
    assert_eq!(client.events(), [Event::Connected], "a blip on the network is not a camera change");

    // It comes back with camera 3 on program: that one change is told.
    fake.set_gone(true);
    wait("the loss to be noticed", || client.status() != Status::Connected);
    fake.inner().dump = fake::studio(3);
    fake.set_gone(false);
    wait("the connection again", || client.status() == Status::Connected);
    assert_eq!(
        client.events(),
        [
            Event::Disconnected,
            Event::Connected,
            Event::Program { me: 0, input: 3 },
            Event::Tally { input: 1, program: false, preview: false },
            Event::Tally { input: 3, program: true, preview: false },
        ]
    );
}

#[test]
fn a_full_switcher_is_not_hammered() {
    let fake = Fake::start(fake::studio(1));
    fake.inner().full = true;
    let client = Client::start(fake.address, Switches::default(), quick(), quiet()).unwrap();
    wait("the refusal", || client.status() == Status::Refused);
    std::thread::sleep(Duration::from_millis(250));
    {
        let inner = fake.inner();
        assert_eq!(inner.hellos, 1, "hellos at the usual pace would have been several by now");
        assert_eq!(inner.seen.len(), 1, "nothing but the one hello: no acknowledgement, no goodbye");
        assert_eq!(inner.sessions(), 0);
    }
    assert!(client.events().is_empty());
    // A slot comes free: the next hello, much later, is taken.
    fake.inner().full = false;
    wait("the connection", || client.status() == Status::Connected);
}

#[test]
fn with_every_switch_off_nothing_but_reads_can_reach_the_wire() {
    let fake = Fake::start(fake::studio(1));
    let client = connected(&fake, Switches::default());
    // Every action, handed straight to the thread (past the checks a caller makes first)…
    for action in every_action() {
        client.act(action);
    }
    // …and every command SoftPresenter must never send, as raw bytes.
    for name in NEVER_SENT {
        client.raw(*name, vec![0; 8]);
    }
    // The three reads go through, the last of them showing the rest were looked at before it.
    for name in action::READS {
        client.raw(*name, Vec::new());
    }
    wait("the reads", || fake.inner().names().len() >= 3);
    std::thread::sleep(Duration::from_millis(100));
    drop(client);
    let inner = fake.inner();
    assert_eq!(inner.names(), ["SRDR", "RMDR", "TiRq"]);
    // Looking at the datagrams themselves: a hello, acknowledgements, the three reads, goodbyes.
    for datagram in &inner.seen {
        let (header, payload) = wire::read(datagram).unwrap();
        match header.flags & !wire::RESEND {
            wire::HELLO => assert!(matches!(payload[0], wire::STATUS_HELLO | wire::STATUS_GOODBYE)),
            wire::ACK => assert!(payload.is_empty()),
            wire::ACK_REQUEST => {
                let names: Vec<[u8; 4]> = wire::commands(payload).map(|(name, _)| name).collect();
                assert_eq!(names.len(), 1);
                assert!(action::READS.contains(&&names[0]), "{}", String::from_utf8_lossy(&names[0]));
                assert_eq!(payload.len(), 8, "a read has no body");
            }
            other => panic!("a datagram of an unexpected kind: {other:#x}"),
        }
    }
}

#[test]
fn every_action_reaches_the_switcher_once_its_switch_is_on_even_through_a_lost_packet() {
    let fake = Fake::start(fake::studio(1));
    let client = connected(&fake, Switches::default());
    // Off, then on while connected.
    client.act(Action::Cut { me: 0 });
    client.set_switches(all_on());
    fake.inner().drop_from_client = 2;
    let actions = every_action();
    for action in &actions {
        client.act(action.clone());
    }
    wait("the actions", || fake.inner().received.len() >= actions.len());
    let wanted: Vec<([u8; 4], Vec<u8>)> = actions.iter().map(|action| action.encode(Some((2, 30)))).collect();
    assert_eq!(fake.inner().received, wanted, "each once and in order (their bytes are checked in `action`)");
    // Still never what has no switch.
    for name in NEVER_SENT {
        client.raw(*name, vec![0; 8]);
    }
    client.raw(*b"TiRq", Vec::new());
    wait("the read", || fake.inner().names().last().is_some_and(|name| name == "TiRq"));
    assert_eq!(fake.inner().received.len(), actions.len() + 1);
}

/// An `Atem` with its file in a folder of the test's own, and short waits.
fn atem(name: &str, log: Log) -> (Atem, std::path::PathBuf) {
    let folder = std::env::temp_dir().join(format!("sp-atem-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let mut atem = Atem::new(Some(folder.join(FILE)), log);
    atem.timing = quick();
    (atem, folder)
}

fn args(words: &str) -> Vec<String> {
    words.split(' ').map(str::to_owned).collect()
}

#[test]
fn the_stream_key_is_in_no_log_line_reply_or_value() {
    let fake = Fake::start(fake::studio(1));
    let lines = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = lines.clone();
    let (mut atem, folder) = atem("key", Arc::new(move |line: &str| sink.lock().unwrap().push(line.to_owned())));
    cli::command(&mut atem, &args(&format!("atem connect {}", fake.address))).unwrap();
    wait("the connection", || atem.known().is_some_and(|known| known.status == Status::Connected));
    fake.push(&[fake::stream_service(), fake::stream_state(4)]);
    wait("the stream", || atem.events().iter().any(|event| matches!(event, Event::Streaming { .. })));

    let status = cli::command(&mut atem, &args("atem")).unwrap();
    let check = cli::command(&mut atem, &args("atem check")).unwrap();
    assert!(status.text.contains("ATEM Mini Extreme ISO") && status.text.contains("1080p23.98"), "{}", status.text);
    let kept = std::fs::read_to_string(folder.join(FILE)).unwrap();
    drop(atem);
    let mut everything = vec![
        status.text,
        status.data.to_string(),
        check.text,
        check.data.to_string(),
        kept,
        format!("{:?}", fake.inner().names()),
    ];
    everything.extend(lines.lock().unwrap().iter().cloned());
    assert!(everything.iter().any(|text| text.contains("YouTube")), "the service's name may be shown");
    assert!(lines.lock().unwrap().iter().any(|line| line.contains("connected: ATEM Mini Extreme ISO")));
    for text in &everything {
        for secret in [fake::STREAM_KEY, "SECRET", fake::STREAM_URL, "rtmp"] {
            assert!(!text.contains(secret), "{secret} in: {text}");
        }
    }
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn one_connection_at_a_time_with_a_goodbye_before_the_next_and_at_the_end() {
    let fake = Fake::start(fake::studio(1));
    let (mut atem, folder) = atem("one", quiet());
    assert!(atem.known().is_none());
    atem.start().unwrap();
    assert!(atem.known().is_none(), "with no address kept, nothing is ever sent");
    assert!(atem.act(Action::Cut { me: 0 }).is_err());
    assert!(atem.connect("not an address").is_err());
    assert!(atem.connect("0.0.0.0").is_err());
    assert_eq!(address("192.168.10.240").unwrap().to_string(), "192.168.10.240:9910");

    let to = fake.address.to_string();
    atem.connect(&to).unwrap();
    wait("the connection", || atem.known().is_some_and(|known| known.status == Status::Connected));
    assert_eq!(fake.inner().sessions(), 1);
    assert_eq!(fake.inner().goodbyes, 0);
    // Connecting again ends the first conversation before the second begins.
    atem.connect(&to).unwrap();
    wait("the goodbye", || fake.inner().goodbyes >= 3);
    assert_eq!(fake.inner().goodbyes, 3, "goodbye is said three times, in case one is lost");
    wait("the connection", || atem.known().is_some_and(|known| known.status == Status::Connected));
    assert_eq!(fake.inner().sessions(), 1);
    // The address is kept, so the next start connects by itself.
    assert_eq!(load(Some(&folder.join(FILE))).address, to);
    drop(atem);
    wait("the goodbye", || {
        let inner = fake.inner();
        inner.sessions() == 0 && inner.goodbyes >= 6
    });
    assert_eq!(fake.inner().goodbyes, 6);

    let mut again = Atem::new(Some(folder.join(FILE)), quiet());
    again.timing = quick();
    again.start().unwrap();
    wait("the connection", || again.known().is_some_and(|known| known.status == Status::Connected));
    again.disconnect().unwrap();
    assert!(again.known().is_none());
    assert_eq!(load(Some(&folder.join(FILE))).address, "");
    let _ = std::fs::remove_dir_all(folder);
}

#[test]
fn the_commands_do_only_what_is_switched_on() {
    crate::i18n::with_language(crate::i18n::Language::English, || {
        let fake = Fake::start(fake::studio(1));
        let (mut atem, folder) = atem("commands", quiet());
        assert_eq!(*atem.config(), Config::default());
        assert!(atem.config().allowed.read_only(), "every switch is off as it comes");
        let status = cli::command(&mut atem, &args("atem")).unwrap();
        assert_eq!(status.text, "No ATEM is set up.\nAllowed to do: nothing (it only reads).");

        cli::command(&mut atem, &args(&format!("atem connect {}", fake.address))).unwrap();
        wait("the connection", || atem.known().is_some_and(|known| known.status == Status::Connected));
        assert!(atem.offered_actions().is_empty(), "nothing is offered while nothing is allowed");
        let refused = cli::command(&mut atem, &args("atem preview 3")).unwrap_err();
        assert!(refused.contains("switch (preview) is off"), "{refused}");
        assert!(cli::command(&mut atem, &args("atem allow everything")).is_err());

        let allowed = cli::command(&mut atem, &args("atem allow preview dsk-on-air")).unwrap();
        assert!(allowed.text.ends_with("Allowed to do: preview, dsk-on-air."), "{}", allowed.text);
        let sent = cli::command(&mut atem, &args("atem preview Camera 3")).unwrap();
        assert_eq!(sent.text, "Sent to the ATEM: preview 3.");
        cli::command(&mut atem, &args("atem dsk on")).unwrap();
        assert!(cli::command(&mut atem, &args("atem cut")).is_err(), "its own switch is still off");
        wait("the two actions", || fake.inner().received.len() >= 2);
        assert_eq!(fake.inner().received, [(*b"CPvI", vec![0, 0, 0, 3]), (*b"CDsL", vec![0, 1, 0, 0])]);
        let offered: Vec<String> = atem.offered_actions().iter().map(Action::said).collect();
        assert_eq!(offered.len(), 10 + 4, "a preview for each input, and each keyer on and off");
        assert!(offered.contains(&"preview 7".to_owned()) && offered.contains(&"dsk 2 off".to_owned()));
        assert!(atem.offered_triggers().contains(&Trigger::Program { me: 0, input: 1 }));

        // A transition is running: the preview is refused until it has finished.
        fake.push(&[fake::transition(0, true, 20, 100)]);
        wait("the transition", || atem.events().contains(&Event::Transition { me: 0, running: true }));
        let refused = cli::command(&mut atem, &args("atem preview 1")).unwrap_err();
        assert!(refused.contains("middle of a transition"), "{refused}");

        // The checks, and where our fill and key go.
        let check = cli::command(&mut atem, &args("atem check")).unwrap();
        assert!(
            check.text.starts_with("The ATEM is in 1080p23.98.\nThe ATEM chooses its video standard"),
            "{}",
            check.text
        );
        assert!(check.text.contains("The keyer is right for our fill and key.\nOur graphics are off air."));
        cli::command(&mut atem, &args("atem keyer 2 fill 7 key 8")).unwrap();
        let check = cli::command(&mut atem, &args("atem check")).unwrap();
        assert!(
            check.text.contains("Downstream keyer 2 takes its fill from Media Player 1, not SP Fill."),
            "{}",
            check.text
        );
        assert!(check.text.contains("Pre Multiplied Key is off on downstream keyer 2."));

        // The switches are kept, and can be taken away again.
        let kept = load(Some(&folder.join(FILE)));
        assert!(
            kept.allowed.has(Switch::Preview) && kept.allowed.has(Switch::DskOnAir) && !kept.allowed.has(Switch::Cut)
        );
        assert_eq!((kept.keyer, kept.fill, kept.key, kept.premultiplied), (1, 7, 8, true));
        cli::command(&mut atem, &args("atem forbid all")).unwrap();
        assert!(load(Some(&folder.join(FILE))).allowed.read_only());
        assert!(cli::command(&mut atem, &args("atem dsk off")).is_err());
        let _ = std::fs::remove_dir_all(folder);
    });
}

/// Reads a real switcher and prints what it says, for the first test on one. It runs only when
/// asked for by name with `--ignored` and `SP_ATEM_PROBE=ADDRESS` set, **and only on the owner's
/// word, with nothing on air**:
///
/// `SP_ATEM_PROBE=192.168.10.240 cargo test -p sp-app atem::tests::probe -- --ignored --nocapture`
///
/// It makes one connection that only reads, watches for a few seconds (`SP_ATEM_PROBE_WATCH`,
/// 5 by default) and says goodbye. With `SP_ATEM_PROBE_PREVIEW=1` it also moves the first mix
/// effect's preview to another input and puts it back as it found it: the one switch it turns
/// on is the preview's, so nothing else can be sent.
#[test]
#[ignore = "talks to a real switcher: only on the owner's word, with nothing on air"]
fn probe() {
    let Ok(typed) = std::env::var("SP_ATEM_PROBE") else { return };
    let to = address(&typed).unwrap();
    let mut switches = Switches::default();
    let move_preview = std::env::var("SP_ATEM_PROBE_PREVIEW").is_ok_and(|value| value == "1");
    switches.set(Switch::Preview, move_preview);
    let began = Instant::now();
    let log: Log = Arc::new(move |line: &str| println!("[{:7.3}] log: {line}", began.elapsed().as_secs_f64()));
    let client = Client::start(to, switches.clone(), Timing::default(), log).unwrap();
    while client.status() != Status::Connected {
        if client.status() == Status::Refused || began.elapsed() > Duration::from_secs(15) {
            println!("not connected: {:?} after {:.1} s", client.status(), began.elapsed().as_secs_f64());
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    println!("connected and read in {:.3} s", began.elapsed().as_secs_f64());
    let state = client.known().state;
    println!("model: {:?} (number {:?}), protocol {:?}", state.product, state.model, state.version);
    let format = checks::format_match(&state);
    println!("video standard: {:?} -> {format:?}", state.video_mode);
    println!("supported standards: {:?}", state.supported_modes);
    println!("auto mode: {:?}", state.auto_mode);
    for (id, input) in &state.inputs {
        println!("input {id}: {:?} {:?}", input.name, input.short);
    }
    for (me, mix) in &state.mix_effects {
        println!(
            "mix effect {me}: program {:?} preview {:?} in transition {} (style {}, {} frames left, position {})",
            mix.program, mix.preview, mix.in_transition, mix.style, mix.frames_left, mix.position
        );
        for (keyer, key) in &mix.keyers {
            println!("  upstream keyer {keyer}: {key:?}");
        }
    }
    for (keyer, key) in &state.downstream_keyers {
        println!("downstream keyer {keyer}: {key:?}");
    }
    println!("tally: {:?}", state.tally);
    println!("macros: {:?}; {:?}", state.macros, state.macro_run);
    println!("streaming: {:?}", state.streaming);
    println!("recording: {:?}", state.recording);
    let wanted = KeyerWanted { keyer: 0, fill: 7, key: 8, premultiplied: true };
    println!("format warning: {:?}", format.warning());
    println!("keyer check (fill 7, key 8, premultiplied): {:?}", checks::keyer_check(&state, &wanted));
    println!("input 7 on air: {:?}", checks::on_air(&state, 7));

    let watch = std::env::var("SP_ATEM_PROBE_WATCH").ok().and_then(|secs| secs.parse().ok()).unwrap_or(5);
    let until = Instant::now() + Duration::from_secs(watch);
    while Instant::now() < until {
        for event in client.events() {
            println!("[{:7.3}] event: {event:?}", began.elapsed().as_secs_f64());
        }
        std::thread::sleep(Duration::from_millis(20));
    }

    if move_preview {
        let state = client.known().state;
        let mix = &state.mix_effects[&0];
        let (program, found) = (mix.program, mix.preview.unwrap());
        // Another camera input: never the program's, so a slip could show nothing new.
        let other =
            (1..=8).find(|input| *input != found && Some(*input) != program && state.inputs.contains_key(input));
        let Some(other) = other else {
            println!("preview: no other input to move it to");
            return;
        };
        let preview_is = |input: u16| {
            let began = Instant::now();
            while began.elapsed() < Duration::from_secs(3) {
                if client.known().state.mix_effects[&0].preview == Some(input) {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        };
        for (to, what) in [(other, "moved"), (found, "put back")] {
            let action = Action::Preview { me: 0, input: to };
            if let Some(refusal) = action.refusal(&client.known().state, &switches) {
                println!("preview: refused ({refusal})");
                break;
            }
            let asked = Instant::now();
            client.act(action);
            println!(
                "preview {what} to {to}: {} after {:.0} ms",
                preview_is(to),
                asked.elapsed().as_secs_f64() * 1000.0
            );
        }
        let now = client.known().state;
        println!(
            "preview as found: {}; program untouched: {}",
            now.mix_effects[&0].preview == Some(found),
            now.mix_effects[&0].program == program
        );
        for event in client.events() {
            println!("[{:7.3}] event: {event:?}", began.elapsed().as_secs_f64());
        }
    }
    drop(client);
    println!("goodbye said after {:.1} s", began.elapsed().as_secs_f64());
}
