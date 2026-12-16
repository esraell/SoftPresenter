//! A check of a Raspberry Pi 4's H.264 decoder straight onto a display plane, outside the app:
//! FFmpeg only takes the video out of its file (`-c:v copy`), the decoder (`sp_kms::ChipDecoder`)
//! decodes each access unit into a buffer the display shows, and each picture is put on the
//! video plane of the first display as soon as the one before has reached it, under a clear
//! slide. Says how many pictures reached the display in how long, the longest wait between two
//! flips, and the processor time this took.
//!
//! ```text
//! chip_h264 VIDEO [--decode-only] [--loops N] [--micros-from T]
//! ```
//!
//! With `--decode-only` nothing is shown (and no display is taken): how fast the decoder goes.
//! It takes the card, so it runs where nothing else draws on it (no window system, the app not
//! running).

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("chip_h264 runs on Linux only");
}

#[cfg(target_os = "linux")]
fn main() {
    if let Err(e) = linux::run() {
        eprintln!("chip_h264: {e}");
        std::process::exit(1);
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::any::Any;
    use std::io::{self, Read};
    use std::process::{Command, Stdio};
    use std::sync::Arc;
    use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
    use std::time::{Duration, Instant};

    use sp_kms::plan::{Fit, place};
    use sp_kms::{Card, ChipDecoder, ChipPicture, Encoding, Pixels, Screen, Video};

    /// Where the next access unit starts in `bytes`, after the one at its start: the next
    /// access unit delimiter (NAL type 9), with the zero before a four-byte start code.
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

    /// Reads FFmpeg's Annex B stream and sends it on one access unit at a time.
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
        if !held.is_empty() {
            let _ = units.send(held);
        }
    }

    fn cpu_seconds() -> f64 {
        let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
        let fields: Vec<&str> = stat.rsplit(')').next().unwrap_or("").split_whitespace().collect();
        let ticks = |at: usize| fields.get(at).and_then(|field| field.parse::<f64>().ok()).unwrap_or(0.0);
        // utime and stime, the 14th and 15th fields (the 12th and 13th after the name).
        (ticks(11) + ticks(12)) / 100.0
    }

    pub(super) fn run() -> io::Result<()> {
        let mut args = std::env::args().skip(1);
        let path = args.next().ok_or_else(|| io::Error::other("usage: chip_h264 VIDEO [--decode-only] [--loops N]"))?;
        let (mut decode_only, mut loops, mut micros_from) = (false, 0u32, 0i64);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--decode-only" => decode_only = true,
                "--loops" => loops = args.next().and_then(|n| n.parse().ok()).unwrap_or(0),
                // Where the units' times start (the app's are seconds in, from 10 s).
                "--micros-from" => micros_from = args.next().and_then(|n| n.parse().ok()).unwrap_or(0),
                other => return Err(io::Error::other(format!("unknown argument {other}"))),
            }
        }
        let card = Card::open()?;
        let mut screen = if decode_only {
            None
        } else {
            let display = card.displays(true).into_iter().next().ok_or_else(|| io::Error::other("no display"))?;
            eprintln!("display {} {} x {} at {} Hz", display.name, display.w, display.h, display.refresh);
            let screen = Screen::open(&card, &display)?;
            if !screen.takes_video(Encoding::Bt709, false) {
                return Err(io::Error::other("the display's planes don't take a video under a slide"));
            }
            Some(screen)
        };
        let mut ffmpeg = Command::new("ffmpeg");
        ffmpeg.args(["-nostdin", "-hide_banner", "-loglevel", "error"]);
        if loops > 0 {
            ffmpeg.args(["-stream_loop", &loops.to_string()]);
        }
        ffmpeg
            .args(["-i", &path, "-map", "0:v:0", "-an", "-sn", "-dn", "-c:v", "copy"])
            .args(["-bsf:v", "h264_mp4toannexb,h264_metadata=aud=insert", "-f", "h264", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped());
        let mut child = ffmpeg.spawn()?;
        let out = child.stdout.take().ok_or_else(|| io::Error::other("no pipe"))?;
        let (send, units) = sync_channel(16);
        std::thread::spawn(move || split(out, send));

        let opened = Instant::now();
        let mut decoder = ChipDecoder::open(&card)?;
        eprintln!("decoder opened in {:.1} ms", opened.elapsed().as_secs_f64() * 1000.0);
        let size = screen.as_ref().map_or((1920, 1080), Screen::size);
        let clear = vec![0u8; size.0 as usize * size.1 as usize * 4];
        let held: Arc<dyn Any + Send + Sync> = Arc::new(());
        let slide = Pixels { bytes: &clear, held: &held };

        let cpu_before = cpu_seconds();
        let (mut fed, mut pictures, mut pending, mut finished) = (0u64, 0u64, None::<Vec<u8>>, false);
        let (mut first, mut last_flip, mut longest, mut late) =
            (None::<Instant>, None::<Instant>, Duration::ZERO, 0u32);
        let mut on_glass: Option<ChipPicture> = None;
        let mut flips_before = 0;
        loop {
            feed(&mut decoder, &units, &mut pending, (&mut fed, micros_from), &mut finished)?;
            if pictures == 0 && opened.elapsed() > Duration::from_secs(5) {
                return Err(io::Error::other(format!("no picture in 5 s, {fed} units fed")));
            }
            match decoder.picture()? {
                Some(picture) => {
                    if pictures == 0 {
                        eprintln!(
                            "first picture {:.1} ms after the decoder opened: {:?}",
                            opened.elapsed().as_secs_f64() * 1000.0,
                            picture.layout
                        );
                        first = Some(Instant::now());
                    }
                    pictures += 1;
                    if let Some(screen) = screen.as_mut() {
                        let buffer =
                            card.chip_buffer(picture.slot()).ok_or_else(|| io::Error::other("no framebuffer"))?;
                        let placed = place(picture.layout.size, Fit::Fill, [0, 0, size.0, size.1])
                            .ok_or_else(|| io::Error::other("nowhere to place it"))?;
                        let video = Video {
                            buffer,
                            shown: card.chip_shown(),
                            size: picture.layout.size,
                            placed,
                            encoding: Encoding::Bt709,
                            full_range: false,
                            feed: None,
                            due: None,
                            live: false,
                        };
                        screen.show_over(video, slide)?;
                        let (flips, at) = screen.flipped();
                        if flips != flips_before {
                            flips_before = flips;
                            if let (Some(before), Some(at)) = (last_flip, at) {
                                let gap = at.saturating_duration_since(before);
                                longest = longest.max(gap);
                                if gap > Duration::from_millis(25) {
                                    late += 1;
                                }
                            }
                            last_flip = at;
                        }
                        // The picture before goes back to the decoder once this one has
                        // reached the display (the card says when).
                        on_glass = Some(picture);
                    }
                }
                None if decoder.ended() => break,
                None => decoder.wait(Duration::from_millis(2))?,
            }
        }
        let spent = first.map_or(Duration::ZERO, |first| first.elapsed());
        let cpu = cpu_seconds() - cpu_before;
        drop(on_glass);
        let _ = child.wait();
        println!(
            "{pictures} pictures from {fed} access units in {:.2} s: {:.1} a second; flips {}, gaps over 25 ms {late}, \
             longest gap {:.1} ms; processor {:.2} s ({:.0} % of one core)",
            spent.as_secs_f64(),
            pictures as f64 / spent.as_secs_f64().max(0.001),
            screen.as_ref().map_or(0, |screen| screen.flipped().0),
            longest.as_secs_f64() * 1000.0,
            cpu,
            100.0 * cpu / spent.as_secs_f64().max(0.001),
        );
        Ok(())
    }

    /// Hands the decoder what FFmpeg has given, while it has room; tells it the stream has
    /// ended once FFmpeg has.
    fn feed(
        decoder: &mut ChipDecoder,
        units: &Receiver<Vec<u8>>,
        pending: &mut Option<Vec<u8>>,
        (fed, micros_from): (&mut u64, i64),
        finished: &mut bool,
    ) -> io::Result<()> {
        loop {
            let unit = match pending.take() {
                Some(unit) => unit,
                None => match units.try_recv() {
                    Ok(unit) => unit,
                    Err(TryRecvError::Empty) => return Ok(()),
                    Err(TryRecvError::Disconnected) => {
                        if !*finished {
                            *finished = true;
                            decoder.finish()?;
                        }
                        return Ok(());
                    }
                },
            };
            if decoder.feed(&unit, micros_from + *fed as i64 * 1000)? {
                *fed += 1;
            } else {
                *pending = Some(unit);
                return Ok(());
            }
        }
    }
}
