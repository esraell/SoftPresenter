//! A check of a Raspberry Pi's HEVC decoder (`sp_kms::HevcDecoder`) against a decoder known to
//! be right, outside the app and with nothing shown: an HEVC stream is decoded into the
//! buffers a display would show, and each picture is written out plain, in the order shown,
//! to be compared byte for byte with FFmpeg's own decoder's.
//!
//! ```text
//! ffmpeg -i VIDEO -c:v copy -bsf:v hevc_mp4toannexb -f hevc video.hevc
//! chip_hevc video.hevc [--loops N] [--units N] [--quiet] | md5sum
//! ffmpeg -i video.hevc -f rawvideo -pix_fmt nv12 - | md5sum      (p010le for ten bits)
//! ```
//!
//! With `--loops N` the stream is decoded N times over, the decoder made ready again in
//! between as it is for a video that goes round. With `--quiet` no picture is written: how
//! fast the decoder goes. With `--units N` only the stream's first N access units are decoded.
//! What it found is said on the standard error.
//!
//! It takes no display and asks the card for nothing, and runs beside whatever draws on it.

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("chip_hevc runs on Linux only");
}

#[cfg(target_os = "linux")]
fn main() {
    if let Err(e) = linux::run() {
        eprintln!("chip_hevc: {e}");
        std::process::exit(1);
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::VecDeque;
    use std::io::{self, Write};
    use std::time::{Duration, Instant};

    use sp_kms::{Card, ChipPicture, HevcDecoder};

    /// Where each NAL unit of an Annex B stream starts (after its start code), and where its
    /// start code does.
    fn nal_starts(bytes: &[u8]) -> Vec<(usize, usize)> {
        let mut starts = Vec::new();
        let mut at = 0;
        while at + 3 <= bytes.len() {
            if bytes[at] == 0 && bytes[at + 1] == 0 && bytes[at + 2] == 1 {
                let code = if at > 0 && bytes[at - 1] == 0 { at - 1 } else { at };
                starts.push((code, at + 3));
                at += 3;
            } else {
                at += 1;
            }
        }
        starts
    }

    /// The stream's access units: each starts at the first NAL unit after a picture's slices
    /// that can't be part of that picture (a parameter set, a delimiter, a note that goes
    /// before a picture, or the first slice of the next).
    fn access_units(bytes: &[u8]) -> Vec<&[u8]> {
        let mut units = Vec::new();
        let (mut from, mut has_picture) = (0, false);
        for (code, nal) in nal_starts(bytes) {
            let Some(&first) = bytes.get(nal) else { break };
            let kind = (first >> 1) & 0x3f;
            let slice = kind < 32;
            let first_slice = slice && bytes.get(nal + 2).is_some_and(|byte| byte & 0x80 != 0);
            let before_a_picture = matches!(kind, 32..=35 | 39 | 41..=44 | 48..=55);
            if has_picture && (first_slice || before_a_picture) {
                units.push(&bytes[from..code]);
                (from, has_picture) = (code, false);
            }
            has_picture |= slice;
        }
        if from < bytes.len() {
            units.push(&bytes[from..]);
        }
        units
    }

    fn cpu_seconds() -> f64 {
        let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
        let fields: Vec<&str> = stat.rsplit(')').next().unwrap_or("").split_whitespace().collect();
        let ticks = |at: usize| fields.get(at).and_then(|field| field.parse::<f64>().ok()).unwrap_or(0.0);
        (ticks(11) + ticks(12)) / 100.0
    }

    /// Writes pictures out plain: NV12, or for ten bits a value P010 (each value in the top
    /// ten bits of sixteen, low byte first).
    struct Writer {
        out: Option<io::StdoutLock<'static>>,
        plain: Vec<u8>,
        wide: Vec<u16>,
        count: u64,
    }

    impl Writer {
        fn write(&mut self, picture: &ChipPicture) -> io::Result<()> {
            self.count += 1;
            let Some(out) = &mut self.out else { return Ok(()) };
            let columns = picture.layout.columns.ok_or_else(|| io::Error::other("a picture not in columns"))?;
            if columns.ten_bit {
                if !columns.unpack_wide(picture.bytes(), picture.layout.size, &mut self.wide) {
                    return Err(io::Error::other("a picture its buffer does not hold"));
                }
                self.plain.clear();
                self.plain.extend(self.wide.iter().flat_map(|value| (value << 6).to_le_bytes()));
            } else if !picture.unpack(&mut self.plain) {
                return Err(io::Error::other("a picture its buffer does not hold"));
            }
            out.write_all(&self.plain)
        }
    }

    pub(super) fn run() -> io::Result<()> {
        let mut args = std::env::args().skip(1);
        let (mut path, mut loops, mut quiet, mut most) = (None, 1u32, false, usize::MAX);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--loops" => loops = args.next().and_then(|n| n.parse().ok()).unwrap_or(1),
                "--quiet" => quiet = true,
                "--units" => most = args.next().and_then(|n| n.parse().ok()).unwrap_or(usize::MAX),
                _ => path = Some(arg),
            }
        }
        let path = path.ok_or_else(|| io::Error::other("usage: chip_hevc FILE.hevc [--loops N] [--quiet]"))?;
        let bytes = std::fs::read(&path)?;
        let mut units = access_units(&bytes);
        units.truncate(most);
        let card = Card::open_beside()?;
        let mut decoder = HevcDecoder::open(&card)?;
        let mut writer = Writer {
            out: (!quiet).then(|| io::stdout().lock()),
            plain: Vec::new(),
            wide: Vec::new(),
            count: 0,
        };
        // (Two pictures are kept after they are written, as a player keeps the one shown and
        // the one before: their buffers must not be written meanwhile.)
        let mut kept: VecDeque<ChipPicture> = VecDeque::new();
        let (began, cpu) = (Instant::now(), cpu_seconds());
        let mut longest_again = Duration::ZERO;
        for round in 0..loops {
            if round > 0 {
                longest_again = longest_again.max(decoder.again()?);
            }
            let mut next = 0;
            let mut finished = false;
            let mut idle = Instant::now();
            while !decoder.ended() {
                let mut moved = false;
                while next < units.len() {
                    if !decoder.feed(units[next], (next as i64 + 1) * 1000)? {
                        break;
                    }
                    (next, moved) = (next + 1, true);
                }
                if next == units.len() && !finished {
                    decoder.finish()?;
                    finished = true;
                }
                while let Some(picture) = decoder.picture()? {
                    writer.write(&picture)?;
                    kept.push_back(picture);
                    if kept.len() > 2 {
                        kept.pop_front();
                    }
                    moved = true;
                }
                if moved {
                    idle = Instant::now();
                } else if idle.elapsed() > Duration::from_secs(3) {
                    return Err(io::Error::other(format!("nothing moved for 3 s, after {} pictures", writer.count)));
                } else {
                    decoder.wait(Duration::from_millis(4))?;
                }
            }
        }
        let (took, cpu) = (began.elapsed().as_secs_f64(), cpu_seconds() - cpu);
        if let Some(out) = &mut writer.out {
            out.flush()?;
        }
        let layout = decoder.layout();
        eprintln!(
            "chip_hevc: {} access units, {} pictures in {took:.2} s ({:.1} a second), {cpu:.2} s of processor time, \
             layout {layout:?}, made ready again in {:.1} ms at most",
            units.len() as u64 * u64::from(loops),
            writer.count,
            writer.count as f64 / took.max(1e-9),
            longest_again.as_secs_f64() * 1000.0,
        );
        Ok(())
    }
}
