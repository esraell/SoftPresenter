//! The connection against the pretend switcher on this computer (`fake`): never a real one.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::action::tests::{all_on, every_action};
use super::client::Client;
use super::fake::{self, Fake};
use super::session::Timing;
use super::state::{MixOption, Mixer, RecordState, StreamState};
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

/// The next events, once there are so many. The client's status changes a moment before its event
/// is sent, so looking right after `wait` for a status can come too early.
fn told(client: &Client, wanted: usize) -> Vec<Event> {
    let mut events = Vec::new();
    wait("the events", || {
        events.extend(client.events());
        events.len() >= wanted
    });
    events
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
    assert_eq!(told(&client, 1), [Event::Connected], "reading the state for the first time changes nothing");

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
    let audio = state.audio.as_ref().unwrap();
    assert_eq!(audio.mixer, Mixer::Fairlight);
    assert_eq!(audio.inputs.keys().copied().collect::<Vec<_>>(), [1, 2, 3, 4, 5, 6, 7, 8, 1301, 1302]);
    let sources = |input: u16| audio.inputs[&input].iter().map(|channel| channel.source).collect::<Vec<_>>();
    assert_eq!((sources(1), sources(7)), (vec![-256, -255], vec![-65280]));
    let fill = &audio.inputs[&7][0];
    assert_eq!((fill.mix, fill.offers.as_slice(), fill.level), (Some(MixOption::Off), &MixOption::ALL[..], 0));
    assert_eq!(audio.inputs[&2][0].level, -1200);
    let microphone = &audio.inputs[&1301][0];
    assert_eq!(
        (microphone.mix, microphone.offers.as_slice()),
        (Some(MixOption::On), &[MixOption::Off, MixOption::On][..])
    );

    // The checks, on what it read.
    let format = checks::format_match(&state);
    let film = checks::OutputMode { width: 1920, height: 1080, rate: (24000, 1001), interlaced: false };
    assert!(format.agrees_with(&film));
    assert!(format.warning().is_some(), "the switcher chooses its standard by itself");
    let wanted = KeyerWanted { keyer: 0, fill: 7, key: 8, premultiplied: true };
    assert_eq!(checks::keyer_check(&state, &wanted), []);
    assert!(!checks::on_air(&state, 7).is_on());
    assert_eq!(checks::fill_sound(&state, 7), FillSound::Off);
}

#[test]
fn what_changes_on_the_switcher_comes_out_as_events() {
    let fake = Fake::start(fake::studio(1));
    let client = connected(&fake, Switches::default());
    assert_eq!(told(&client, 1), [Event::Connected]);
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
    assert_eq!(told(&client, 1), [Event::Connected]);

    fake.set_gone(true);
    wait("the loss to be noticed", || client.status() != Status::Connected);
    assert_eq!(told(&client, 1), [Event::Disconnected]);
    assert_eq!(client.known().state.mix_effects[&0].program, Some(1), "what it last said is kept");

    // It comes back just as it was: connected, and nothing else is told.
    fake.set_gone(false);
    wait("the connection again", || client.status() == Status::Connected);
    assert_eq!(told(&client, 1), [Event::Connected], "a blip on the network is not a camera change");

    // It comes back with camera 3 on program: that one change is told.
    fake.set_gone(true);
    wait("the loss to be noticed", || client.status() != Status::Connected);
    fake.inner().dump = fake::studio(3);
    fake.set_gone(false);
    wait("the connection again", || client.status() == Status::Connected);
    assert_eq!(
        told(&client, 5),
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
    let state = client.known().state;
    let wanted: Vec<([u8; 4], Vec<u8>)> = actions.iter().flat_map(|action| action.encode(&state)).collect();
    assert_eq!(wanted.len(), actions.len());
    assert_eq!(fake.inner().received, wanted, "each once and in order (their bytes are checked in `action`)");
    // Still never what has no switch.
    for name in NEVER_SENT {
        client.raw(*name, vec![0; 8]);
    }
    client.raw(*b"TiRq", Vec::new());
    wait("the read", || fake.inner().names().last().is_some_and(|name| name == "TiRq"));
    assert_eq!(fake.inner().received.len(), actions.len() + 1);
}

/// The address and the switches aren't lost to one start that couldn't read them.
#[test]
fn a_damaged_file_is_kept_aside_told_and_never_saved_over() {
    let mut config = Config { address: "192.168.10.240".to_owned(), ..Config::default() };
    config.allowed.set(Switch::Cut, true);
    let good = serde_json::to_vec_pretty(&config).unwrap();
    crate::whole_file::tests::check_loader(
        FILE,
        crate::whole_file::What::Atem,
        &good,
        |path| load(Some(path), None).1,
        |path| save(Some(path), &Config::default(), None).unwrap(),
    );
}

/// A later version's file, read after going back to this one: a switch this one doesn't know
/// allows nothing, and the address and the other switches are kept.
#[test]
fn a_switch_this_version_doesnt_know_leaves_the_rest_as_it_was() {
    let dir = crate::whole_file::tests::TestDir::new("atem-later");
    let later = r#"{"address": "192.168.10.240:9910", "allowed": ["cut", "later"]}"#;
    std::fs::write(dir.0.join("atem-on-here.json"), format!(r#"{{"connect": true, "settings": {later}}}"#)).unwrap();
    let (config, unread) = load(Some(&dir.0.join(FILE)), Some("here"));
    assert_eq!((config.address.as_str(), unread), ("192.168.10.240:9910", None));
    assert_eq!(config.allowed.on().collect::<Vec<_>>(), [Switch::Cut]);
}

/// An `Atem` with its file in a folder of the test's own, and short waits.
fn atem(name: &str, log: Log) -> (Atem, std::path::PathBuf) {
    let folder = crate::test_folder::folder().join(format!("sp-atem-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let mut atem = Atem::at(Some(folder.join(FILE)), log, Some("here".to_owned()));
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
    assert_eq!(load(Some(&folder.join(FILE)), None).0.address, to);
    drop(atem);
    wait("the goodbye", || {
        let inner = fake.inner();
        inner.sessions() == 0 && inner.goodbyes >= 6
    });
    assert_eq!(fake.inner().goodbyes, 6);

    let mut again = Atem::at(Some(folder.join(FILE)), quiet(), Some("here".to_owned()));
    again.timing = quick();
    again.start().unwrap();
    wait("the connection", || again.known().is_some_and(|known| known.status == Status::Connected));
    again.disconnect();
    assert!(again.known().is_none());
    assert_eq!(load(Some(&folder.join(FILE)), None).0.address, "");
    let _ = std::fs::remove_dir_all(folder);
}

/// What is allowed holds until the app quits when it couldn't be saved, every switch of it, and the
/// reply says so (`not_saved`).
#[test]
fn a_change_that_couldnt_be_saved_is_made_and_says_so_in_its_reply() {
    let (mut atem, folder) = atem("not-saved", quiet());
    // A file where the folder goes: nothing can be written there.
    let _ = std::fs::remove_file(&folder);
    std::fs::write(&folder, "in the way").unwrap();
    let words: Vec<&str> = Switch::ALL.into_iter().map(Switch::word).collect();
    let reply = cli::command(&mut atem, &args(&format!("atem allow {}", words.join(" ")))).expect("made");
    assert!(reply.warnings.iter().any(|warning| warning.code == "not_saved"), "{reply:?}");
    assert_eq!(reply.data["applied"], true, "not to be sent again");
    assert_eq!(atem.config().allowed.on().count(), words.len(), "every one of them");
    std::fs::remove_file(&folder).unwrap();
    let reply = cli::command(&mut atem, &args("atem forbid all")).expect("made");
    assert!(reply.warnings.is_empty(), "{reply:?}");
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
        let kept = load(Some(&folder.join(FILE)), Some("here")).0;
        assert!(
            kept.allowed.has(Switch::Preview) && kept.allowed.has(Switch::DskOnAir) && !kept.allowed.has(Switch::Cut)
        );
        assert_eq!((kept.keyer, kept.fill, kept.key, kept.premultiplied), (1, 7, 8, true));
        cli::command(&mut atem, &args("atem forbid all")).unwrap();
        assert!(load(Some(&folder.join(FILE)), Some("here")).0.allowed.read_only());
        assert!(cli::command(&mut atem, &args("atem dsk off")).is_err());
        let _ = std::fs::remove_dir_all(folder);
    });
}

/// An input's sound, through `sp atem`'s own commands: listed as the mixer has it, refused while
/// the audio switch is off, set once it is on (the bytes exactly, every channel of a split
/// input), read back from what the switcher then says with nothing else of the input changed,
/// and refused again once the switch is off.
#[test]
fn an_inputs_sound_is_set_only_with_its_switch_on_and_read_back() {
    crate::i18n::with_language(crate::i18n::Language::English, || {
        let fake = Fake::start(fake::studio(1));
        let (mut atem, folder) = atem("audio", quiet());
        assert!(cli::command(&mut atem, &args("atem audio")).unwrap_err().contains("isn't connected"));
        cli::command(&mut atem, &args(&format!("atem connect {}", fake.address))).unwrap();
        wait("the connection", || atem.known().is_some_and(|known| known.status == Status::Connected));

        let listed = cli::command(&mut atem, &args("atem audio")).unwrap();
        assert!(listed.text.starts_with("Sound mixer: Fairlight.\n"), "{}", listed.text);
        assert!(
            listed
                .text
                .contains("\nInput 1 (Camera 1): left off (muted), fader 0.0 dB; right off (muted), fader 0.0 dB.\n"),
            "{}",
            listed.text
        );
        assert!(listed.text.contains("\nInput 2 (Camera 2): off (muted), fader -12.0 dB.\n"), "{}", listed.text);
        assert!(listed.text.contains("\nInput 7 (SP Fill): off (muted), fader 0.0 dB.\n"), "{}", listed.text);
        assert!(listed.text.contains("\nInput 1301: on, fader 0.0 dB.\n"), "{}", listed.text);
        assert!(listed.text.ends_with("is off in the ATEM\u{2019}s mixer, so the video sound sent with the fill doesn\u{2019}t go into the program."));
        assert_eq!(listed.data["mixer"], "fairlight");
        assert_eq!(listed.data["fill_sound"], "off");
        assert_eq!(listed.data["inputs"][6]["input"], 7);
        assert_eq!(listed.data["inputs"][6]["channels"][0]["mix"], "off");
        assert_eq!(listed.data["inputs"][6]["channels"][0]["source"], -65280);
        let status = cli::command(&mut atem, &args("atem")).unwrap();
        assert!(
            status.text.contains(
                "\nSound mixer: Fairlight, 10 inputs (sp atem audio lists them). The sound of SP Fill (input 7) is off"
            ),
            "{}",
            status.text
        );

        // The switch is off: refused, and nothing sent.
        let refused = cli::command(&mut atem, &args("atem audio 7 on")).unwrap_err();
        assert!(refused.contains("switch (audio) is off"), "{refused}");
        assert!(atem.offered_actions().is_empty());

        // Only the audio switch on: the one change goes, and comes back as the switcher tells it.
        let allowed = cli::command(&mut atem, &args("atem allow audio")).unwrap();
        assert!(allowed.text.ends_with("Allowed to do: audio."), "{}", allowed.text);
        let sent = cli::command(&mut atem, &args("atem audio 7 on")).unwrap();
        assert_eq!(sent.text, "Sent to the ATEM: audio 7 on.");
        wait("the change", || !fake.inner().received.is_empty());
        let mut fill_on = vec![0x01, 0x00, 0x00, 0x07, 0, 0, 0, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01, 0x00];
        fill_on.extend_from_slice(&[0; 28]);
        fill_on.extend_from_slice(&[0x02, 0, 0, 0]);
        assert_eq!(fake.inner().received, [(*b"CFSP", fill_on)]);
        let fill = |atem: &Atem| atem.known().unwrap().state.audio.unwrap().inputs[&7].clone();
        wait("the read-back", || fill(&atem)[0].mix == Some(MixOption::On));
        assert_eq!((fill(&atem)[0].level, fill(&atem)[0].source), (0, -65280));
        assert_eq!(fake.inner().sound[&(7, -65280)], fake::Sound { takes: 7, mix: 2, fader: 0, gain: 0 });
        let check = cli::command(&mut atem, &args("atem check")).unwrap();
        assert!(check.text.ends_with("The sound of SP Fill (input 7) is on in the ATEM\u{2019}s mixer, so the video sound sent with the fill goes into the program."), "{}", check.text);
        assert_eq!(check.data["fill_sound"], "on");
        assert!(
            cli::command(&mut atem, &args("atem audio"))
                .unwrap()
                .text
                .contains("\nInput 7 (SP Fill): on, fader 0.0 dB.\n")
        );

        // Camera 2's fader and gain stay as they were: the mask names the mix option alone.
        cli::command(&mut atem, &args("atem audio Camera 2 afv")).unwrap();
        let camera = |atem: &Atem| atem.known().unwrap().state.audio.unwrap().inputs[&2][0].clone();
        wait("camera 2", || camera(&atem).mix == Some(MixOption::Afv));
        assert_eq!(camera(&atem).level, -1200);
        assert_eq!(fake.inner().sound[&(2, -65280)], fake::Sound { takes: 7, mix: 4, fader: -1200, gain: 300 });
        // A split input: both its channels.
        cli::command(&mut atem, &args("atem audio 1 on")).unwrap();
        wait("camera 1", || fake.inner().received.len() >= 4);
        let channels: Vec<i64> = fake.inner().received[2..]
            .iter()
            .map(|(name, body)| {
                assert_eq!(name, b"CFSP");
                i64::from_be_bytes(body[8..16].try_into().unwrap())
            })
            .collect();
        assert_eq!(channels, [-256, -255]);
        wait("both channels", || {
            atem.known().unwrap().state.audio.unwrap().inputs[&1].iter().all(|c| c.mix == Some(MixOption::On))
        });
        // What can't be: a microphone following a picture, an input the mixer hasn't.
        assert!(cli::command(&mut atem, &args("atem audio 1301 afv")).unwrap_err().contains("can't be set to AFV"));
        assert!(cli::command(&mut atem, &args("atem audio 99 on")).unwrap_err().contains("has no input 99"));
        assert!(cli::command(&mut atem, &args("atem audio 7 loud")).is_err());
        let offered: Vec<String> = atem.offered_actions().iter().map(Action::said).collect();
        assert_eq!(offered.len(), 8 * 3 + 2 * 2, "each input's options, the microphones without AFV");
        assert!(offered.contains(&"audio 7 on".to_owned()) && !offered.contains(&"audio 1301 afv".to_owned()));

        // Off again: refused, and nothing more sent.
        cli::command(&mut atem, &args("atem forbid audio")).unwrap();
        assert!(cli::command(&mut atem, &args("atem audio 7 off")).unwrap_err().contains("switch (audio) is off"));
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(fake.inner().received.len(), 4);
        assert!(load(Some(&folder.join(FILE)), Some("here")).0.allowed.read_only());
        let _ = std::fs::remove_dir_all(folder);
    });
}

/// The classic mixer: one `CAMI`, and the `AMIP` that comes back, with the gain as it was.
#[test]
fn an_inputs_sound_on_the_classic_mixer() {
    let classic = fake::Sound { takes: 0, mix: 0, fader: 0, gain: 16384 };
    let dump = vec![
        [
            fake::version(2, 30),
            fake::product("ATEM Television Studio HD", 0x05),
            fake::mixer(true, 8),
            fake::input(7, "SP Fill", "SPF"),
            fake::classic_input(7, classic),
            fake::classic_input(8, classic),
            wire::command(b"InCm", &[1, 0, 0, 0]),
        ]
        .concat(),
    ];
    let fake = Fake::start(dump);
    {
        let mut inner = fake.inner();
        inner.classic = true;
        inner.sound = [((7, 0), classic), ((8, 0), classic)].into();
    }
    let mut switches = Switches::default();
    switches.set(Switch::Audio, true);
    let client = connected(&fake, switches.clone());
    let state = client.known().state;
    let audio = state.audio.as_ref().unwrap();
    assert_eq!(audio.mixer, Mixer::Classic);
    assert_eq!(audio.inputs[&7][0].mix, Some(MixOption::Off));
    assert_eq!(audio.inputs[&7][0].level, -602, "16384 is half of 0 dB's 32768: -6.02 dB");
    let action = Action::AudioMix { input: 7, mix: MixOption::On };
    assert_eq!(action.refusal(&state, &switches), None);
    client.act(action);
    wait("the change", || !fake.inner().received.is_empty());
    assert_eq!(fake.inner().received, [(*b"CAMI", vec![0x01, 0, 0, 7, 1, 0, 0x80, 0, 0, 0, 0, 0])]);
    wait("the read-back", || client.known().state.audio.unwrap().inputs[&7][0].mix == Some(MixOption::On));
    assert_eq!(client.known().state.audio.unwrap().inputs[&7][0].level, -602, "the gain is left as it was");
    assert_eq!(fake.inner().sound[&(7, 0)], fake::Sound { takes: 0, mix: 1, fader: 0, gain: 16384 });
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
    match &state.audio {
        Some(audio) => {
            println!("sound mixer: {:?}", audio.mixer);
            for (input, channels) in &audio.inputs {
                println!("  sound of input {input}: {channels:?}");
            }
        }
        None => println!("sound mixer: not said"),
    }
    println!("fill's sound (input 7): {:?}", checks::fill_sound(&state, 7));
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

/// Sets one input's sound in a real switcher's mixer and reads it back, through `sp atem`'s own
/// commands with a data folder of its own: `atem connect`, `atem audio`, `atem allow audio`,
/// `atem audio INPUT OPTION`, `atem audio`, `atem forbid audio`, `atem disconnect`. The audio
/// switch is the only one ever on, so nothing else can be sent. It runs only when asked for by
/// name with `--ignored`, `SP_ATEM_PROBE=ADDRESS` and `SP_ATEM_PROBE_AUDIO="7 on"` set, **and
/// only on the owner's word for that change**; it sends nothing while the switcher streams or
/// records:
///
/// `SP_ATEM_PROBE=192.168.10.240 SP_ATEM_PROBE_AUDIO="7 on" cargo test -p sp-app atem::tests::probe_audio -- --ignored --nocapture`
#[test]
#[ignore = "changes a real switcher's sound: only on the owner's word for that change"]
fn probe_audio() {
    let (Ok(typed), Ok(change)) = (std::env::var("SP_ATEM_PROBE"), std::env::var("SP_ATEM_PROBE_AUDIO")) else {
        return;
    };
    let change: Vec<&str> = change.split_whitespace().collect();
    let [input, option] = change[..] else { panic!("SP_ATEM_PROBE_AUDIO is INPUT on|off|afv") };
    let (input, wanted): (u16, MixOption) = (input.parse().unwrap(), MixOption::from_word(option).unwrap());
    let began = Instant::now();
    let folder = crate::test_folder::folder().join(format!("sp-atem-probe-audio-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let log: Log = Arc::new(move |line: &str| println!("[{:7.3}] log: {line}", began.elapsed().as_secs_f64()));
    let mut atem = Atem::at(Some(folder.join(FILE)), log, Some("here".to_owned()));
    let say = |atem: &mut Atem, words: &str| {
        let reply = cli::command(atem, &args(words));
        match &reply {
            Ok(reply) => println!("$ sp {words}\n{}", reply.text),
            Err(error) => println!("$ sp {words}\nrefused: {error}"),
        }
        reply
    };
    say(&mut atem, &format!("atem connect {typed}")).unwrap();
    while atem.known().is_none_or(|known| known.status != Status::Connected) {
        assert!(began.elapsed() < Duration::from_secs(15), "not connected: {:?}", atem.known().map(|k| k.status));
        std::thread::sleep(Duration::from_millis(5));
    }
    let before = atem.known().unwrap().state;
    let channels = |state: &AtemState| state.audio.as_ref().and_then(|audio| audio.inputs.get(&input).cloned());
    println!("input {input}'s sound before: {:?}", channels(&before));
    say(&mut atem, "atem audio").unwrap();
    let idle = before.streaming.as_ref().is_none_or(|streaming| streaming.state == StreamState::Idle)
        && before.recording.as_ref().is_none_or(|recording| recording.state == RecordState::Idle);
    if !idle {
        println!("the switcher is streaming or recording: nothing sent");
    } else if channels(&before).is_some_and(|all| all.iter().all(|channel| channel.mix == Some(wanted))) {
        println!("input {input}'s sound is already {}: nothing sent", wanted.word());
    } else {
        say(&mut atem, "atem allow audio").unwrap();
        let asked = Instant::now();
        let sent = say(&mut atem, &format!("atem audio {input} {}", wanted.word()));
        if sent.is_ok() {
            let read_back = |atem: &Atem| {
                channels(&atem.known().unwrap().state).is_some_and(|all| all.iter().all(|c| c.mix == Some(wanted)))
            };
            while !read_back(&atem) && asked.elapsed() < Duration::from_secs(3) {
                std::thread::sleep(Duration::from_millis(5));
            }
            println!(
                "read back as {}: {} after {:.0} ms",
                wanted.word(),
                read_back(&atem),
                asked.elapsed().as_secs_f64() * 1000.0
            );
        }
        say(&mut atem, "atem forbid audio").unwrap();
    }
    let after = atem.known().unwrap().state;
    println!("input {input}'s sound after: {:?}", channels(&after));
    say(&mut atem, "atem audio").unwrap();
    // Everything else as it was: the input's sound put back as found, and the rest compared.
    let mut unchanged = after.clone();
    if let (Some(audio), Some(found)) = (unchanged.audio.as_mut(), channels(&before)) {
        audio.inputs.insert(input, found);
    }
    let same = |name: &str, equal: bool| println!("{name} as before: {equal}");
    same("program, preview and transitions", unchanged.mix_effects == before.mix_effects);
    same("downstream keyers", unchanged.downstream_keyers == before.downstream_keyers);
    same(
        "streaming and recording",
        (&unchanged.streaming, &unchanged.recording) == (&before.streaming, &before.recording),
    );
    same("the rest of the sound mixer", unchanged.audio == before.audio);
    say(&mut atem, "atem disconnect").unwrap();
    drop(atem);
    let _ = std::fs::remove_dir_all(&folder);
    println!("goodbye said after {:.1} s", began.elapsed().as_secs_f64());
}

/// Each switcher command on plan and apply (`commands::settings::studio`): the plan changes
/// nothing kept, sends nothing and opens no connection, and is refused as the command is, by the
/// action's own switch first of all, off as it comes; carried out, it does what the command does.
#[test]
fn a_plan_for_the_switcher_sends_nothing_and_does_what_the_command_does() {
    use crate::commands::settings::studio::{apply_switcher, plan_switcher};
    crate::i18n::with_language(crate::i18n::Language::English, || {
        let fake = Fake::start(fake::studio(1));
        let (mut atem, folder) = atem("plans", quiet());
        for typed in ["atem on", "atem cut", "atem stream start", "atem connect nowhere"] {
            let refused = plan_switcher(&atem, &args(typed)).expect_err(typed);
            assert_eq!(refused, cli::command(&mut atem, &args(typed)).unwrap_err(), "{typed}");
        }
        let connect = plan_switcher(&atem, &args(&format!("atem connect {}", fake.address))).unwrap();
        assert!(atem.known().is_none(), "the plan opened no connection");
        assert_eq!(*atem.config(), Config::default(), "and kept nothing");
        assert!(apply_switcher(&mut atem, connect).is_ok());
        wait("the connection", || atem.known().is_some_and(|known| known.status == Status::Connected));
        assert!(atem.config().allowed.read_only(), "every switch is off as it comes");

        // Whatever is done on the switcher is refused by its own switch, as the command is.
        for typed in [
            "atem cut",
            "atem auto",
            "atem program 2",
            "atem preview 3",
            "atem dsk on",
            "atem dsk tie on",
            "atem dsk fill 7",
            "atem dsk premultiplied on",
            "atem usk on",
            "atem macro run 1",
            "atem macro stop",
            "atem label 1 Pulpit",
            "atem stream start",
            "atem record start",
            "atem audio 7 on",
        ] {
            let refused = plan_switcher(&atem, &args(typed)).expect_err(typed);
            assert_eq!(refused, cli::command(&mut atem, &args(typed)).unwrap_err(), "{typed}");
        }

        let allow = plan_switcher(&atem, &args("atem allow preview")).unwrap();
        assert!(atem.config().allowed.read_only(), "the plan turned nothing on");
        assert!(apply_switcher(&mut atem, allow).is_ok_and(|said| said.text.ends_with("Allowed to do: preview.")));
        let preview = plan_switcher(&atem, &args("atem preview Camera 3")).unwrap();
        assert_eq!(preview.words(), "Do this on the ATEM: preview 3.");
        assert!(fake.inner().received.is_empty(), "the plan sent nothing");
        let stale = plan_switcher(&atem, &args("atem preview 2")).unwrap();
        let sent = apply_switcher(&mut atem, preview).map_err(|refusal| refusal.0.text).unwrap();
        assert_eq!(sent.text, "Sent to the ATEM: preview 3.");
        wait("the preview", || !fake.inner().received.is_empty());
        assert_eq!(fake.inner().received, [(*b"CPvI", vec![0, 0, 0, 3])]);

        // The switch turned off after a plan was made: the plan doesn't go through.
        let keyer = plan_switcher(&atem, &args("atem keyer 2 fill 7 key 8")).unwrap();
        let forbid = plan_switcher(&atem, &args("atem forbid all")).unwrap();
        assert!(apply_switcher(&mut atem, forbid).is_ok());
        assert!(
            apply_switcher(&mut atem, stale).is_err_and(|refusal| refusal.0.text.contains("switch (preview) is off"))
        );
        assert_eq!(fake.inner().received.len(), 1, "nothing more was sent");
        cli::command(&mut atem, &args("atem keyer 1 fill 5 key 6")).unwrap();
        let refused = apply_switcher(&mut atem, keyer).expect_err("the keyer moved since").0;
        assert_eq!((refused.code.as_deref(), atem.wanted().keyer), (Some("changed"), 0));

        for typed in ["atem off", "atem on", "atem disconnect"] {
            let plan = plan_switcher(&atem, &args(typed)).unwrap();
            assert!(!format!("{} {}", plan.words(), plan.data()).contains("127.0.0.1"), "{typed}: the address");
            assert!(apply_switcher(&mut atem, plan).is_ok(), "{typed}");
        }
        assert_eq!((atem.config().address.as_str(), atem.known().is_none()), ("", true));
        let _ = std::fs::remove_dir_all(folder);
    });
}
