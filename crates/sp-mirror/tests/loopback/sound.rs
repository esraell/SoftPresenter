//! The sound's part of the end-to-end tests: a sender's packets, as an iPhone sends them, and
//! what comes out on standard output. The sound is a tone of 1000 Hz, 0.4 loud on the left and
//! 0.2 on the right, coded once with Apple's own encoders (as a phone's is) and kept in
//! `tests/data`: each packet behind its length as two bytes, big end first. (AAC-ELD at a phone's
//! rate is not exact: decoded, the tone's loudest is between 0.37 and 0.45.)

use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering};

use aws_lc_rs::cipher::{AES_128, EncryptingKey, EncryptionContext, UnboundCipherKey};
use aws_lc_rs::iv::FixedLength;

use super::*;

pub const ELD: &[u8] = include_bytes!("../data/tone.aac-eld");
pub const LC: &[u8] = include_bytes!("../data/tone.aac-lc");
pub const ALAC: &[u8] = include_bytes!("../data/tone.alac");
/// The `eiv` that [`Sender::setup_session`] gives.
const IV: [u8; 16] = [3; 16];
/// The seconds from 1900 to 1970, which a sync packet's time has in it and a picture's has not.
const FROM_1900: u64 = 2_208_988_800;

/// A piece of sound as it came out on standard output.
pub struct Heard {
    pub stamp: u64,
    pub session: u32,
    pub at: Instant,
    /// Left and right in turn.
    pub samples: Vec<f32>,
}

impl Heard {
    pub fn new(stamp: u64, session: u32, at: Instant, bytes: &[u8]) -> Heard {
        let samples = bytes.as_chunks::<4>().0.iter().map(|four| f32::from_le_bytes(*four)).collect();
        Heard { stamp, session, at, samples }
    }
}

fn packets(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut rest = bytes;
    while let [high, low, after @ ..] = rest {
        let (packet, after) = after.split_at(usize::from(u16::from_be_bytes([*high, *low])));
        out.push(packet.to_vec());
        rest = after;
    }
    out
}

/// The sender's side of the sound stream.
pub struct SoundOut {
    socket: UdpSocket,
    control: UdpSocket,
    data_port: u16,
    control_port: u16,
    key: [u8; 16],
    /// Samples in a packet, and the packets already coded, sent over and over.
    samples: u32,
    packets: Vec<Vec<u8>>,
    /// Each packet is sent this often: with the two before it, as AAC-ELD is.
    copies: u16,
    pub sent: u32,
    /// The first sample's time, in nanoseconds on the sender's clock.
    pub began: u64,
}

/// The first packet's number, near where the numbers go round, and its first sample's.
const FIRST_SEQ: u16 = 65_500;
const FIRST_RTP: u32 = u32::MAX - 10_000;

impl SoundOut {
    /// Asks for the sound stream and nothing else, and gives its ports.
    pub fn setup(sender: &mut Sender, key: &[u8; 16], (compression, samples): (u64, u32), coded: &[u8]) -> SoundOut {
        let socket = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let control = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        // Never read with a time limit: on Windows a packet that comes just as a read's time is up
        // can be lost, and with it the receiver's one request.
        control.set_nonblocking(true).unwrap();
        let number = |value: u64| Value::Integer(value.into());
        let body = plist_bytes(&dict(vec![(
            "streams",
            Value::Array(vec![dict(vec![
                ("type", number(96)),
                ("ct", number(compression)),
                ("spf", number(samples.into())),
                ("controlPort", number(control.local_addr().unwrap().port().into())),
            ])]),
        )]));
        let (status, body) =
            sender.request("SETUP", "rtsp://127.0.0.1/1", Some("application/x-apple-binary-plist"), &body);
        assert_eq!(status, 200);
        let answer = Value::from_reader(std::io::Cursor::new(body)).unwrap();
        let stream = answer.as_dictionary().unwrap().get("streams").unwrap().as_array().unwrap()[0].clone();
        let port = |key: &str| stream.as_dictionary().unwrap().get(key).unwrap().as_unsigned_integer().unwrap() as u16;
        let (data_port, control_port) = (port("dataPort"), port("controlPort"));
        assert!(data_port != 0 && control_port != 0);
        let copies = if compression == 8 { 3 } else { 1 };
        let packets = packets(coded);
        let began = 50_000_000_000;
        SoundOut { socket, control, data_port, control_port, key: *key, samples, packets, copies, sent: 0, began }
    }

    fn packet(&self, number: u32) -> Vec<u8> {
        let mut body = self.packets[number as usize % self.packets.len()].clone();
        let whole = body.len() / 16 * 16;
        EncryptingKey::cbc(UnboundCipherKey::new(&AES_128, &self.key).unwrap())
            .unwrap()
            .less_safe_encrypt(&mut body[..whole], EncryptionContext::Iv128(FixedLength::from(&IV)))
            .unwrap();
        let mut out = vec![0x80, 0x60];
        out.extend(FIRST_SEQ.wrapping_add(number as u16).to_be_bytes());
        out.extend(FIRST_RTP.wrapping_add(number * self.samples).to_be_bytes());
        out.extend([0; 4]);
        out.extend(body);
        out
    }

    /// When this packet's first sample belongs, in nanoseconds on the sender's clock.
    pub fn time(&self, number: u32) -> u64 {
        self.began + u64::from(number) * u64::from(self.samples) * 1_000_000_000 / 44_100
    }

    /// Says when the next packet to be sent belongs.
    pub fn sync(&self) {
        let time = self.time(self.sent);
        let fraction = (u128::from(time % 1_000_000_000) << 32).div_ceil(1_000_000_000) as u64;
        let ntp = ((time / 1_000_000_000 + FROM_1900) << 32) | fraction;
        let mut packet = vec![0x80, 0xd4, 0, 4];
        packet.extend(FIRST_RTP.wrapping_add(self.sent * self.samples).to_be_bytes());
        packet.extend(ntp.to_be_bytes());
        packet.extend([0; 4]);
        self.control.send_to(&packet, (Ipv4Addr::LOCALHOST, self.control_port)).unwrap();
    }

    fn put(&self, packet: &[u8]) {
        self.socket.send_to(packet, (Ipv4Addr::LOCALHOST, self.data_port)).unwrap();
    }

    /// Sends the next packet, unless `lost` says that one never arrives.
    pub fn send(&mut self, lost: impl Fn(u32) -> bool) {
        for back in (0..u32::from(self.copies)).rev() {
            if let Some(number) = self.sent.checked_sub(back)
                && !lost(number)
            {
                self.put(&self.packet(number));
            }
        }
        self.sent += 1;
    }

    /// Sends this many at the pace a sender does, with a sync before the first and each hundred.
    fn play(&mut self, count: u32, lost: impl Fn(u32) -> bool) {
        let (start, first) = (Instant::now(), self.sent);
        while self.sent < first + count {
            if (self.sent - first).is_multiple_of(100) {
                self.sync();
                std::thread::sleep(Duration::from_millis(2));
            }
            self.send(&lost);
            let due = Duration::from_nanos(self.time(self.sent) - self.time(first));
            std::thread::sleep(due.saturating_sub(start.elapsed()));
        }
    }

    /// The packets the receiver asked for again since the last look: the first, and how many.
    fn asked(&self) -> Vec<(u32, u16)> {
        std::iter::from_fn(|| request(&self.control)).collect()
    }

    /// Plays this many, all but the packet `again`, which is sent when it is asked for: at once,
    /// as a phone does, not between two packets.
    fn play_sending_again(&mut self, count: u32, again: u32) {
        let answer = [&[0x80, 0xd6, 0, 1][..], &self.packet(again)].concat();
        let (control, to) = (self.control.try_clone().unwrap(), (Ipv4Addr::LOCALHOST, self.control_port));
        let (played, began) = (AtomicBool::new(false), Instant::now());
        std::thread::scope(|scope| {
            scope.spawn(|| {
                // (Bounded, or a panic while it plays would be waited for without end.)
                while !played.load(Ordering::Relaxed) && began.elapsed() < Duration::from_secs(10) {
                    if let Some((first, _)) = request(&control) {
                        assert_eq!(first, again);
                        control.send_to(&answer, to).unwrap();
                    } else {
                        std::thread::sleep(Duration::from_millis(1));
                    }
                }
            });
            self.play(count, |number| number == again);
            played.store(true, Ordering::Relaxed);
        });
    }
}

/// The next request for lost packets, if one has come: the first, and how many.
fn request(control: &UdpSocket) -> Option<(u32, u16)> {
    let mut request = [0_u8; 64];
    let (len, _) = control.recv_from(&mut request).ok()?;
    assert_eq!((len, &request[..2]), (8, &[0x80, 0xd5][..]));
    let first = u16::from_be_bytes([request[4], request[5]]).wrapping_sub(FIRST_SEQ);
    Some((first.into(), u16::from_be_bytes([request[6], request[7]])))
}

/// A sender let in without being asked about.
pub fn connected(helper: &Helper) -> (Sender, [u8; 16], u32) {
    let mut sender = Sender::connect(helper.control);
    let (ekey, key) = sender.begin(5);
    sender.setup_session(&ekey, "A phone");
    assert_eq!(sender.answer().unwrap().0, 200);
    let id = helper.expect("connected")["id"].as_u64().unwrap() as u32;
    (sender, key, id)
}

/// All the sound there is until none has come for a while.
fn heard(helper: &Helper) -> Vec<Heard> {
    std::iter::from_fn(|| helper.sounds.recv_timeout(Duration::from_millis(400)).ok()).collect()
}

fn loudest(pieces: &[Heard], side: usize) -> f32 {
    let samples = pieces.iter().flat_map(|piece| piece.samples.iter().skip(side).step_by(2));
    samples.fold(0.0, |most: f32, sample| most.max(sample.abs()))
}

/// Every piece begins when the one before it ends, by the sender's clock and by its length.
fn assert_joined(pieces: &[Heard], began: u64) {
    let mut samples = 0_u64;
    for (n, piece) in pieces.iter().enumerate() {
        let due = began + samples * 1_000_000_000 / 44_100;
        assert!(piece.stamp.abs_diff(due) < 50_000, "piece {n} is stamped {}, due {due}", piece.stamp);
        samples += piece.samples.len() as u64 / 2;
    }
}

#[test]
fn a_screens_sound_comes_once_it_is_allowed_and_not_before_and_stops_with_its_stream() {
    let ffmpeg = need_ffmpeg!();
    let mut helper = Helper::start(true, Some(ffmpeg));
    let mut sender = Sender::connect(helper.control);
    let (ekey, key) = sender.begin(0);
    sender.setup_session(&ekey, "A phone");
    let id = helper.expect("asks")["id"].as_u64().unwrap() as u32;
    // Not allowed yet: the sender goes on to its sound all the same, and gets no port for it.
    let streams = plist_bytes(&dict(vec![(
        "streams",
        Value::Array(vec![dict(vec![("type", Value::Integer(96_u64.into())), ("ct", Value::Integer(8_u64.into()))])]),
    )]));
    let mut other = Sender::connect(helper.control);
    other.begin(1);
    assert_eq!(other.request("SETUP", "rtsp://127.0.0.1/1", None, &streams).0, 400);
    assert!(heard(&helper).is_empty(), "nothing is heard of a sender that is not allowed");
    helper.say(&format!(r#"{{"allow":{id}}}"#));
    assert_eq!(sender.answer().unwrap().0, 200);
    let mut sound = SoundOut::setup(&mut sender, &key, (8, 480), ELD);
    sound.play(90, |_| false);
    assert_eq!(helper.expect("sound")["codec"], "AAC-ELD");
    let pieces = heard(&helper);
    // Each packet once, the last too, timed by the sender's clock.
    assert_eq!(pieces.iter().map(|piece| piece.samples.len() / 2).sum::<usize>(), 90 * 480);
    assert!(pieces.iter().all(|piece| piece.session == id));
    assert_joined(&pieces, sound.began);
    let (left, right) = (loudest(&pieces[20..], 0), loudest(&pieces[20..], 1));
    assert!((0.37..0.46).contains(&left) && (0.18..0.24).contains(&right), "{left} {right}");
    // Only the sound stops: the session goes on, and what still comes for it is not heard.
    let teardown =
        plist_bytes(&dict(vec![("streams", Value::Array(vec![dict(vec![("type", Value::Integer(96_u64.into()))])]))]));
    assert_eq!(sender.request("TEARDOWN", "rtsp://127.0.0.1/1", None, &teardown).0, 200);
    sound.play(20, |_| false);
    assert!(heard(&helper).is_empty());
    // It may begin again.
    let mut sound = SoundOut::setup(&mut sender, &key, (8, 480), ELD);
    sound.play(20, |_| false);
    assert_eq!(heard(&helper).iter().map(|piece| piece.samples.len() / 2).sum::<usize>(), 20 * 480);
    // The operator's Stop: nothing after it.
    helper.say(r#"{"stop":true}"#);
    helper.expect("stopped");
    sound.play(20, |_| false);
    assert!(heard(&helper).is_empty());
    helper.finish();
}

#[test]
fn lost_packets_are_asked_for_again_or_are_silence_of_their_own_length() {
    let ffmpeg = need_ffmpeg!();
    let helper = Helper::start(false, Some(ffmpeg));
    let (mut sender, key, _) = connected(&helper);
    let mut sound = SoundOut::setup(&mut sender, &key, (8, 480), ELD);
    // One copy in three arrives, whichever: nothing is missing.
    sound.play(30, |number| number % 3 == 1 && number < 29);
    // (Those were lost altogether: all three copies carry the same number.)
    let pieces = heard(&helper);
    assert_joined(&pieces, sound.began);
    assert!(!sound.asked().is_empty());
    // Two gone for good.
    let before = sound.sent;
    let again = before + 40;
    sound.play(35, |number| number == before + 20 || number == before + 21);
    let asked = sound.asked();
    assert!(asked.iter().any(|(first, count)| (*first, *count) == (before + 20, 2)), "{asked:?}");
    assert!(asked.len() <= 3, "asked for without end: {asked:?}");
    // One that comes when it is asked for.
    sound.play_sending_again(25, again);
    let pieces = heard(&helper);
    assert_joined(&pieces, sound.time(before));
    let total: usize = pieces.iter().map(|piece| piece.samples.len() / 2).sum();
    assert_eq!(total, 60 * 480, "time did not slip");
    let silent: Vec<_> = pieces.iter().filter(|piece| piece.samples[400..500].iter().all(|s| *s == 0.0)).collect();
    assert_eq!(silent.len(), 1, "the two lost for good, and not the one sent again");
    assert_eq!(silent[0].samples.len() / 2, 2 * 480);
    helper.finish();
}

/// What reaches this computer is read, also a packet that comes just as the wait for it is up: at a
/// phone's pace that is often. (On Windows dozens of these six thousand were lost.)
#[test]
fn no_packet_of_the_sound_is_lost_on_this_computer() {
    const HELPERS: usize = 4;
    // Each is sent three times, but for the first two, which the first packets can't bring.
    const SENT: usize = HELPERS * (3 * 500 - 3);
    // A busy system may itself drop one now and then.
    const MAY_BE_DROPPED: usize = 10;
    let ffmpeg = need_ffmpeg!();
    let one = || {
        let helper = Helper::start(false, Some(ffmpeg.clone()));
        let (mut sender, key, _) = connected(&helper);
        let mut sound = SoundOut::setup(&mut sender, &key, (8, 480), ELD);
        sound.play(500, |_| false);
        heard(&helper);
        assert_eq!(sender.request("TEARDOWN", "rtsp://127.0.0.1/1", None, &[]).0, 200);
        let came = std::iter::from_fn(|| helper.events.recv_timeout(WAIT).ok()).find_map(|event| {
            let said = event["text"].as_str()?.strip_prefix("the sound ended: ")?;
            said.split_once(" packets came")?.0.parse::<usize>().ok()
        });
        helper.finish();
        came.expect("how many packets came")
    };
    let came: Vec<usize> = std::thread::scope(|scope| {
        let all: Vec<_> = (0..HELPERS).map(|_| scope.spawn(one)).collect();
        all.into_iter().map(|one| one.join().expect("a helper's count")).collect()
    });
    let lost = SENT - came.iter().sum::<usize>();
    assert!(lost <= MAY_BE_DROPPED, "{lost} of {SENT} were lost: {came:?} came");
}

/// The network loses a fifth of a second of sound, then a second, then ten, in each of the three
/// formats: the device stays, every message is one SoftPresenter takes (what reads them looks), and
/// the sound after each loss has its own time. The first is filled with silence, the others are
/// not: nothing makes up seconds of it.
#[test]
fn a_moment_or_seconds_of_lost_sound_do_not_end_the_screen() {
    let ffmpeg = need_ffmpeg!();
    let through = |format: (u64, u32), coded: &[u8]| {
        let helper = Helper::start(false, Some(ffmpeg.clone()));
        let (mut sender, key, _) = connected(&helper);
        let mut sound = SoundOut::setup(&mut sender, &key, format, coded);
        sound.packets.truncate(50);
        let packets = |samples: u32| samples / format.1;
        let half = packets(22_050);
        sound.play(half, |_| false);
        for lost in [44_100 / 5, 44_100, 10 * 44_100] {
            // The device still says every second that it is there.
            let mut left = packets(lost);
            while left > 0 {
                let some = left.min(packets(44_100));
                sound.play(some, |_| true);
                assert_eq!(sender.request("POST", "/feedback", None, &[]).0, 200);
                left -= some;
            }
            let from = sound.sent;
            sound.play(half, |number| number < from);
        }
        let pieces = heard(&helper);
        // Where a piece doesn't begin as the one before it ends, and by how many samples.
        let gaps: Vec<u32> = pieces
            .windows(2)
            .filter_map(|two| {
                let end = two[0].stamp + two[0].samples.len() as u64 / 2 * 1_000_000_000 / 44_100;
                let gap = two[1].stamp as i64 - end as i64;
                assert!(gap > -50_000, "{format:?}: a piece came before its time by {gap}");
                (gap >= 50_000).then(|| (gap as f64 * 44_100.0 / 1e9).round() as u32)
            })
            .collect();
        // (Apple Lossless waits so long for lost packets that a few after a second of them go too.)
        let due = [44_100, 10 * 44_100].map(|lost| packets(lost) * format.1);
        let most = 4 * format.1;
        assert!(
            gaps.len() == 2 && gaps.iter().zip(due).all(|(gap, due)| (due - 3..due + most).contains(gap)),
            "{gaps:?}"
        );
        // All that was sent is there: as sound, as silence, or in those two gaps.
        let there = pieces.iter().map(|piece| piece.samples.len() as u32 / 2).sum::<u32>() + gaps.iter().sum::<u32>();
        assert!(there.abs_diff(sound.sent * format.1) <= 6, "{format:?}: {there} of {}", sound.sent * format.1);
        assert!(helper.events.try_iter().all(|event| event["event"] != "stopped"), "{format:?}: the device stays");
        helper.finish();
    };
    std::thread::scope(|scope| {
        for (format, coded) in [((8, 480), ELD), ((2, 352), ALAC), ((4, 1024), LC)] {
            let through = &through;
            scope.spawn(move || through(format, coded));
        }
    });
}

#[test]
fn a_format_that_cannot_be_played_is_said_and_the_screen_goes_on() {
    let ffmpeg = need_ffmpeg!();
    let helper = Helper::start(false, Some(ffmpeg));
    let (mut sender, key, id) = connected(&helper);
    for format in [(1, 352), (8, 512), (77, 4_000_000_000)] {
        let mut sound = SoundOut::setup(&mut sender, &key, format, ELD);
        assert_eq!(helper.expect("no_sound")["why"], "format");
        sound.samples = 480;
        sound.play(10, |_| false);
    }
    assert!(heard(&helper).is_empty());
    let port = sender.setup_streams(9);
    let mut video = VideoOut::connect(port, &key, 9);
    super::play(&helper, &mut video, &wide(), id, Duration::from_millis(5));
    helper.finish();
}

/// Music with no picture: Apple Lossless, which has its own packets and settings; and AAC-LC.
/// For longer than a silent sender is kept, with nothing said on the control channel.
#[test]
fn a_sender_with_sound_only_is_heard_and_kept_while_its_sound_comes() {
    let ffmpeg = need_ffmpeg!();
    let helper = Helper::start(false, Some(ffmpeg));
    let (mut sender, key, _) = connected(&helper);
    let mut sound = SoundOut::setup(&mut sender, &key, (4, 1024), LC);
    sound.play(20, |_| false);
    let pieces = heard(&helper);
    assert_eq!(pieces.iter().map(|piece| piece.samples.len() / 2).sum::<usize>(), 20 * 1024);
    assert_joined(&pieces, sound.began);
    let mut sound = SoundOut::setup(&mut sender, &key, (2, 352), ALAC);
    // (Only the first packets: the last of the kept ones is a short one, tested below.)
    sound.packets.truncate(50);
    sound.play(8 * 125, |_| false);
    let last = Instant::now();
    let pieces = heard(&helper);
    assert_eq!(pieces.iter().map(|piece| piece.samples.len() / 2).sum::<usize>(), 1000 * 352);
    assert_joined(&pieces, sound.began);
    assert!((loudest(&pieces, 0) - 0.4).abs() < 0.01);
    let late = pieces.last().unwrap().at.saturating_duration_since(last);
    assert!(late < Duration::from_millis(80), "the last packet came out {late:?} after it was sent");
    assert!(helper.events.try_iter().all(|event| event["event"] != "stopped"));
    // The sender pauses: what waits is to be forgotten.
    assert_eq!(sender.request("FLUSH", "rtsp://127.0.0.1/1", None, &[]).0, 200);
    assert!(heard(&helper)[0].samples.is_empty());
    helper.finish();
}

/// Rubbish among the packets, and rubbish in them once decrypted: the sound goes on after it, on
/// time, and the program is well.
#[test]
fn rubbish_does_not_stop_the_sound_or_move_it() {
    let ffmpeg = need_ffmpeg!();
    let helper = Helper::start(false, Some(ffmpeg));
    let (mut sender, key, _) = connected(&helper);
    let mut sound = SoundOut::setup(&mut sender, &key, (8, 480), ELD);
    sound.play(10, |_| false);
    let mut seed = 0x1234_5678_9ABC_DEF1_u64;
    for round in 0..3000_u32 {
        let mut bytes: Vec<u8> = (0..1 + round as usize % 1400)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                seed as u8
            })
            .collect();
        // Half of them look like packets, with a number near the present one's.
        if round % 2 == 0 && bytes.len() > 12 {
            bytes[..4].copy_from_slice(&sound.packet(sound.sent + round % 7)[..4]);
        }
        let port = if round % 5 == 0 { sound.control_port } else { sound.data_port };
        sound.socket.send_to(&bytes, (Ipv4Addr::LOCALHOST, port)).unwrap();
        if round % 100 == 0 {
            std::thread::sleep(Duration::from_millis(11));
        }
    }
    heard(&helper);
    // Three seconds later it is as it was.
    sound.sent += 500;
    sound.play(270, |_| false);
    heard(&helper);
    let from = sound.sent;
    sound.play(60, |_| false);
    let pieces = heard(&helper);
    assert_joined(&pieces, sound.time(from));
    assert!((0.37..0.46).contains(&loudest(&pieces, 0)));
    helper.finish();
}

/// A packet that decodes to fewer samples than a packet has (the last of the kept Apple Lossless
/// ones, to 40): they are heard, silence follows for the rest, and nothing after it moves.
#[test]
fn a_packet_of_another_length_does_not_move_the_ones_after_it() {
    let ffmpeg = need_ffmpeg!();
    let helper = Helper::start(false, Some(ffmpeg));
    let (mut sender, key, _) = connected(&helper);
    let mut sound = SoundOut::setup(&mut sender, &key, (2, 352), ALAC);
    let whole = sound.packets.len() as u32;
    sound.play(whole * 3 - 1, |_| false);
    let pieces = heard(&helper);
    assert_joined(&pieces, sound.began);
    assert_eq!(pieces.iter().map(|piece| piece.samples.len() / 2).sum::<usize>(), (whole as usize * 3 - 1) * 352);
    let short: Vec<_> = pieces.iter().filter(|piece| piece.samples.len() != 2 * 352).collect();
    assert_eq!(short.iter().map(|piece| piece.samples.len() / 2).collect::<Vec<_>>(), [40, 312, 40, 312]);
    assert!(short[1].samples[200..].iter().all(|sample| *sample == 0.0) && loudest(&pieces[50..51], 0) > 0.05);
    assert!((loudest(&pieces, 0) - 0.4).abs() < 0.01);
    helper.finish();
}

/// FFmpeg stands still for two seconds: the packets that waited come out after it, and each piece,
/// then and later, has its own time.
#[test]
#[cfg(unix)]
fn a_stall_in_decoding_gives_no_piece_of_sound_anothers_time() {
    let told = Told::new(&need_ffmpeg!(), "sound-stall");
    let helper = Helper::start(false, Some(told.path()));
    let (mut sender, key, _) = connected(&helper);
    let mut sound = SoundOut::setup(&mut sender, &key, (8, 480), ELD);
    sound.play(90, |_| false);
    told.signal("-STOP");
    sound.play(180, |_| false);
    told.signal("-CONT");
    sound.play(270, |_| false);
    let pieces = heard(&helper);
    assert_joined(&pieces, sound.began);
    assert_eq!(pieces.iter().map(|piece| piece.samples.len() / 2).sum::<usize>(), 540 * 480);
    helper.finish();
}
