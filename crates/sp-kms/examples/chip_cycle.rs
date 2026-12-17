//! A check of how a Raspberry Pi 4's H.264 decoder takes being opened and closed, outside the
//! app and with nothing shown: one decoder after another, one beside another that keeps
//! playing, one closed while it stands still, and one closed as another opens. Each step says
//! what it did and how long each opening and closing took; a decoder that gives no picture for
//! two seconds is said, left open, and another is tried beside it.
//!
//! ```text
//! chip_cycle VIDEO STEP [TIMES]
//! ```
//!
//! STEP: `serial` (open, play, close), `beside` (the same beside one that plays on), `stood`
//! (beside one that plays on: open, stand still 3 s, play 0.3 s, close, open at once),
//! `kept` (as `beside`, the closed decoder's last picture held on), `race` (beside one that
//! plays on: one closes on another thread as the next opens), `three` (three at once),
//! `again` (beside one that plays on: one decoder played, then made ready again for another
//! place in the video and played from there, its last picture held meanwhile, TIMES times
//! over, never closed between), `againend` (the same, its stream ended and its last picture
//! taken before each time).
//! It takes the card: the app must not be running.

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("chip_cycle runs on Linux only");
}

#[cfg(target_os = "linux")]
fn main() {
    if let Err(e) = linux::run() {
        println!("chip_cycle: STOPPED: {e}");
        std::process::exit(1);
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io::{self, Read};
    use std::process::{Child, Command, Stdio};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
    use std::time::{Duration, Instant};

    use sp_kms::{Card, ChipDecoder, ChipPicture};

    /// As `chip_h264`'s: where the next access unit starts, at its delimiter.
    fn next_unit(bytes: &[u8]) -> Option<usize> {
        let mut at = 3;
        while at + 3 < bytes.len() {
            if bytes[at] == 0 && bytes[at + 1] == 0 && bytes[at + 2] == 1 && bytes[at + 3] & 0x1f == 9 {
                return Some(if bytes[at - 1] == 0 { at - 1 } else { at });
            }
            at += 1;
        }
        None
    }

    fn split(mut out: impl Read, units: std::sync::mpsc::SyncSender<Vec<u8>>) {
        let mut held = Vec::new();
        let mut chunk = vec![0u8; 1 << 16];
        loop {
            match out.read(&mut chunk) {
                Ok(0) | Err(_) => break,
                Ok(n) => held.extend_from_slice(&chunk[..n]),
            }
            while let Some(at) = next_unit(&held) {
                let rest = held.split_off(at);
                if units.send(std::mem::replace(&mut held, rest)).is_err() {
                    return;
                }
            }
        }
    }

    fn ms(since: Instant) -> f64 {
        since.elapsed().as_secs_f64() * 1000.0
    }

    /// One decoder with the FFmpeg that feeds it.
    struct Session {
        name: String,
        decoder: ChipDecoder,
        child: Child,
        units: Receiver<Vec<u8>>,
        pending: Option<Vec<u8>>,
        fed: u64,
        pictures: u64,
        last: Option<ChipPicture>,
    }

    impl Session {
        fn open(card: &Card, path: &str, from: f64, name: &str) -> io::Result<Session> {
            let mut child = Command::new("ffmpeg")
                .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-stream_loop", "-1"])
                .args(["-ss", &format!("{from:.3}"), "-i", path, "-map", "0:v:0", "-an", "-c:v", "copy"])
                .args(["-bsf:v", "h264_mp4toannexb,h264_metadata=aud=insert", "-f", "h264", "pipe:1"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .spawn()?;
            let out = child.stdout.take().ok_or_else(|| io::Error::other("no pipe"))?;
            let (send, units) = sync_channel(16);
            std::thread::spawn(move || split(out, send));
            let began = Instant::now();
            let decoder = ChipDecoder::open(card)?;
            println!("  {name}: opened in {:.1} ms", ms(began));
            Ok(Session { name: name.to_owned(), decoder, child, units, pending: None, fed: 0, pictures: 0, last: None })
        }

        fn feed(&mut self) -> io::Result<()> {
            loop {
                let unit = match self.pending.take() {
                    Some(unit) => unit,
                    None => match self.units.try_recv() {
                        Ok(unit) => unit,
                        Err(TryRecvError::Empty | TryRecvError::Disconnected) => return Ok(()),
                    },
                };
                if self.decoder.feed(&unit, self.fed as i64 * 16_667)? {
                    self.fed += 1;
                } else {
                    self.pending = Some(unit);
                    return Ok(());
                }
            }
        }

        /// Feeds for `time`; taking its pictures (about 60 a second) or leaving them, so the
        /// decoder fills its buffers and stands still. An error if, taking, none came for 2 s.
        fn play(&mut self, time: Duration, take: bool, stop: Option<&AtomicBool>) -> io::Result<()> {
            let (began, mut last) = (Instant::now(), Instant::now());
            while began.elapsed() < time && !stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
                self.feed()?;
                if !take {
                    // (Its events are read, so that it makes its pictures' buffers.)
                    if self.last.is_none() {
                        self.last = self.decoder.picture()?;
                    }
                    std::thread::sleep(Duration::from_millis(4));
                    continue;
                }
                match self.decoder.picture()? {
                    Some(picture) => {
                        self.pictures += 1;
                        self.last = Some(picture);
                        last = Instant::now();
                        std::thread::sleep(Duration::from_millis(12));
                    }
                    None if last.elapsed() > Duration::from_secs(2) => {
                        return Err(io::Error::other(format!(
                            "{}: NO PICTURE for 2 s ({} fed, {} pictures so far)",
                            self.name, self.fed, self.pictures
                        )));
                    }
                    None => self.decoder.wait(Duration::from_millis(4))?,
                }
            }
            Ok(())
        }

        /// The same decoder goes on from another place in the video: FFmpeg is started there,
        /// and the decoder made ready again (after its stream was ended and its pictures
        /// taken to the last, with `ended`). Its last picture stays held.
        fn again(&mut self, path: &str, from: f64, ended: bool) -> io::Result<()> {
            let _ = self.child.kill();
            let _ = self.child.wait();
            if ended {
                // (What FFmpeg gave before it was stopped is fed, then the end told.)
                let began = Instant::now();
                self.feed()?;
                self.decoder.finish()?;
                let had = self.pictures;
                while !self.decoder.ended() {
                    match self.decoder.picture()? {
                        Some(picture) => {
                            self.pictures += 1;
                            self.last = Some(picture);
                        }
                        None if began.elapsed() > Duration::from_secs(5) => {
                            return Err(io::Error::other(format!(
                                "{}: its stream's END did not come in 5 s ({} pictures came after it was told)",
                                self.name,
                                self.pictures - had
                            )));
                        }
                        None => self.decoder.wait(Duration::from_millis(4))?,
                    }
                }
                println!("  {}: its stream ended in {:.1} ms", self.name, ms(began));
            }
            let mut child = Command::new("ffmpeg")
                .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-stream_loop", "-1"])
                .args(["-ss", &format!("{from:.3}"), "-i", path, "-map", "0:v:0", "-an", "-c:v", "copy"])
                .args(["-bsf:v", "h264_mp4toannexb,h264_metadata=aud=insert", "-f", "h264", "pipe:1"])
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .spawn()?;
            let out = child.stdout.take().ok_or_else(|| io::Error::other("no pipe"))?;
            let (send, units) = sync_channel(16);
            std::thread::spawn(move || split(out, send));
            (self.child, self.units, self.pending) = (child, units, None);
            let took = self.decoder.again()?;
            println!(
                "  {}: made ready again in {:.1} ms, after {} pictures",
                self.name,
                took.as_secs_f64() * 1000.0,
                self.pictures
            );
            Ok(())
        }

        /// Closes it; its last picture comes back when it is to be held on.
        fn close(mut self, keep: bool) -> Option<ChipPicture> {
            let _ = self.child.kill();
            let _ = self.child.wait();
            let last = self.last.take().filter(|_| keep);
            let (name, pictures, began) = (self.name.clone(), self.pictures, Instant::now());
            drop(self.decoder);
            println!("  {name}: closed in {:.1} ms after {pictures} pictures", ms(began));
            last
        }
    }

    /// Plays a session; one whose decoder gives no picture is left open, not closed.
    fn played(mut session: Session, time: Duration, take: bool) -> io::Result<Session> {
        match session.play(time, take, None) {
            Ok(()) => Ok(session),
            Err(e) => {
                let _ = session.child.kill();
                std::mem::forget(session);
                Err(e)
            }
        }
    }

    /// A decoder that plays on, on a thread of its own, until told to stop; then closed.
    fn plays_on(
        card: &Card,
        path: &str,
        stop: &Arc<AtomicBool>,
        pictures: &Arc<AtomicU64>,
    ) -> std::thread::JoinHandle<()> {
        let (card, path, stop, count) = (card.clone(), path.to_owned(), stop.clone(), pictures.clone());
        std::thread::spawn(move || {
            let mut on = match Session::open(&card, &path, 0.0, "playing on") {
                Ok(on) => on,
                Err(e) => return println!("  playing on: NOT OPENED: {e}"),
            };
            while !stop.load(Ordering::Relaxed) {
                if let Err(e) = on.play(Duration::from_millis(200), true, Some(&stop)) {
                    println!("  {e}: LEFT OPEN");
                    stop.store(true, Ordering::Relaxed);
                    std::mem::forget(on);
                    return;
                }
                count.store(on.pictures, Ordering::Relaxed);
            }
            on.close(false);
        })
    }

    pub(super) fn run() -> io::Result<()> {
        let mut args = std::env::args().skip(1);
        let usage =
            || io::Error::other("usage: chip_cycle VIDEO serial|beside|stood|kept|race|three|again|againend [TIMES]");
        let path = args.next().ok_or_else(usage)?;
        let step = args.next().ok_or_else(usage)?;
        let times: u32 = args.next().and_then(|n| n.parse().ok()).unwrap_or(5);
        let card = Card::open()?;
        let stop = Arc::new(AtomicBool::new(false));
        let on_pictures = Arc::new(AtomicU64::new(0));
        let beside = step != "serial";
        let on = beside.then(|| plays_on(&card, &path, &stop, &on_pictures));
        if beside {
            std::thread::sleep(Duration::from_millis(1500));
        }
        // How long a decoder plays before it is closed (CYC_MS; its first picture takes some 450 ms).
        let short = std::env::var("CYC_MS").ok().and_then(|ms| ms.parse().ok()).unwrap_or(900);
        let short = Duration::from_millis(short);
        let began = Instant::now();
        let result = (|| {
            let mut kept: Option<ChipPicture> = None;
            let mut other: Option<Session> = None;
            for time in 1..=times {
                if stop.load(Ordering::Relaxed) {
                    return Err(io::Error::other("the decoder that plays on stopped"));
                }
                let before = on_pictures.load(Ordering::Relaxed);
                println!("{step} {time} of {times}, {:.2} s in", ms(began) / 1000.0);
                let from = f64::from(time % 7) * 1.7;
                // (A decoder the computer has no place for is refused, which is as it should
                // be: said, and the step goes on.)
                let open = |from: f64, name: &str| match Session::open(&card, &path, from, name) {
                    Err(e) if e.kind() == io::ErrorKind::ResourceBusy => {
                        println!("  {name}: refused: {e}");
                        Ok(None)
                    }
                    other => other.map(Some),
                };
                match step.as_str() {
                    "serial" | "beside" | "kept" => {
                        if let Some(b) = open(from, "b")? {
                            // (The picture kept from the time before goes only now, after the
                            // next decoder has opened and played.)
                            kept = played(b, short, true)?.close(step == "kept");
                        } else {
                            kept = None;
                        }
                    }
                    "stood" => {
                        let mut held = None;
                        if let Some(b) = open(from, "b (stands still 3 s)")? {
                            let b = played(played(b, Duration::from_secs(3), false)?, short, true)?;
                            held = b.close(true);
                        }
                        if let Some(c) = open(from + 0.3, "c (at once)")? {
                            played(c, Duration::from_secs(1), true)?.close(false);
                        }
                        drop(held);
                    }
                    "race" => {
                        let b = match other.take() {
                            Some(b) => Some(b),
                            None => open(from, "b")?,
                        };
                        let closing = match b {
                            Some(b) => {
                                let b = played(b, short, true)?;
                                Some(std::thread::spawn(move || drop(b.close(false))))
                            }
                            None => None,
                        };
                        let c = open(from + 0.3, "c (as b closes)")?;
                        if let Some(closing) = closing {
                            let _ = closing.join();
                        }
                        other = match c {
                            Some(c) => Some(played(c, short, true)?),
                            None => None,
                        };
                    }
                    "again" | "againend" => {
                        let mut b = match other.take() {
                            Some(b) => b,
                            None => match open(from, "b")? {
                                Some(b) => played(b, short, true)?,
                                None => continue,
                            },
                        };
                        let had = b.pictures;
                        let began = Instant::now();
                        b.again(&path, from + 0.4, step == "againend")?;
                        let mut b = played(b, Duration::from_millis(30), true)?;
                        while b.pictures == had && began.elapsed() < Duration::from_secs(2) {
                            b = played(b, Duration::from_millis(10), true)?;
                        }
                        println!("  b: its first picture after came {:.1} ms after it was asked", ms(began));
                        other = Some(played(b, short, true)?);
                    }
                    "three" => {
                        let b = open(from, "b")?;
                        let c = open(from + 0.5, "c")?;
                        let b = match b {
                            Some(b) => Some(played(b, short, true)?),
                            None => None,
                        };
                        if let Some(c) = c {
                            played(c, short, true)?.close(false);
                        }
                        if let Some(b) = b {
                            played(b, short, true)?.close(false);
                        }
                    }
                    _ => return Err(usage()),
                }
                if beside {
                    std::thread::sleep(Duration::from_millis(300));
                    let now = on_pictures.load(Ordering::Relaxed);
                    println!("  playing on: {} pictures meanwhile", now - before);
                }
            }
            drop(kept);
            if let Some(other) = other {
                other.close(false);
            }
            Ok(())
        })();
        if let Err(e) = &result {
            // The decoder that failed is left open (its session was dropped with the error only
            // where it had been closed): whether another still works beside it is what is asked.
            println!("  {e}");
            match Session::open(&card, &path, 0.0, "another, after the failure") {
                Ok(another) => match played(another, Duration::from_secs(1), true) {
                    Ok(another) => {
                        println!("  another decoder still gives pictures: {}", another.pictures);
                        another.close(false);
                    }
                    Err(e) => println!("  another decoder (left open too): {e}"),
                },
                Err(e) => println!("  another decoder could NOT be opened: {e}"),
            }
            // FFmpeg's own use of the decoder, while those that failed are still open.
            let canary = Command::new("ffmpeg")
                .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-c:v", "h264_v4l2m2m", "-i", &path])
                .args(["-frames:v", "10", "-f", "null", "-"])
                .status();
            println!("  FFmpeg with the decoder, the failed ones still open: {canary:?}");
            println!("  playing on gave {} pictures by now", on_pictures.load(Ordering::Relaxed));
            std::thread::sleep(Duration::from_secs(1));
            println!("  and {} a second on; the program ends now", on_pictures.load(Ordering::Relaxed));
        }
        let (open, most, longest, stopped) = sp_kms::chip_decoder_state();
        println!(
            "  decoders: {open} open, {most} at most at once, longest wait for an answer {longest:.0} ms; {stopped:?}"
        );
        stop.store(true, Ordering::Relaxed);
        if let Some(on) = on {
            let _ = on.join();
        }
        result.map(|()| println!("{step}: done, {times} times"))
    }
}
