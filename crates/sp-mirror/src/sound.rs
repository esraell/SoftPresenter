//! The sound beside a mirrored screen, or on its own: receiving its packets, putting them in
//! order, decrypting them, decoding them with FFmpeg, and handing them to SoftPresenter timed by
//! the sender's clock.
//!
//! What a sender sends (always 44,100 samples a second, stereo): AAC-ELD beside a mirrored
//! screen, Apple Lossless for music on its own, and AAC-LC. Anything else is received, not
//! played, and said.
//!
//! The rules it keeps:
//! - Only packets from the address of the sender that was allowed are looked at, and the stream
//!   only exists once it was.
//! - Everything that waits is bounded: [`HOLD`] packets to be put in order, [`TO_DECODE`] to be
//!   decoded, and what the queue to SoftPresenter allows. Beyond that, sound is left out.
//! - Time never slips. Each piece of sound is timed by its own number in the sender's count, not
//!   by how much was decoded before it; a lost packet is a moment of silence of its own length.
//!   Which piece it is, FFmpeg says itself (each packet's place goes through it as a time), so
//!   neither one it leaves out nor a computer that stands still can give a piece another's time.
//! - A lost packet is asked for again, a few times and at a bounded pace, and waited for only
//!   so long as it can still be heard in its place.
//!
//! FFmpeg is told exactly what it reads: one stream in Matroska, written here, because AAC-ELD
//! has no simpler wrapping. No word of its command line or of that wrapping comes from a sender.
//!
//! Follows UxPlay's `lib/raop_rtp.c` and `lib/raop_buffer.c` (copyright (C) 2011-2012 Juho
//! Vähä-Herttua, (C) 2019 dsafa22, modified by Florian Draschbacher and F. Duncanh;
//! LGPL-2.1-or-later).

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::net::{IpAddr, UdpSocket};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use aws_lc_rs::cipher::{AES_128, DecryptingKey, DecryptionContext, UnboundCipherKey};
use aws_lc_rs::iv::FixedLength;
use serde_json::json;

use crate::clock::Sync;
use crate::decode::{self, Kind, Pictures};
use crate::events::{log, say};

/// The one rate senders use.
pub const RATE: u32 = 44_100;
/// The longest packet: a real one stays under 1500 bytes. One longer is cut by the read, and
/// then left out.
const MAX_PACKET: usize = 2048;
/// How many packets may wait for one before them.
const HOLD: usize = 128;
/// How many packets may wait for FFmpeg.
const TO_DECODE: usize = 256;
/// The bytes in front of a packet's sound.
const HEAD: usize = 12;
/// The longest silence put in for lost packets, in samples. Past it the sender itself paused or
/// jumped, and the next piece is only given its own time.
const MOST_FILLED: i32 = (RATE / 5) as i32;
/// The most of it in one piece, in samples: well under what SoftPresenter takes in one message, and
/// under [`decode::PART`].
const SILENCE: usize = 4096;
/// How long the edge of a gap takes to fade, in samples: two milliseconds, enough for no click.
const EDGE: usize = 96;
/// The least time between two requests for lost packets, and how many of them one gap gets.
const ASK_AGAIN: Duration = Duration::from_millis(30);
const ASKS: u32 = 3;
/// How many times in ten seconds FFmpeg is started for a stream before it is given up.
const MAX_STARTS: usize = 4;

/// What the sound is coded in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// AAC-ELD, beside a mirrored screen.
    AacEld,
    /// Apple Lossless, for music on its own.
    Alac,
    AacLc,
}

impl Format {
    /// The format a sender's `SETUP` names: its compression type, samples in a packet and, if it
    /// says one, the rate. `None` for one that is not known here.
    pub fn asked(compression: u64, samples: u64, rate: Option<u64>) -> Option<Format> {
        let format = match compression {
            2 => Format::Alac,
            4 => Format::AacLc,
            8 => Format::AacEld,
            _ => return None,
        };
        (samples == format.samples() as u64 && rate.is_none_or(|rate| rate == u64::from(RATE))).then_some(format)
    }

    pub fn name(self) -> &'static str {
        match self {
            Format::AacEld => "AAC-ELD",
            Format::Alac => "Apple Lossless",
            Format::AacLc => "AAC-LC",
        }
    }

    /// Samples (of each channel) in a packet.
    fn samples(self) -> usize {
        match self {
            Format::AacEld => 480,
            Format::Alac => 352,
            Format::AacLc => 1024,
        }
    }

    /// Matroska's name for the codec, and the codec's own settings.
    fn track(self) -> (&'static [u8], &'static [u8]) {
        match self {
            // 44,100 Hz, stereo, 480 samples a frame, low delay.
            Format::AacEld => (b"A_AAC", &[0xf8, 0xe8, 0x50, 0x00]),
            Format::AacLc => (b"A_AAC", &[0x12, 0x10]),
            // 352 samples a packet, 16 bits, stereo, 44,100 Hz.
            Format::Alac => {
                (b"A_ALAC", &[0, 0, 1, 0x60, 0, 16, 40, 10, 14, 2, 0, 0xff, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xac, 0x44])
            }
        }
    }

    /// How long a missing packet is waited for. AAC-ELD comes in time to be heard at once, and
    /// every packet comes three times over, a hundredth of a second apart; Apple Lossless comes
    /// well before it is due.
    fn patience(self) -> Duration {
        match self {
            Format::AacEld => Duration::from_millis(60),
            Format::AacLc => Duration::from_millis(100),
            Format::Alac => Duration::from_millis(400),
        }
    }
}

/// One packet of sound, still coded. No body: the sender had nothing to send.
#[derive(Debug, PartialEq, Eq)]
struct Packet {
    seq: u16,
    /// The number of its first sample in the sender's count.
    rtp: u32,
    body: Vec<u8>,
}

/// AES-128 in CBC mode, begun again at each packet. Only whole blocks are encrypted; what is
/// left after them is as it was.
struct Cipher {
    key: DecryptingKey,
    iv: [u8; 16],
}

impl Cipher {
    fn new(key: &[u8; 16], iv: [u8; 16]) -> Option<Cipher> {
        let key = UnboundCipherKey::new(&AES_128, key).and_then(DecryptingKey::cbc).ok()?;
        Some(Cipher { key, iv })
    }

    fn decrypt(&self, body: &mut [u8]) -> bool {
        let whole = body.len() / 16 * 16;
        let context = DecryptionContext::Iv128(FixedLength::from(&self.iv));
        whole == 0 || self.key.decrypt(&mut body[..whole], context).is_ok()
    }
}

/// Reads a data packet, still encrypted.
fn packet(bytes: &[u8], format: Format) -> Option<Packet> {
    if !(HEAD..MAX_PACKET).contains(&bytes.len()) || bytes[0] & 0xc0 != 0x80 || bytes[1] & 0x7f != 0x60 {
        return None;
    }
    let seq = u16::from_be_bytes([bytes[2], bytes[3]]);
    let rtp = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let body = &bytes[HEAD..];
    // The mark of nothing to send, and Apple Lossless's packet that only names the format.
    let nothing = body == [0x00, 0x68, 0x34, 0x00] || (format == Format::Alac && bytes.len() == 44);
    Some(Packet { seq, rtp, body: if nothing { Vec::new() } else { body.to_vec() } })
}

/// Puts packets in order. One missing is waited for while those after it are held.
struct Order {
    next: Option<u16>,
    held: Vec<Option<Packet>>,
    count: usize,
    /// Since when the next one has been missing with others after it, when it was last asked for
    /// again, and how often.
    missing: Option<(Instant, Option<Instant>, u32)>,
    patience: Duration,
    lost: u64,
}

impl Order {
    fn new(patience: Duration) -> Order {
        let held = std::iter::repeat_with(|| None).take(HOLD).collect();
        Order { next: None, held, count: 0, missing: None, patience, lost: 0 }
    }

    /// Forgets what waits: the next to come is the first.
    fn forget(&mut self) {
        self.held.iter_mut().for_each(|place| *place = None);
        (self.next, self.count, self.missing) = (None, 0, None);
    }

    fn put(&mut self, packet: Packet) {
        let next = *self.next.get_or_insert(packet.seq);
        let ahead = packet.seq.wrapping_sub(next) as i16;
        // One that came already, or too late.
        if (-(HOLD as i16)..0).contains(&ahead) {
            return;
        }
        // Too far from the rest to belong with them: the sender started its count again.
        if ahead < 0 || ahead as usize >= HOLD {
            self.forget();
            self.next = Some(packet.seq);
        }
        let place = &mut self.held[usize::from(packet.seq) % HOLD];
        if place.is_none() {
            *place = Some(packet);
            self.count += 1;
        }
    }

    /// The next packet in order, if it has come, or those before it have been waited for enough.
    fn take(&mut self, now: Instant) -> Option<Packet> {
        let mut next = self.next?;
        if self.count == 0 {
            self.missing = None;
            return None;
        }
        if self.held[usize::from(next) % HOLD].is_none() {
            let (since, ..) = *self.missing.get_or_insert((now, None, 0));
            if now.duration_since(since) < self.patience {
                return None;
            }
            let skipped = self.gap(next);
            self.lost += u64::from(skipped);
            next = next.wrapping_add(skipped);
        }
        self.missing = None;
        self.next = Some(next.wrapping_add(1));
        let packet = self.held[usize::from(next) % HOLD].take()?;
        self.count -= 1;
        Some(packet)
    }

    /// How many packets are missing from this one on.
    fn gap(&self, next: u16) -> u16 {
        (0..HOLD as u16).take_while(|ahead| self.held[usize::from(next.wrapping_add(*ahead)) % HOLD].is_none()).count()
            as u16
    }

    /// What to ask the sender for again: the first missing, and how many. Not at once (a packet
    /// may only be out of its place, and AAC-ELD's next brings it again), nor without end.
    fn ask(&mut self, now: Instant) -> Option<(u16, u16)> {
        let next = self.next?;
        let (since, asked, times) = self.missing.as_mut()?;
        if now.duration_since(asked.unwrap_or(*since)) < ASK_AGAIN || *times >= ASKS {
            return None;
        }
        (*asked, *times) = (Some(now), *times + 1);
        Some((next, self.gap(next)))
    }
}

/// A Matroska element: its number, how long it is, and what it holds.
fn element(id: &[u8], body: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(id);
    out.extend_from_slice(&(0x1000_0000 | body.len() as u32).to_be_bytes());
    out.extend_from_slice(body);
}

/// An element of a length not known yet: it ends where the next of its kind begins.
fn endless(id: &[u8], out: &mut Vec<u8>) {
    out.extend_from_slice(id);
    out.extend_from_slice(&[0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]);
}

/// What goes in front of the first packet: the file's header and its one track.
fn stream_head(format: Format) -> Vec<u8> {
    let (codec, private) = format.track();
    let mut header = Vec::new();
    for (id, value) in [([0x42, 0x86], 1_u8), ([0x42, 0xf7], 1), ([0x42, 0xf2], 4), ([0x42, 0xf3], 8)] {
        element(&id, &[value], &mut header);
    }
    element(&[0x42, 0x82], b"matroska", &mut header);
    element(&[0x42, 0x87], &[4], &mut header);
    element(&[0x42, 0x85], &[2], &mut header);
    let mut audio = Vec::new();
    element(&[0xb5], &f64::from(RATE).to_be_bytes(), &mut audio);
    element(&[0x9f], &[2], &mut audio);
    element(&[0x62, 0x64], &[16], &mut audio);
    let mut track = Vec::new();
    for (id, value) in [(&[0xd7][..], 1_u8), (&[0x73, 0xc5], 1), (&[0x83], 2)] {
        element(id, &[value], &mut track);
    }
    element(&[0x86], codec, &mut track);
    element(&[0x63, 0xa2], private, &mut track);
    element(&[0xe1], &audio, &mut track);
    let mut tracks = Vec::new();
    element(&[0xae], &track, &mut tracks);
    let mut info = Vec::new();
    // Times are in milliseconds.
    element(&[0x2a, 0xd7, 0xb1], &1_000_000_u32.to_be_bytes(), &mut info);
    let mut out = Vec::new();
    element(&[0x1a, 0x45, 0xdf, 0xa3], &header, &mut out);
    endless(&[0x18, 0x53, 0x80, 0x67], &mut out);
    element(&[0x15, 0x49, 0xa9, 0x66], &info, &mut out);
    element(&[0x16, 0x54, 0xae, 0x6b], &tracks, &mut out);
    out
}

/// Wraps the packets, one after another.
struct Wrap {
    format: Format,
    /// The time the present cluster began, in milliseconds.
    cluster: Option<u64>,
}

impl Wrap {
    /// The packet's `place` among those FFmpeg is given is its time, as if none were missing:
    /// see [`place`].
    fn packet(&mut self, place: u64, body: &[u8], out: &mut Vec<u8>) {
        let at = place * self.format.samples() as u64 * 1000 / u64::from(RATE);
        let began = match self.cluster {
            Some(began) if at - began < 1000 => began,
            _ => {
                endless(&[0x1f, 0x43, 0xb6, 0x75], out);
                element(&[0xe7], &at.to_be_bytes(), out);
                self.cluster = Some(at);
                at
            }
        };
        let mut block = vec![0x81];
        block.extend_from_slice(&((at - began) as i16).to_be_bytes());
        block.push(0x80);
        block.extend_from_slice(body);
        element(&[0xa3], &block, out);
    }
}

/// FFmpeg's command line: every word fixed. It is given one thread for decoding (`-threads`
/// before the input), or Apple Lossless comes out a tenth of a second late.
///
/// The filters: the one shape of sound that is read here; then, for each block before it is
/// written, two lines on standard error with its time ([`place`]) and its length, as
/// [`decode::NUMBERED`] does for pictures. A packet can hold fewer samples than it should, so the
/// length has to be said, or all after it would be read from the wrong place. Nothing after those
/// lines changes a block.
fn ffmpeg_args() -> Vec<String> {
    let filters = format!(
        "aformat=sample_fmts=flt:sample_rates={RATE}:channel_layouts=stereo,\
         astats=metadata=1:reset=1:measure_perchannel=none:measure_overall=Number_of_samples,\
         ametadata=mode=print:key={LENGTH}:direct=1:file=pipe\\\\:2"
    );
    let words = "-hide_banner -nostats -loglevel error -probesize 32 -analyzeduration 0 -threads 1 -f matroska \
                 -copyts -i pipe:0 -vn -sn -dn -flush_packets 1 -c:a pcm_f32le -af";
    let mut args: Vec<String> = words.split_whitespace().map(str::to_owned).collect();
    args.push(filters);
    args.extend(["-f", "f32le", "pipe:1"].map(str::to_owned));
    args
}

/// FFmpeg's name for a block's length.
const LENGTH: &str = "lavfi.astats.Overall.Number_of_samples";
/// The longest block read, in samples: more than any decoder's.
const LONGEST: usize = 65_536;

/// The length in such a line. FFmpeg may be in the middle of another line when it writes one.
fn length(line: &[u8]) -> Option<usize> {
    let line = String::from_utf8_lossy(line);
    let after = &line[line.rfind(LENGTH)? + LENGTH.len()..];
    after.strip_prefix('=')?.split('.').next()?.trim_end().parse().ok()
}

/// Which packet a block was, from the time FFmpeg gives it (in samples). The time went in as
/// whole milliseconds, so it is up to some 50 samples off, and packets are at least 352 apart.
/// (Below zero: FFmpeg gave none, see [`decode::number`].)
fn place(format: Format, time: i64) -> Option<u64> {
    let samples = format.samples() as i64;
    if time < 0 {
        return None;
    }
    u64::try_from(time.checked_add(samples / 2)?.div_euclid(samples)).ok()
}

/// The packets FFmpeg was given and has not given back, by their places: each one's number in the
/// sender's count.
#[derive(Default)]
struct Given {
    next: u64,
    waiting: VecDeque<(u64, u32)>,
}

impl Given {
    /// Far more than FFmpeg and its pipe hold. A sender whose packets all are rubbish gets none
    /// back; the oldest are forgotten then, and a block of one forgotten is left out, never given
    /// another's time.
    const MOST: usize = 4096;

    /// The place of a packet about to be handed over.
    fn give(&mut self, rtp: u32) -> u64 {
        if self.waiting.len() >= Self::MOST {
            self.waiting.pop_front();
        }
        let place = self.next;
        self.next += 1;
        self.waiting.push_back((place, rtp));
        place
    }

    /// The number of the packet that came back. They come in order, so those before it were left
    /// out: FFmpeg could not decode them.
    fn back(&mut self, place: u64) -> Option<u32> {
        while let Some((of, rtp)) = self.waiting.pop_front_if(|(of, _)| *of <= place) {
            if of == place {
                return Some(rtp);
            }
        }
        None
    }
}

/// Joins decoded blocks: a gap in the sender's count is filled with silence of its length, and
/// the sound's edges at it are faded, so that a lost packet neither clicks nor moves the rest.
#[derive(Default)]
struct Join {
    expected: Option<u32>,
    last: [f32; 2],
}

impl Join {
    /// `samples` (left and right in turn) begin at `rtp`; `give` gets each piece and its number.
    fn block(&mut self, rtp: u32, samples: &mut [f32], mut give: impl FnMut(u32, &[f32])) {
        let gap = self.expected.map(|expected| rtp.wrapping_sub(expected) as i32);
        if let (Some(gap @ 1..=MOST_FILLED), Some(expected)) = (gap, self.expected) {
            let gap = gap as usize;
            for start in (0..gap).step_by(SILENCE) {
                let mut fill = vec![0.0; (gap - start).min(SILENCE) * 2];
                // Only where the sound breaks off is there anything to fade.
                let edge = if start == 0 { EDGE } else { 0 };
                for (n, pair) in fill.as_chunks_mut::<2>().0.iter_mut().take(edge).enumerate() {
                    let level = 1.0 - (n + 1) as f32 / EDGE as f32;
                    (pair[0], pair[1]) = (self.last[0] * level, self.last[1] * level);
                }
                give(expected.wrapping_add(start as u32), &fill);
            }
        }
        if gap != Some(0) {
            for (n, pair) in samples.as_chunks_mut::<2>().0.iter_mut().take(EDGE).enumerate() {
                let level = n as f32 / EDGE as f32;
                pair.iter_mut().for_each(|sample| *sample *= level);
            }
        }
        if let [.., left, right] = samples {
            self.last = [*left, *right];
        }
        self.expected = Some(rtp.wrapping_add((samples.len() / 2) as u32));
        give(rtp, samples);
    }
}

/// Where decoded sound goes: SoftPresenter, under the session's number.
#[derive(Clone)]
struct Out {
    pictures: Arc<Pictures>,
    session: u32,
    sync: Arc<Mutex<Option<Sync>>>,
    /// Pieces sent, and pieces left out because SoftPresenter took none.
    sent: Arc<AtomicU64>,
    left_out: Arc<AtomicU64>,
}

impl Out {
    fn give(&self, rtp: u32, samples: &[f32]) {
        let stamp = self.sync.lock().ok().and_then(|sync| *sync).map_or(0, |sync| sync.stamp(rtp, RATE));
        let len = std::mem::size_of_val(samples) as u32;
        let mut message = Vec::with_capacity(decode::HEADER_LEN + len as usize);
        message.extend_from_slice(&decode::header(Kind::Sound, self.session, (RATE, 2), len, stamp));
        samples.iter().for_each(|sample| message.extend_from_slice(&sample.to_le_bytes()));
        let count = if self.pictures.queue(self.session, message) { &self.sent } else { &self.left_out };
        count.fetch_add(1, Ordering::Relaxed);
    }
}

/// One FFmpeg child, decoding one stream of sound.
struct Decoder {
    child: Child,
    feed: Option<SyncSender<Packet>>,
    threads: Vec<std::thread::JoinHandle<()>>,
    alive: Arc<AtomicBool>,
}

impl Decoder {
    fn start(ffmpeg: &Path, format: Format, out: Out) -> std::io::Result<Decoder> {
        let mut command = Command::new(ffmpeg);
        command.args(ffmpeg_args()).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        #[cfg(windows)]
        {
            // No console window for the child.
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command.spawn()?;
        let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let alive = Arc::new(AtomicBool::new(true));
        let given = Arc::new(Mutex::new(Given::default()));
        let (feed, packets) = sync_channel::<Packet>(TO_DECODE);
        let (said, blocks) = mpsc::channel();
        let mut threads = Vec::new();
        if let Some(stdin) = stdin {
            let (given, alive) = (given.clone(), alive.clone());
            threads.push(std::thread::spawn(move || {
                write_packets(stdin, format, &packets, &given);
                alive.store(false, Ordering::Relaxed);
            }));
        }
        if let Some(stdout) = stdout {
            let alive = alive.clone();
            threads.push(std::thread::spawn(move || {
                read_sound(stdout, format, &blocks, &given, &out);
                alive.store(false, Ordering::Relaxed);
            }));
        }
        if let Some(stderr) = stderr {
            threads.push(std::thread::spawn(move || {
                let mut time = -1;
                decode::read_ffmpeg_lines(stderr, |line| {
                    if let Some(said) = decode::number(line) {
                        time = said;
                        return true;
                    }
                    length(line).is_some_and(|length| said.send((time, length)).is_ok())
                });
            }));
        }
        Ok(Decoder { child, feed: Some(feed), threads, alive })
    }

    fn runs(&self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }

    /// Gives FFmpeg a packet, never waiting: with too many waiting already this one is left out,
    /// and is silence of its own length later.
    fn feed(&self, packet: Packet) {
        if let Some(feed) = &self.feed {
            let _ = feed.try_send(packet);
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        self.feed = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

fn write_packets(mut to: impl Write, format: Format, packets: &Receiver<Packet>, given: &Mutex<Given>) {
    let mut wrap = Wrap { format, cluster: None };
    let mut bytes = stream_head(format);
    for packet in packets {
        let Ok(place) = given.lock().map(|mut given| given.give(packet.rtp)) else { return };
        wrap.packet(place, &packet.body, &mut bytes);
        if to.write_all(&bytes).and_then(|()| to.flush()).is_err() {
            return;
        }
        bytes.clear();
    }
}

/// Reads the blocks, whose times and lengths FFmpeg says before it writes them.
fn read_sound(mut from: impl Read, format: Format, blocks: &Receiver<(i64, usize)>, given: &Mutex<Given>, out: &Out) {
    let (mut bytes, mut samples) = (Vec::new(), Vec::new());
    let mut join = Join::default();
    for (time, length) in blocks {
        bytes.resize(length.min(LONGEST) * 8, 0);
        if length > LONGEST || from.read_exact(&mut bytes).is_err() {
            return;
        }
        // One longer than a packet would run into the next; one shorter ends in silence.
        samples.clear();
        samples.extend(bytes.as_chunks::<4>().0.iter().take(format.samples() * 2).map(|four| {
            let value = f32::from_le_bytes(*four);
            if value.is_finite() { value } else { 0.0 }
        }));
        let rtp = place(format, time).and_then(|place| given.lock().ok()?.back(place));
        let Some(rtp) = rtp else { continue };
        join.block(rtp, &mut samples, |rtp, piece| out.give(rtp, piece));
    }
}

/// What a stream of sound is started with.
pub struct Start {
    pub peer: IpAddr,
    /// The sender's own control port, where lost packets are asked for; 0 for none.
    pub their_control: u16,
    pub data: UdpSocket,
    pub control: UdpSocket,
    /// `None` for one that can't be played: its packets are read and dropped, since a sender
    /// leaves altogether when its sound is refused.
    pub format: Option<Format>,
    pub key: [u8; 16],
    pub iv: [u8; 16],
    pub session: u32,
    pub pictures: Arc<Pictures>,
    pub ffmpeg: PathBuf,
    /// When the sender was last heard from.
    pub heard: Arc<Mutex<Instant>>,
}

/// A sender's sound being received. It stops when this is dropped.
pub struct Sound {
    stop: Arc<AtomicBool>,
    flush: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Sound {
    pub fn start(start: Start) -> Sound {
        let (stop, flush) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (stopped, flushed) = (stop.clone(), flush.clone());
        let thread = std::thread::spawn(move || receive(start, &stopped, &flushed));
        Sound { stop, flush, thread: Some(thread) }
    }

    /// The sender wants what it already sent forgotten (it paused, or skipped).
    pub fn flush(&self) {
        self.flush.store(true, Ordering::Relaxed);
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn receive(start: Start, stop: &AtomicBool, flush: &AtomicBool) {
    let Start { peer, their_control, data, control, format, key, iv, session, pictures, ffmpeg, heard } = start;
    let _ = data.set_read_timeout(Some(Duration::from_millis(10)));
    let _ = control.set_nonblocking(true);
    let sync = Arc::new(Mutex::new(None));
    let (sent, left_out) = (Arc::default(), Arc::default());
    let out = Out { pictures, session, sync: sync.clone(), sent, left_out };
    let mut order = Order::new(format.map_or(Duration::ZERO, Format::patience));
    let cipher = Cipher::new(&key, iv);
    let mut decoder: Option<Decoder> = None;
    let mut starts: Vec<Instant> = Vec::new();
    let (mut given_up, mut said) = (false, false);
    let (mut packets, mut asked) = (0_u64, 0_u16);
    let mut bytes = [0_u8; MAX_PACKET];
    while !stop.load(Ordering::Relaxed) {
        let mut take = |bytes: &[u8]| {
            if let Some(packet) = format.and_then(|format| packet(bytes, format)) {
                packets += 1;
                order.put(packet);
            }
        };
        match data.recv_from(&mut bytes) {
            Ok((len, from)) if from.ip() == peer => {
                if let Ok(mut heard) = heard.lock() {
                    *heard = Instant::now();
                }
                take(&bytes[..len]);
            }
            Ok(_) => {}
            Err(error) if matches!(error.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            // Windows says so here when a packet sent earlier found nobody: no reason to spin.
            Err(_) => std::thread::sleep(Duration::from_millis(5)),
        }
        for _ in 0..16 {
            match control.recv_from(&mut bytes) {
                Ok((len, from)) if from.ip() == peer => {
                    // A packet asked for again, behind four bytes of its own; or a sync.
                    if len > 4 && bytes[1] & 0x7f == 0x56 {
                        take(&bytes[4..len]);
                    } else if let (Some(read), Ok(mut sync)) = (Sync::read(&bytes[..len]), sync.lock()) {
                        *sync = Some(read);
                    }
                }
                Ok(_) => {}
                Err(_) => break,
            }
        }
        let now = Instant::now();
        if flush.swap(false, Ordering::Relaxed) {
            order.forget();
            // A message with no sound in it: SoftPresenter forgets what waits.
            out.give(0, &[]);
        }
        while let Some(mut packet) = order.take(now) {
            let (Some(format), Some(cipher)) = (format, &cipher) else { continue };
            if packet.body.is_empty() || given_up || !cipher.decrypt(&mut packet.body) {
                continue;
            }
            if decoder.as_ref().is_some_and(|decoder| !decoder.runs()) {
                decoder = None;
            }
            if decoder.is_none() {
                starts.retain(|at| now.duration_since(*at) < Duration::from_secs(10));
                let started = (starts.len() < MAX_STARTS).then(|| Decoder::start(&ffmpeg, format, out.clone()));
                match started {
                    Some(Ok(started)) => decoder = Some(started),
                    failed => {
                        given_up = true;
                        log(match failed {
                            None => "FFmpeg stopped again and again on the sound; it is not started again",
                            Some(_) => "FFmpeg could not be started for the sound",
                        });
                        say(json!({ "event": "no_sound", "id": session, "why": "decoder" }));
                        continue;
                    }
                }
                if !said {
                    said = true;
                    log(format!("the sound: {} at {RATE} Hz", format.name()));
                    say(json!({ "event": "sound", "id": session, "codec": format.name() }));
                }
                starts.push(now);
            }
            if let Some(decoder) = &decoder {
                decoder.feed(packet);
            }
        }
        if their_control != 0
            && let Some((first, count)) = order.ask(now)
        {
            asked = asked.wrapping_add(1);
            let mut request = [0x80, 0xd5, 0, 0, 0, 0, 0, 0];
            request[2..4].copy_from_slice(&asked.to_be_bytes());
            request[4..6].copy_from_slice(&first.to_be_bytes());
            request[6..].copy_from_slice(&count.to_be_bytes());
            let _ = control.send_to(&request, (peer, their_control));
        }
    }
    drop(decoder);
    log(format!(
        "the sound ended: {packets} packets came, {} were lost, {asked} requests for lost ones, {} pieces handed on (the longest wait for SoftPresenter to take one {:.1} ms), {} left out",
        order.lost,
        out.sent.load(Ordering::Relaxed),
        out.pictures.longest_wait().as_secs_f64() * 1000.0,
        out.left_out.load(Ordering::Relaxed),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(seq: u16, rtp: u32, body: &[u8]) -> Vec<u8> {
        let mut out = vec![0x80, 0x60];
        out.extend(seq.to_be_bytes());
        out.extend(rtp.to_be_bytes());
        out.extend([0; 4]);
        out.extend(body);
        out
    }

    fn plain(seq: u16) -> Packet {
        Packet { seq, rtp: u32::from(seq) * 480, body: vec![1] }
    }

    fn ms(count: u64) -> Duration {
        Duration::from_millis(count)
    }

    #[test]
    fn the_formats_senders_use_are_known_and_no_others() {
        assert_eq!(Format::asked(8, 480, None), Some(Format::AacEld));
        assert_eq!(Format::asked(2, 352, Some(44_100)), Some(Format::Alac));
        assert_eq!(Format::asked(4, 1024, Some(44_100)), Some(Format::AacLc));
        for (kind, samples, rate) in [
            (1, 352, None),
            (8, 512, None),
            (8, u64::MAX, None),
            (u64::MAX, 480, None),
            (8, 480, Some(48_000)),
            (0, 0, Some(0)),
        ] {
            assert_eq!(Format::asked(kind, samples, rate), None);
        }
    }

    #[test]
    fn a_packet_is_read_and_whatever_is_none_is_not() {
        let read = packet(&bytes(7, 480, &[1, 2, 3]), Format::AacEld).unwrap();
        assert_eq!(read, Packet { seq: 7, rtp: 480, body: vec![1, 2, 3] });
        // The mark of nothing to send, an empty one, and Apple Lossless's bare format.
        for (body, format) in
            [(&[0, 0x68, 0x34, 0][..], Format::AacEld), (&[], Format::AacEld), (&[9; 32], Format::Alac)]
        {
            assert!(packet(&bytes(7, 480, body), format).unwrap().body.is_empty());
        }
        assert_eq!(packet(&bytes(7, 480, &[9; 32]), Format::AacEld).unwrap().body.len(), 32);
        for len in 0..HEAD {
            assert!(packet(&bytes(7, 480, &[])[..len], Format::AacEld).is_none());
        }
        // One the read filled to the end was longer, and cut.
        assert!(packet(&bytes(7, 480, &[0; MAX_PACKET - HEAD]), Format::AacEld).is_none());
        let mut other = bytes(7, 480, &[1]);
        other[1] = 0x54;
        assert!(packet(&other, Format::AacEld).is_none());
    }

    /// NIST SP 800-38A, F.2.1 and F.2.2: two blocks of AES-128 in CBC mode.
    #[test]
    fn each_packet_is_decrypted_from_the_beginning_and_its_tail_left_as_it_is() {
        let hex = |text: &str| -> Vec<u8> {
            (0..text.len() / 2).map(|i| u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).unwrap()).collect()
        };
        let key: [u8; 16] = hex("2b7e151628aed2a6abf7158809cf4f3c").try_into().unwrap();
        let iv: [u8; 16] = hex("000102030405060708090a0b0c0d0e0f").try_into().unwrap();
        let coded = hex("7649abac8119b246cee98e9b12e9197d5086cb9b507219ee95db113a917678b2");
        let plain = hex("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e51");
        let cipher = Cipher::new(&key, iv).unwrap();
        // Twice, each from the beginning; then with bytes after the last whole block.
        for tail in [&[][..], &[], &[1, 2, 3]] {
            let mut body = [&coded, tail].concat();
            assert!(cipher.decrypt(&mut body));
            assert_eq!(body, [&plain, tail].concat());
        }
        let mut short = vec![5; 15];
        assert!(cipher.decrypt(&mut short));
        assert_eq!(short, [5; 15]);
    }

    #[test]
    fn packets_come_out_once_each_and_in_order_across_the_numbers_going_round() {
        let mut order = Order::new(ms(60));
        let now = Instant::now();
        // As AAC-ELD is sent: 0, 0 1, 0 1 2, 1 2 3 and so on.
        let mut out = Vec::new();
        for n in 0..20_u16 {
            for back in (0..3).rev().filter(|back| *back <= n) {
                order.put(plain(65_530_u16.wrapping_add(n - back)));
                out.extend(std::iter::from_fn(|| order.take(now)).map(|packet| packet.seq));
            }
        }
        assert_eq!(out, (0..20).map(|n| 65_530_u16.wrapping_add(n)).collect::<Vec<_>>());
        assert_eq!((order.count, order.lost), (0, 0));
    }

    #[test]
    fn a_missing_packet_is_waited_for_then_given_up_and_one_too_late_is_left_out() {
        let mut order = Order::new(ms(60));
        let now = Instant::now();
        for seq in [10, 13, 12] {
            order.put(plain(seq));
        }
        assert_eq!(order.take(now).unwrap().seq, 10);
        assert!(order.take(now).is_none());
        assert!(order.take(now + ms(59)).is_none());
        // It is asked for, not at once, and only so often.
        assert_eq!(order.ask(now + ms(5)), None);
        let asked: Vec<_> = (30..1000).filter_map(|at| order.ask(now + ms(at))).collect();
        assert_eq!(asked, [(11, 1); ASKS as usize]);
        assert_eq!(order.take(now + ms(61)).unwrap().seq, 12);
        assert_eq!(order.take(now + ms(61)).unwrap().seq, 13);
        assert_eq!(order.lost, 1);
        order.put(plain(11));
        assert!(order.take(now + ms(62)).is_none());
        // The one after goes on.
        order.put(plain(14));
        assert_eq!(order.take(now + ms(62)).unwrap().seq, 14);
    }

    #[test]
    fn a_stranger_can_make_nothing_grow() {
        let mut order = Order::new(ms(60));
        let mut now = Instant::now();
        let mut seed = 0x1234_5678_9ABC_DEF1_u64;
        let mut requests = 0;
        for _ in 0..200_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            order.put(plain(if seed.is_multiple_of(4) { seed as u16 } else { (seed % 200) as u16 }));
            assert!(order.count <= HOLD && order.held.len() == HOLD);
            assert_eq!(order.count, order.held.iter().flatten().count());
            now += Duration::from_micros(100);
            if let Some((_, count)) = order.ask(now) {
                assert!(usize::from(count) <= HOLD);
                requests += 1;
            }
            if seed.is_multiple_of(3) {
                while order.take(now).is_some() {}
            }
        }
        // Twenty seconds of it: no more than one request each ASK_AGAIN.
        assert!(requests <= 20_000 / ASK_AGAIN.as_millis(), "{requests}");
    }

    #[test]
    fn a_lost_packet_is_silence_of_its_own_length_with_soft_edges() {
        let mut join = Join::default();
        let mut out: Vec<(u32, Vec<f32>)> = Vec::new();
        let mut block = |rtp: u32| {
            join.block(rtp, &mut [0.5; 960], |rtp, piece| out.push((rtp, piece.to_vec())));
        };
        block(1000);
        block(1480);
        block(2440);
        // A pause of a minute is not filled: the sound after it has its own time.
        block(2440 + 60 * RATE);
        let numbers: Vec<_> = out.iter().map(|(rtp, piece)| (*rtp, piece.len() / 2)).collect();
        assert_eq!(numbers, [(1000, 480), (1480, 480), (1960, 480), (2440, 480), (2440 + 60 * RATE, 480)]);
        assert!(out[1].1.iter().all(|sample| *sample == 0.5), "nothing is changed where nothing is missing");
        // From one sample to the next there is no step a click could come from.
        let joined: Vec<f32> = out[1..4].iter().flat_map(|(_, piece)| piece.iter().step_by(2).copied()).collect();
        assert!(joined.windows(2).all(|pair| (pair[0] - pair[1]).abs() < 0.01));
        assert!(out[2].1[2 * EDGE..].iter().all(|sample| *sample == 0.0));
    }

    #[test]
    fn a_long_gap_is_silence_in_pieces_each_with_its_own_time_and_a_longer_one_is_not_filled() {
        for format in [Format::AacEld, Format::Alac, Format::AacLc] {
            let samples = format.samples() as u32;
            // Near where the sender's count goes round. A fifth of a second lost is filled, as
            // near to it as whole packets come and to the sample; a second and ten are not.
            let whole = MOST_FILLED as u32 / samples * samples;
            for (lost, filled) in [(whole, true), (MOST_FILLED as u32, true), (RATE, false), (10 * RATE, false)] {
                let mut join = Join::default();
                let mut out: Vec<(u32, Vec<f32>)> = Vec::new();
                let first = u32::MAX - 5000;
                let after = first.wrapping_add(samples + lost);
                for rtp in [first, after, after.wrapping_add(samples)] {
                    let mut block = vec![0.5; samples as usize * 2];
                    join.block(rtp, &mut block, |rtp, piece| out.push((rtp, piece.to_vec())));
                }
                assert!(out.iter().all(|(_, piece)| piece.len() * 4 < decode::PART), "{}", format.name());
                if !filled {
                    let numbers: Vec<_> = out.iter().map(|(rtp, _)| *rtp).collect();
                    assert_eq!(numbers, [first, after, after.wrapping_add(samples)], "{}", format.name());
                    continue;
                }
                let mut due = first;
                for (rtp, piece) in &out {
                    assert_eq!(*rtp, due, "{}", format.name());
                    due = due.wrapping_add(piece.len() as u32 / 2);
                }
                assert_eq!(due, after.wrapping_add(2 * samples));
                // It fades where it breaks off and where it goes on, and is silent in between.
                let left: Vec<f32> = out.iter().flat_map(|(_, piece)| piece.iter().step_by(2).copied()).collect();
                assert!(left.windows(2).all(|pair| (pair[0] - pair[1]).abs() < 0.01), "no step to be heard");
                let gap = &left[samples as usize..][..lost as usize];
                assert!(gap[0] > 0.4 && gap[EDGE..].iter().all(|sample| *sample == 0.0));
            }
        }
    }

    #[test]
    fn a_block_has_its_own_packets_number_whatever_was_left_out_or_waited() {
        for format in [Format::AacEld, Format::Alac, Format::AacLc] {
            let samples = format.samples() as u64;
            let mut given = Given::default();
            // Any number wait at once, as when FFmpeg stands still.
            for n in 0..3000_u32 {
                assert_eq!(given.give(n * 7), u64::from(n));
            }
            for n in (0..3000_u64).filter(|n| !(500..540).contains(n) && n % 97 != 3) {
                // The time as it goes in (whole milliseconds), in FFmpeg's samples, a little off.
                let time = (n * samples * 1000 / 44_100 * 44_100 / 1000) as i64;
                for off in [-45, 0, 45] {
                    assert_eq!(place(format, (time + off).max(0)), Some(n), "{} {n}", format.name());
                }
                assert_eq!(given.back(n), Some(n as u32 * 7));
            }
        }
        assert_eq!((place(Format::Alac, i64::MAX), place(Format::Alac, -1)), (None, None));
        // Rubbish that never comes back is not kept without end, and gives nothing a wrong number.
        let mut given = Given::default();
        (0..10_000).for_each(|n| assert_eq!(given.give(n), u64::from(n)));
        assert_eq!(given.waiting.len(), Given::MOST);
        assert_eq!((given.back(3), given.back(9999), given.back(9999)), (None, Some(9999), None));
    }

    #[test]
    fn a_blocks_length_is_read_from_whatever_ffmpeg_says_around_it() {
        assert_eq!(length(b"lavfi.astats.Overall.Number_of_samples=352.000000\n"), Some(352));
        assert_eq!(length(b"[alac @ 0x1] Errlavfi.astats.Overall.Number_of_samples=40.000000\r\n"), Some(40));
        for other in [&b"frame:0 pts:7 pts_time:0.1\n"[..], b"lavfi.astats.Overall.Number_of_samples\n", b"=352\n", b""]
        {
            assert_eq!(length(other), None);
        }
    }

    #[test]
    fn ffmpeg_is_told_the_format_in_fixed_words() {
        let words = ffmpeg_args();
        let at = |word: &str| words.iter().position(|other| other == word).unwrap();
        assert_eq!(words[at("-f") + 1], "matroska");
        assert!(at("-f") < at("-i") && at("-threads") < at("-i"));
        assert_eq!(&words[words.len() - 3..], ["-f", "f32le", "pipe:1"]);
        assert!(words[at("-af") + 1].ends_with("pipe\\\\:2"));
        // The wrapping begins with Matroska's mark and carries the codec's settings.
        for format in [Format::AacEld, Format::Alac, Format::AacLc] {
            let head = stream_head(format);
            assert!(head.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]));
            let (codec, private) = format.track();
            for part in [codec, private] {
                assert!(head.windows(part.len()).any(|bytes| bytes == part));
            }
        }
    }
}
