//! A video tried with FFmpeg before anyone plays it (see [`crate::check`]): its first picture, the
//! start of its sound, and how fast its pictures decode. FFmpeg is run with the arguments playing
//! uses ([`Pictures::command`]), the same decoder first and the same ones after it when that one
//! gives nothing, at a low priority, and is ended as soon as enough has come.

use super::*;
use crate::check::{Sound as Heard, Why};

/// How long a first picture is waited for: three times as long as the screens wait.
const FIRST_WITHIN: Duration = Duration::from_secs(30);

/// A measurement stopped after this long counts: something on the screens stops each one of a
/// video's, and one that decodes very slowly would never be found out.
const ENOUGH_TO_SAY: Duration = Duration::from_secs(3);

/// How a run of FFmpeg's ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum End {
    /// As much came as was asked for.
    Enough,
    /// FFmpeg stopped by itself before that.
    RanOut,
    /// It was told to stop.
    Stopped,
    /// It took too long.
    TooLong,
}

/// What came of a run.
struct Came {
    /// How many whole pieces (pictures, or bits of sound).
    pieces: u64,
    /// From the first piece to the last, or to the end of the time given.
    took: Duration,
    end: End,
    /// What FFmpeg said, its first lines.
    said: String,
}

/// The command run at a low priority: a check never competes with a video that plays. Not the
/// lowest, which on a Mac would keep it to the slow cores and measure those.
fn at_low_priority(command: &Command) -> Command {
    #[cfg(unix)]
    let mut low = {
        let mut low = Command::new("/usr/bin/nice");
        low.args(["-n", "10"]).arg(command.get_program());
        low
    };
    #[cfg(not(unix))]
    let mut low = Command::new(command.get_program());
    low.args(command.get_args());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x4000;
        low.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
    }
    low
}

/// Runs FFmpeg and takes pieces of `piece` bytes from it, dropping them, until `want` have come,
/// it stops, `stop` is set, no first piece came in [`FIRST_WITHIN`], or `within` has passed since
/// the first. The program has ended when this returns.
fn take(mut command: Command, piece: usize, want: u64, within: Duration, stop: &AtomicBool) -> Option<Came> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().ok()?;
    let (Some(mut out), Some(mut errors)) = (child.stdout.take(), child.stderr.take()) else {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    };
    let (tell, told) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut bytes = vec![0u8; piece];
        while out.read_exact(&mut bytes).is_ok() {
            if tell.send(Instant::now()).is_err() {
                break;
            }
        }
    });
    // Read to its end, though only the start is kept: left unread it would fill, and stop FFmpeg.
    // Where nothing here decodes the video, FFmpeg says so of every picture to the file's end:
    // once is enough.
    let hopeless = std::sync::Arc::new(AtomicBool::new(false));
    let no_hope = std::sync::Arc::clone(&hopeless);
    let said = std::thread::spawn(move || {
        let (mut kept, mut some) = (Vec::new(), [0u8; 4096]);
        while let Ok(read) = errors.read(&mut some)
            && read > 0
        {
            if kept.len() < 4096 {
                kept.extend_from_slice(&some[..read]);
                if av1_needs_a_chip(&String::from_utf8_lossy(&kept)) {
                    no_hope.store(true, Ordering::Relaxed);
                }
            }
        }
        String::from_utf8_lossy(&kept).into_owned()
    });
    let began = Instant::now();
    let (mut pieces, mut first, mut last) = (0u64, None, began);
    let end = loop {
        if stop.load(Ordering::Relaxed) {
            last = Instant::now();
            break End::Stopped;
        }
        if pieces == 0 && hopeless.load(Ordering::Relaxed) {
            break End::RanOut;
        }
        match told.recv_timeout(Duration::from_millis(20)) {
            Ok(at) => {
                pieces += 1;
                first.get_or_insert(at);
                last = at;
                if pieces >= want {
                    break End::Enough;
                }
            }
            Err(RecvTimeoutError::Disconnected) => break End::RanOut,
            Err(RecvTimeoutError::Timeout) => {}
        }
        let late = match first {
            Some(first) => first.elapsed() > within,
            None => began.elapsed() > FIRST_WITHIN,
        };
        if late {
            last = Instant::now();
            break End::TooLong;
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    // The reader may be about to say one more has come: nobody listens, and it ends.
    drop(told);
    let _ = reader.join();
    let said = said.join().unwrap_or_default();
    Some(Came { pieces, took: first.map_or(Duration::ZERO, |first| last.duration_since(first)), end, said })
}

/// Decodes `want` pictures from `from` seconds in, as playing the file would: with the decoder
/// playing asks for, then, where that gives none, with those it falls back to.
fn pictures(
    path: &Path,
    info: &Info,
    (from, want, within): (f64, u64, Duration),
    (low, light): (bool, Light),
    stop: &AtomicBool,
) -> Result<Came, Why> {
    let ffmpeg = tool("ffmpeg").ok_or(Why::NoFfmpeg)?;
    let (hardware, _) = decoder_for(HARDWARE, info, false);
    let colours = info.colours.filter(|_| !rgba_forced());
    let planes = |hardware: Option<&str>| colours.map(|colours| (PlaneLayout::for_run(info, hardware), colours));
    let on_chip = scale_on_chip(cfg!(windows), info, hardware, planes(hardware), || patched_ffmpeg(&ffmpeg));
    let mut ways = vec![(hardware, on_chip)];
    if on_chip {
        ways.push((hardware, false));
    }
    if hardware.is_some() {
        ways.push((None, false));
    }
    let size = match colours {
        Some(_) if info.width <= MAX_W && info.height <= MAX_H => (info.width, info.height),
        _ => fitted(info, MAX_W, MAX_H),
    };
    let (w, h) = size;
    let mut said = String::new();
    for (hardware, on_chip) in ways {
        let planes = planes(hardware);
        let bytes = if planes.is_some() { Planes::bytes(w, h) } else { (w as usize) * (h as usize) * 4 };
        let command =
            Pictures { size, planes, on_chip, light }.command(&ffmpeg, path, info, hardware, (from, false, None));
        let command = if low { at_low_priority(&command) } else { command };
        let came = take(command, bytes, want, within, stop).ok_or(Why::Unfinished)?;
        match came.end {
            // A measurement that had gone on for a while says enough.
            End::Stopped if came.took < ENOUGH_TO_SAY => return Err(Why::Unfinished),
            // Nothing in all that time, and no error: the computer or the drive is too busy to say.
            End::TooLong if came.pieces == 0 && came.said.trim().is_empty() => return Err(Why::Unfinished),
            _ if came.pieces > 0 => return Ok(came),
            // What the last way said is what counts: the ones before may only lack a device.
            _ => said = came.said,
        }
    }
    Err(no_picture(path, &said))
}

/// Tries for the file's first picture.
pub(crate) fn first_picture(path: &Path, stop: &AtomicBool) -> Result<(), Why> {
    if tool("ffmpeg").is_none() || tool("ffprobe").is_none() {
        return Err(Why::NoFfmpeg);
    }
    let Ok((info, _)) = probe_remembered(path) else { return Err(no_picture(path, "")) };
    pictures(path, &info, (0.0, 1, FIRST_WITHIN), (true, Light::Whole), stop).map(|_| ())
}

/// Tries for the start of the file's sound.
pub(crate) fn sound(path: &Path, stop: &AtomicBool) -> Heard {
    let Ok((info, _)) = probe_remembered(path) else { return Heard::None };
    let Some(ffmpeg) = tool("ffmpeg").filter(|_| info.sound) else { return Heard::None };
    let command = at_low_priority(&sound_command(&ffmpeg, path, 0.0, false, 48_000, None));
    match take(command, 2048, 1, FIRST_WITHIN, stop) {
        // Only a run that ended by itself with nothing says that there is no sound to be had.
        Some(Came { pieces: 0, end: End::RanOut, .. }) => Heard::CantDecode,
        _ => Heard::Plays,
    }
}

/// How many times faster than it plays the file decodes (see [`crate::check::decode_speed`]).
pub(crate) fn speed(path: &Path, seconds: f64, stop: &AtomicBool, low: bool) -> Option<f64> {
    let (info, _) = probe_remembered(path).ok()?;
    let length = info.pictures.unwrap_or(0.0);
    let from = if length > 2.0 * seconds { length / 3.0 } else { 0.0 };
    let want = (seconds * info.fps).ceil() as u64 + 1;
    let within = Duration::from_secs_f64(seconds * 1.5);
    // As light as playing goes before the pictures fall behind ([`crate::behind`]): slower than
    // that, it can't keep up.
    let came = pictures(path, &info, (from, want, within), (low, Light::NoUnused), stop).ok()?;
    speed_of(&came, info.fps)
}

/// The speed a run's pictures say. The first picture counts for nothing, as the time to it is
/// the starting of the program; fewer than half a second of them say nothing.
fn speed_of(came: &Came, fps: f64) -> Option<f64> {
    let after = came.pieces.saturating_sub(1) as f64;
    if matches!(came.end, End::Enough | End::RanOut) && after < fps * 0.5 {
        return None;
    }
    let took = came.took.as_secs_f64().max(0.001);
    Some(after / fps / took)
}

/// Why no picture came, from what FFmpeg's prober says the file is and what FFmpeg `said`.
fn no_picture(path: &Path, said: &str) -> Why {
    let Some(ffprobe) = tool("ffprobe") else { return Why::NoFfmpeg };
    let out = quiet(ffprobe)
        .args(["-v", "error", "-print_format", "json", "-show_streams"])
        .arg(path)
        .stdin(Stdio::null())
        .output();
    let Ok(out) = out else { return Why::Unfinished };
    no_picture_in(&serde_json::from_slice(&out.stdout).unwrap_or_default(), said)
}

fn no_picture_in(json: &serde_json::Value, said: &str) -> Why {
    let streams = json["streams"].as_array().map(Vec::as_slice).unwrap_or_default();
    let is = |stream: &serde_json::Value, kind: &str| stream["codec_type"] == kind;
    let Some(video) = streams.iter().find(|stream| is(stream, "video") && stream["disposition"]["attached_pic"] != 1)
    else {
        return if streams.iter().any(|stream| is(stream, "audio")) { Why::OnlySound } else { Why::Unreadable };
    };
    let tag = video["codec_tag_string"].as_str().unwrap_or("");
    if ["drmi", "encv", "enca"].contains(&tag) {
        return Why::Protected;
    }
    match video["codec_name"].as_str().filter(|name| !["", "none", "unknown"].contains(name)) {
        None => Why::NoDecoder(tag.to_owned()),
        Some(name) if lacks_decoder(said) => Why::NoDecoder(format_name(name)),
        Some(_) => Why::Unreadable,
    }
}

/// Whether FFmpeg said that it has no decoder for the pictures: none built in, or (AV1, which it
/// decodes only on the graphics chip) none on this computer.
fn lacks_decoder(said: &str) -> bool {
    let said = said.to_lowercase();
    ["no decoder found for", "decoder not found", "but no decoder", "support hardware accelerated"]
        .iter()
        .any(|words| said.contains(words))
}

/// A format's name as people write it, from FFmpeg's.
fn format_name(name: &str) -> String {
    let known = match name {
        "h264" => "H.264",
        "vvc" => "H.266",
        "prores" => "ProRes",
        "prores_raw" => "ProRes RAW",
        "mpeg4" => "MPEG-4",
        "mpeg2video" => "MPEG-2",
        "mpeg1video" => "MPEG-1",
        other => return other.to_uppercase(),
    };
    known.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn why_no_picture_came_is_read_from_what_the_file_is() {
        let of = |streams: &str, said: &str| {
            no_picture_in(&serde_json::from_str(&format!(r#"{{"streams":[{streams}]}}"#)).expect("JSON"), said)
        };
        let av1 = r#"{"codec_type":"video","codec_name":"av1","codec_tag_string":"av01"}"#;
        // FFmpeg's own words.
        let said = "[av1 @ 0x1] Your platform doesn't support hardware accelerated AV1 decoding.";
        assert_eq!(of(av1, said), Why::NoDecoder("AV1".to_owned()));
        assert_eq!(of(av1, "[av1 @ 0x1] Invalid data found"), Why::Unreadable);
        assert_eq!(of(r#"{"codec_type":"video","codec_tag_string":"xyz1"}"#, ""), Why::NoDecoder("xyz1".to_owned()));
        let locked = r#"{"codec_type":"video","codec_name":"h264","codec_tag_string":"drmi"}"#;
        assert_eq!(of(locked, ""), Why::Protected);
        assert_eq!(of("", ""), Why::Unreadable);
        // A song with a cover picture has sound only.
        let cover = r#"{"codec_type":"audio"},{"codec_type":"video","disposition":{"attached_pic":1}}"#;
        assert_eq!(of(cover, ""), Why::OnlySound);
    }

    #[test]
    fn a_speed_counts_the_pictures_after_the_first() {
        let came =
            |pieces, seconds, end| Came { pieces, took: Duration::from_secs_f64(seconds), end, said: String::new() };
        // 180 pictures of 30 a second (six seconds) in two seconds.
        assert_eq!(speed_of(&came(181, 2.0, End::Enough), 30.0), Some(3.0));
        // Cut off at nine seconds with three seconds' worth.
        let slow = speed_of(&came(91, 9.0, End::TooLong), 30.0).expect("a speed");
        assert!((slow - 1.0 / 3.0).abs() < 1e-9, "{slow}");
        // One picture, then nothing for all the time given.
        assert_eq!(speed_of(&came(1, 9.0, End::TooLong), 30.0), Some(0.0));
        // Too short a video to say.
        assert_eq!(speed_of(&came(5, 0.01, End::RanOut), 30.0), None);
    }
}
