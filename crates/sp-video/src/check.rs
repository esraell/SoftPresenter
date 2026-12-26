//! Whether a video can be played on this computer, asked before anyone shows it: a first picture
//! is decoded the way the app would play the file, by the system's player or by FFmpeg, and its
//! sound is tried. How fast the pictures decode is measured apart ([`decode_speed`]), as it takes
//! seconds of work. Both read the file and run programs: they are for a thread of their own,
//! never one that draws. The app keeps the answers and tells them (its `media_check`).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

use crate::ffmpeg::measuring;

/// Which player gives a video's pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Player {
    /// The system's own (AVFoundation, on a Mac).
    System,
    Ffmpeg,
}

/// Why neither player gives a picture of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The file isn't there, or can't be opened now (its drive is away). It says nothing about the
    /// video.
    Away,
    /// Another program has the file to itself, as one that is copying it may. It says nothing about
    /// the video either.
    Held,
    /// The file is there and the app may not open it: the system's or the file's own permissions.
    NotAllowed,
    /// The check was told to stop, or gave up waiting for the computer. It says nothing about the
    /// video either.
    Unfinished,
    /// The system's player can't play it, and FFmpeg, which might, isn't on this computer.
    NoFfmpeg,
    /// Nothing here decodes its format, whose name this is ("AV1").
    NoDecoder(String),
    /// It is locked to the shop it came from.
    Protected,
    /// It has sound, and no pictures.
    OnlySound,
    /// It can't be read as a video: damaged, cut short, or something else under a video's name.
    Unreadable,
}

impl Why {
    /// Whether it says that the video can't be played here. The other answers are "can't tell".
    /// [`Why::NoFfmpeg`] is sure only while the app isn't fetching FFmpeg: whoever would refuse or
    /// remove a file for it asks that first.
    pub fn is_sure(&self) -> bool {
        !matches!(self, Why::Away | Why::Held | Why::Unfinished)
    }

    /// Whether a file still being copied can look so: its answer counts only once the file has
    /// stopped changing.
    pub fn may_be_half_copied(&self) -> bool {
        matches!(self, Why::Unreadable | Why::OnlySound | Why::NotAllowed)
    }
}

/// What a video's sound does here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sound {
    Plays,
    /// It has none.
    None,
    /// It has sound that can't be decoded here: the video plays silent.
    CantDecode,
}

/// What a check found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub picture: Result<Player, Why>,
    pub sound: Sound,
}

/// How many checks (and measurements, and stills being read) are under way, and when the last one ended.
static UNDER_WAY: Mutex<(u32, Option<Instant>)> = Mutex::new((0, None));

/// A check, a measurement or the reading of a still under way, until it is dropped.
pub(crate) struct UnderWay;

impl UnderWay {
    pub(crate) fn begins() -> UnderWay {
        UNDER_WAY.lock().unwrap_or_else(PoisonError::into_inner).0 += 1;
        UnderWay
    }
}

impl Drop for UnderWay {
    fn drop(&mut self) {
        let mut known = UNDER_WAY.lock().unwrap_or_else(PoisonError::into_inner);
        *known = (known.0 - 1, Some(Instant::now()));
    }
}

/// Whether a check was under way at any time since `then`. It works the same chip and processor as a
/// video that plays, which may fall behind for that and not for what it is.
pub(crate) fn under_way_since(then: Instant) -> bool {
    let (now, ended) = *UNDER_WAY.lock().unwrap_or_else(PoisonError::into_inner);
    now > 0 || ended.is_some_and(|ended| ended >= then)
}

/// Whether the system refused a file because another program has it, or a part of it, to itself.
/// Windows' own answers for that (a sharing violation, a lock violation) have no kind in Rust; the
/// others are what a Mac or Linux says of a file on a Windows share.
fn is_held(error: &std::io::Error) -> bool {
    use std::io::ErrorKind::{ExecutableFileBusy, ResourceBusy};
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    matches!(error.kind(), ResourceBusy | ExecutableFileBusy)
        || cfg!(windows) && matches!(error.raw_os_error(), Some(SHARING_VIOLATION | LOCK_VIOLATION))
}

/// Why a file can't be opened now; `None` when it can. A byte of it is read too: a part that is
/// locked refuses only that.
fn refused(path: &Path) -> Option<Why> {
    let mut file = match std::fs::File::open(path) {
        Ok(file) => file,
        Err(error) if is_held(&error) => return Some(Why::Held),
        Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => return Some(Why::NotAllowed),
        Err(_) => return Some(Why::Away),
    };
    std::io::Read::read(&mut file, &mut [0]).is_err_and(|error| is_held(&error)).then_some(Why::Held)
}

/// Whether another program has the file to itself now. It opens the file and no more.
pub fn held(path: &Path) -> bool {
    refused(path) == Some(Why::Held)
}

/// Decodes the file's first picture and the start of its sound, as playing it would, and says
/// what came. `stop` ends it early, with [`Why::Unfinished`].
pub fn check(path: &Path, stop: &AtomicBool) -> Check {
    let _under_way = UnderWay::begins();
    let nothing = |why| Check { picture: Err(why), sound: Sound::None };
    if let Some(why) = refused(path) {
        return nothing(why);
    }
    if stop.load(Ordering::Relaxed) {
        return nothing(Why::Unfinished);
    }
    #[cfg(target_os = "macos")]
    if system_gives_a_picture(path) {
        let sound = match crate::mac::sound_plays(path) {
            Some(true) => Sound::Plays,
            Some(false) => Sound::CantDecode,
            None => Sound::None,
        };
        return Check { picture: Ok(Player::System), sound };
    }
    match measuring::first_picture(path, stop) {
        Ok(()) => Check { picture: Ok(Player::Ffmpeg), sound: measuring::sound(path, stop) },
        // The file may have gone, or its drive, while it was read.
        Err(why) => nothing(refused(path).unwrap_or(why)),
    }
}

/// How many times faster than it plays a video's pictures decode here, with the decoder that
/// playing it uses (the graphics chip's where playing uses that): 2.0 is twice as fast as needed.
/// It decodes up to `seconds` of the video, from a third of the way in, and takes at most about
/// one and a half times as long. A reading that could be slow is taken twice, and the better one
/// counts: something else on the computer can slow one. `None` when it can't be measured, or
/// `stop` ended it.
pub fn decode_speed(path: &Path, seconds: f64, stop: &AtomicBool) -> Option<f64> {
    /// Below this, a reading is taken again.
    const DOUBTFUL: f64 = 1.5;
    // Testing aid: SOFTPRESENTER_DECODE_SPEED ("Name.mp4=0.7") says how fast a file decodes.
    if let Some(speed) = said_speed(crate::testing_aid("SOFTPRESENTER_DECODE_SPEED").as_deref(), path) {
        return Some(speed);
    }
    let _under_way = UnderWay::begins();
    let first = speed_once(path, seconds, stop, true)?;
    if first >= DOUBTFUL {
        return Some(first);
    }
    // Stopped in the second, the first is what there is.
    Some(speed_once(path, seconds, stop, false).map_or(first, |second| second.max(first)))
}

/// The copy of a video that this computer would decode more easily, from what FFmpeg says the file is.
pub fn easier_copy(path: &Path) -> crate::Easier {
    match crate::ffmpeg::probe_remembered(path) {
        Ok((info, _)) => crate::Easier::than(info.stored.0, info.stored.1, info.codec == crate::ffmpeg::Codec::H264),
        Err(_) => crate::Easier::Smaller,
    }
}

fn speed_once(path: &Path, seconds: f64, stop: &AtomicBool, low: bool) -> Option<f64> {
    #[cfg(target_os = "macos")]
    if system_gives_a_picture(path) {
        return crate::mac::decode_speed(path, seconds, stop);
    }
    measuring::speed(path, seconds, stop, low)
}

/// Whether the system's player plays the file: it says so, FFmpeg isn't to play it for its sound, it
/// hasn't played it with no picture before, and it gives a first picture now (it says yes to some it
/// then can't open).
#[cfg(target_os = "macos")]
fn system_gives_a_picture(path: &Path) -> bool {
    crate::system_plays(path) == Some(true)
        && !crate::ffmpeg::no_av1_aid()
        && !crate::mac::ffmpeg_plays_its_sound(path)
        && !crate::gave_none_before(path)
        && crate::mac::still(path, 320, 0.0).is_ok()
}

/// The speed a testing aid gives a file: "Name.mp4=0.7", several apart by commas.
fn said_speed(said: Option<&str>, path: &Path) -> Option<f64> {
    let name = path.file_name()?.to_string_lossy();
    said?.split(',').find_map(|one| {
        let (file, speed) = one.rsplit_once('=')?;
        if file.trim() == name { speed.trim().parse().ok() } else { None }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let dir = crate::test_folder::folder().join(format!("sp-video-check-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a folder");
        dir
    }

    /// Makes a file with FFmpeg; `false`, said, where there is none, or it can't: the app's own has
    /// neither the pictures made up here nor the encoders.
    fn made(what: &str, file: &Path, args: &[&str]) -> bool {
        let Some(ffmpeg) = crate::ffmpeg_program() else {
            crate::skipped(&format!("FFmpeg isn't on this computer: {what} wasn't checked"));
            return false;
        };
        let mut command = std::process::Command::new(ffmpeg);
        command.args(["-v", "error", "-y"]).args(args).arg(file).stdin(std::process::Stdio::null());
        let made = command.output().expect("FFmpeg runs");
        let said = String::from_utf8_lossy(&made.stderr);
        if said.contains("Unknown encoder") || said.contains("Unknown input format") {
            crate::skipped_in_part(&format!("this computer's FFmpeg can't make {}: {what}", file.display()));
            return false;
        }
        assert!(made.status.success(), "{}: {said}", file.display());
        true
    }

    const BARS: [&str; 4] = ["-f", "lavfi", "-i", "testsrc2=s=320x180:r=30:d=3"];
    const TONE: [&str; 4] = ["-f", "lavfi", "-i", "sine=d=3"];
    const H264: [&str; 4] = ["-c:v", "libx264", "-pix_fmt", "yuv420p"];

    fn check_now(path: &Path) -> Check {
        check(path, &AtomicBool::new(false))
    }

    #[test]
    fn a_video_that_plays_is_said_to_with_its_sound() {
        let dir = folder("plays");
        let (mp4, mkv, silent) = (dir.join("a.mp4"), dir.join("a.mkv"), dir.join("silent.mp4"));
        let what = "a_video_that_plays_is_said_to_with_its_sound";
        let whole = [&BARS[..], &TONE, &H264, &["-c:a", "aac"]].concat();
        if !made(what, &mp4, &whole) || !made(what, &mkv, &whole) || !made(what, &silent, &[&BARS[..], &H264].concat())
        {
            return;
        }
        let system = if cfg!(target_os = "macos") { Player::System } else { Player::Ffmpeg };
        assert_eq!(check_now(&mp4), Check { picture: Ok(system), sound: Sound::Plays });
        assert_eq!(check_now(&mkv), Check { picture: Ok(Player::Ffmpeg), sound: Sound::Plays });
        assert_eq!(check_now(&silent), Check { picture: Ok(system), sound: Sound::None });
        for file in [&mp4, &mkv] {
            let speed = decode_speed(file, 2.0, &AtomicBool::new(false));
            // (How fast says how busy this computer is with its other tests, not whether the file plays.)
            assert!(speed.is_some_and(|speed| speed > 0.0), "{} decodes at {speed:?}", file.display());
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Vorbis in an MP4 or a MOV, which a Mac's own player leaves silent: FFmpeg plays the video with
    /// its sound, so nothing is wrong with it.
    #[test]
    fn a_video_whose_sound_only_ffmpeg_plays_is_not_said_to_be_silent() {
        let dir = folder("vorbis");
        if crate::ffmpeg_program().is_none() {
            crate::skipped("FFmpeg isn't on this computer: a video whose sound is Vorbis wasn't checked");
            return;
        }
        // Made once and kept: FFmpeg 9 on Windows stops at the end of writing one with its own Vorbis
        // encoder. (`ffmpeg -f lavfi -i testsrc2=s=64x36:r=30:d=3 -f lavfi -i sine=d=3 -c:v libx264
        // -crf 40 -pix_fmt yuv420p -c:a vorbis -ac 2 -strict -2 -bitexact`, FFmpeg 8.1.)
        let films: [(&str, &[u8]); 2] = [
            ("vorbis.mp4", include_bytes!("../testdata/film-with-vorbis.mp4")),
            ("vorbis.mov", include_bytes!("../testdata/film-with-vorbis.mov")),
        ];
        for (name, film) in films {
            let file = dir.join(name);
            std::fs::write(&file, film).expect("the film is written");
            let answer = check_now(&file);
            assert_eq!(answer, Check { picture: Ok(Player::Ffmpeg), sound: Sound::Plays }, "{name}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_file_that_cant_play_says_why_and_one_that_cant_be_looked_at_isnt_blamed() {
        let dir = folder("cant");
        let what = "a_file_that_cant_play_says_why_and_one_that_cant_be_looked_at_isnt_blamed";
        assert_eq!(check_now(&dir.join("gone.mp4")).picture, Err(Why::Away));
        let whole = dir.join("whole.mp4");
        if !made(what, &whole, &[&BARS[..], &H264].concat()) {
            return;
        }
        let stopped = check(&whole, &AtomicBool::new(true));
        assert_eq!(stopped.picture, Err(Why::Unfinished));
        for name in ["junk.mp4", "junk.mkv"] {
            let junk = dir.join(name);
            std::fs::write(&junk, "not a video at all").expect("junk");
            assert_eq!(check_now(&junk).picture, Err(Why::Unreadable), "{name}");
        }
        // Half of an MP4, whose index is at its end: as one still being copied.
        let bytes = std::fs::read(&whole).expect("the video");
        let half = dir.join("half.mp4");
        std::fs::write(&half, &bytes[..bytes.len() / 2]).expect("half");
        let answer = check_now(&half).picture;
        assert!(answer.as_ref().is_err_and(Why::may_be_half_copied), "{answer:?}");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let closed = |mode| std::fs::set_permissions(&whole, std::fs::Permissions::from_mode(mode)).expect("set");
            closed(0o000);
            // (Not for the system's own user, who may open anything.)
            if std::fs::File::open(&whole).is_err() {
                assert_eq!(check_now(&whole).picture, Err(Why::NotAllowed));
            }
            closed(0o644);
        }
        let sound = dir.join("sound.mp4");
        if made(what, &sound, &[&TONE[..], &["-c:a", "aac"]].concat()) {
            assert_eq!(check_now(&sound).picture, Err(Why::OnlySound));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// What each system says of a file another program has to itself is known for that by its number, and
    /// nothing else is taken for it.
    #[test]
    fn a_file_another_program_has_is_known_by_the_systems_own_number() {
        let of = std::io::Error::from_raw_os_error;
        #[cfg(windows)]
        let (held, others) = ([32, 33], [2, 3, 5]);
        // EBUSY and ETXTBSY; ENOENT, EIO and EACCES. (32 and 33 are EPIPE and EDOM here.)
        #[cfg(unix)]
        let (held, others) = ([16, 26], [2, 5, 13, 32, 33]);
        assert!(held.into_iter().all(|code| is_held(&of(code))));
        assert!(!others.into_iter().any(|code| is_held(&of(code))));
        assert!(!Why::Held.is_sure());
    }

    /// Held as Explorer's copy holds a file (opened for nobody else), and with a part of it locked.
    #[cfg(windows)]
    #[test]
    fn a_file_another_program_has_to_itself_is_held_until_it_lets_go() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = folder("held");
        let file = dir.join("held.mp4");
        std::fs::write(&file, "some of it").expect("a file");
        let alone = std::fs::OpenOptions::new().write(true).share_mode(0).open(&file).expect("opened alone");
        assert_eq!(check_now(&file).picture, Err(Why::Held));
        drop(alone);
        assert!(!held(&file));
        let locked = std::fs::OpenOptions::new().read(true).write(true).open(&file).expect("opened");
        locked.lock().expect("locked");
        assert!(held(&file), "locked, though it opens");
        locked.unlock().expect("unlocked");
        assert!(!held(&file));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// For choosing how fast is fast enough: prints what is found of each file of a folder,
    /// measured three times. `SP_CHECK_FILES=<folder> cargo test -p sp-video --release check_files --
    /// --ignored --nocapture`.
    #[test]
    #[ignore = "a tool: it needs a folder of videos"]
    fn check_files() {
        let folder = std::env::var("SP_CHECK_FILES").expect("SP_CHECK_FILES, a folder of videos");
        let mut files: Vec<_> = std::fs::read_dir(folder).expect("the folder").flatten().map(|e| e.path()).collect();
        files.sort();
        for file in files {
            let began = std::time::Instant::now();
            let found = check_now(&file);
            let took = began.elapsed();
            let speeds: Vec<String> = (0..3)
                .map(|_| decode_speed(&file, 6.0, &AtomicBool::new(false)))
                .map(|speed| speed.map_or("-".to_owned(), |speed| format!("{speed:.2}")))
                .collect();
            println!("{:?} {found:?} in {took:?}; speeds {}", file.file_name(), speeds.join(" "));
        }
    }

    /// Reading a still for a tile works the chip too: a video that falls behind meanwhile isn't blamed.
    #[test]
    fn a_still_being_read_counts_as_a_check_under_way() {
        // Another test's check may be under way: this begins once none is.
        let began = Instant::now();
        let then = loop {
            let now = Instant::now();
            if !under_way_since(now) {
                break now;
            }
            assert!(began.elapsed() < std::time::Duration::from_secs(60), "the others' checks never ended");
            std::thread::sleep(std::time::Duration::from_millis(1));
        };
        assert!(crate::still(Path::new("/nowhere/at all.mp4"), 64).is_err());
        assert!(under_way_since(then));
    }

    #[test]
    fn a_testing_aid_gives_a_file_its_speed() {
        let said = Some("Slow.mp4=0.7, Other.mov=3");
        assert_eq!(said_speed(said, Path::new("/x/Slow.mp4")), Some(0.7));
        assert_eq!(said_speed(said, Path::new("/x/Other.mov")), Some(3.0));
        assert_eq!(said_speed(said, Path::new("/x/Good.mp4")), None);
        assert_eq!(said_speed(None, Path::new("/x/Slow.mp4")), None);
    }
}
