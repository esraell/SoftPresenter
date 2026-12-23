//! Decoding: an FFmpeg child for each size of picture a sender sends, and handing the newest
//! decoded picture to SoftPresenter on standard output.
//!
//! FFmpeg is told exactly what it reads (`-f h264` or `-f hevc`, never guessed), and no word of
//! its command line comes from a sender: only the codec, and two numbers worked out here.
//!
//! Two things keep the newest picture from waiting for the next one (docs/airplay-plan.md has
//! the measurements): an access unit delimiter is written after every picture
//! ([`crate::stream::annex_b`]), so FFmpeg's reader knows the picture has ended; and FFmpeg's
//! raw-video writer is given one thread (`-threads 1` as an *output* option), because with more
//! it keeps each picture until the next arrives.

use std::collections::VecDeque;
use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::late::{HeldUp, Lateness};
use crate::stream::{Codec, Settings};

/// The largest picture handed on. A sender's picture is scaled down to fit, never up.
pub const MAX_WIDTH: u32 = 1920;
pub const MAX_HEIGHT: u32 = 1080;

/// The most bytes of ordered messages ([`Pictures::queue`]) that wait to be written: several
/// seconds of a mirrored screen still coded, and its sound.
const MOST_QUEUED: usize = 8 * 1024 * 1024;

/// The words in front of each message on standard output.
pub const MAGIC: &[u8; 4] = b"SPM2";
/// The length of the header in front of each message.
pub const HEADER_LEN: usize = 32;

/// What a message on standard output holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u32)]
pub enum Kind {
    /// A picture, `width * height * 4` bytes of RGBA.
    Rgba = 1,
    /// A picture in two planes (NV12), BT.709 and limited range: `width * height` bytes of
    /// brightness, then half as many of colour pairs. Both sides are even.
    Nv12 = 2,
    /// One picture still coded: an H.264 access unit (start codes), with the parameter sets in
    /// front of the first and of the first after they change.
    H264 = 3,
    /// Sound ([`crate::sound`]): 32-bit floats, left and right in turn. The header's width is
    /// the rate and its height the channels. With no bytes: the sound that waits is to be
    /// forgotten.
    Sound = 16,
    /// The next bytes of the picture sent in parts ([`IN_PARTS`]).
    Part = 32,
}

/// With this bit in its kind, a picture's header has no bytes behind it: the length is the whole
/// picture's, and its bytes come in messages of kind [`Kind::Part`]. Between two of them only
/// sound may come, so none waits behind a picture that SoftPresenter is slow to take.
pub const IN_PARTS: u32 = 1 << 31;
/// The most bytes in one part; a picture no longer than this is sent whole. With its header, what
/// a pipe holds.
pub const PART: usize = 64 * 1024 - HEADER_LEN;

/// The 32 bytes in front of a message: the magic, then the kind, the width, the height, the
/// session and the length of what follows, each as four little-endian bytes, and the time the
/// sender gave it in eight: nanoseconds on the sender's own clock, 0 when it gave none.
pub fn header(kind: Kind, session: u32, size: (u32, u32), len: u32, stamp: u64) -> [u8; HEADER_LEN] {
    header_of(kind as u32, session, size, len, stamp)
}

fn header_of(kind: u32, session: u32, (width, height): (u32, u32), len: u32, stamp: u64) -> [u8; HEADER_LEN] {
    let mut header = [0_u8; HEADER_LEN];
    header[..4].copy_from_slice(MAGIC);
    for (at, number) in [(4, kind), (8, width), (12, height), (16, session), (20, len)] {
        header[at..at + 4].copy_from_slice(&number.to_le_bytes());
    }
    header[24..].copy_from_slice(&stamp.to_le_bytes());
    header
}

/// The pictures SoftPresenter asked for as it said hello.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Wanted {
    /// RGBA, as a painted slide takes them.
    #[default]
    Rgba,
    /// Two planes, as a display's own plane takes them (a Room box): less than half the bytes,
    /// and no turning into RGBA, which costs a small computer more than the decoding.
    Nv12,
    /// The coded pictures themselves where the computer's own decoder takes them
    /// ([`chip_takes`]), and two planes from FFmpeg otherwise.
    H264,
}

impl Wanted {
    pub fn named(word: &str) -> Wanted {
        match word {
            "nv12" => Wanted::Nv12,
            "h264" => Wanted::H264,
            _ => Wanted::Rgba,
        }
    }
}

/// Whether a Raspberry Pi 4's decoder takes a stream: H.264 of up to 1920 x 1088, a multiple of
/// 32 pixels wide (its rows are padded to that, which a picture's readers don't take).
pub fn chip_takes(settings: &Settings) -> bool {
    settings.codec == Codec::H264
        && settings.width <= 1920
        && settings.height <= 1088
        && settings.width.is_multiple_of(32)
        && settings.height.is_multiple_of(2)
}

/// FFmpeg's command line for a stream. Everything is fixed but the codec, the size shown and
/// which of the two kinds of picture comes out.
pub fn ffmpeg_args(codec: Codec, width: u32, height: u32, kind: Kind) -> Vec<String> {
    let mut args: Vec<String> = [
        "-hide_banner",
        "-loglevel",
        "error",
        "-flags",
        "low_delay",
        "-probesize",
        "32",
        "-analyzeduration",
        "0",
        "-f",
        codec.name(),
        "-i",
        "pipe:0",
        "-an",
        "-sn",
        "-dn",
        "-threads",
        "1",
        // Each picture once, as it comes: never one doubled or left out to keep a rate the
        // stream claims, which would also put the pictures' times beside the wrong ones.
        "-fps_mode",
        "passthrough",
        "-vf",
    ]
    .iter()
    .map(|word| (*word).to_owned())
    .collect();
    let (scale, format) = match kind {
        Kind::Nv12 => (format!("scale={width}:{height}:out_color_matrix=bt709:out_range=tv"), "nv12"),
        _ => (format!("scale={width}:{height}"), "rgba"),
    };
    args.push(scale);
    args.extend(["-pix_fmt", format, "-f", "rawvideo", "pipe:1"].iter().map(|word| (*word).to_owned()));
    args
}

struct Picture {
    kind: Kind,
    session: u32,
    width: u32,
    height: u32,
    /// The sender's time for it, in nanoseconds on its clock; 0 when not known.
    stamp: u64,
    bytes: Vec<u8>,
}

#[derive(Default)]
struct Slot {
    newest: Option<Picture>,
    spare: Option<Vec<u8>>,
    /// Whole messages (header and bytes), written in order and never dropped.
    /// Each with its session, and when it was put here.
    queued: VecDeque<(u32, Vec<u8>, Instant)>,
    /// The bytes of the queued together, at most [`MOST_QUEUED`].
    queued_bytes: usize,
    /// The session of the picture being written in parts, until that session is over.
    in_parts: Option<u32>,
    /// Writing has failed: nothing waits for it any longer.
    closed: bool,
}

impl Slot {
    /// The first sound that waits, past anything else.
    fn sound(&mut self) -> Option<(Vec<u8>, Instant)> {
        let at = self.queued.iter().position(|(_, message, _)| {
            message.get(4..8).is_some_and(|kind| kind == (Kind::Sound as u32).to_le_bytes())
        })?;
        let (_, message, since) = self.queued.remove(at)?;
        self.queued_bytes -= message.len();
        Some((message, since))
    }
}

/// What waits to be written out: the newest decoded picture, and the messages that must all
/// arrive in order ([`Pictures::queue`]). Decoded pictures are not queued: one that arrives
/// while the one before has not been taken replaces it.
#[derive(Default)]
pub struct Pictures {
    slot: Mutex<Slot>,
    ready: Condvar,
    /// Pictures decoded, and pictures replaced before they were written.
    pub decoded: AtomicU64,
    pub replaced: AtomicU64,
    /// The longest a queued message waited until SoftPresenter had taken it, in microseconds,
    /// since last asked ([`Pictures::longest_wait`]).
    waited: AtomicU64,
}

impl Pictures {
    fn put(&self, picture: Picture) {
        self.decoded.fetch_add(1, Ordering::Relaxed);
        let Ok(mut slot) = self.slot.lock() else { return };
        if let Some(old) = slot.newest.replace(picture) {
            self.replaced.fetch_add(1, Ordering::Relaxed);
            slot.spare = Some(old.bytes);
        }
        self.ready.notify_one();
    }

    /// A decoded picture that is not handed on: its buffer serves for the next.
    fn pass_over(&self, bytes: Vec<u8>) {
        self.decoded.fetch_add(1, Ordering::Relaxed);
        self.replaced.fetch_add(1, Ordering::Relaxed);
        if let Ok(mut slot) = self.slot.lock() {
            slot.spare = Some(bytes);
        }
    }

    /// A buffer of `len` bytes: the one last written out, if there is one.
    fn buffer(&self, len: usize) -> Vec<u8> {
        let mut buffer = self.slot.lock().ok().and_then(|mut slot| slot.spare.take()).unwrap_or_default();
        buffer.resize(len, 0);
        buffer
    }

    /// Puts one message (its header, then its bytes, in one piece) behind those already waiting.
    /// Never waits, so whoever reads the network is never held up: `false`, with the message
    /// left out, when too much waits already ([`MOST_QUEUED`]) or SoftPresenter has gone.
    pub fn queue(&self, session: u32, message: Vec<u8>) -> bool {
        let Ok(mut slot) = self.slot.lock() else { return false };
        if slot.closed || slot.queued_bytes + message.len() > MOST_QUEUED {
            return false;
        }
        slot.queued_bytes += message.len();
        slot.queued.push_back((session, message, Instant::now()));
        self.ready.notify_one();
        true
    }

    /// The longest a queued message waited until it was taken, since this was last asked.
    pub fn longest_wait(&self) -> Duration {
        Duration::from_micros(self.waited.swap(0, Ordering::Relaxed))
    }

    /// What still waits of a session that is over is not written.
    pub fn forget(&self, session: u32) {
        if let Ok(mut slot) = self.slot.lock() {
            slot.queued.retain(|(of, ..)| *of != session);
            slot.queued_bytes = slot.queued.iter().map(|(_, message, _)| message.len()).sum();
            slot.newest.take_if(|picture| picture.session == session);
            slot.in_parts.take_if(|of| *of == session);
        }
    }

    /// Writes each queued message, and each newest picture, to `out` until writing fails
    /// (SoftPresenter has gone).
    pub fn write_to(&self, mut out: impl Write) {
        enum Next {
            Message(u32, Vec<u8>, Instant),
            Picture(Picture),
        }
        loop {
            let next = {
                let Ok(mut slot) = self.slot.lock() else { return };
                loop {
                    // The queued first: they are small, and sound among them cannot wait.
                    if let Some((session, message, since)) = slot.queued.pop_front() {
                        slot.queued_bytes -= message.len();
                        break Next::Message(session, message, since);
                    }
                    if let Some(picture) = slot.newest.take() {
                        break Next::Picture(picture);
                    }
                    let Ok(next) = self.ready.wait(slot) else { return };
                    slot = next;
                }
            };
            let written = match &next {
                Next::Message(session, message, _) => match message.split_first_chunk::<HEADER_LEN>() {
                    // (Only a picture still coded is ever so long.)
                    Some((head, bytes)) if bytes.len() > PART => self.write_parts(&mut out, *session, *head, bytes),
                    _ => out.write_all(message).and_then(|()| out.flush()),
                },
                Next::Picture(picture) => {
                    let Picture { kind, session, width, height, stamp, bytes } = picture;
                    let head = header(*kind, *session, (*width, *height), bytes.len() as u32, *stamp);
                    if bytes.len() > PART {
                        self.write_parts(&mut out, *session, head, bytes)
                    } else {
                        out.write_all(&head).and_then(|()| out.write_all(bytes)).and_then(|()| out.flush())
                    }
                }
            };
            let Ok(mut slot) = self.slot.lock() else { return };
            if written.is_err() {
                slot.closed = true;
                slot.queued.clear();
                return;
            }
            match next {
                Next::Picture(picture) => slot.spare = Some(picture.bytes),
                Next::Message(_, _, since) => self.taken(since),
            }
        }
    }

    fn taken(&self, since: Instant) {
        self.waited.fetch_max(since.elapsed().as_micros() as u64, Ordering::Relaxed);
    }

    /// Writes a long picture in parts ([`IN_PARTS`]), and between them the sound that waits.
    /// Stops in the middle of one whose session is over.
    fn write_parts(
        &self,
        out: &mut impl Write,
        session: u32,
        mut head: [u8; HEADER_LEN],
        bytes: &[u8],
    ) -> std::io::Result<()> {
        let gone = || std::io::Error::other("the lock is gone");
        head[7] |= (IN_PARTS >> 24) as u8;
        self.slot.lock().map_err(|_| gone())?.in_parts = Some(session);
        out.write_all(&head)?;
        for part in bytes.chunks(PART) {
            loop {
                let mut slot = self.slot.lock().map_err(|_| gone())?;
                if slot.in_parts.is_none() {
                    return out.flush();
                }
                let Some((sound, since)) = slot.sound() else { break };
                drop(slot);
                out.write_all(&sound)?;
                self.taken(since);
            }
            out.write_all(&header(Kind::Part, session, (0, 0), part.len() as u32, 0))?;
            out.write_all(part)?;
        }
        self.slot.lock().map_err(|_| gone())?.in_parts = None;
        out.flush()
    }
}

/// The pictures FFmpeg has been given and has not given back: the sender's time for each, and
/// when it was handed over. FFmpeg gives them back in order, one for one (`low_delay`, and a
/// mirrored screen has no pictures shown out of order); a raw stream has no place for a time.
#[derive(Default)]
struct Given(VecDeque<(u64, Instant)>);

impl Given {
    /// More than this many waiting means FFmpeg left some out (it could not decode them): the
    /// oldest go, so the times stay beside their pictures.
    const MOST: usize = 32;

    fn give(&mut self, stamp: u64) {
        if self.0.len() >= Self::MOST {
            self.0.pop_front();
        }
        self.0.push_back((stamp, Instant::now()));
    }

    /// The time of the picture that just came back, and how long it took.
    fn back(&mut self) -> (u64, Duration) {
        self.0.pop_front().map_or((0, Duration::ZERO), |(stamp, at)| (stamp, at.elapsed()))
    }
}

/// Says when decoding has fallen behind: every picture for [`Behind::FOR`] came out more than
/// [`Behind::LATE`] after it went in. Said once.
#[derive(Default)]
struct Behind {
    since: Option<Instant>,
    said: bool,
}

impl Behind {
    const LATE: Duration = Duration::from_millis(400);
    const FOR: Duration = Duration::from_secs(3);

    fn came(&mut self, took: Duration, now: Instant) -> bool {
        if took < Self::LATE {
            self.since = None;
            return false;
        }
        let since = *self.since.get_or_insert(now);
        !self.said && now.duration_since(since) >= Self::FOR && {
            self.said = true;
            true
        }
    }
}

/// One FFmpeg child, decoding one stream at one size.
pub struct Decoder {
    child: Child,
    stdin: Option<ChildStdin>,
    threads: Vec<std::thread::JoinHandle<()>>,
    alive: Arc<AtomicBool>,
    given: Arc<Mutex<Given>>,
    pub width: u32,
    pub height: u32,
}

impl Decoder {
    /// Starts FFmpeg for a stream with these settings and writes the settings to it. Its
    /// pictures go to `pictures`, of this `kind`, under the session's number. `behind` is set
    /// when this computer decodes slower than the pictures come.
    pub fn start(
        ffmpeg: &Path,
        settings: &Settings,
        kind: Kind,
        session: u32,
        pictures: Arc<Pictures>,
        behind: Arc<AtomicBool>,
    ) -> std::io::Result<Decoder> {
        let (width, height) = crate::stream::shown_size(settings.width, settings.height, MAX_WIDTH, MAX_HEIGHT);
        let mut command = Command::new(ffmpeg);
        command
            .args(ffmpeg_args(settings.codec, width, height, kind))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        #[cfg(windows)]
        {
            // No console window for the child.
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command.spawn()?;
        let mut stdin = child.stdin.take();
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let alive = Arc::new(AtomicBool::new(true));
        let given = Arc::new(Mutex::new(Given::default()));
        let mut threads = Vec::new();
        if let Some(mut stdout) = stdout {
            let (alive, given) = (alive.clone(), given.clone());
            let started = Instant::now();
            threads.push(std::thread::spawn(move || {
                let pixels = width as usize * height as usize;
                let len = if kind == Kind::Nv12 { pixels * 3 / 2 } else { pixels * 4 };
                let mut first = true;
                let mut slow = Behind::default();
                let (mut late, mut held) = (Lateness::default(), HeldUp::new("in FFmpeg"));
                loop {
                    let mut bytes = pictures.buffer(len);
                    if stdout.read_exact(&mut bytes).is_err() {
                        break;
                    }
                    if first {
                        first = false;
                        crate::events::log(format!(
                            "the first picture came out of FFmpeg {} ms after it started",
                            started.elapsed().as_millis()
                        ));
                    }
                    let ((stamp, took), newer) =
                        given.lock().map(|mut given| (given.back(), !given.0.is_empty())).unwrap_or_default();
                    held.note(took);
                    if slow.came(took, Instant::now()) {
                        behind.store(true, Ordering::Relaxed);
                        crate::events::log(format!(
                            "this computer decodes the screen slower than it comes ({} ms behind); the next one is asked for smaller",
                            took.as_millis()
                        ));
                    }
                    if late.pass_over(stamp, Instant::now(), newer) {
                        pictures.pass_over(bytes);
                    } else {
                        pictures.put(Picture { kind, session, width, height, stamp, bytes });
                    }
                }
                alive.store(false, Ordering::Relaxed);
            }));
        }
        if let Some(stderr) = stderr {
            threads.push(std::thread::spawn(move || say_ffmpeg_lines(stderr)));
        }
        if let Some(stdin) = stdin.as_mut() {
            stdin.write_all(&settings.parameter_sets)?;
        }
        Ok(Decoder { child, stdin, threads, alive, given, width, height })
    }

    /// Gives FFmpeg a picture, with the sender's time for it. `false` when FFmpeg has stopped.
    pub fn feed(&mut self, bytes: &[u8], stamp: u64) -> bool {
        if !self.alive.load(Ordering::Relaxed) {
            return false;
        }
        if let Ok(mut given) = self.given.lock() {
            given.give(stamp);
        }
        match self.stdin.as_mut() {
            Some(stdin) => stdin.write_all(bytes).and_then(|()| stdin.flush()).is_ok(),
            None => false,
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        self.stdin = None;
        let _ = self.child.kill();
        let _ = self.child.wait();
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// Passes on the first few things FFmpeg says, cleaned and cut, and reads the rest away.
pub fn say_ffmpeg_lines(stderr: impl Read) {
    use std::io::BufRead;
    let mut said = 0;
    let mut reader = std::io::BufReader::new(stderr.take(1 << 20));
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.by_ref().take(512).read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        if said < 12 {
            said += 1;
            let text = String::from_utf8_lossy(&line);
            crate::events::log(format!("FFmpeg: {}", crate::events::clean_to(&text, 200, "(nothing)")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffmpeg_is_told_the_format_and_given_one_output_thread() {
        let args = ffmpeg_args(Codec::Hevc, 498, 1080, Kind::Rgba);
        let at = |word: &str| args.iter().position(|arg| arg == word).unwrap();
        // The format is named, before the input.
        assert_eq!(args[at("-f") + 1], "hevc");
        assert!(at("-f") < at("-i"));
        assert_eq!(args[at("-i") + 1], "pipe:0");
        // One thread for the raw-video writer, after the input: the held picture's cure.
        assert!(at("-threads") > at("-i"));
        assert_eq!(args[at("-threads") + 1], "1");
        assert_eq!(args[at("-vf") + 1], "scale=498:1080");
        assert_eq!(&args[args.len() - 3..], ["-f", "rawvideo", "pipe:1"]);
        assert_eq!(ffmpeg_args(Codec::H264, 16, 16, Kind::Rgba)[at("-f") + 1], "h264");
        // Nothing but fixed words and the two numbers.
        assert!(args.iter().all(|arg| arg.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_=:".contains(&b))));
        // For a display's plane: two planes in the colours the app is told they are in.
        let planes = ffmpeg_args(Codec::H264, 1280, 720, Kind::Nv12);
        assert!(planes.contains(&"scale=1280:720:out_color_matrix=bt709:out_range=tv".to_owned()));
        assert!(planes.contains(&"nv12".to_owned()) && !planes.contains(&"rgba".to_owned()));
    }

    #[test]
    fn the_pis_decoder_is_given_only_what_it_takes() {
        let of = |codec, width, height| Settings { codec, width, height, parameter_sets: Vec::new() };
        assert!(chip_takes(&of(Codec::H264, 1920, 1080)));
        assert!(chip_takes(&of(Codec::H264, 1920, 886)));
        assert!(!chip_takes(&of(Codec::H264, 498, 1080)), "a phone held upright: rows not of 32");
        assert!(!chip_takes(&of(Codec::H264, 2560, 1440)));
        assert!(!chip_takes(&of(Codec::Hevc, 1920, 1080)));
    }

    #[test]
    fn a_pictures_time_stays_with_it_and_a_slow_computer_is_noticed_once() {
        let mut given = Given::default();
        given.give(5);
        given.give(6);
        assert_eq!((given.back().0, given.back().0, given.back().0), (5, 6, 0));
        (0..100).for_each(|n| given.give(n));
        assert_eq!(given.0.len(), Given::MOST);
        assert_eq!(given.back().0, 100 - Given::MOST as u64);
        let start = Instant::now();
        let late = Duration::from_millis(500);
        let mut slow = Behind::default();
        assert!(!slow.came(late, start));
        assert!(!slow.came(Duration::from_millis(30), start + Duration::from_secs(2)));
        assert!(!slow.came(late, start + Duration::from_secs(4)), "it had caught up");
        assert!(slow.came(late, start + Duration::from_secs(8)));
        assert!(!slow.came(late, start + Duration::from_secs(9)));
    }

    #[test]
    fn queued_messages_all_arrive_in_order_before_the_newest_picture() {
        let pictures = Arc::new(Pictures::default());
        pictures.put(Picture { kind: Kind::Rgba, session: 1, width: 1, height: 1, stamp: 0, bytes: vec![9; 4] });
        for n in 0..64_u8 {
            assert!(pictures.queue(1, vec![n]));
        }
        // More than may wait: left out at once, and nobody is held up.
        assert!(!pictures.queue(1, vec![200; MOST_QUEUED]));
        struct Until(Vec<u8>, usize);
        impl Write for Until {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                if self.0.len() >= self.1 {
                    return Err(std::io::ErrorKind::BrokenPipe.into());
                }
                self.0.extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let whole = 64 + HEADER_LEN + 4;
        let mut out = Until(Vec::new(), whole);
        std::thread::scope(|scope| {
            scope.spawn(|| pictures.write_to(&mut out));
            std::thread::sleep(Duration::from_millis(100));
            // The next write fails: whoever brings more is told.
            pictures.queue(1, vec![7]);
        });
        assert_eq!(out.0[..64], (0..64_u8).collect::<Vec<_>>());
        assert_eq!(&out.0[64..68], MAGIC);
        assert!(!pictures.queue(1, vec![7]));
    }

    #[test]
    fn what_waits_of_a_session_that_ended_is_let_go() {
        let pictures = Pictures::default();
        pictures.queue(1, vec![1]);
        pictures.queue(2, vec![2]);
        pictures.put(Picture { kind: Kind::Nv12, session: 1, width: 2, height: 2, stamp: 0, bytes: vec![0; 6] });
        pictures.forget(1);
        let slot = pictures.slot.lock().unwrap();
        assert!(slot.newest.is_none());
        assert_eq!((slot.queued.len(), slot.queued_bytes), (1, 1));
    }

    #[test]
    fn a_picture_that_was_not_taken_is_replaced_by_the_next() {
        let pictures = Arc::new(Pictures::default());
        for n in 0..3_u8 {
            pictures.put(Picture { kind: Kind::Rgba, stamp: 3, session: 7, width: 2, height: 1, bytes: vec![n; 8] });
        }
        assert_eq!(pictures.decoded.load(Ordering::Relaxed), 3);
        assert_eq!(pictures.replaced.load(Ordering::Relaxed), 2);
        // The writer writes the newest, then fails on the next write and stops.
        struct Once(Vec<u8>, usize);
        impl Write for Once {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                if self.1 == 0 {
                    return Err(std::io::ErrorKind::BrokenPipe.into());
                }
                self.0.extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                self.1 -= 1;
                Ok(())
            }
        }
        let mut out = Once(Vec::new(), 1);
        pictures.put(Picture { kind: Kind::Rgba, stamp: 3, session: 7, width: 2, height: 1, bytes: vec![9; 8] });
        let writer = pictures.clone();
        std::thread::scope(|scope| {
            scope.spawn(|| writer.write_to(&mut out));
            std::thread::sleep(std::time::Duration::from_millis(50));
            pictures.put(Picture { kind: Kind::Rgba, stamp: 3, session: 7, width: 2, height: 1, bytes: vec![1; 8] });
        });
        let mut expected = header(Kind::Rgba, 7, (2, 1), 8, 3).to_vec();
        expected.extend([9; 8]);
        assert_eq!(out.0, expected);
        assert_eq!(&out.0[..4], b"SPM2");
    }

    fn sound_message(first: u8) -> Vec<u8> {
        [&header(Kind::Sound, 7, (44_100, 2), 8, 1)[..], &[first; 8]].concat()
    }

    fn picture(shade: u8, len: usize) -> Picture {
        Picture { kind: Kind::Nv12, stamp: 3, session: 7, width: 2, height: 1, bytes: vec![shade; len] }
    }

    /// Each message as it was written: its kind, its length's word, its bytes.
    fn messages(mut wire: &[u8]) -> Vec<(u32, usize, Vec<u8>)> {
        let mut all = Vec::new();
        while let Some((head, rest)) = wire.split_first_chunk::<HEADER_LEN>() {
            let number = |at: usize| u32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
            assert_eq!(&head[..4], MAGIC);
            let (kind, len) = (number(4), number(20) as usize);
            let (bytes, rest) = rest.split_at(if kind & IN_PARTS != 0 { 0 } else { len });
            all.push((kind, len, bytes.to_vec()));
            wire = rest;
        }
        all
    }

    /// Takes what is written, and does something as each part comes.
    struct At<'a, F: FnMut(usize)> {
        wire: &'a mut Vec<u8>,
        parts: usize,
        does: F,
    }

    impl<F: FnMut(usize)> Write for At<'_, F> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.wire.extend_from_slice(bytes);
            if bytes.len() > HEADER_LEN {
                self.parts += 1;
                (self.does)(self.parts);
            }
            if bytes.len() == 1 { Err(std::io::ErrorKind::BrokenPipe.into()) } else { Ok(bytes.len()) }
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn sound_goes_between_the_parts_of_a_long_picture_and_other_messages_after_it() {
        let (pictures, mut wire) = (Pictures::default(), Vec::new());
        let len = 3 * PART + 5;
        pictures.put(picture(9, len));
        let coded = [&header(Kind::H264, 7, (2, 1), 4, 4)[..], &[5; 4]].concat();
        pictures.write_to(At {
            wire: &mut wire,
            parts: 0,
            does: |part| {
                if part == 2 {
                    pictures.queue(7, coded.clone());
                    pictures.queue(7, sound_message(1));
                    pictures.queue(7, sound_message(2));
                    // (One byte ends the writer here.)
                    pictures.queue(7, vec![0]);
                }
            },
        });
        let wire = messages(&wire[..wire.len() - 1]);
        let kinds: Vec<u32> = wire.iter().map(|(kind, ..)| *kind).collect();
        let (part, sound) = (Kind::Part as u32, Kind::Sound as u32);
        assert_eq!(kinds, [Kind::Nv12 as u32 | IN_PARTS, part, part, sound, sound, part, part, Kind::H264 as u32]);
        assert_eq!((wire[0].1, wire[3].2[0], wire[4].2[0], wire[7].2.len()), (len, 1, 2, 4));
        let whole: Vec<u8> =
            wire.iter().filter(|(kind, ..)| *kind == part).flat_map(|(.., bytes)| bytes.clone()).collect();
        assert_eq!(whole, vec![9; len]);
        assert_eq!(pictures.slot.lock().unwrap().queued_bytes, 0);
    }

    #[test]
    fn a_long_picture_stops_where_its_session_ends_and_the_next_one_is_whole() {
        let (pictures, mut wire) = (Pictures::default(), Vec::new());
        let len = 4 * PART;
        pictures.put(picture(9, len));
        pictures.write_to(At {
            wire: &mut wire,
            parts: 0,
            does: |part| match part {
                2 => {
                    pictures.queue(7, sound_message(1));
                    pictures.forget(7);
                    pictures.put(picture(4, len));
                }
                6 => drop(pictures.queue(7, vec![0])),
                _ => {}
            },
        });
        let wire = messages(&wire[..wire.len() - 1]);
        let shades: Vec<(usize, Option<u8>)> =
            wire.iter().map(|(_, len, bytes)| (*len, bytes.first().copied())).collect();
        let (first, next) = ((PART, Some(9)), (PART, Some(4)));
        assert_eq!(shades, [(len, None), first, first, (len, None), next, next, next, next]);
    }

    /// A measurement (`--ignored --nocapture`, in release): pictures of 8 MB to a reader over a
    /// pipe, whole as they were and in parts: how long one takes, and how long sound that comes
    /// every ten milliseconds waits at most, with a reader that is quick and one that is slow.
    #[test]
    #[ignore = "a measurement"]
    fn how_long_sound_waits_behind_pictures() {
        const LEN: usize = 1920 * 1080 * 4;
        for (reader_waits, count) in [(Duration::ZERO, 300_u32), (Duration::from_micros(500), 40)] {
            for (parts, sounds) in [(false, false), (true, false), (false, true), (true, true)] {
                let (mut from, to) = std::io::pipe().unwrap();
                let pictures = Arc::new(Pictures::default());
                let reader = std::thread::spawn(move || {
                    let mut room = vec![0; 256 * 1024];
                    while from.read(&mut room).is_ok_and(|got| got > 0) {
                        if !reader_waits.is_zero() {
                            std::thread::sleep(reader_waits);
                        }
                    }
                });
                let over = Arc::new(AtomicBool::new(false));
                let source = sounds.then(|| {
                    let (pictures, over) = (pictures.clone(), over.clone());
                    std::thread::spawn(move || {
                        while !over.load(Ordering::Relaxed) {
                            pictures.queue(7, [&header(Kind::Sound, 7, (44_100, 2), 3840, 1)[..], &[0; 3840]].concat());
                            std::thread::sleep(Duration::from_millis(10));
                        }
                    })
                });
                let mut out = std::io::LineWriter::new(to);
                let bytes = vec![9_u8; LEN];
                let began = Instant::now();
                for _ in 0..count {
                    let head = header(Kind::Rgba, 7, (1920, 1080), LEN as u32, 3);
                    if parts {
                        pictures.write_parts(&mut out, 7, head, &bytes).unwrap();
                    } else {
                        out.write_all(&head).and_then(|()| out.write_all(&bytes)).and_then(|()| out.flush()).unwrap();
                    }
                    while let Some((sound, since)) = { pictures.slot.lock().unwrap().sound() } {
                        out.write_all(&sound).unwrap();
                        pictures.taken(since);
                    }
                }
                let each = began.elapsed().as_secs_f64() * 1000.0 / f64::from(count);
                over.store(true, Ordering::Relaxed);
                source.into_iter().for_each(|source| source.join().unwrap());
                drop(out);
                reader.join().unwrap();
                println!(
                    "reader waits {reader_waits:?}, {}, sound {sounds}: {each:.2} ms a picture, sound waited {:.2} ms at most",
                    if parts { "in parts" } else { "whole" },
                    pictures.longest_wait().as_secs_f64() * 1000.0
                );
            }
        }
    }
}
