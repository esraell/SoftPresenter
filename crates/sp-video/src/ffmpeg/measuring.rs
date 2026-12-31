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
    /// Whether FFmpeg, having stopped by itself, said that all went well.
    well: bool,
    /// What FFmpeg said, its first lines.
    said: String,
}

impl Came {
    /// Whether FFmpeg itself says that there is nothing to be had from the file: it went through it
    /// and found none, or named a fault of the file's. One that was ended, or that failed for
    /// another reason (the drive, memory), says nothing of the file.
    fn blames(&self, path: &Path) -> bool {
        let said = without_name(&self.said, path);
        self.pieces == 0 && self.end == End::RanOut && !may_pass(&said) && (self.well || of_the_file(&said))
    }
}

/// How long FFmpeg, its output at its end, is given to end by itself.
const ENDS_WITHIN: Duration = Duration::from_secs(2);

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
    let mut run = ANSWERS.start(&mut command).ok()?;
    let (mut out, mut errors) = (run.out.take()?, run.err.take()?);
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
    // It is asked how it ended only when it stopped by itself.
    let mut well = false;
    if end == End::RanOut && !hopeless.load(Ordering::Relaxed) {
        let since = Instant::now();
        while since.elapsed() < ENDS_WITHIN {
            match run.try_wait() {
                Ok(None) => std::thread::sleep(Duration::from_millis(5)),
                Ok(Some(status)) => {
                    well = status.success();
                    break;
                }
                Err(_) => break,
            }
        }
    }
    drop(run);
    // The reader may be about to say one more has come: nobody listens, and it ends.
    drop(told);
    let _ = reader.join();
    let said = said.join().unwrap_or_default();
    Some(Came { pieces, took: first.map_or(Duration::ZERO, |first| last.duration_since(first)), end, well, said })
}

/// The decoder playing the file would ask for ([`playing_decoder`]). One of the computer's own
/// (a Raspberry Pi's, in the app) is not asked: it may be decoding what the screens show, and
/// playing falls back to FFmpeg's decoder where it can't take a video.
fn measured_with(info: &Info) -> Option<&'static str> {
    decoder_for(playing_decoder(HARDWARE, info, true), info, false)
        .0
        .filter(|decoder| chip::own(Some(decoder)).is_none())
}

/// Whether how fast FFmpeg decodes the file says how it will play: not where a decoder of the
/// computer's own plays it, which [`measured_with`] doesn't ask (a 4K video a Raspberry Pi plays
/// well would be measured on its processor, and called too heavy).
fn speed_says_anything(decoder: Option<&str>) -> bool {
    chip::own(decoder).is_none()
}

/// Decodes `want` pictures from `from` seconds in, as playing the file would: with the decoder
/// playing asks for, then, where that gives none, with those it falls back to.
fn pictures(
    path: &Path,
    info: &Info,
    (from, want, within): (f64, u64, Duration),
    low: bool,
    stop: &AtomicBool,
) -> Result<Came, Why> {
    let ffmpeg = tool("ffmpeg").ok_or(Why::NoFfmpeg)?;
    let hardware = measured_with(info);
    let colours = info.colours.filter(|_| !rgba_forced());
    // (Counted by their size, so asked for with nothing between them.)
    let planes =
        |hardware: Option<&str>| colours.map(|colours| (PlaneLayout::for_run(info, hardware).unframed(), colours));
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
    let mut last = None;
    for (hardware, on_chip) in ways {
        let planes = planes(hardware);
        let bytes = if planes.is_some() { Planes::bytes(w, h) } else { (w as usize) * (h as usize) * 4 };
        let command = Pictures { size, planes, on_chip, light: Light::Whole, after_a_stop: false }.command(
            &ffmpeg,
            path,
            info,
            hardware,
            (from, false, None),
        );
        let command = if low { at_low_priority(&command) } else { command };
        let came = take(command, bytes, want, within, stop).ok_or(Why::Unfinished)?;
        match came.end {
            // A measurement that had gone on for a while says enough.
            End::Stopped if came.took < ENOUGH_TO_SAY => return Err(Why::Unfinished),
            // Nothing in all that time: the computer or the drive is too busy to say.
            End::TooLong if came.pieces == 0 => return Err(Why::Unfinished),
            _ if came.pieces > 0 => return Ok(came),
            // What the last way said is what counts: the ones before may only lack a device.
            _ => last = Some(came),
        }
    }
    Err(no_picture(path, last.as_ref()))
}

/// Tries for the file's first picture.
pub(crate) fn first_picture(path: &Path, stop: &AtomicBool) -> Result<(), Why> {
    if tool("ffmpeg").is_none() || tool("ffprobe").is_none() {
        return Err(Why::NoFfmpeg);
    }
    let Ok((info, _)) = probe_remembered(path) else { return Err(no_picture(path, None)) };
    pictures(path, &info, (0.0, 1, FIRST_WITHIN), true, stop).map(|_| ())
}

/// Tries for the start of the file's sound.
pub(crate) fn sound(path: &Path, stop: &AtomicBool) -> Heard {
    let Ok((info, _)) = probe_remembered(path) else { return Heard::None };
    let Some(ffmpeg) = tool("ffmpeg").filter(|_| info.sound) else { return Heard::None };
    let command = at_low_priority(&sound_command(&ffmpeg, path, 0.0, false, 48_000, None));
    match take(command, 2048, 1, FIRST_WITHIN, stop) {
        // Only FFmpeg's own word says that there is no sound to be had.
        Some(came) if came.blames(path) => Heard::CantDecode,
        _ => Heard::Plays,
    }
}

/// How many times faster than it plays the file decodes (see [`crate::check::decode_speed`]).
pub(crate) fn speed(path: &Path, seconds: f64, stop: &AtomicBool, low: bool) -> Option<f64> {
    let (info, _) = probe_remembered(path).ok()?;
    if !speed_says_anything(decoder_for(playing_decoder(HARDWARE, &info, true), &info, false).0) {
        return None;
    }
    let length = info.pictures.unwrap_or(0.0);
    let from = if length > 2.0 * seconds { length / 3.0 } else { 0.0 };
    let want = (seconds * info.fps).ceil() as u64 + 1;
    let within = Duration::from_secs_f64(seconds * 1.5);
    let came = pictures(path, &info, (from, want, within), low, stop).ok()?;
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

/// Why no picture came, from what FFmpeg's prober says the file is and how FFmpeg's run `came` out
/// (`None`: there was none, as the prober gave no size to run it for). [`Why::Unfinished`] unless one
/// of the two says that it is the file.
fn no_picture(path: &Path, came: Option<&Came>) -> Why {
    let Some(ffprobe) = tool("ffprobe") else { return Why::NoFfmpeg };
    let out = ANSWERS.output(
        quiet(ffprobe).args(["-v", "error", "-print_format", "json", "-show_streams", "-show_format"]).arg(path),
    );
    let Ok(out) = out else { return Why::Unfinished };
    let said = without_name(&String::from_utf8_lossy(&out.stderr), path);
    if may_pass(&said) || !(out.status.success() || of_the_file(&said)) {
        return Why::Unfinished;
    }
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    if out.status.success() && json.is_null() {
        return Why::Unfinished;
    }
    no_picture_in(&json, came.map(|came| (came.said.as_str(), came.blames(path))))
}

/// `came`: what FFmpeg said as it gave no picture, and whether that blames the file.
fn no_picture_in(json: &serde_json::Value, came: Option<(&str, bool)>) -> Why {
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
    let blamed = match came {
        Some((_, blamed)) => blamed,
        // The prober answered now: it has no size, or it is only that it didn't answer before.
        None => info_from(json).is_none(),
    };
    match video["codec_name"].as_str().filter(|name| !["", "none", "unknown"].contains(name)) {
        None => Why::NoDecoder(tag.to_owned()),
        Some(name) if came.is_some_and(|(said, _)| lacks_decoder(said)) => Why::NoDecoder(format_name(name)),
        Some(_) if blamed => Why::Unreadable,
        Some(_) => Why::Unfinished,
    }
}

/// Whether FFmpeg, or ffprobe, that ended so and wrote these errors says of the file itself that it can't be
/// read. One that was ended or crashed says nothing of it (`code` is none for one a signal ended), and neither
/// do words of the drive or the computer.
pub(super) fn says_no(success: bool, code: Option<i32>, errors: &[u8], path: &Path) -> bool {
    // (255: FFmpeg was told to end. 0xC0000005 and the like: Windows ended it, as it crashed.)
    if code.is_none_or(|code| code == 255 || (0xC000_0000..0xC100_0000).contains(&(code as u32))) {
        return false;
    }
    let said = without_name(&String::from_utf8_lossy(errors), path);
    !may_pass(&said) && (success || of_the_file(&said))
}

/// What FFmpeg said, in small letters, without the file's name, which may hold any words.
fn without_name(said: &str, path: &Path) -> String {
    said.replace(&*path.to_string_lossy(), "").to_lowercase()
}

/// Whether FFmpeg's words name something that can be over in a moment: the drive, the network or the
/// computer, not the file. (The system's own words for it, which FFmpeg passes on.)
fn may_pass(said: &str) -> bool {
    const WORDS: [&str; 19] = [
        "input/output error",
        "i/o error",
        "timed out",
        "temporarily unavailable",
        "resource busy",
        "resource deadlock",
        "cannot allocate memory",
        "not enough space",
        "permission denied",
        "operation not permitted",
        "too many open files",
        "no such file or directory",
        "no such device",
        "device not configured",
        "stale",
        "host is down",
        "no route to host",
        "network is",
        "interrupted system call",
    ];
    WORDS.iter().any(|words| said.contains(words))
}

/// Whether FFmpeg's words name a fault of the file's own, or a format it has no decoder for.
fn of_the_file(said: &str) -> bool {
    const WORDS: [&str; 11] = [
        "invalid data found",
        "moov atom not found",
        "could not find codec parameters",
        "cannot determine format of input stream",
        "received no packets",
        "decode error rate",
        "error while decoding",
        "not yet implemented in ffmpeg",
        "end of file",
        "no frame!",
        "max pixel count",
    ];
    lacks_decoder(said) || WORDS.iter().any(|words| said.contains(words))
}

/// Whether FFmpeg said that it has no decoder for a stream: none built in, or (AV1, which it
/// decodes only on the graphics chip) none on this computer.
fn lacks_decoder(said: &str) -> bool {
    let said = said.to_lowercase();
    ["no decoder found for", "decoder not found", "but no decoder", "support hardware accelerated", "decoder (codec"]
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
            let json = serde_json::from_str(&format!(r#"{{"streams":[{streams}]}}"#)).expect("JSON");
            no_picture_in(&json, Some((said, of_the_file(&said.to_lowercase()))))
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
        // Nothing said of the file.
        assert_eq!(of(av1, ""), Why::Unfinished);
        assert_eq!(of(av1, "Error opening output files: Cannot allocate memory"), Why::Unfinished);
    }

    /// Nor is one that was ended, or that speaks of the drive, a word on the file.
    #[test]
    fn only_ffmpegs_own_word_on_the_file_is_a_no() {
        let path = Path::new("/videos/Permission denied.mkv");
        let no = |success, code, said: &str| says_no(success, code, said.as_bytes(), path);
        assert!(no(true, Some(0), ""), "it read all of it, and there was no picture");
        assert!(no(false, Some(1), "/videos/Permission denied.mkv: Invalid data found when processing input"));
        assert!(no(false, Some(-1_094_995_529), "moov atom not found"), "its own code on Windows");
        assert!(!no(false, None, "moov atom not found"), "a signal ended it");
        assert!(!no(false, Some(255), "moov atom not found"), "it was told to end");
        assert!(!no(false, Some(0xC000_0005_u32 as i32), "moov atom not found"), "it crashed on Windows");
        assert!(!no(false, Some(1), ""), "ended from Windows' Task Manager");
        for passing in ["Cannot allocate memory", "Resource temporarily unavailable", "Too many open files"] {
            assert!(!no(false, Some(1), passing), "{passing}");
        }
        assert!(!no(true, Some(0), "Input/output error"), "the drive went away");
    }

    /// The file's name is no word of FFmpeg's.
    #[test]
    fn what_ffmpeg_says_of_the_drive_is_told_from_what_it_says_of_the_file() {
        let path = Path::new("/Videos/The network is stale.mp4");
        let words = |said: &str| {
            let said = without_name(said, path);
            (may_pass(&said), of_the_file(&said))
        };
        assert_eq!(words("/Videos/The network is stale.mp4: Invalid data found when processing input"), (false, true));
        assert_eq!(words("/Videos/The network is stale.mp4: Input/output error"), (true, false));
        assert_eq!(words("/Videos/The network is stale.mp4: Operation timed out"), (true, false));
        // (What a picture larger than any video is refused with.)
        let past =
            "[png @ 0x1] Picture size 16384x8193 exceeds specified max pixel count 134217728, see the documentation";
        assert_eq!(words(past), (false, true));
        assert_eq!(words(""), (false, false));
    }

    /// Programs that stand in for FFmpeg's: only what one says of the file blames it.
    #[cfg(unix)]
    #[test]
    fn a_program_that_fails_or_is_ended_does_not_blame_the_file() {
        let ran = |script: &str| {
            let mut command = Command::new("/bin/sh");
            command.args(["-c", script]);
            take(command, 4, 1, Duration::from_secs(1), &AtomicBool::new(false)).expect("it ran")
        };
        let path = Path::new("/Videos/a.mp4");
        for script in ["exit 1", "kill -9 $$", "echo '/Videos/a.mp4: Input/output error' >&2; exit 1"] {
            let came = ran(script);
            assert_eq!((came.pieces, came.end), (0, End::RanOut), "{script}");
            assert!(!came.blames(path), "{script}");
        }
        for script in ["exit 0", "echo '/Videos/a.mp4: Invalid data found when processing input' >&2; exit 1"] {
            assert!(ran(script).blames(path), "{script}");
        }
    }

    /// Set for the copy of this test program that quits as the app does: the file it asks FFmpeg about.
    #[cfg(unix)]
    const QUITS_WHILE_IT_ASKS: &str = "SP_TEST_QUITS_WHILE_IT_ASKS";

    /// The FFmpegs and ffprobes on a file now, by their pids.
    #[cfg(unix)]
    fn programs_on(file: &Path) -> Vec<String> {
        let all = Command::new("/bin/ps").args(["-axww", "-o", "pid=,command="]).output().expect("ps");
        let on = |line: &&str| line.contains(&*file.to_string_lossy());
        String::from_utf8_lossy(&all.stdout)
            .lines()
            .filter(on)
            .filter_map(|line| line.split_whitespace().next().map(str::to_owned))
            .collect()
    }

    /// Whatever FFmpeg or ffprobe is asked for an answer as the app quits ends with it. The file is a pipe
    /// nobody writes to, so each goes on for ever unless it is ended.
    #[cfg(unix)]
    #[test]
    fn nothing_asked_of_ffmpeg_outlives_the_app() {
        type Ask = fn(&Path);
        let asks: [(&str, Ask); 6] = [
            ("what a video is", |path| _ = probe(path)),
            ("how long it lasts", |path| _ = read_lengths(path, &serde_json::Value::Null)),
            ("why it has no picture", |path| _ = no_picture(path, None)),
            ("its last key picture", |path| _ = last_key(path, 0.0, 1.0, 1.0)),
            ("what a sound is", |path| _ = sound_info(path)),
            ("whether its sound plays", |path| {
                let ffmpeg = tool("ffmpeg").expect("FFmpeg");
                let command = sound_command(&ffmpeg, path, 0.0, false, 48_000, None);
                _ = take(command, 2048, 1, FIRST_WITHIN, &AtomicBool::new(false));
            }),
        ];
        if let Some(asked) = std::env::var_os(QUITS_WHILE_IT_ASKS) {
            let (which, file) = asked.to_str().and_then(|asked| asked.split_once(' ')).expect("which, and the file");
            let (ask, file) = (asks[which.parse::<usize>().expect("a number")].1, PathBuf::from(file));
            let on = file.clone();
            std::thread::spawn(move || ask(&on));
            let began = Instant::now();
            while programs_on(&file).is_empty() || ANSWERS.running().as_ref().is_none_or(Vec::is_empty) {
                assert!(began.elapsed() < Duration::from_secs(30), "it was never asked");
                std::thread::sleep(Duration::from_millis(20));
            }
            end_answers();
            std::process::exit(7);
        }
        if tool("ffmpeg").is_none() || tool("ffprobe").is_none() {
            println!("no FFmpeg here: not checked");
            return;
        }
        let mut left = Vec::new();
        for (which, (what, _)) in asks.iter().enumerate() {
            let name = format!("sp-asked-at-quit-{}-{which}.mkv", std::process::id());
            let file = crate::test_folder::folder().join(name);
            assert!(Command::new("mkfifo").arg(&file).status().expect("mkfifo").success());
            let copy = Command::new(std::env::current_exe().expect("this test program"))
                .args(["ffmpeg::measuring::tests::nothing_asked_of_ffmpeg_outlives_the_app", "--exact", "--nocapture"])
                .env(QUITS_WHILE_IT_ASKS, format!("{which} {}", file.display()))
                .output()
                .expect("the copy ran");
            let quitted = Instant::now();
            while !programs_on(&file).is_empty() && quitted.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(Duration::from_millis(20));
            }
            let on = programs_on(&file);
            for pid in &on {
                let _ = Command::new("/bin/kill").args(["-9", pid]).status();
            }
            let _ = std::fs::remove_file(&file);
            let said = String::from_utf8_lossy(&copy.stderr);
            assert_eq!(copy.status.code(), Some(7), "NOTHING LEARNT of {what}: {said}");
            if !on.is_empty() {
                left.push(*what);
            }
        }
        assert!(left.is_empty(), "FFmpeg goes on after the app, asked {left:?}");
    }

    /// A Raspberry Pi's own decoder isn't measured, nor FFmpeg's on the processor in its place;
    /// FFmpeg's use of a chip is. Pictures are asked for with nothing between them, as they are
    /// counted by their size.
    #[test]
    fn a_video_the_computers_own_decoder_plays_is_given_no_speed() {
        for own in [CHIP, CHIP_HEVC] {
            assert!(!speed_says_anything(Some(own)), "{own}");
        }
        for measured in [None, Some("drm"), Some("vaapi"), Some("videotoolbox")] {
            assert!(speed_says_anything(measured), "{measured:?}");
        }
        assert_eq!(PlaneLayout::Yuv420pFramed.unframed(), PlaneLayout::Yuv420p);
        assert_eq!(PlaneLayout::Nv12.unframed(), PlaneLayout::Nv12);
    }

    #[test]
    fn a_speed_counts_the_pictures_after_the_first() {
        let came = |pieces, seconds, end| Came {
            pieces,
            took: Duration::from_secs_f64(seconds),
            end,
            well: true,
            said: String::new(),
        };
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
