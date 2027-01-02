//! Videos the system's player can't play (MKV, WebM, AVI and the like, or a codec the computer
//! lacks), played with FFmpeg run as a separate program: one copy decodes the pictures, another
//! the sound. Nothing is converted first, so a video brought in at the last minute plays at
//! once. The pictures are paced here, by a clock that the sound starts, so they keep in step;
//! pausing simply stops reading, and FFmpeg waits on its full pipe. Only a seek starts FFmpeg
//! again. Where the codec allows, FFmpeg decodes on the graphics chip: the Mac's video hardware,
//! Direct3D 11's video decoder on Windows (see [`HARDWARE`]); on Linux, DRM for HEVC on supported
//! systems (a Raspberry Pi 5), or else the decoder of the graphics that draw, for the videos it
//! pays for (see [`linux_decoder`]).
//!
//! Videos lent to the GPU come as 4:2:0 planes where the video allows (see [`colours_of`]).
//! The GPU turns them into colours. FFmpeg gives NV12 when asked to decode on the graphics
//! chip, and keeps the separate chroma planes of 8-bit 4:2:0 video when decoding on the
//! processor alone. Other pictures come as RGBA pixels FFmpeg converts on the processor.

use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::behind::{Behind, Light, ON_PI, Verdict, light_at_start, stays_with_sound};
use crate::room::Room;
use crate::sound::STARTS_WITHIN;
use crate::{Begin, Chroma, Colours, Frame, Lending, Matrix, Planes};

mod linux_decoder;
pub(crate) mod measuring;
pub use linux_decoder::{DrawingGpu, set_drawing_gpu};

/// The largest picture asked of FFmpeg: the screens are 1080p.
pub(crate) const MAX_W: u32 = 1920;
pub(crate) const MAX_H: u32 = 1080;
/// SHA-256 of ffmpeg.exe built with the Direct3D 11 scaler fixes.
const PATCHED_FFMPEG_SHA256: Option<&str> = Some("e338ea3226a1f4701ae9e21f210cbc1444bc1e1df81b0fe28af19fc38b6ef7ce");
/// The sound is asked for as stereo at the output's rate, as 32-bit floats.
const CHANNELS: u16 = 2;
/// At most half a second of sound waits to be played; FFmpeg is held back beyond that.
const SOUND_AHEAD: Duration = Duration::from_millis(500);

/// The graphics chip's video decoder FFmpeg is asked to use (`-hwaccel`): the Mac's video
/// hardware, or Direct3D 11's decoder on Windows (DXVA2, the older one, can't make its device
/// outside the desktop session, as for a program started by a service). FFmpeg decodes with
/// its own decoder where the chip has none for the codec, but stops if the decoder can't be set
/// up at all (no graphics driver, say): a still that gets nothing that way, or a run that stops
/// with an error before its first picture, is asked for again without it. On Linux, the
/// decoder of the graphics that draw ([`MACHINE`]), chosen once FFmpeg has said what the video
/// is.
const HARDWARE: Option<&str> = if cfg!(target_os = "macos") {
    Some("videotoolbox")
} else if cfg!(windows) {
    Some("d3d11va")
} else if cfg!(target_os = "linux") {
    Some(MACHINE)
} else {
    None
};

#[cfg(target_os = "linux")]
const DRM: &str = "drm";

/// A Raspberry Pi's own decoders, in the app ([`crate::chip`]): a Pi 4's for H.264 and a
/// Pi 5's and 4's for HEVC, chosen on Linux only (`chip_decoder`, `hevc_chip_decoder`).
mod chip;
use crate::chip::Own;
use chip::{CHIP, CHIP_HEVC};

#[cfg(target_os = "linux")]
static DRM_FAILED: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "linux")]
fn lists_drm(hwaccels: &str) -> bool {
    hwaccels.lines().any(|line| line.trim() == DRM)
}

#[cfg(target_os = "linux")]
fn names_hevc_decoder(name: &str) -> bool {
    name.to_ascii_lowercase().contains("hevc")
}

/// Checks the FFmpeg playback uses and the decoder exposed by the kernel, once on a player's
/// thread. FFmpeg can list DRM even on a computer without an HEVC decoder.
#[cfg(target_os = "linux")]
fn drm_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        let Some(ffmpeg) = tool("ffmpeg") else { return false };
        let has_hevc = std::fs::read_dir("/sys/class/video4linux").is_ok_and(|entries| {
            entries.filter_map(Result::ok).any(|entry| {
                entry.file_name().to_string_lossy().starts_with("video")
                    && std::fs::read_to_string(entry.path().join("name")).is_ok_and(|name| names_hevc_decoder(&name))
            })
        });
        has_hevc
            && quiet(ffmpeg)
                .args(["-hide_banner", "-hwaccels"])
                .stdin(Stdio::null())
                .output()
                .is_ok_and(|out| out.status.success() && lists_drm(&String::from_utf8_lossy(&out.stdout)))
    })
}

#[cfg(target_os = "linux")]
fn drm_decoder(codec: Codec, override_value: Option<&str>, available: impl FnOnce() -> bool) -> Option<&'static str> {
    if override_value.is_some_and(|value| value.trim().eq_ignore_ascii_case("off")) {
        return None;
    }
    (available() && codec == Codec::Hevc).then_some(DRM)
}

/// The decoder playing a video asks for first, before what is known of its failures
/// ([`decoder_for`]): `hardware`, but on Linux a decoder the computer has of its own comes
/// before the drawing graphics' ([`MACHINE`]). `planes`: its pictures are asked for as planes.
/// Playing a video and checking one before it is played ([`measuring`]) both ask here, so what
/// is checked is what plays.
#[cfg(target_os = "linux")]
fn playing_decoder(hardware: Option<&'static str>, info: &Info, planes: bool) -> Option<&'static str> {
    let override_value = std::env::var("SOFTPRESENTER_VIDEO_HWACCEL").ok();
    let override_value = override_value.as_deref().map(str::trim).filter(|value| !value.is_empty());
    let lent = planes && crate::room::planes_lent() && !rgba_forced();
    let answers = |own| crate::chip::decoders(own).is_some() && crate::chip::stopped(own).is_none();
    let drm = || drm_available() && !DRM_FAILED.load(Ordering::Relaxed);
    playing_decoder_in(hardware, info, lent, override_value, answers, drm)
}

#[cfg(not(target_os = "linux"))]
fn playing_decoder(hardware: Option<&'static str>, _info: &Info, _planes: bool) -> Option<&'static str> {
    hardware
}

/// [`playing_decoder`], with the computer given: whether a display lends its memory for the
/// pictures (`lent`), what the testing switch says, which of the computer's own decoders are
/// there and answer, and whether FFmpeg can use the HEVC one. A decoder the switch names is
/// left to `linux_decoder`.
#[cfg(target_os = "linux")]
fn playing_decoder_in(
    hardware: Option<&'static str>,
    info: &Info,
    lent: bool,
    override_value: Option<&str>,
    answers: impl Fn(Own) -> bool,
    drm: impl FnOnce() -> bool,
) -> Option<&'static str> {
    let named = override_value.is_some_and(|value| !value.eq_ignore_ascii_case("off"));
    if named || !matches!(hardware, None | Some(MACHINE)) {
        return hardware;
    }
    // (The app's own use of the HEVC decoder first, straight onto the planes; FFmpeg's use of
    // it, which copies each picture, for the HEVC that one doesn't take.)
    hevc_chip_decoder(info, lent, override_value, || answers(Own::Hevc))
        .or_else(|| drm_decoder(info.codec, override_value, drm))
        .or_else(|| chip_decoder(info, lent, override_value, || answers(Own::H264)))
        .or(hardware)
}

/// Whether a decoder of the computer's own, given a video's pictures as the file has them
/// stored, gives them as they are shown: neither turned nor of pixels that aren't square.
/// Nothing on that way turns or reshapes a picture; FFmpeg does, so such a video is FFmpeg's.
#[cfg(target_os = "linux")]
fn shown_as_stored(info: &Info) -> bool {
    !info.turned && info.stored == (info.width, info.height)
}

/// The computer's own H.264 decoder for a video, where a display shows its pictures from its
/// own memory (`planes`: a Room box on its planes, the pictures asked for as planes) and the
/// app has such a decoder (`available`): an H.264 video of 8-bit 4:2:0 pictures, not
/// interlaced, no larger than 1920 x 1088 (the Raspberry Pi 4's decoder's limit), a multiple of
/// 32 pixels wide, shown as it is stored ([`shown_as_stored`]). A 1080p60 video decoded on the Pi 4's processor showed 823 of its 874 pictures in 15 s.
/// `SOFTPRESENTER_VIDEO_HWACCEL=off` keeps it on the processor.
#[cfg(target_os = "linux")]
fn chip_decoder(
    info: &Info,
    planes: bool,
    override_value: Option<&str>,
    available: impl FnOnce() -> bool,
) -> Option<&'static str> {
    if override_value.is_some_and(|value| value.trim().eq_ignore_ascii_case("off")) {
        return None;
    }
    // Its lines are padded to 32 bytes, which the app's readers of a picture's planes don't
    // take (a 1366-wide picture's lines are 1376 bytes): those sizes are FFmpeg's.
    let (width, height) = info.stored;
    let fits = width <= 1920
        && height <= 1088
        && width.is_multiple_of(32)
        && height.is_multiple_of(2)
        && shown_as_stored(info)
        && info.planar_420
        && !info.interlaced;
    (planes && info.codec == Codec::H264 && info.colours.is_some() && fits && available()).then_some(CHIP)
}

/// The computer's own HEVC decoder for a video, in the app, where a display shows its pictures
/// from its own memory (`planes`) and the app has such a decoder (`available`): an HEVC video
/// of 8-bit 4:2:0 pictures, not interlaced, shown as they are stored ([`shown_as_stored`]), of
/// even sizes up to 4096 x 2304 (what a Raspberry Pi's decoder is made for). Its pictures go from the decoder to the display's plane with
/// nothing copied, where FFmpeg's use of the same decoder ([`drm_decoder`]) copies each one
/// out and writes it down a pipe. Pictures of ten bits stay with FFmpeg: the app's readers of
/// a picture's pixels take eight. `SOFTPRESENTER_VIDEO_HWACCEL=off` keeps it on the processor.
#[cfg(target_os = "linux")]
fn hevc_chip_decoder(
    info: &Info,
    planes: bool,
    override_value: Option<&str>,
    available: impl FnOnce() -> bool,
) -> Option<&'static str> {
    if override_value.is_some_and(|value| value.trim().eq_ignore_ascii_case("off")) {
        return None;
    }
    let (width, height) = info.stored;
    let fits = width <= 4096
        && height <= 2304
        && width >= 64
        && height >= 64
        && width.is_multiple_of(2)
        && height.is_multiple_of(2)
        && shown_as_stored(info)
        && info.planar_420
        && !info.interlaced;
    (planes && info.codec == Codec::Hevc && info.colours.is_some() && fits && available()).then_some(CHIP_HEVC)
}

/// The size of the pictures a run gives, for the log: the video's own from the computer's own
/// decoder (the display fits them), else the size FFmpeg was asked to fit them into.
fn pictures_size(own: Option<Own>, video: (u32, u32), asked: (u32, u32)) -> (u32, u32) {
    if own.is_some() { video } else { asked }
}

/// The decoder a video goes on with when the computer's own (`decoder`) could not decode it:
/// FFmpeg's use of the HEVC decoder for a video the app's own use of it did not take (it reads
/// more kinds of stream), where there is one and the decoder still answers (`answers`); else
/// none, FFmpeg's own on the processor.
#[cfg(target_os = "linux")]
fn after_own_decoder(decoder: &str, answers: bool, drm: impl FnOnce() -> bool) -> Option<&'static str> {
    (decoder == CHIP_HEVC && answers && !DRM_FAILED.load(Ordering::Relaxed) && drm()).then_some(DRM)
}

/// A DRM start can be retried when FFmpeg stopped or the first-picture wait ran out. Claim the
/// timeout before the picture reader can put out a late picture from the run being replaced.
#[cfg(target_os = "linux")]
fn drm_retry_needed(first: &OnceLock<bool>, exited: bool, waited: Duration, limit: Duration) -> bool {
    first.get().is_none() && (exited || waited >= limit) && first.set(false).is_ok()
}

/// Asked for in place of a decoder's name: the decoder of the graphics that draw, for a video of
/// a kind it pays to decode there (see [`linux_decoder::for_video`]), or none. Never handed to
/// FFmpeg: [`decoder_for`] makes it a decoder's name or nothing.
const MACHINE: &str = "the drawing graphics' own";

/// Where an FFmpeg program is: in the app, then where Homebrew and others put it. An app opened
/// from the Finder isn't given the shell's search path, so the places are named in full.
pub fn tool(name: &str) -> Option<PathBuf> {
    // Testing aid: SOFTPRESENTER_HIDE_FFMPEG=1 behaves as on a computer without FFmpeg.
    if crate::testing_aid("SOFTPRESENTER_HIDE_FFMPEG").is_some() {
        return None;
    }
    places(name).into_iter().find(|place| place.is_file())
}

/// The folder the app keeps its own FFmpeg in, when it was told one (a test copy's own, see
/// [`fetched_folder`]).
static FETCHED: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// The app has checked that the folder holds its own FFmpeg (see [`set_fetched_checked`]).
static CHECKED: AtomicBool = AtomicBool::new(false);

/// Tells the lookup where the app keeps its own FFmpeg, in place of the usual folder: a test
/// copy keeps it in its own data folder. The first one set stays.
pub fn set_fetched_folder(folder: PathBuf) {
    let _ = FETCHED.set(folder);
}

/// Tells the lookup that the app has checked the folder holds its own FFmpeg (its SHA-256s), so
/// it is looked in first, before the program's own folder: the app then runs that copy wherever
/// the program was started from.
pub fn set_fetched_checked(checked: bool) {
    CHECKED.store(checked, Ordering::Relaxed);
}

/// The folder the app keeps its own FFmpeg in on Windows, copied there from beside the program
/// or fetched (the app's `ffmpeg_fetch`): `%LOCALAPPDATA%\SoftPresenter\ffmpeg`, unless the app
/// named another; elsewhere only one the app named.
pub fn fetched_folder() -> Option<PathBuf> {
    if let Some(folder) = FETCHED.get() {
        return Some(folder.clone());
    }
    if !cfg!(windows) {
        return None;
    }
    std::env::var_os("LOCALAPPDATA")
        .filter(|local| !local.is_empty())
        .map(|local| PathBuf::from(local).join("SoftPresenter").join("ffmpeg"))
}

/// The places an FFmpeg program is looked for, in order. First beside the app's own program (and
/// in a Mac app's Resources), where the app's own FFmpeg is; but once the app has checked that
/// the folder it keeps its own FFmpeg in ([`fetched_folder`], on Windows
/// `%LOCALAPPDATA%\SoftPresenter\ffmpeg`) holds it, that folder comes first. Then, on Windows,
/// the folders on the search path: a tester's copy was started on its own from the Desktop,
/// without the app's FFmpeg beside it, and a video it played said FFmpeg wasn't on the computer.
/// Elsewhere, where Homebrew and the system put it.
pub fn places(name: &str) -> Vec<PathBuf> {
    places_with(name, fetched_folder().as_deref(), CHECKED.load(Ordering::Relaxed))
}

/// [`places`], with `fetched` as the folder the app keeps its own FFmpeg in (none: no such
/// folder), checked to hold it or not. What is kept there is always the Windows build, so the
/// programs there are looked for by their Windows names on any system (a test fetches on any
/// system).
pub fn places_with(name: &str, fetched: Option<&Path>, checked: bool) -> Vec<PathBuf> {
    let file = if cfg!(windows) { format!("{name}.exe") } else { name.to_owned() };
    let kept = fetched.map(|folder| folder.join(format!("{name}.exe")));
    let mut places: Vec<PathBuf> = Vec::new();
    if checked {
        places.extend(kept.clone());
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)) {
        places.push(dir.join(&file));
        places.push(dir.join("../Resources").join(&file));
    }
    if !checked {
        places.extend(kept);
    }
    if cfg!(windows) {
        if let Some(path) = std::env::var_os("PATH") {
            places.extend(std::env::split_paths(&path).filter(|dir| dir.is_absolute()).map(|dir| dir.join(&file)));
        }
    } else {
        for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
            places.push(Path::new(dir).join(&file));
        }
    }
    places
}

fn shown_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// Why an AV1 video can't be played where nothing decodes it, after its name, and what to do.
pub const NO_AV1: &str = "this computer can't play AV1 video. Save it as H.264 (.mp4) and add it again.";

/// What is said of a video FFmpeg gave no picture of, for which it `said` this. An FFmpeg
/// without dav1d (docs/licences/ffmpeg.md says which of the app's own have it) decodes AV1 only on
/// the graphics chip, and many computers' chips can't.
fn unplayable(name: &str, said: &str) -> String {
    if av1_needs_a_chip(said) {
        format!("{name}: {NO_AV1}")
    } else {
        format!("{name}: FFmpeg could not play the video: {said}")
    }
}

/// Testing aid: SOFTPRESENTER_NO_AV1=1 behaves as on a computer whose graphics chip can't decode AV1,
/// for every video: the system says that it can't play it, and FFmpeg has its own AV1 decoder alone.
pub(crate) fn no_av1_aid() -> bool {
    crate::testing_aid("SOFTPRESENTER_NO_AV1").is_some()
}

/// [`missing`], as a reason a video wasn't read.
fn no_ffmpeg(path: &Path) -> NotRead {
    NotRead { said: missing(path), unanswered: true, passing: false }
}

fn missing(path: &Path) -> String {
    format!(
        "{}: this video needs FFmpeg to play, and FFmpeg isn't on this computer. Most MP4 and MOV videos play without it.",
        shown_name(path)
    )
}

/// Why a video wasn't read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotRead {
    /// The sentence for the operator.
    pub said: String,
    /// It says nothing of the video: FFmpeg isn't here, couldn't be started, or ended without an answer
    /// (it was ended, it crashed, there was no memory). Never a reason to throw the file away.
    pub unanswered: bool,
    /// Asked again, FFmpeg may answer.
    pub passing: bool,
}

impl NotRead {
    /// FFmpeg gave no answer this time.
    fn unanswered(said: String) -> NotRead {
        NotRead { said, unanswered: true, passing: true }
    }
}

impl From<String> for NotRead {
    fn from(said: String) -> NotRead {
        NotRead { said, unanswered: false, passing: false }
    }
}

impl std::fmt::Display for NotRead {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.said)
    }
}

/// Runs FFmpeg or ffprobe about a file, and gives how it ended with all it wrote.
fn run_about(command: &mut Command, path: &Path) -> Result<Output, NotRead> {
    #[cfg(unix)]
    if killed_for_a_test(path) {
        *command = Command::new("/bin/sh");
        command.args(["-c", "kill -9 $$"]);
    }
    ANSWERS
        .output(command)
        .map_err(|e| NotRead::unanswered(format!("{}: FFmpeg could not be started ({e}).", shown_name(path))))
}

/// Why there is nothing to use in what FFmpeg or ffprobe wrote of a file: `no`, if it says so of the file
/// itself, or that it gave no answer.
fn refusal(out: &Output, path: &Path, no: String) -> NotRead {
    if measuring::says_no(out.status.success(), out.status.code(), &out.stderr, path) {
        return no.into();
    }
    NotRead::unanswered(format!("{}: FFmpeg gave no answer about this video ({}).", shown_name(path), out.status))
}

/// Testing aid: SOFTPRESENTER_FFMPEG_KILLED=<part of a name> has the system end each FFmpeg asked what a
/// video with that in its name is, or for a still of it, until the file SOFTPRESENTER_FFMPEG_KILLED_UNTIL
/// names is there.
#[cfg(unix)]
fn killed_for_a_test(path: &Path) -> bool {
    crate::testing_aid("SOFTPRESENTER_FFMPEG_KILLED")
        .is_some_and(|part| path.file_name().is_some_and(|name| name.to_string_lossy().contains(&part)))
        && !crate::testing_aid("SOFTPRESENTER_FFMPEG_KILLED_UNTIL").is_some_and(|until| Path::new(&until).exists())
}

/// What FFmpeg says a video is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Info {
    /// The size its pictures are shown in: turned as the file says ([`turn_of`]), their pixels square.
    pub width: u32,
    pub height: u32,
    /// The size its pictures are stored in, which is what decoding them costs.
    pub stored: (u32, u32),
    /// The file says to turn or mirror its pictures (a phone's video filmed upright). FFmpeg does so
    /// by itself, but only with pictures in the computer's memory, not on the graphics chip.
    pub turned: bool,
    /// Pictures a second, between 1 and 60.
    pub fps: f64,
    /// The whole file's length (its longest stream's).
    pub duration: Option<f64>,
    /// How long its pictures last: the video stream's own length (see [`stream_length`]), or
    /// the whole file's where the stream says none. What a looping video goes round at.
    pub pictures: Option<f64>,
    /// How long its sound lasts, read the same way; `None` with no sound.
    pub sound_length: Option<f64>,
    pub sound: bool,
    /// How its pictures stand for colours, when they can go to the GPU as their own planes
    /// (see [`colours_of`]).
    pub colours: Option<Colours>,
    /// The stream's pixel format has separate 8-bit 4:2:0 planes.
    planar_420: bool,
    /// Its pictures have more than 8 bits a colour.
    deep: bool,
    /// How its pictures are coded, as far as the graphics chip's decoders go.
    pub codec: Codec,
    /// Its pictures are fields of interlaced video, as ffprobe says.
    interlaced: bool,
    /// The file's own time at its start (ffprobe's `start_time`): FFmpeg's `-copyts` gives
    /// times from it.
    start: f64,
    /// Its pictures name no colour standard and are 720 lines or more: BT.709's
    /// ([`Matrix::unnamed`]), which FFmpeg's converter is told when it makes the pixels.
    unnamed_hd: bool,
    /// The file says nowhere where its key pictures are, and FFmpeg goes to a place in it without
    /// asking: see [`read_from`].
    names_no_keys: bool,
    /// The file keeps no times for when its pictures are shown (H.264 and HEVC in an .avi), only their
    /// order. FFmpeg takes such a film round by itself with the first pass's times again, and drops
    /// every picture after the first pass, for ever.
    keeps_no_times: bool,
    /// The file is a transport stream (.ts, .m2ts, .mts). Taken round by FFmpeg itself, every pass after the
    /// first began at the second key picture: the screens stood on the last picture as long as what was
    /// left out lasts, 2 s in one film (FFmpeg 7.1 to 9.0.2, on any computer).
    later_passes_lack_a_start: bool,
    /// The file doesn't say how long its pictures last by themselves (an .flv never does), and it has
    /// sound: [`Info::pictures`] is then the whole file's length, which may be a few pictures longer, or a
    /// whole song. Only for a file too large to read for it ([`READ_FOR_LENGTHS`]).
    pictures_length_unsaid: bool,
}

/// How much longer than its pictures a video's sound may go on and FFmpeg still take the two
/// round together by itself, besides a picture's time: a coder's padding at the end (AAC
/// pads its last block to 1024 samples, 23 ms at 44.1 kHz) is no reason to stop looping
/// seamlessly.
const SOUND_PADDING: f64 = 0.05;

/// The shortest pictures a looping video starts afresh for each pass so that its sound goes
/// round with them (see [`Info::sound_outlasts_pictures`]): FFmpeg takes 30 to 250 ms to give
/// a run's first picture, a stand that shorter passes would make most of the loop.
const SHORTEST_PASS: f64 = 1.0;

impl Info {
    /// Whether its sound goes on longer than its pictures, by more than a picture's time and a
    /// coder's padding ([`SOUND_PADDING`]). FFmpeg's own looping (`-stream_loop`) then takes
    /// the sound round later than the pictures, a little later every time round (its two
    /// programs each go round at their own stream's end), so a looping video starts each pass
    /// again instead, its sound cut to its pictures' length. Sound shorter than the pictures,
    /// or longer by less than that, goes round in step with them pass by pass while FFmpeg
    /// takes the pictures round (see [`Info::sound_goes_round_with_pictures`]); sound twice as
    /// long as the pictures or more (pictures that go round under a song, which cutting would
    /// never let be heard whole) goes round by itself, and pictures shorter than
    /// [`SHORTEST_PASS`] are never started afresh for each pass.
    fn sound_outlasts_pictures(&self) -> bool {
        match (self.sound_length, self.pictures) {
            (Some(sound), Some(pictures)) if self.sound => {
                sound - pictures > (1.0 / self.fps).max(SOUND_PADDING)
                    && sound < 2.0 * pictures
                    && pictures >= SHORTEST_PASS
            }
            _ => false,
        }
    }

    /// Whether a looping run from `from` seconds, part way in, may be followed by the video
    /// from its start in the same run (see [`joins_start`]).
    fn joins_from(&self, from: f64, start_point: f64, ends_early: bool) -> bool {
        // The sound and the pictures each go on into their own from the start, where theirs
        // from part way in end: of lengths further apart than this they would part by as much.
        let together = match (self.sound_length, self.pictures) {
            (Some(sound), Some(pictures)) if self.sound => (sound - pictures).abs() <= 0.040,
            _ => !self.sound,
        };
        from > start_point && start_point <= 0.0 && !ends_early && together && self.loops_itself_from(start_point)
    }

    /// Whether FFmpeg may take a looping video round by itself (`-stream_loop`) on a run from
    /// `from` seconds: only from its very start, only while its sound doesn't outlast its
    /// pictures, only if its file [keeps their times](Self::keeps_no_times) and
    /// [begins whole again](Self::later_passes_lack_a_start), and, with sound, only if
    /// it says how long its pictures last: FFmpeg takes them round at their own end, and the sound went
    /// round at the whole file's (67 ms apart in an .flv of 10 s, and 67 ms more every time round). From
    /// anywhere later, FFmpeg's later passes keep the first pass's times, and
    /// it drops their pictures up to about where the first began: the screens stood on the
    /// last picture while FFmpeg decoded through them (on a Windows PC, for 8 to 14 s on a
    /// 60 s video started at 50 s), and every pass after went on from the middle, never from
    /// the start.
    fn loops_itself_from(&self, from: f64) -> bool {
        let unsaid = self.pictures_length_unsaid && self.pictures.is_none_or(|length| length >= SHORTEST_PASS);
        let kept = !self.keeps_no_times && !self.later_passes_lack_a_start;
        from <= 0.0 && !self.sound_outlasts_pictures() && kept && !unsaid
    }

    /// Whether a looping video that FFmpeg takes round by itself has its sound taken round
    /// with its pictures, pass by pass (see [`Sound::read_passes`]): its sound within twice and
    /// half its pictures' length (longer, it is a song under pictures that go round, and goes
    /// round by itself as before; shorter, a sound under them), and passes no shorter than
    /// [`SHORTEST_PASS`]. FFmpeg's own looping takes the sound round at the sound's own end, and
    /// a sound pass and a picture pass are rarely the same length: at 29.97 pictures a second a
    /// 10 s video's pictures last 10.01 s, and its sound 10.00 s, so the sound came 10 ms earlier
    /// against its pictures every time round (FFmpeg 9.0.2; 6 s in 10 minutes of a 10 s loop
    /// is 0.6 s).
    fn sound_goes_round_with_pictures(&self) -> bool {
        match (self.sound_length, self.pictures) {
            (Some(sound), Some(pictures)) if self.sound => {
                pictures >= SHORTEST_PASS && sound < 2.0 * pictures && 2.0 * sound > pictures
            }
            _ => false,
        }
    }

    /// How much of its sound a run from `from` seconds decodes at most, `limit` being what its
    /// end point leaves: a looping video whose sound outlasts its pictures goes round at its
    /// pictures' end, so its sound is cut there, and each pass starts the two together.
    fn sound_limit(&self, looping: bool, from: f64, limit: Option<f64>) -> Option<f64> {
        let cut = self.pictures.filter(|_| looping && self.sound_outlasts_pictures());
        limit.into_iter().chain(cut.map(|length| (length - from).max(0.0))).reduce(f64::min)
    }
}

/// Whether a looping video's run from `from` seconds, part way in, is followed by a second
/// FFmpeg that plays it from its start and round by itself: the first's pictures and sound are
/// read to their end, then the second's, into the same clock, decoder and screens, so the video
/// goes round in place. FFmpeg alone takes only a run from the very start round
/// ([`Info::loops_itself_from`]): any other played to its end once and was started again
/// there, the last picture standing until the new start's first came (2 to 2.5 s on a
/// Raspberry Pi 4 with three videos open). Only for a video played whole (no start or end
/// point), with sound and pictures of one length; and only where asked ([`Player::join_start`]:
/// a video opened a second time to take over from the one playing, which is always part way
/// in).
fn joins_start(info: &Info, from: f64, start_point: f64, ends_early: bool) -> bool {
    info.joins_from(from, start_point, ends_early)
}

/// How a video's pictures are coded, as far as the graphics chip's decoders go: each codec
/// FFmpeg (9.0.2, as `scripts/build-ffmpeg.sh` builds it) can decode on the chip through
/// Direct3D 11 on Windows or the Mac's video hardware (its `libavcodec/hwaccels.h`), and the
/// rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    H264,
    Hevc,
    Vp9,
    Av1,
    Mpeg1,
    Mpeg2,
    Mpeg4,
    H263,
    Vc1,
    Wmv3,
    ProRes,
    ProResRaw,
    Other,
}

impl Codec {
    /// The codec of FFmpeg's name for it (ffprobe's `codec_name`).
    fn named(name: &str) -> Codec {
        match name {
            "h264" => Codec::H264,
            "hevc" => Codec::Hevc,
            "vp9" => Codec::Vp9,
            "av1" => Codec::Av1,
            "mpeg1video" => Codec::Mpeg1,
            "mpeg2video" => Codec::Mpeg2,
            "mpeg4" => Codec::Mpeg4,
            "h263" => Codec::H263,
            "vc1" => Codec::Vc1,
            "wmv3" => Codec::Wmv3,
            "prores" => Codec::ProRes,
            "prores_raw" => Codec::ProResRaw,
            _ => Codec::Other,
        }
    }

    /// Whether FFmpeg 9.0.2 can decode it on the graphics chip through `decoder` (its
    /// `libavcodec/hwaccels.h`, as `scripts/build-ffmpeg.sh` builds it for each system); `None`
    /// for a decoder not named there.
    fn on_chip(self, decoder: &str) -> Option<bool> {
        match decoder {
            "d3d11va" => Some(matches!(
                self,
                Codec::H264 | Codec::Hevc | Codec::Vp9 | Codec::Av1 | Codec::Mpeg2 | Codec::Vc1 | Codec::Wmv3
            )),
            "videotoolbox" => Some(matches!(
                self,
                Codec::H264
                    | Codec::Hevc
                    | Codec::Vp9
                    | Codec::Av1
                    | Codec::Mpeg1
                    | Codec::Mpeg2
                    | Codec::Mpeg4
                    | Codec::H263
                    | Codec::ProRes
                    | Codec::ProResRaw
            )),
            // NVIDIA's decoder (NVDEC) and VA-API, as our Linux build has them (VP8, MJPEG and
            // VVC, which they also take, are among the rest here).
            "cuda" => Some(matches!(
                self,
                Codec::H264
                    | Codec::Hevc
                    | Codec::Vp9
                    | Codec::Av1
                    | Codec::Mpeg1
                    | Codec::Mpeg2
                    | Codec::Mpeg4
                    | Codec::Vc1
                    | Codec::Wmv3
            )),
            "vaapi" => Some(matches!(
                self,
                Codec::H264
                    | Codec::Hevc
                    | Codec::Vp9
                    | Codec::Av1
                    | Codec::Mpeg2
                    | Codec::Mpeg4
                    | Codec::H263
                    | Codec::Vc1
                    | Codec::Wmv3
            )),
            _ => None,
        }
    }

    /// FFmpeg's name for it; "other codec" for the rest.
    fn name(self) -> &'static str {
        match self {
            Codec::H264 => "h264",
            Codec::Hevc => "hevc",
            Codec::Vp9 => "vp9",
            Codec::Av1 => "av1",
            Codec::Mpeg1 => "mpeg1video",
            Codec::Mpeg2 => "mpeg2video",
            Codec::Mpeg4 => "mpeg4",
            Codec::H263 => "h263",
            Codec::Vc1 => "vc1",
            Codec::Wmv3 => "wmv3",
            Codec::ProRes => "prores",
            Codec::ProResRaw => "prores_raw",
            Codec::Other => "other codec",
        }
    }
}

/// What a video is, as far as the graphics chip's decoder goes, for remembering that the
/// decoder couldn't take one ([`decoder_failed_before`]): the decoder asked for, the codec, and
/// its size (up to 1080p, up to 4K, larger), which chips' decoders differ on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DecoderKind {
    decoder: &'static str,
    codec: Codec,
    size: u8,
}

impl DecoderKind {
    fn of(decoder: &'static str, info: &Info) -> DecoderKind {
        DecoderKind { decoder, codec: info.codec, size: DecoderKind::size_of(info) }
    }

    /// A video's size, as chips' decoders differ on it: 0 up to 1080p, 1 up to 4K, 2 larger.
    fn size_of(info: &Info) -> u8 {
        let pixels = u64::from(info.stored.0) * u64::from(info.stored.1);
        if pixels <= 1920 * 1088 {
            0
        } else if pixels <= 4096 * 2304 {
            1
        } else {
            2
        }
    }

    /// Its size, for the log.
    fn size_words(self) -> &'static str {
        match self.size {
            0 => "up to 1080p",
            1 => "up to 4K",
            _ => "larger than 4K",
        }
    }
}

/// The most kinds remembered: a few decoders, codecs and sizes.
const DECODER_FAILURES: usize = 64;

struct DecoderFailure {
    kind: DecoderKind,
    repeated: bool,
}

type DecoderFailures = Mutex<Vec<DecoderFailure>>;

/// Playback starts that stopped before the first picture with the chip's decoder and then
/// gave pictures with FFmpeg's own. After two such failures, later videos of that kind start
/// without the chip's decoder for the rest of the run.
static DECODER_FAILED: DecoderFailures = Mutex::new(Vec::new());

/// Whether the decoder has repeatedly failed on playback of this kind of video.
fn decoder_failed_before(memory: &DecoderFailures, kind: DecoderKind) -> bool {
    memory.lock().unwrap_or_else(PoisonError::into_inner).iter().any(|failure| failure.kind == kind && failure.repeated)
}

/// Records a confirmed playback failure, keeping at most the first kinds seen.
fn remember_decoder_failed(memory: &DecoderFailures, kind: DecoderKind) {
    let mut failed = memory.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(failure) = failed.iter_mut().find(|failure| failure.kind == kind) {
        failure.repeated = true;
    } else if failed.len() < DECODER_FAILURES {
        failed.push(DecoderFailure { kind, repeated: false });
    }
}

/// The decoder's name in a [`DecoderKind`] for a video FFmpeg decodes on the processor.
const ON_PROCESSOR: &str = "processor";

/// A kind of video as far as how light it has to be decoded goes: its [`DecoderKind`], whether
/// it has more than 30 pictures a second, and whether FFmpeg also turns each picture into
/// colours (`rgba`: pictures asked for as RGBA, not as planes). That is work of its own, most
/// of it on a small computer, which decoding lighter hardly lessens: a Raspberry Pi 5 that had
/// to decode a 1080p60 video lighter to feed an NDI output with RGBA then decoded every such
/// video lighter, the ones its display shows as planes too, which it decodes whole with room
/// to spare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LightKind {
    kind: DecoderKind,
    fast: bool,
    rgba: bool,
}

impl LightKind {
    fn of(decoder: Option<&'static str>, info: &Info, planes: bool) -> LightKind {
        let kind = DecoderKind::of(decoder.unwrap_or(ON_PROCESSOR), info);
        LightKind { kind, fast: info.fps > 30.5, rgba: !planes }
    }

    /// Its line in the file, without how light: the decoder, the codec (FFmpeg's name), the
    /// size and the rate, then `rgba` for pictures FFmpeg turns into colours, with tabs between.
    fn line(self) -> String {
        let codec = CODEC_NAMES.iter().find(|name| Codec::named(name) == self.kind.codec).unwrap_or(&"other");
        let rate = if self.fast { "over-30" } else { "to-30" };
        let rgba = if self.rgba { "\trgba" } else { "" };
        format!("{}\t{codec}\t{}\t{rate}{rgba}", self.kind.decoder, self.kind.size)
    }

    fn read(line: &str) -> Option<(LightKind, Light)> {
        let mut parts = line.split('\t');
        let (decoder, codec, size, rate, next) =
            (parts.next()?, parts.next()?, parts.next()?, parts.next()?, parts.next()?);
        let (rgba, light) = if next == "rgba" { (true, parts.next()?) } else { (false, next) };
        let decoder = LIGHT_DECODERS.iter().copied().find(|known| *known == decoder)?;
        let codec =
            if codec == "other" { Codec::Other } else { Some(Codec::named(codec)).filter(|c| *c != Codec::Other)? };
        let kind = DecoderKind { decoder, codec, size: size.parse().ok().filter(|size| *size <= 2)? };
        let fast = match rate {
            "to-30" => false,
            "over-30" => true,
            _ => return None,
        };
        let light = [Light::NoUnused].into_iter().find(|l| l.arguments()[1] == light)?;
        Some((LightKind { kind, fast, rgba }, light))
    }
}

/// FFmpeg's names of the codecs [`Codec`] tells apart, for [`LightKind::line`].
const CODEC_NAMES: [&str; 12] =
    ["h264", "hevc", "vp9", "av1", "mpeg1video", "mpeg2video", "mpeg4", "h263", "vc1", "wmv3", "prores", "prores_raw"];

/// The decoders a [`LightKind`] read from the file can name: every one a run's pictures are
/// asked of FFmpeg with (`drm` is a Raspberry Pi's HEVC decoder).
const LIGHT_DECODERS: [&str; 6] = [ON_PROCESSOR, "videotoolbox", "d3d11va", "cuda", "vaapi", "drm"];

/// How light videos of a kind had to be decoded on this computer for their pictures to keep up
/// with their sound (see [`crate::behind`]): the next video of the kind is decoded so from its
/// first picture. Kept in a file in the app's folder ([`set_learned_file`]), so it is known the
/// next time the app runs; a computer that decodes a kind whole in time never has a line for
/// it. Not for good: a video decoded lighter that shows room to spare is tried fuller, and what
/// was learned is changed or forgotten when that works (a computer that was only busy once).
#[derive(Default)]
struct Learned {
    known: Vec<(LightKind, Light)>,
    file: Option<PathBuf>,
}

static LIGHT: Mutex<Learned> = Mutex::new(Learned { known: Vec::new(), file: None });

/// The file's first line.
const LEARNED_HEAD: &str = "# Kinds of video this computer decodes lighter (FFmpeg's -skip_frame), so that their pictures \
                            keep up with their sound. SoftPresenter writes it; delete it to forget.";

/// Tells where what was learned about decoding lighter is kept (see [`LIGHT`]), and reads it.
/// The first file set stays.
pub fn set_learned_file(file: PathBuf) {
    learn_from(&LIGHT, file);
}

fn learn_from(memory: &Mutex<Learned>, file: PathBuf) {
    let mut memory = memory.lock().unwrap_or_else(PoisonError::into_inner);
    if memory.file.is_some() {
        return;
    }
    for (kind, light) in std::fs::read_to_string(&file).unwrap_or_default().lines().filter_map(LightKind::read) {
        if !memory.known.iter().any(|(known, _)| *known == kind) {
            memory.known.push((kind, light));
        }
    }
    memory.file = Some(file);
}

/// A video decoded lighter within so long of a check of others may have fallen behind for that.
const LIGHT_IS_ITS_OWN: Duration = Duration::from_secs(5);

/// How light videos of `kind` were found to need decoding.
fn remembered_light(memory: &Mutex<Learned>, kind: LightKind) -> Light {
    let memory = memory.lock().unwrap_or_else(PoisonError::into_inner);
    memory.known.iter().find(|(known, _)| *known == kind).map_or(Light::Whole, |(_, light)| *light)
}

/// Videos of `kind` are decoded as `light` from now on (whole: nothing is kept of the kind),
/// written to the file at once.
fn remember_light(memory: &Mutex<Learned>, kind: LightKind, light: Light) {
    let mut memory = memory.lock().unwrap_or_else(PoisonError::into_inner);
    memory.known.retain(|(known, _)| *known != kind);
    if light != Light::Whole {
        memory.known.push((kind, light));
    }
    if let Some(file) = &memory.file {
        let mut text = format!("{LEARNED_HEAD}\n");
        for (kind, light) in &memory.known {
            text.push_str(&format!("{}\t{}\n", kind.line(), light.arguments()[1]));
        }
        // Not written, it is learned again the next time the app runs.
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(file, text);
    }
}

/// What is remembered of Linux's chip decoders that FFmpeg could make no device for (see
/// [`DEVICE_FAILED`]).
struct DeviceFailures {
    /// Decoders whose device isn't there: not asked for again while the app runs.
    missing: Vec<&'static str>,
    /// Decoders whose device couldn't be made for a reason that can pass, with how many times in
    /// a row (a video that got its device since starts the count again).
    in_a_row: Vec<(&'static str, u32)>,
}

impl DeviceFailures {
    const fn new() -> Self {
        Self { missing: Vec::new(), in_a_row: Vec::new() }
    }
}

/// Linux's chip decoders FFmpeg could make no device for (it said so, and stopped before any
/// picture). One whose device isn't there (no driver, no render node, no right to open one; see
/// [`NoDevice::Missing`]) isn't asked for again while the app runs: later videos, of any kind,
/// are decoded on the processor at once, as no later video changes that. One whose device
/// couldn't be made this time ([`NoDevice::ForNow`]: NVIDIA's memory taken by other videos or
/// programs, or a reason not known) is asked for again by the next video, and is given up only
/// after [`DEVICE_TRIES`] such failures in a row. Other systems' decoders are remembered by kind
/// only, after two failures ([`DECODER_FAILED`]).
static DEVICE_FAILED: Mutex<DeviceFailures> = Mutex::new(DeviceFailures::new());

/// How many failures in a row to make a device for a reason that can pass give a decoder up for
/// the rest of the run (see [`DEVICE_FAILED`]): a reason read wrongly then costs three videos a
/// restart each, not every video.
const DEVICE_TRIES: u32 = 3;

/// Whether `decoder`'s device was given up on this computer (see [`DEVICE_FAILED`]).
fn device_failed_before(memory: &Mutex<DeviceFailures>, decoder: &str) -> bool {
    memory.lock().unwrap_or_else(PoisonError::into_inner).missing.contains(&decoder)
}

/// Remembers that FFmpeg could make no device for `decoder`, if it is one of Linux's, and why.
/// Says whether the decoder is now given up for the rest of the run.
fn remember_device_failed(memory: &Mutex<DeviceFailures>, decoder: &'static str, why: NoDevice) -> bool {
    let mut failed = memory.lock().unwrap_or_else(PoisonError::into_inner);
    if !linux_decoder::DECODERS.contains(&decoder) {
        return false;
    }
    let given_up = match why {
        NoDevice::Missing => true,
        NoDevice::ForNow => {
            let tries = match failed.in_a_row.iter_mut().find(|(failed, _)| *failed == decoder) {
                Some((_, tries)) => {
                    *tries += 1;
                    *tries
                }
                None => {
                    failed.in_a_row.push((decoder, 1));
                    1
                }
            };
            tries >= DEVICE_TRIES
        }
    };
    if given_up && !failed.missing.contains(&decoder) {
        failed.missing.push(decoder);
    }
    given_up
}

/// Remembers that a video got `decoder`'s device: failures that can pass count from none again.
fn remember_device_worked(memory: &Mutex<DeviceFailures>, decoder: &str) {
    memory.lock().unwrap_or_else(PoisonError::into_inner).in_a_row.retain(|(failed, _)| *failed != decoder);
}

/// Why FFmpeg could make no device for the chip's decoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NoDevice {
    /// The device isn't there: no driver, no render node, no right to open it.
    Missing,
    /// It couldn't be made this time, for a reason that can pass (NVIDIA's memory full, as when
    /// another 4K video or another program holds it) or one not known.
    ForNow,
}

/// What FFmpeg says (at `-loglevel error`, the line before "Device creation failed") when a
/// chip's device isn't there: VA-API's render node missing or not to be opened, or no driver for
/// it; NVIDIA's driver library missing; CUDA's errors for no device, a driver that doesn't
/// match, or a chip it can't use. The `CUDA_ERROR_` names are followed by a colon in FFmpeg's
/// line ("… failed -> CUDA_ERROR_INVALID_DEVICE: invalid device ordinal"). Out of memory
/// (`CUDA_ERROR_OUT_OF_MEMORY`) isn't here: it passes once the memory is given back.
const MISSING_WORDS: [&str; 11] = [
    "No VA display found",
    "Failed to initialise VAAPI connection",
    "Cannot load libcuda",
    "Could not dynamically load CUDA",
    "CUDA_ERROR_NO_DEVICE:",
    "CUDA_ERROR_INVALID_DEVICE:",
    "CUDA_ERROR_INSUFFICIENT_DRIVER:",
    "CUDA_ERROR_SYSTEM_DRIVER_MISMATCH:",
    "CUDA_ERROR_COMPAT_NOT_SUPPORTED_ON_DEVICE:",
    "CUDA_ERROR_NOT_SUPPORTED:",
    "CUDA_ERROR_DEVICE_NOT_LICENSED:",
];

/// The codes "Device creation failed: N." gives (FFmpeg's `AVERROR` of Linux's error numbers)
/// that say the device isn't there: EPERM (NVIDIA's driver library couldn't be loaded), ENOENT,
/// EIO (VA-API's driver couldn't start), ENXIO, EACCES, ENODEV, EINVAL (no VA-API display for
/// the render node asked), ENOSYS. FFmpeg's "external library" error (-542398533) is CUDA's for
/// any failure, out of memory too, so it says nothing by itself.
const MISSING_CODES: [i64; 8] = [-1, -2, -5, -6, -13, -19, -22, -38];

/// FFmpeg's code for running out of memory (`AVERROR(ENOMEM)` on Linux).
const OUT_OF_MEMORY: i64 = -12;

/// What FFmpeg's pictures program said of the chip's device, line by line (see
/// [`DeviceWords::read`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct DeviceWords {
    /// It could make no device for the chip's decoder (fftools' `hw_device_init_from_string`
    /// and `hw_device_setup_for_decode`): "Device creation failed: -22.", "No device available
    /// for decoder: device type vaapi needed for codec h264."
    failed: bool,
    /// The code "Device creation failed" gave.
    code: Option<i64>,
    /// A line said the device isn't there ([`MISSING_WORDS`]).
    missing: bool,
}

impl DeviceWords {
    /// Takes in one line FFmpeg wrote.
    fn read(&mut self, line: &str) {
        if let Some((_, code)) = line.split_once("Device creation failed:") {
            self.failed = true;
            self.code = self.code.or_else(|| code.trim().trim_end_matches('.').parse().ok());
        }
        if line.contains("No device available for decoder") {
            self.failed = true;
        }
        if MISSING_WORDS.iter().any(|words| line.contains(words)) {
            self.missing = true;
        }
    }

    /// Why `decoder` got no device, from what was said; `None` if FFmpeg didn't say it got none.
    /// VA-API's device is made from its render node alone, so only running out of memory passes
    /// there; CUDA's, only what says the device isn't there is taken as missing.
    fn no_device(self, decoder: &str) -> Option<NoDevice> {
        let missing = self.missing
            || self.code.is_some_and(|code| MISSING_CODES.contains(&code))
            || (decoder == "vaapi" && self.code != Some(OUT_OF_MEMORY));
        self.failed.then_some(if missing { NoDevice::Missing } else { NoDevice::ForNow })
    }
}

/// Why the chip's decoder isn't asked for a video it otherwise would be.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refused {
    /// It failed on videos of this kind before ([`DECODER_FAILED`]).
    Kind(DecoderKind),
    /// It couldn't be set up on this computer ([`DEVICE_FAILED`]).
    Device(&'static str),
}

/// The graphics chip's decoder to ask FFmpeg for a video of this kind (for a still, or for
/// playing): `hardware` ([`MACHINE`] made the drawing graphics' own, where it pays), unless it
/// couldn't be set up on this computer before, or repeatedly failed on playback of the same kind
/// before; then `None`, with why.
fn decoder_for(hardware: Option<&'static str>, info: &Info, still: bool) -> (Option<&'static str>, Option<Refused>) {
    decoder_for_in(hardware, info, still, (&DEVICE_FAILED, &DECODER_FAILED))
}

/// Whether the chip's decoder can give wrong pictures of a video like this and say nothing: an Intel
/// Mac's (macOS 12) gives H.264 of 10 bits mostly as green. Such a video, which is rare, is the
/// processor's on every Mac.
fn spoils(decoder: &str, info: &Info) -> bool {
    decoder == "videotoolbox" && info.codec == Codec::H264 && info.deep
}

/// [`decoder_for`], with what is remembered of decoders' failures given (the app's own, or a
/// test's).
fn decoder_for_in(
    hardware: Option<&'static str>,
    info: &Info,
    still: bool,
    (devices, kinds): (&Mutex<DeviceFailures>, &DecoderFailures),
) -> (Option<&'static str>, Option<Refused>) {
    let hardware = match hardware {
        Some(MACHINE) => linux_decoder::for_video(info.codec, DecoderKind::size_of(info), still),
        other => other,
    };
    let hardware = hardware.filter(|decoder| !spoils(decoder, info) && !no_av1_aid());
    let Some(decoder) = hardware else { return (None, None) };
    if device_failed_before(devices, decoder) {
        return (None, Some(Refused::Device(decoder)));
    }
    let kind = DecoderKind::of(decoder, info);
    if decoder_failed_before(kinds, kind) {
        return (None, Some(Refused::Kind(kind)));
    }
    (Some(decoder), None)
}

/// FFmpeg's arguments for decoding with `decoder` on the graphics chip: `-hwaccel`, and the
/// device to open it on where one was chosen (VA-API's render node, on Linux).
fn hwaccel_args(decoder: &str) -> Vec<String> {
    hwaccel_args_on(decoder, linux_decoder::device_for(decoder))
}

fn hwaccel_args_on(decoder: &str, device: Option<&str>) -> Vec<String> {
    let mut args = vec!["-hwaccel".to_owned(), decoder.to_owned()];
    if let Some(device) = device {
        args.extend(["-hwaccel_device".to_owned(), device.to_owned()]);
    }
    args
}

/// Whether pictures in this pixel format of FFmpeg's have more than 8 bits a colour: `yuv420p10le`,
/// `yuv422p12le`, `p010le`; not `yuv420p` or `nv12`.
fn more_than_8_bits(format: &str) -> bool {
    let depth = format.trim_end_matches("le").trim_end_matches("be");
    [9, 10, 12, 14, 16].iter().any(|bits| depth.ends_with(&format!("p{bits}")) || depth.ends_with(&format!("p0{bits}")))
}

/// How a video's pictures stand for colours, when they can go to the GPU as their own planes:
/// pictures in 4:2:0 YUV with no alpha (as nearly every video is: H.264, HEVC, VP9, AV1 and the
/// rest, 8-bit or deeper, which FFmpeg brings down to 8 bits), in a standard FFmpeg's converter
/// has numbers for. Its standard is the one the stream names; where it names none, BT.709 for
/// pictures of 720 lines or more and BT.601 for smaller ones ([`Matrix::unnamed`]), as players
/// and televisions take such a video, and as a live source's pictures are taken. Its range is
/// the whole of each byte only where the stream says so (or its pixel format is the JPEG one),
/// limited otherwise, as FFmpeg takes it.
///
/// `None` for anything else: pictures with clear parts or of RGB pixels, colour kept for every
/// pixel or every two (which planes of a quarter would lose), or a standard of another kind.
/// Those come as RGBA, converted by FFmpeg, as before.
fn colours_of(video: &serde_json::Value) -> Option<Colours> {
    let format = video["pix_fmt"].as_str()?;
    let quarter = ["yuv420p", "yuvj420p", "nv12", "nv21", "p010", "p012", "p016"];
    if !quarter.iter().any(|kind| format.starts_with(kind)) {
        return None;
    }
    let matrix = match video["color_space"].as_str().unwrap_or("unknown") {
        "bt709" => Matrix::Bt709,
        "fcc" => Matrix::Fcc,
        "smpte240m" => Matrix::Smpte240,
        "bt2020nc" | "bt2020c" => Matrix::Bt2020,
        "bt470bg" | "smpte170m" => Matrix::Bt601,
        name if names_no_standard(name) => Matrix::unnamed(lines_of(video)),
        _ => return None,
    };
    let full_range = format.starts_with("yuvj") || matches!(video["color_range"].as_str(), Some("pc" | "jpeg"));
    Some(Colours { matrix, full_range })
}

/// Whether ffprobe's `color_space` names no standard.
fn names_no_standard(name: &str) -> bool {
    matches!(name, "unknown" | "unspecified" | "reserved")
}

/// How many lines a stream's pictures have, as ffprobe says.
fn lines_of(video: &serde_json::Value) -> u32 {
    video["height"].as_u64().unwrap_or(0) as u32
}

/// A rate written as FFmpeg writes it, "30000/1001", as a number.
fn rate(text: &str) -> Option<f64> {
    let (top, bottom) = text.split_once('/')?;
    let (top, bottom) = (top.parse::<f64>().ok()?, bottom.parse::<f64>().ok()?);
    (bottom > 0.0 && top > 0.0).then(|| top / bottom)
}

/// A stream's own length, as ffprobe says it: its `duration` (MP4, MOV), or the `DURATION` tag
/// Matroska and WebM files give each stream instead ("00:00:03.000000000"). FFmpeg writes there when the
/// stream ends, so what it begins later than the file isn't of its length: taken for it, the sound of a
/// looping .mkv whose pictures begin 21 ms in came 21 ms later every time round. (mkvmerge, which says
/// that it wrote the tags, writes the length.)
fn stream_length(stream: &serde_json::Value) -> Option<f64> {
    let tagged = || {
        let mut parts = stream["tags"]["DURATION"].as_str()?.split(':').map(|part| part.trim().parse::<f64>().ok());
        let (hours, minutes, seconds) = (parts.next()??, parts.next()??, parts.next()??);
        let said = parts.next().is_none().then_some(hours * 3600.0 + minutes * 60.0 + seconds)?;
        let begins = stream["start_time"].as_str().and_then(|text| text.parse::<f64>().ok()).unwrap_or(0.0);
        let is_the_end = stream["tags"]["_STATISTICS_WRITING_APP"].is_null();
        Some(if is_the_end { said - begins } else { said })
    };
    stream["duration"]
        .as_str()
        .and_then(|text| text.parse::<f64>().ok())
        .or_else(tagged)
        .filter(|length| length.is_finite() && *length > 0.0)
}

/// How far a video's pictures are to be turned, in degrees, as FFmpeg itself takes it: from the
/// stream's display matrix. `None` with none. (An old file's `rotate` tag alone means nothing to
/// FFmpeg, which gives such pictures as they are stored.)
fn turn_of(video: &serde_json::Value) -> Option<f64> {
    video["side_data_list"].as_array()?.iter().find_map(|data| data["rotation"].as_f64())
}

/// The shape of a video's pixels, their width by their height: 1 where the file doesn't say.
fn pixel_shape(video: &serde_json::Value) -> f64 {
    let shape = video["sample_aspect_ratio"].as_str().and_then(|text| rate(&text.replace(':', "/")));
    shape.filter(|shape| (0.1..=10.0).contains(shape)).unwrap_or(1.0)
}

/// Reads what ffprobe says of a video, as JSON.
fn info_from(json: &serde_json::Value) -> Option<Info> {
    let streams = json["streams"].as_array()?;
    let video =
        streams.iter().find(|stream| stream["codec_type"] == "video" && stream["disposition"]["attached_pic"] != 1)?;
    let width = u32::try_from(video["width"].as_u64()?).ok()?;
    let height = u32::try_from(video["height"].as_u64()?).ok()?;
    let stored = (width, height);
    // Square pixels: as many rows, of as many as show the picture's shape.
    let shape = pixel_shape(video);
    let width = if shape == 1.0 { width } else { ((f64::from(width) * shape / 2.0).round() as u32).max(1) * 2 };
    let turn = turn_of(video);
    let on_its_side = turn.is_some_and(|by| (by.rem_euclid(180.0) - 90.0).abs() < 1.0);
    let (width, height) = if on_its_side { (height, width) } else { (width, height) };
    let fps = video["avg_frame_rate"]
        .as_str()
        .and_then(rate)
        .or_else(|| video["r_frame_rate"].as_str().and_then(rate))
        .unwrap_or(30.0)
        .clamp(1.0, 60.0);
    let duration = json["format"]["duration"].as_str().and_then(|text| text.parse::<f64>().ok());
    let pictures = stream_length(video).or(duration);
    let audio = streams.iter().find(|stream| stream["codec_type"] == "audio");
    let sound = audio.is_some();
    let sound_length = audio.and_then(|audio| stream_length(audio).or(duration));
    let colours = colours_of(video);
    let unnamed_hd = names_no_standard(video["color_space"].as_str().unwrap_or("unknown"))
        && Matrix::unnamed(lines_of(video)) == Matrix::Bt709;
    let planar_420 = matches!(video["pix_fmt"].as_str(), Some("yuv420p" | "yuvj420p"));
    let deep = video["pix_fmt"].as_str().is_some_and(more_than_8_bits);
    let codec = Codec::named(video["codec_name"].as_str().unwrap_or(""));
    let interlaced = matches!(video["field_order"].as_str(), Some("tt" | "bb" | "tb" | "bt"));
    let start = json["format"]["start_time"]
        .as_str()
        .and_then(|text| text.parse::<f64>().ok())
        .filter(|start| start.is_finite())
        .unwrap_or(0.0);
    (width > 0 && height > 0).then_some(Info {
        width,
        height,
        stored,
        turned: turn.is_some(),
        fps,
        duration,
        pictures,
        sound_length,
        sound,
        colours,
        planar_420,
        deep,
        codec,
        interlaced,
        start,
        unnamed_hd,
        names_no_keys: json["format"]["format_name"].as_str().is_some_and(names_no_keys),
        keeps_no_times: json["format"]["format_name"] == "avi" && matches!(codec, Codec::H264 | Codec::Hevc),
        later_passes_lack_a_start: json["format"]["format_name"] == "mpegts",
        pictures_length_unsaid: sound && stream_length(video).is_none(),
    })
}

/// Whether files of this kind, as FFmpeg names it, say nowhere where their key pictures are: transport
/// streams (.ts, .m2ts, .mts), MPEG's own files (.mpg, .vob) and Windows' recordings (.wtv).
fn names_no_keys(kind: &str) -> bool {
    matches!(kind, "mpegts" | "mpeg" | "wtv")
}

/// The largest picture FFmpeg may unpack: a little more than the largest video there is (15,360 by
/// 8,640). FFmpeg goes by what a file holds and not by its name, so a picture of any size named as a
/// video would be unpacked whole, and several at once.
const MOST_PIXELS: [&str; 2] = ["-max_pixels", "134217728"];

/// FFmpeg or ffprobe, as the app starts each of them: told the largest picture it may unpack
/// ([`MOST_PIXELS`], which counts for the first file named after it), and without a console window.
/// SoftPresenter is a window program on Windows, and a console program it starts would otherwise
/// open a black window of its own on the operator's screen, every time a video plays.
fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
    let mut command = Command::new(program);
    command.args(MOST_PIXELS);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Who wrote a line of FFmpeg's (`h264 @ 0000020a5c4e8a40`, from `[h264 @ 0000020a5c4e8a40] …`)
/// and what it said.
fn speaker(line: &str) -> (Option<&str>, &str) {
    let line = line.trim();
    if let Some(rest) = line.strip_prefix('[')
        && let Some((who, said)) = rest.split_once("] ")
        && who.contains(" @ ")
    {
        return (Some(who), said.trim());
    }
    (None, line)
}

/// Whether a line FFmpeg wrote (at `-loglevel error`) says it went on decoding a video without
/// the graphics chip, and why. FFmpeg 9.0.2 writes "Failed setup for format d3d11: hwaccel
/// initialisation returned error." (`libavcodec/decode.c`) when the chip's decoder can't take
/// the video, and goes on with its own decoder in the same program; the chip decoder's own
/// reason, when it gave one at that level ("Failed to create D3D11VA video decoder"), is the
/// line before, written by the same decoder. Each part is cut to 160 letters.
fn fell_back_to_processor(previous: &str, line: &str) -> Option<String> {
    let (who, said) = speaker(line);
    if !said.contains("Failed setup for format") {
        return None;
    }
    let cut = |text: &str| text.chars().take(160).collect::<String>();
    match speaker(previous) {
        (Some(before), why) if Some(before) == who && !why.is_empty() => Some(format!("{}; {}", cut(why), cut(said))),
        _ => Some(cut(said)),
    }
}

/// Whether a line FFmpeg wrote says its `av1` decoder can't decode a video. That decoder works only
/// through the graphics chip's: where the chip can't take the video, or isn't asked, it never goes
/// on by itself as other codecs' do, but says this of every picture and gives none
/// (`libavcodec/av1dec.c`). FFmpeg takes it only when asked for the chip (`-hwaccel`), or where it
/// has no other: ours has dav1d, which it takes when the chip isn't asked for.
fn av1_needs_a_chip(line: &str) -> bool {
    line.contains("doesn't support hardware accelerated AV1 decoding")
}

/// What FFmpeg has said since a run's last picture came, to tell one that gives no more: a video
/// its decoder can't decode has it write errors for every picture, and go on through the file as
/// fast as it can read it, round and round where it loops by itself (`-stream_loop`), and never
/// stop. A video damaged in the middle says as much, for as long as the damage takes to read, and
/// its pictures come after it: once a video has given one, only the chip's decoder is given up.
#[derive(Default)]
struct Fruitless {
    lines: u32,
    /// The first of the lines, and the last.
    since: Option<(Instant, Instant)>,
}

impl Fruitless {
    /// This many lines at least.
    const LINES: u32 = 30;
    /// Lines this far apart aren't FFmpeg running on: they are counted from none again (one that
    /// is paused, say, waits to hand its pictures on, and says nothing meanwhile).
    const APART: Duration = Duration::from_millis(500);
    /// For this long with the graphics chip's decoder, which only costs a start of FFmpeg without
    /// it; and with FFmpeg's own, after which the video doesn't play.
    const ON_CHIP: Duration = Duration::from_secs(1);
    const ON_PROCESSOR: Duration = Duration::from_secs(5);

    /// What a run's lines are counted by; none for a run whose pictures a decoder of the
    /// computer's own decodes (`own`). There FFmpeg only takes the video's pictures out of the
    /// file, still coded, and what it says of them is not what the decoder makes of them: that
    /// decoder says itself when it can't go on (see `ffmpeg::chip`).
    fn of_a_run(own: bool) -> Option<Arc<Mutex<Fruitless>>> {
        (!own).then(Arc::default)
    }

    /// How long a run that only writes errors goes on, with the graphics chip's decoder or FFmpeg's
    /// own, in a video that `played`: that has given a picture, in this run or one before. `None`:
    /// to the file's end, where FFmpeg stops by itself. A run FFmpeg takes round by itself has no
    /// such end, so there only its own pictures count: it began at the file's start.
    fn most(on_chip: bool, played: bool) -> Option<Duration> {
        if on_chip { Some(Self::ON_CHIP) } else { (!played).then_some(Self::ON_PROCESSOR) }
    }

    /// A picture came.
    fn picture(&mut self) {
        *self = Self::default();
    }

    /// FFmpeg wrote a line at `now`: whether to give the run up, after `most` of them.
    fn line(&mut self, line: &str, now: Instant, most: Option<Duration>) -> bool {
        let first = match self.since {
            Some((first, last)) if now.saturating_duration_since(last) < Self::APART => first,
            _ => {
                self.lines = 0;
                now
            }
        };
        self.since = Some((first, now));
        self.lines = self.lines.saturating_add(1);
        let lasted = now.saturating_duration_since(first);
        av1_needs_a_chip(line) || (self.lines >= Self::LINES && most.is_some_and(|most| lasted >= most))
    }
}

/// Whether a run that stopped after giving pictures stopped in the middle of the video, a second or
/// more before the end meant (`end`), its last picture at `at`.
fn stopped_in_the_middle(at: f64, end: Option<f64>) -> bool {
    end.is_some_and(|end| at < end - 1.0)
}

/// Whether a run whose pictures stopped at `at` stopped part way: before the video's pictures end
/// (`end`), or, in a run taken round (`round`: the length of a pass), part way through a pass. There
/// `at` counts on through the passes, and one just past a pass's end is at that end: a file's
/// lengths aren't exact, and FFmpeg can't take every file round.
fn stopped_part_way(at: f64, end: Option<f64>, round: Option<f64>) -> bool {
    let Some(length) = round else { return stopped_in_the_middle(at, end) };
    let into = at % length;
    (at < length || into >= 1.0) && stopped_in_the_middle(into, Some(length))
}

/// How long before their end a video's pictures are sure to have one still to give: its last two
/// pictures' time. (FFmpeg gives one picture from there, or none from part way into the last.)
fn last_pictures(fps: f64) -> f64 {
    (2.0 / fps.max(1.0)).max(0.05)
}

/// Where a video that doesn't loop is started when it is asked to go to `from`: there, or at the
/// last pictures before its `end` point or its `pictures`' own end, whichever comes first, so that
/// one sought past them stands on its last picture and has played to its end. A file is often a
/// little longer than its pictures, as its sound is.
fn within_its_pictures(from: f64, start_point: f64, end: Option<f64>, pictures: Option<f64>, fps: f64) -> f64 {
    let end = end.into_iter().chain(pictures).reduce(f64::min);
    end.map_or(from, |end| from.min((end - last_pictures(fps)).max(start_point)))
}

/// Whether a run from `from` begins at the end of its video's pictures, where the file says how long
/// they are.
fn begins_at_their_end(from: f64, pictures: Option<f64>, fps: f64) -> bool {
    pictures.is_some_and(|length| from > length - 2.0 * last_pictures(fps))
}

/// Whether a run that gave no picture, begun later than its video's start (`later`), is the video at
/// its end: it began past the last picture, or in one that stands for the rest of the video, as in a
/// screen recording. FFmpeg, saying `said`, named nothing wrong, and the video has given pictures
/// before; at the end of its pictures (`near_end`) one of the two is enough, as its last ones may be
/// damaged. A run from the video's start (its start point) that gives none is a video that can't play.
fn is_at_its_end(later: bool, near_end: bool, gave_before: bool, said: &str) -> bool {
    let nothing_wrong = named_nothing_wrong(said);
    later && if near_end { nothing_wrong || gave_before } else { nothing_wrong && gave_before }
}

/// Whether FFmpeg, in a run that gave no picture, named nothing wrong (`said`, its first line): that
/// nothing was there to write is no fault of the video's.
fn named_nothing_wrong(said: &str) -> bool {
    said.is_empty() || said.contains("Nothing was written into output file")
}

/// Linux's chip decoder a run asked for (`hardware`) that FFmpeg went on without, and why
/// (`fallback`, see [`fell_back_to_processor`]): the runs after ask for none (see
/// `Direct::leave_declined_chip`). Other systems' decoders are kept.
fn declined_chip(hardware: Option<&'static str>, fallback: Option<String>) -> Option<(&'static str, String)> {
    let decoder = hardware.filter(|decoder| linux_decoder::DECODERS.contains(decoder))?;
    fallback.map(|why| (decoder, why))
}

/// What the log says of how a video was decoded, a moment after its first picture came with the
/// graphics chip's decoder asked for: on the processor, as FFmpeg has no decoder on the chip for
/// its codec through `decoder`; on the processor, as FFmpeg said it went on without the chip
/// (`fallback`, why); or neither. FFmpeg says nothing when it decodes on the processor a video
/// whose decoder doesn't offer the chip's format for that video (`get_format` in
/// `fftools/ffmpeg_dec.c` then takes the first of its own), so the last says what was asked and
/// what FFmpeg reported, not that the chip decoded it.
fn decoding_words(name: &str, decoder: &str, codec: Codec, fallback: Option<&str>) -> String {
    match (codec.on_chip(decoder), fallback) {
        (Some(false), _) => {
            let named = if codec == Codec::Other { String::new() } else { format!(" ({})", codec.name()) };
            format!("{name} is decoded on the processor: FFmpeg has no {decoder} decoder for its codec{named}")
        }
        (_, Some(why)) => format!(
            "{name} is decoded on the processor: FFmpeg couldn't use the graphics chip ({decoder}) for it and said: \
             {why}"
        ),
        (_, None) => format!(
            "{name}: decoding was asked of the graphics chip ({decoder}), and FFmpeg reported no fallback to the \
             processor"
        ),
    }
}

/// What a video is: its size, frame rate, length and whether it has sound. Runs ffprobe every
/// time: [`probe_remembered`] asks it once for a file that hasn't changed.
fn probe(path: &Path) -> Result<Info, NotRead> {
    let ffprobe = tool("ffprobe").ok_or_else(|| no_ffmpeg(path))?;
    let mut command = quiet(ffprobe);
    command.args(["-v", "error", "-print_format", "json", "-show_streams", "-show_format"]);
    let out = run_about(command.arg(path).stdin(Stdio::null()), path)?;
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    let mut info = info_from(&json)
        .ok_or_else(|| refusal(&out, path, format!("{}: not a video SoftPresenter can open.", shown_name(path))))?;
    if info.pictures_length_unsaid
        && std::fs::metadata(path).is_ok_and(|file| file.len() <= READ_FOR_LENGTHS)
        && let Some((pictures, sound)) = read_lengths(path, &json)
    {
        info.pictures = Some(pictures);
        info.sound_length = Some(sound);
        info.duration = info.duration.or(Some(pictures.max(sound)));
        info.pictures_length_unsaid = false;
    }
    Ok(info)
}

/// The largest file read whole for how long its pictures and its sound last, when it doesn't say
/// ([`Info::pictures_length_unsaid`]): 180 MB take ffprobe 0.1 s on a fast disk, and a film that goes
/// round is seldom larger than this. A larger one is started again for each pass.
const READ_FOR_LENGTHS: u64 = 64 * 1024 * 1024;

/// How long a file's pictures and its sound last, each by itself, from the times of all it holds.
fn read_lengths(path: &Path, json: &serde_json::Value) -> Option<(f64, f64)> {
    let out = ANSWERS
        .output(
            quiet(tool("ffprobe")?)
                .args(["-v", "error", "-show_entries", "packet=stream_index,pts_time,duration_time", "-of", "csv=p=0"])
                .arg(path),
        )
        .ok()?;
    let said = String::from_utf8_lossy(&out.stdout);
    let streams = json["streams"].as_array()?;
    let of = |kind: &str| {
        let stream =
            streams.iter().find(|stream| stream["codec_type"] == kind && stream["disposition"]["attached_pic"] != 1)?;
        length_in(&said, stream["index"].as_u64()?)
    };
    Some((of("video")?, of("audio")?))
}

/// How long a stream lasts in what ffprobe says of a file's packets (a line each: its stream, when it is
/// shown or heard, for how long).
fn length_in(said: &str, stream: u64) -> Option<f64> {
    let time = |text: &str| text.parse::<f64>().ok().filter(|time| time.is_finite());
    let (starts, ends) = said
        .lines()
        .filter_map(|line| {
            let mut parts = line.trim().split(',');
            let of = parts.next()?.parse::<u64>().ok()?;
            let at = time(parts.next()?)?;
            (of == stream).then(|| (at, at + parts.next().and_then(time).unwrap_or(0.0)))
        })
        .reduce(|(first, last), (starts, ends)| (first.min(starts), last.max(ends)))?;
    Some(ends - starts).filter(|length| *length > 0.0)
}

/// When the key pictures of a video come (the pictures FFmpeg can start from at once), in
/// seconds into it as its player counts them: those from `from` on, `span` seconds of them.
/// Runs ffprobe over that part of the file and waits for it (0.2 s for six seconds of a 1080p
/// file on a Raspberry Pi 5): never on a thread that draws. Empty when it could not be asked.
pub fn key_pictures(path: &Path, from: f64, span: f64) -> Vec<f64> {
    let Some(ffprobe) = tool("ffprobe") else { return Vec::new() };
    let start = probe_remembered(path).map_or(0.0, |(info, _)| info.start);
    let part = format!("{:.3}%+{:.3}", (from + start).max(0.0), span.max(0.0));
    let out = ANSWERS.output(
        quiet(ffprobe)
            .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time,flags"])
            .args(["-of", "csv=p=0", "-read_intervals", &part])
            .arg(path),
    );
    out.map(|out| key_times(&String::from_utf8_lossy(&out.stdout), start, from)).unwrap_or_default()
}

/// The key pictures' times in what ffprobe says of a file's packets (a line each: the time,
/// then its marks, `K` for a key picture), counted from the file's own `start`, in order; none
/// before `from` (ffprobe begins at the key picture before the place it was asked for).
fn key_times(said: &str, start: f64, from: f64) -> Vec<f64> {
    let mut times: Vec<f64> = said
        .lines()
        .filter_map(|line| {
            let (time, marks) = line.trim().split_once(',')?;
            let time = time.parse::<f64>().ok().filter(|time| time.is_finite())?;
            marks.contains('K').then_some(time - start)
        })
        .filter(|time| *time >= from)
        .collect();
    times.sort_by(f64::total_cmp);
    times.dedup();
    times
}

/// How many files' details are remembered ([`probe_remembered`]): far more than one service
/// shows, at well under a kilobyte each.
const REMEMBERED: usize = 256;

/// What ffprobe said of the videos looked at lately, for as long as the app runs (never
/// written anywhere): a video played again, lined up, its still taken or its length asked by
/// the media bin, starts FFmpeg without starting ffprobe first. Starting ffprobe took 100 to
/// 300 ms on the Windows test PC, every time (and up to 1.8 s at a busy moment).
static PROBED: Memory<Info> = Memory::new(REMEMBERED);

/// Whether the exact FFmpeg binary selected for playback has the scaler fixes.
static PATCHED: Memory<bool> = Memory::new(8);
/// The videos whose Direct3D 11 scaler stopped before its first picture.
static SCALE_FAILED: Memory<bool> = Memory::new(REMEMBERED);

type Sha256Reader = fn(&Path) -> std::io::Result<String>;
static SHA256_READER: OnceLock<Sha256Reader> = OnceLock::new();

/// Installs the app's file hasher so playback can verify the selected FFmpeg executable.
#[cfg(windows)]
pub fn set_ffmpeg_sha256_reader(reader: Sha256Reader) {
    let _ = SHA256_READER.set(reader);
}

fn patched_ffmpeg(path: &Path) -> bool {
    let (Some(expected), Some(read)) = (PATCHED_FFMPEG_SHA256, SHA256_READER.get()) else { return false };
    remembered(&PATCHED, path, Stamp::of(path), SHARED_FOR, |path| {
        read(path).map(|actual| actual == expected).map_err(|error| error.to_string())
    })
    .is_ok_and(|(patched, _)| patched)
}

/// How long one thread waits for the answer another is already asking for about the same file
/// ([`remembered`]) before it asks for itself, as it did before answers were shared: half of
/// what the screens wait for a video's first picture, and far longer than ffprobe has taken.
const SHARED_FOR: Duration = Duration::from_secs(5);

/// A file as it was when it was looked at: its length and when it was last changed. A file
/// written again or replaced since has another, and is looked at again.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stamp {
    len: u64,
    modified: std::time::SystemTime,
}

impl Stamp {
    /// The file's stamp now; `None` when the system can't say (then nothing is remembered).
    fn of(path: &Path) -> Option<Stamp> {
        let meta = std::fs::metadata(path).ok()?;
        Some(Stamp { len: meta.len(), modified: meta.modified().ok()? })
    }
}

/// The last few answers about files, each kept with the file's stamp and its path as given;
/// past `most`, the one used longest ago goes. With them, the files being asked about now.
struct Remembered<V> {
    most: usize,
    kept: VecDeque<(PathBuf, Stamp, V)>,
    /// The files a thread is asking about at this moment, as they were when it began.
    asking: Vec<(PathBuf, Stamp)>,
    /// How many threads are waiting for another's answer at this moment.
    waiting: usize,
}

/// [`Remembered`] answers, shared by the threads that ask: `answered` wakes those waiting for
/// an answer another thread is asking for.
struct Memory<V> {
    held: Mutex<Remembered<V>>,
    answered: Condvar,
}

impl<V> Memory<V> {
    const fn new(most: usize) -> Memory<V> {
        Memory {
            held: Mutex::new(Remembered { most, kept: VecDeque::new(), asking: Vec::new(), waiting: 0 }),
            answered: Condvar::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Remembered<V>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A file a thread is asking about, noted in the memory until this goes: when the answer is
/// kept, when there is none, and when the asking panics. Those waiting for it are woken each
/// time, so none waits for an answer that will never come.
struct Asking<'a, V> {
    memory: &'a Memory<V>,
    path: &'a Path,
    stamp: Stamp,
}

impl<V> Drop for Asking<'_, V> {
    fn drop(&mut self) {
        let mut held = self.memory.lock();
        if let Some(at) = held.asking.iter().position(|(path, stamp)| path == self.path && *stamp == self.stamp) {
            held.asking.swap_remove(at);
        }
        drop(held);
        self.memory.answered.notify_all();
    }
}

/// How an answer about a file was come by ([`remembered`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    /// Asked for now, by this thread.
    Asked,
    /// Another thread was asking about the same file: its answer was waited for and taken.
    Shared,
    /// Kept from an earlier time, the file unchanged since.
    Remembered,
}

impl<V: Clone> Remembered<V> {
    fn is_asked(&self, path: &Path, stamp: Stamp) -> bool {
        self.asking.iter().any(|(asked, as_it_was)| asked == path && *as_it_was == stamp)
    }

    /// The answer kept for the file, if it is as it was then; one kept for it as it was before a
    /// change goes.
    fn get(&mut self, path: &Path, stamp: Stamp) -> Option<V> {
        let at = self.kept.iter().position(|(kept, ..)| kept == path)?;
        let entry = self.kept.remove(at)?;
        if entry.1 != stamp {
            return None;
        }
        let value = entry.2.clone();
        self.kept.push_back(entry);
        Some(value)
    }

    fn keep(&mut self, path: PathBuf, stamp: Stamp, value: V) {
        self.kept.retain(|(kept, ..)| *kept != path);
        while self.kept.len() >= self.most.max(1) {
            self.kept.pop_front();
        }
        self.kept.push_back((path, stamp, value));
    }
}

/// What `ask` says of a file, or what it said before of the file as it is now, with how the
/// answer was come by. The stamp is the file's before it is asked, so a file that changes while
/// it is asked is asked again next time. A failed answer isn't kept. Nothing holds the lock
/// while `ask` runs.
///
/// Two threads asking about the same file (as it is now) at once ask once: the second waits
/// for the first's answer and takes it (a video added to the media bin and shown at once: its
/// still's reader and its player both need to know what it is, and each used to start ffprobe).
/// It never waits for longer than its own asking would have had to: if the first has no answer
/// (the file can't be read, or its thread panicked) the second asks for itself and says what
/// it is told, as before, and after `share_for` it stops waiting and asks for itself too.
fn remembered<V: Clone, E>(
    memory: &Memory<V>,
    path: &Path,
    stamp: Option<Stamp>,
    share_for: Duration,
    ask: impl FnOnce(&Path) -> Result<V, E>,
) -> Result<(V, Answer), E> {
    let Some(stamp) = stamp else { return ask(path).map(|value| (value, Answer::Asked)) };
    let waiting_since = Instant::now();
    let mut how = Answer::Remembered;
    let mut held = memory.lock();
    let noted = loop {
        if let Some(value) = held.get(path, stamp) {
            return Ok((value, how));
        }
        if !held.is_asked(path, stamp) {
            // Nobody is asking (any more): this thread does, and others wait for it.
            held.asking.push((path.to_owned(), stamp));
            break true;
        }
        let left = share_for.saturating_sub(waiting_since.elapsed());
        if left.is_zero() {
            // The other is taking too long: asked here as well, with nothing noted (its note
            // stays until it is done).
            break false;
        }
        how = Answer::Shared;
        held.waiting += 1;
        held = memory.answered.wait_timeout(held, left).unwrap_or_else(PoisonError::into_inner).0;
        held.waiting -= 1;
    };
    drop(held);
    let asking = noted.then(|| Asking { memory, path, stamp });
    let value = ask(path)?;
    memory.lock().keep(path.to_owned(), stamp, value.clone());
    // Its note goes, which wakes those waiting for it; an answer that was asked for beside
    // another's asking wakes them too, as it is theirs as well.
    match asking {
        Some(asking) => drop(asking),
        None => memory.answered.notify_all(),
    }
    Ok((value, Answer::Asked))
}

/// What a video is, as [`probe`] says, asked of ffprobe only the first time for a file that
/// hasn't changed since (its length and its time of change the same), and only once by threads
/// that ask at the same moment; with it, how the answer was come by.
pub fn probe_remembered(path: &Path) -> Result<(Info, Answer), NotRead> {
    remembered(&PROBED, path, Stamp::of(path), SHARED_FOR, probe)
}

/// What the log's line about a video opened adds to how long FFmpeg took to say what it is.
fn answer_words(how: Answer) -> &'static str {
    match how {
        Answer::Asked => "",
        Answer::Shared => " (asked once, with another reader of the file)",
        Answer::Remembered => " (remembered)",
    }
}

/// A start less than this many seconds in isn't looked for in the file: it is read from its very
/// start, and what comes before is dropped. For a video with B-pictures in a file that keeps no times of
/// its own for them (AVI, FLV) FFmpeg looks 3/23 s before the place asked for. Before the first picture
/// it finds nothing, says so only in a warning, and reads on from further in: the pictures began at the
/// next keyframe, or there were none.
const NEAR_THE_START: f64 = 0.25;

/// Whether FFmpeg is to look for this place in the file (see [`NEAR_THE_START`]).
fn is_looked_for(from: f64) -> bool {
    from >= NEAR_THE_START
}

/// From where a file is read for its pictures from `from` on; what comes before `from` is dropped.
///
/// In most files FFmpeg goes to the key picture before the place asked for by itself. In those that
/// [name none](Info::names_no_keys) it goes to the place, and gives pictures from the NEXT key picture
/// on: up to 10 s too late in a recording. So the one before is looked for here, which reads that part
/// of the file: never on a thread that draws.
fn read_from(path: &Path, info: &Info, from: f64) -> f64 {
    if !is_looked_for(from) {
        return 0.0;
    }
    if !info.names_no_keys {
        return from;
    }
    let stamp = Stamp::of(path);
    // (Nearer the start than is looked through, the film's first picture is one.)
    if from > FARTHEST_KEY && stamp.is_some_and(|stamp| KEYLESS.lock().get(path, stamp).is_some()) {
        return from;
    }
    // (Most have one every second or two; what is read again costs little.)
    for back in [3.0, 12.0, FARTHEST_KEY] {
        if from <= back {
            return 0.0;
        }
        match last_key(path, info.start, from, back) {
            Some(Some(key)) => {
                // (A little before it: sound and pictures of one moment lie apart in the file.)
                let before = key - 0.5;
                return if is_looked_for(before) { before } else { 0.0 };
            }
            Some(None) => {}
            None => return from,
        }
    }
    if let Some(stamp) = stamp {
        KEYLESS.lock().keep(path.to_owned(), stamp, ());
    }
    from
}

/// How far back [`read_from`] looks for a key picture, in seconds.
const FARTHEST_KEY: f64 = 40.0;

/// The files in which [`read_from`] found no key picture that far back (some encoders renew the picture bit by
/// bit and mark none): not looked through again, up to 100 MB of a recording at every start and jump.
static KEYLESS: Memory<()> = Memory::new(REMEMBERED);

/// When the last key picture up to `from` comes, of those in the `back` seconds before it, if there is
/// one; `None` when the file could not be asked.
fn last_key(path: &Path, start: f64, from: f64, back: f64) -> Option<Option<f64>> {
    let part = format!("{:.3}%{:.3}", from - back + start, from + start);
    let out = ANSWERS
        .output(
            quiet(tool("ffprobe")?)
                .args(["-v", "error", "-select_streams", "v:0", "-show_entries", "packet=pts_time,dts_time,flags"])
                .args(["-of", "csv=p=0", "-read_intervals", &part])
                .arg(path),
        )
        .ok()
        .filter(|out| out.status.success())?;
    Some(last_key_in(&String::from_utf8_lossy(&out.stdout), start, from))
}

/// The last key picture up to `from` in what ffprobe says of a file's packets (a line each: when it is
/// shown, when it is decoded, its marks).
fn last_key_in(said: &str, start: f64, from: f64) -> Option<f64> {
    // (MPEG's own files may leave out when it is shown: some pictures after it is decoded.)
    const SHOWN_AFTER: f64 = 0.1;
    let time = |text: &str| text.parse::<f64>().ok().filter(|time| time.is_finite());
    said.lines()
        .filter_map(|line| {
            let mut parts = line.trim().split(',');
            let (shown, decoded, marks) = (parts.next()?, parts.next()?, parts.next()?);
            let at = time(shown).or_else(|| Some(time(decoded)? + SHOWN_AFTER))?;
            marks.contains('K').then_some(at - start)
        })
        .filter(|at| *at <= from)
        .max_by(f64::total_cmp)
}

/// The arguments every FFmpeg program for a file starts with: errors only, where to start (`read`:
/// from where the file is read for that, see [`read_from`]),
/// whether FFmpeg goes round and round by itself (`goes_round`; a video's run does only from its
/// very start, see [`Info::loops_itself_from`]), and the file.
///
/// From the file's very start it is asked with no `-ss`: see [`NEAR_THE_START`], and in Matroska and
/// WebM the first packet of AAC or Opus sound has a time before 0 (the encoder's priming, which the
/// decoder skips), and `-ss 0` drops that whole packet, so the sound came 20 to 23 ms ahead of its
/// pictures.
fn input(command: &mut Command, path: &Path, (from, read): (f64, f64), goes_round: bool) {
    command.args(["-nostdin", "-hide_banner", "-loglevel", "error"]);
    if goes_round {
        command.args(["-stream_loop", "-1"]);
    }
    if read > 0.0 {
        command.args(["-ss", &format!("{read:.3}")]);
    }
    #[cfg(test)]
    if path.file_name().is_some_and(|name| name.to_string_lossy().contains(tests::ON_A_SLOW_DISK)) {
        command.arg("-re");
        // The app's own number above 1080p there: with as many as r1 has processors, the films' sixteen
        // reference pictures need more surfaces than NVIDIA's decoder has (32), and it refuses them.
        if cfg!(target_os = "linux") {
            command.args(["-threads", "4"]);
        }
    }
    command.arg("-i").arg(path).stdin(Stdio::null());
    // (After the file it is said of what comes out.)
    if from > read {
        command.args(["-ss", &format!("{:.3}", from - read)]);
    }
}

fn picture_input(
    ffmpeg: &Path,
    path: &Path,
    ((from, read), goes_round): ((f64, f64), bool),
    info: &Info,
    hardware: Option<&str>,
    light: Light,
) -> Command {
    let mut pictures = quiet(ffmpeg);
    if let Some(decoder) = hardware {
        pictures.args(hwaccel_args(decoder));
    }
    pictures.args(light.arguments());
    // Up to 1080p, two decoding threads keep up and hold far less memory than FFmpeg's own
    // choice (a 1080p VP9 video: about 190 MB, against about 270 MB). Larger, on Linux, a few,
    // more for a run that jumps in part way (see [`threads_above_1080`]); elsewhere FFmpeg's
    // choice, which larger videos need to keep up.
    let threads = if info.stored.1 <= MAX_H { Some(2) } else { threads_above_1080(hardware, from > 0.0) };
    if let Some(threads) = threads {
        pictures.args(["-threads", &threads.to_string()]);
    }
    if info.codec == Codec::Av1 && no_av1_aid() {
        pictures.args(["-c:v", "av1"]);
    }
    input(&mut pictures, path, (from, read), goes_round);
    pictures
}

/// FFmpeg asked to decode a file's sound from `from` seconds (going round and round by itself
/// with `goes_round`), for `limit` seconds at most: stereo 32-bit floats at `rate` samples a
/// second, to its output. The video player's sound and the audio player's tracks are both
/// decoded this way.
fn sound_command(ffmpeg: &Path, path: &Path, from: f64, goes_round: bool, rate: u32, limit: Option<f64>) -> Command {
    let mut command = quiet(ffmpeg);
    // (Sound has no key pictures to begin at.)
    let read = if is_looked_for(from) { from } else { 0.0 };
    input(&mut command, path, (from, read), goes_round);
    if let Some(limit) = limit {
        command.args(["-t", &format!("{limit:.6}")]);
    }
    command
        .args(["-vn", "-sn", "-ac", &CHANNELS.to_string(), "-ar", &rate.to_string(), "-f", "f32le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    command
}

/// A file's sound as FFmpeg decodes it: stereo 32-bit floats, read off its output a piece at a
/// time, whole frames only.
pub struct SoundReader {
    out: Box<dyn Read + Send>,
    bytes: Box<[u8]>,
    carry: Vec<u8>,
}

/// The bytes of one stereo frame of 32-bit floats.
const FRAME_BYTES: usize = 4 * CHANNELS as usize;

impl SoundReader {
    fn new(out: impl Read + Send + 'static) -> SoundReader {
        SoundReader { out: Box::new(out), bytes: vec![0u8; 16384].into_boxed_slice(), carry: Vec::new() }
    }

    /// Reads what FFmpeg has decoded next onto the end of `samples`, left and right side by
    /// side: how many samples were added, 0 once its sound has all been read. Waits for FFmpeg.
    pub fn read(&mut self, samples: &mut Vec<f32>) -> std::io::Result<usize> {
        loop {
            let read = self.out.read(&mut self.bytes)?;
            if read == 0 {
                return Ok(0);
            }
            self.carry.extend_from_slice(&self.bytes[..read]);
            let whole = self.carry.len() / FRAME_BYTES * FRAME_BYTES;
            if whole == 0 {
                continue;
            }
            let before = samples.len();
            samples.extend(self.carry[..whole].as_chunks::<4>().0.iter().map(|four| f32::from_le_bytes(*four)));
            self.carry.drain(..whole);
            return Ok(samples.len() - before);
        }
    }
}

/// Starts FFmpeg decoding a file's sound from `from` seconds, stereo at `rate`: the program,
/// to end when the sound is no longer wanted (which ends a read waiting on it), and its sound.
pub fn decode_sound(path: &Path, from: f64, rate: u32) -> Result<(Child, SoundReader), String> {
    let ffmpeg = tool("ffmpeg").ok_or_else(|| "FFmpeg isn't on this computer.".to_owned())?;
    let mut child = sound_command(&ffmpeg, path, from.max(0.0), false, rate, None)
        .spawn()
        .map_err(|e| format!("FFmpeg could not be started: {e}"))?;
    let out = child.stdout.take().ok_or_else(|| "FFmpeg could not be started.".to_owned())?;
    Ok((child, SoundReader::new(out)))
}

/// Whether FFmpeg gives the first of a file's sound.
#[cfg(target_os = "macos")]
pub fn sound_decodes(path: &Path) -> bool {
    let Ok((mut child, mut sound)) = decode_sound(path, 0.0, 48_000) else { return false };
    let came = sound.read(&mut Vec::new()).is_ok_and(|some| some > 0);
    let _ = child.kill();
    let _ = child.wait();
    came
}

/// What FFmpeg says a sound file is.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundInfo {
    /// Seconds, when known.
    pub duration: Option<f64>,
    /// FFmpeg's name for how the sound is coded ("alac", "opus", "wmav2"…).
    pub codec: String,
    pub channels: u32,
    pub rate: u32,
}

/// Why FFmpeg can't play a sound file.
#[derive(Clone, Debug, PartialEq)]
pub enum SoundProblem {
    /// FFmpeg isn't on this computer.
    NoFfmpeg,
    /// It is locked to the shop it came from (Apple Music and the iTunes Store's FairPlay).
    Protected,
    /// It has no sound in it (a video with none, say).
    NoSound,
    /// FFmpeg can't read it: what FFmpeg says, or how it fell short.
    Unreadable(String),
}

/// What FFmpeg (its `ffprobe`) says a sound file is, or why it can't be played.
pub fn sound_info(path: &Path) -> Result<SoundInfo, SoundProblem> {
    let ffprobe = tool("ffprobe").ok_or(SoundProblem::NoFfmpeg)?;
    let out = ANSWERS
        .output(
            quiet(ffprobe).args(["-v", "error", "-print_format", "json", "-show_streams", "-show_format"]).arg(path),
        )
        .map_err(|e| SoundProblem::Unreadable(format!("FFmpeg could not be started ({e})")))?;
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    // What it said, less the file's name it begins with.
    let said = String::from_utf8_lossy(&out.stderr);
    let said = said.lines().rev().map(str::trim).find(|line| !line.is_empty()).unwrap_or("");
    let said = said.rsplit(": ").next().unwrap_or(said).to_owned();
    sound_info_from(&json, &said)
}

/// Reads what ffprobe says of a sound file, as JSON, and the last thing it said wrong.
fn sound_info_from(json: &serde_json::Value, said: &str) -> Result<SoundInfo, SoundProblem> {
    let streams = json["streams"].as_array().map(Vec::as_slice).unwrap_or_default();
    // Sound locked to its shop: Apple's FairPlay ("drms"; "drmi" for a video's), or common
    // encryption's ("enca").
    let locked = ["drms", "drmi", "enca", "drmz"];
    if streams.iter().any(|stream| stream["codec_tag_string"].as_str().is_some_and(|tag| locked.contains(&tag))) {
        return Err(SoundProblem::Protected);
    }
    let Some(sound) = streams.iter().find(|stream| stream["codec_type"] == "audio") else {
        return Err(if streams.is_empty() {
            SoundProblem::Unreadable(if said.is_empty() {
                "not a kind of file FFmpeg knows".to_owned()
            } else {
                said.to_owned()
            })
        } else {
            SoundProblem::NoSound
        });
    };
    let codec = sound["codec_name"].as_str().unwrap_or("").to_owned();
    if codec.is_empty() || codec == "none" {
        let tag = sound["codec_tag_string"].as_str().unwrap_or("?");
        return Err(SoundProblem::Unreadable(format!("FFmpeg has no decoder for its sound ({tag})")));
    }
    let seconds = |value: &serde_json::Value| value.as_str().and_then(|text| text.parse::<f64>().ok());
    let duration = seconds(&sound["duration"])
        .or_else(|| seconds(&json["format"]["duration"]))
        .filter(|s| s.is_finite() && *s > 0.0);
    let number = |value: &serde_json::Value| {
        value.as_u64().or_else(|| value.as_str().and_then(|text| text.parse().ok())).unwrap_or(0) as u32
    };
    Ok(SoundInfo { duration, codec, channels: number(&sound["channels"]), rate: number(&sound["sample_rate"]) })
}

/// The size pictures are asked for in: within a box, keeping the shape, with even sides as
/// the pixel formats need.
fn fitted(info: &Info, max_w: u32, max_h: u32) -> (u32, u32) {
    let (w, h) = (f64::from(info.width), f64::from(info.height));
    let scale = (f64::from(max_w) / w).min(f64::from(max_h) / h).min(1.0);
    let even = |side: f64| ((side.round() as u32).max(2)) & !1;
    (even(w * scale), even(h * scale))
}

/// A still from a video, about `at` seconds in (sooner in a short video), no larger than
/// `max_side` on its longer side.
pub fn still(path: &Path, max_side: u32, at: f64) -> Result<Frame, NotRead> {
    still_with(path, max_side, at, HARDWARE)
}

/// [`still`], asking FFmpeg to decode with `hardware` first.
fn still_with(path: &Path, max_side: u32, at: f64, hardware: Option<&'static str>) -> Result<Frame, NotRead> {
    let (info, _) = probe_remembered(path)?;
    let ffmpeg = tool("ffmpeg").ok_or_else(|| no_ffmpeg(path))?;
    let (w, h) = fitted(&info, max_side, max_side);
    let at = info.duration.map_or(0.0, |length| at.min(length * 0.5));
    // As for playing: the graphics chip's decoder where the codec allows (and FFmpeg's own
    // decoder where it doesn't). One that can't be set up gets nothing, and this picture is asked
    // for again without it, which for AV1 needs an FFmpeg with dav1d (ours has it).
    let (hardware, _) = decoder_for(hardware, &info, true);
    let read = read_from(path, &info, at);
    let made = |hardware: Option<&str>| {
        let mut command = quiet(&ffmpeg);
        if let Some(decoder) = hardware {
            // Stopped at its first error: one that can't decode the video would have FFmpeg read
            // the file to its end first.
            command.arg("-xerror").args(hwaccel_args(decoder));
        }
        input(&mut command, path, (at, read), false);
        command
            .args(["-frames:v", "1", "-an", "-sn", "-vf", &format!("scale={w}:{h},setsar=1")])
            .args(["-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"]);
        run_about(&mut command, path)
    };
    let wanted = (w as usize) * (h as usize) * 4;
    let mut out = made(hardware);
    if hardware.is_some() && !out.as_ref().is_ok_and(|out| out.stdout.len() == wanted) {
        out = made(None);
    }
    let out = out?;
    if out.stdout.len() != wanted {
        let no = format!("{}: FFmpeg could not read a picture from this video.", shown_name(path));
        return Err(refusal(&out, path, no));
    }
    Ok(Frame { width: w, height: h, rgba: out.stdout })
}

/// The FFmpegs (and ffprobes) run for an answer: what a file is, a still of it, whether it plays and how
/// fast. A player's own end with it.
static ANSWERS: Answers = Answers::new();

/// Ends the FFmpegs run for an answer, and starts no more: as the app quits, so that none outlives it.
/// Waits for none of them. Whoever waits for one of their answers is told that there is none.
pub fn end_answers() {
    ANSWERS.end();
}

/// See [`ANSWERS`].
struct Answers {
    /// `None` once the app quits.
    running: Mutex<Option<Vec<(u64, Child)>>>,
    started: AtomicU64,
}

impl Answers {
    const fn new() -> Answers {
        Answers { running: Mutex::new(Some(Vec::new())), started: AtomicU64::new(0) }
    }

    fn running(&self) -> std::sync::MutexGuard<'_, Option<Vec<(u64, Child)>>> {
        self.running.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Starts one, its output and errors to be read; an error once the app quits.
    fn start(&self, command: &mut Command) -> std::io::Result<Running<'_>> {
        if self.running().is_none() {
            return Err(quitting());
        }
        // (Not started under the lock: that can take seconds, and quitting waits for the lock.)
        let mut child = command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
        let (out, err) = (child.stdout.take(), child.stderr.take());
        let id = self.started.fetch_add(1, Ordering::Relaxed);
        match &mut *self.running() {
            Some(running) => running.push((id, child)),
            None => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(quitting());
            }
        }
        Ok(Running { of: self, id, out, err })
    }

    /// Runs one and gives all it writes, as [`Command::output`]; an error if it is ended meanwhile, or
    /// the app quits.
    fn output(&self, command: &mut Command) -> std::io::Result<Output> {
        let mut run = self.start(command)?;
        let (out, err) = (run.out.take(), run.err.take());
        // (Both at once: FFmpeg stands still while either is full.)
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        std::thread::scope(|scope| {
            // (No thread for it, as when memory is short, is an error and no panic. What it had to read is
            // closed then, and so is `out`.)
            let said = &mut stderr;
            let err = err.map(|mut err| {
                std::thread::Builder::new().spawn_scoped(scope, move || err.read_to_end(said).map(drop))
            });
            err.transpose()?;
            out.map_or(Ok(0), |mut out| out.read_to_end(&mut stdout))
        })?;
        // (Waited for only once it is out of the list: what is in it can always be ended.)
        let status = run.off_the_list().ok_or_else(quitting)?.wait()?;
        Ok(Output { status, stdout, stderr })
    }

    fn end(&self) {
        let running = self.running().take();
        for (_, mut child) in running.into_iter().flatten() {
            let _ = child.kill();
        }
    }
}

fn quitting() -> std::io::Error {
    std::io::Error::other("the app is quitting")
}

/// One of [`Answers`]: ended, and waited for, when it is let go.
struct Running<'a> {
    of: &'a Answers,
    id: u64,
    out: Option<std::process::ChildStdout>,
    err: Option<std::process::ChildStderr>,
}

impl Running<'_> {
    fn off_the_list(&self) -> Option<Child> {
        let mut running = self.of.running();
        let running = running.as_mut()?;
        let at = running.iter().position(|(id, _)| *id == self.id)?;
        Some(running.swap_remove(at).1)
    }

    /// How it ended, if it has by itself; an error if the app quits.
    fn try_wait(&self) -> std::io::Result<Option<std::process::ExitStatus>> {
        let mut running = self.of.running();
        let child = running.iter_mut().flatten().find(|(id, _)| *id == self.id);
        child.ok_or_else(quitting)?.1.try_wait()
    }
}

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if let Some(mut child) = self.off_the_list() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// The time a run of the video has played for: started by the first sound played, which waits
/// for the run's first picture (see [`sound_may_start`]), or, with no sound, by the first
/// picture ready; stopped while paused. The sound and the pictures both go by it, so its zero
/// is the same instant for both. Played on after a pause it goes on as it started: with the first
/// sample the output takes, at that sample's place. (The output takes its sound a block at a time:
/// going on at once, the clock was up to a block off the sound after each pause, one way or the
/// other, and that added up from pause to pause.)
///
/// It doesn't wait for the sound for ever, as nobody takes any while the system opens another
/// output, which can take seconds: after [`PLAYS_ON_WITHIN`], or [`STARTS_WITHIN`] at its start, it
/// goes by itself, and the sound joins it where it is by then ([`Clock::meet`]).
#[derive(Default)]
struct Clock {
    state: Mutex<ClockState>,
    /// The sound is to say its place with its next sample ([`Clock::meet`]): the clock was played
    /// on and waits for it, or went by itself meanwhile.
    asks: AtomicBool,
    /// The run's first picture is out, put where the screens take it ([`Clock::picture_is_out`]).
    has_picture: AtomicBool,
    /// Where the sound card's delay is known (a Room box): how far the clock was past the sound
    /// handed to the card as the card took each block of it, smoothed, in microseconds, with
    /// `handed_known` set once it has been (see [`SoundSource::note_block`]).
    handed_behind: std::sync::atomic::AtomicI64,
    handed_known: AtomicBool,
}

#[derive(Default)]
struct ClockState {
    started: Option<Instant>,
    paused: bool,
    /// Since when it stands: paused, or played on and waiting for the sound.
    paused_at: Option<Instant>,
    paused_for: Duration,
    /// Sound that has begun is played by it, until the source of it ends.
    has_sound: bool,
    /// Since when it waits for the sound, to go on or to start.
    waits_since: Option<Instant>,
    /// It waited long enough and went by itself; the sound hasn't joined it yet.
    alone: bool,
}

/// How long a video played on after a pause waits for its sound at most (see [`Clock`]): far
/// longer than an output's blocks last, and too short to be taken for a Play that did nothing.
const PLAYS_ON_WITHIN: Duration = Duration::from_millis(250);

impl ClockState {
    fn start(&mut self) {
        if self.started.is_none() {
            self.waits_since = None;
            let now = crate::sound::now();
            self.started = Some(now);
            if self.paused {
                self.paused_at = Some(now);
            }
        }
    }

    fn elapsed(&self) -> Option<Duration> {
        let now = self.paused_at.unwrap_or_else(crate::sound::now);
        Some(now.saturating_duration_since(self.started?).saturating_sub(self.paused_for))
    }

    /// Goes on from where it stands, as of `when`.
    fn goes_on(&mut self, when: Instant) {
        if let Some(at) = self.paused_at.take() {
            self.paused_for += when.saturating_duration_since(at);
        }
    }

    /// Goes by itself if it has waited for the sound long enough: whether it does so just now. It
    /// has the longer time for its start, as the first of the sound is lost then.
    fn waited_enough(&mut self) -> bool {
        let within = if self.started.is_some() { PLAYS_ON_WITHIN } else { STARTS_WITHIN };
        let Some(until) = self.waits_since.map(|since| since + within) else { return false };
        if crate::sound::now() < until {
            return false;
        }
        self.waits_since = None;
        self.alone = true;
        self.started.get_or_insert(until);
        self.goes_on(until);
        true
    }
}

impl Clock {
    /// Its state, once it has gone by itself if it is time to.
    fn state(&self) -> Option<std::sync::MutexGuard<'_, ClockState>> {
        let mut state = self.state.lock().ok()?;
        if state.waited_enough() {
            self.asks.store(true, Ordering::Relaxed);
        }
        Some(state)
    }

    fn start(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.start();
        }
    }

    /// Starts it with the first sample of the sound, which it goes by from here on.
    fn start_with_sound(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.has_sound = true;
            state.start();
        }
    }

    /// The run's first picture is out: the sound may start, and the clock with it. For whichever
    /// thread puts the pictures out, the pipe's reader or the computer's own decoder's.
    fn picture_is_out(&self) {
        if self.has_picture.swap(true, Ordering::AcqRel) {
            return;
        }
        if let Ok(mut state) = self.state.lock()
            && state.started.is_none()
            && !state.paused
        {
            state.waits_since = Some(crate::sound::now());
        }
    }

    /// One whose run has its first picture out already.
    #[cfg(test)]
    fn with_picture() -> Arc<Clock> {
        let clock = Arc::new(Clock::default());
        clock.picture_is_out();
        clock
    }

    fn has_picture(&self) -> bool {
        self.has_picture.load(Ordering::Acquire)
    }

    /// Before its start: the output takes the run's sound, which has a reason of its own not to
    /// begin yet (see [`SoundSource`]). The clock waits on. Said on the sound card's thread, a few
    /// hundred times a second: where another thread has the lock, the next time does.
    fn sound_is_asked_for(&self) {
        if let Ok(mut state) = self.state.try_lock()
            && state.started.is_none()
            && let Some(since) = &mut state.waits_since
        {
            *since = crate::sound::now();
        }
    }

    /// The output takes the next sample, `place` seconds into the sound, and the clock had waited
    /// for it, or gone by itself: it goes on from that place, but never back. Gives how much of the
    /// sound is to be skipped, for it to be where the clock is: after a clock that went by itself,
    /// or where it comes `from_silence`. (Else it was still heard, and stays whole.)
    fn meet(&self, place: f64, from_silence: bool) -> Duration {
        let Some(mut state) = self.state() else { return Duration::ZERO };
        // Paused again meanwhile, or not.
        if state.paused || !self.asks.swap(false, Ordering::Relaxed) {
            return Duration::ZERO;
        }
        state.has_sound = true;
        state.waits_since = None;
        let alone = std::mem::take(&mut state.alone);
        let (Some(started), Some(stood)) = (state.started, state.elapsed()) else { return Duration::ZERO };
        let place = Duration::try_from_secs_f64(place).unwrap_or_default();
        let from = stood.max(place);
        state.paused_at = None;
        state.paused_for = crate::sound::now().saturating_duration_since(started).saturating_sub(from);
        // The card's blocks were measured against the clock as it went before.
        self.handed_known.store(false, Ordering::Relaxed);
        if alone || from_silence { from - place } else { Duration::ZERO }
    }

    /// The sound has ended, or its output is gone: it goes on by itself.
    fn sound_ended(&self) {
        let Some(mut state) = self.state() else { return };
        (state.has_sound, state.alone) = (false, false);
        self.asks.store(false, Ordering::Relaxed);
        if state.started.is_some() && state.waits_since.take().is_some() {
            state.goes_on(crate::sound::now());
        }
    }

    /// How far the clock is past the sound handed to the card when the card takes a block of
    /// it (less than zero: more sound has been handed over than the clock has counted), where
    /// that is measured (see [`SoundSource::note_block`]).
    fn handed_behind(&self) -> Option<f64> {
        self.handed_known.load(Ordering::Relaxed).then(|| self.handed_behind.load(Ordering::Relaxed) as f64 / 1e6)
    }

    /// How long after its time on the clock a picture is put out as things stand (see
    /// [`picture_wait`]), and whether one may be called late by that. It may not while the sound
    /// plays and how far the clock is past it isn't known yet, as after a Play until the first of
    /// the sound is there: the wait is short by that much then.
    fn picture_timing(&self, heard_after: Option<Duration>, shown_after: Option<Duration>) -> (f64, bool) {
        let behind = self.handed_behind();
        let known = heard_after.is_none() || behind.is_some() || !self.state.lock().is_ok_and(|state| state.has_sound);
        (picture_wait(heard_after, behind, shown_after), known)
    }

    /// True while paused.
    fn paused(&self) -> bool {
        self.state.lock().is_ok_and(|state| state.paused)
    }

    /// Seconds played, or `None` before it starts.
    fn elapsed(&self) -> Option<f64> {
        Some(self.state()?.elapsed()?.as_secs_f64())
    }

    fn set_paused(&self, paused: bool) {
        let Some(mut state) = self.state() else { return };
        if state.paused == paused {
            return;
        }
        state.paused = paused;
        let now = crate::sound::now();
        if paused {
            state.waits_since = None;
            if state.started.is_some() {
                state.paused_at.get_or_insert(now);
            }
        } else if state.started.is_none() {
            state.waits_since = self.has_picture().then_some(now);
        } else if state.has_sound {
            state.waits_since = Some(now);
            self.asks.store(true, Ordering::Relaxed);
        } else {
            state.goes_on(now);
        }
    }
}

/// Sound decoded and waiting to be played, shared by the thread that reads it from FFmpeg and
/// the source the sound output plays.
struct Sound {
    rate: u32,
    waiting: Mutex<VecDeque<f32>>,
    room: Condvar,
    done: AtomicBool,
    stop: Arc<AtomicBool>,
    paused: AtomicBool,
    volume: AtomicU32,
    clock: Arc<Clock>,
    /// A DRM attempt may be restarted from the same place, so hold its sound until it has a picture.
    #[cfg(target_os = "linux")]
    drm_attempt: bool,
    /// When the run was started, for how long its sound has waited for that picture.
    began: Instant,
    /// How long it waits for that picture at most (see [`sound_waits`]).
    waits: Duration,
    /// The FFmpeg programs decoding a looping video's sound pass by pass (see
    /// [`Sound::read_passes`]): ended with the run.
    passes: Mutex<Vec<Child>>,
    /// Lines for the log from the thread reading the sound, taken by the player's thread.
    said: Mutex<Vec<String>>,
}

/// How long before a pass of a looping video's sound is all read FFmpeg is started for the next
/// (see [`Sound::read_passes`]), so that even where starting a program takes a moment, the
/// next pass is there in time.
const PASS_LEAD: Duration = Duration::from_secs(2);

/// The most samples of a looping video's sound pass kept from its first pass to be played again
/// for every pass after it (see [`Sound::read_passes`]), in place of an FFmpeg started for each
/// pass: 2 MiB, a pass of up to 5.4 s at 48,000 frames a second in stereo. Each pass's FFmpeg
/// decodes the same sound (the same command each time), so playing the first again is exact.
const REPLAYED_PASS_MOST: usize = 1 << 19;

/// How long the FFmpeg of a looping video's first sound pass is waited for to end once its
/// sound has run out before the pass's end, to see whether it ended well (see
/// [`Sound::ended_whole`]).
const PASS_END_WAIT: Duration = Duration::from_millis(300);

/// How much shorter than the file's sound a first pass that ran out early may be and still be
/// played again (see [`Sound::ended_whole`]): room for the length a file gives its sound and
/// the frames FFmpeg decodes from it not quite agreeing.
const PASS_SHORT_BY: Duration = Duration::from_millis(100);

/// How long after FFmpeg couldn't be started for a looping video's next sound pass it is tried
/// again (see [`Sound::start_next`]), the wait doubling at each failure up to
/// [`PASS_RETRY_MOST`].
const PASS_RETRY_FIRST: Duration = Duration::from_millis(250);
const PASS_RETRY_MOST: Duration = Duration::from_secs(4);

/// Tries at starting FFmpeg for a looping video's next sound pass that failed in a row, and when
/// to try again (see [`Sound::start_next`]).
#[derive(Default)]
struct PassStarts {
    failed: u32,
    again_at: Option<Instant>,
}

/// The frame of a looping video's sound at which pass `pass` begins (from 0), its passes each
/// `length` seconds at `rate` frames a second: counted from the first pass, so that rounding a
/// pass to whole frames never adds up.
fn pass_begins(pass: u64, length: f64, rate: u32) -> u64 {
    (pass as f64 * length * f64::from(rate)).round() as u64
}

impl Sound {
    fn new(rate: u32, clock: Arc<Clock>, began: Instant, stop: Arc<AtomicBool>, paused: bool, volume: f32) -> Self {
        Self {
            rate,
            waiting: Mutex::new(VecDeque::with_capacity(Self::ahead(rate))),
            room: Condvar::new(),
            done: AtomicBool::new(false),
            stop,
            paused: AtomicBool::new(paused),
            volume: AtomicU32::new(volume.to_bits()),
            clock,
            #[cfg(target_os = "linux")]
            drm_attempt: false,
            began,
            waits: SOUND_WAITS_FOR_PICTURE,
            passes: Mutex::new(Vec::new()),
            said: Mutex::new(Vec::new()),
        }
    }

    fn ahead(rate: u32) -> usize {
        (SOUND_AHEAD.as_millis() as usize * rate as usize / 1000) * usize::from(CHANNELS)
    }

    fn decode(
        &self,
        ffmpeg: &Path,
        path: &Path,
        from: f64,
        goes_round: bool,
        limit: Option<f64>,
    ) -> Result<(Child, SoundReader), String> {
        let mut child = sound_command(ffmpeg, path, from, goes_round, self.rate, limit)
            .spawn()
            .map_err(|e| format!("FFmpeg could not be started: {e}"))?;
        let out = child.stdout.take().ok_or_else(|| "FFmpeg could not be started.".to_owned())?;
        Ok((child, SoundReader::new(out)))
    }

    /// Puts samples where the sound output takes them, holding them back while half a second is
    /// already waiting. False once the run is stopped.
    fn push(&self, samples: &[f32]) -> bool {
        let ahead = Self::ahead(self.rate);
        let Ok(mut waiting) = self.waiting.lock() else { return false };
        while waiting.len() >= ahead && !self.stop.load(Ordering::Relaxed) {
            match self.room.wait_timeout(waiting, Duration::from_millis(50)) {
                Ok((still_waiting, _)) => waiting = still_waiting,
                Err(_) => return false,
            }
        }
        if self.stop.load(Ordering::Relaxed) {
            return false;
        }
        waiting.extend(samples.iter().copied());
        true
    }

    /// Says the sound has all been read. With none read at all (this range can lie beyond the
    /// audio track), the clock starts now.
    fn read_out(&self, had_sound: bool) {
        if !had_sound {
            self.clock.start();
        }
        self.done.store(true, Ordering::Release);
    }

    /// Reads what FFmpeg decoded, holding it back while half a second is already waiting.
    fn read(&self, mut out: SoundReader) {
        let mut samples = Vec::new();
        let mut had_sound = false;
        loop {
            samples.clear();
            match out.read(&mut samples) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            if !self.push(&samples) {
                return;
            }
            had_sound = true;
        }
        self.read_out(had_sound);
    }

    /// Reads a looping video's sound pass by pass, each pass exactly as long as a pass of its
    /// pictures (`length` seconds, which FFmpeg takes round by itself): FFmpeg decodes each pass
    /// from the start, cut at that length (`first` is the first pass's), and a sound shorter
    /// than that is followed by silence up to it. A short pass's sound (see
    /// [`REPLAYED_PASS_MOST`]) is kept from the first pass and played again for each pass after
    /// it, with no FFmpeg started for them, unless that first pass came short of the file's
    /// sound (`sound_length` seconds; see [`Sound::ended_whole`]). For a longer one, the next
    /// pass's FFmpeg is started [`PASS_LEAD`] before this one's sound is all read. One that
    /// can't be started (no file handles left, a virus scanner holding FFmpeg's program) is
    /// tried again while the pass plays on, and its pass is silent: the loop's sound comes back
    /// at the pass after the one it is started in, each pass still beginning where its
    /// pictures' pass does, and the log says so.
    fn read_passes(&self, ffmpeg: &Path, path: &Path, length: f64, sound_length: Option<f64>, first: SoundReader) {
        let channels = usize::from(CHANNELS);
        let mut samples = Vec::new();
        let (mut out, mut next) = (Some(first), None);
        let (mut pass, mut pushed) = (0u64, 0u64);
        let mut starts = PassStarts::default();
        let lead = (PASS_LEAD.as_secs_f64() * f64::from(self.rate)) as u64;
        // The first pass's sound, while it is kept to be played again; and whether it is.
        let longest = pass_begins(1, length, self.rate) + 1;
        let most = usize::try_from(longest).map_or(usize::MAX, |frames| frames.saturating_mul(channels));
        let mut kept = (most <= REPLAYED_PASS_MOST).then(Vec::new);
        let mut replaying = false;
        loop {
            let ends = pass_begins(pass + 1, length, self.rate);
            let mut decoded = 0u64;
            if let Some(sound) = kept.as_ref().filter(|_| replaying) {
                let frames = ((sound.len() / channels) as u64).min(ends - pushed);
                for chunk in sound[..frames as usize * channels].chunks(4096 * channels) {
                    if !self.push(chunk) {
                        return;
                    }
                }
                (pushed, decoded) = (pushed + frames, frames);
            } else if let Some(mut reading) = out.take() {
                let (mut broke, mut ran_out) = (false, false);
                while pushed < ends {
                    if kept.is_none() && ends - pushed <= lead {
                        self.start_next(&mut next, &mut starts, (ffmpeg, path, length));
                    }
                    samples.clear();
                    match reading.read(&mut samples) {
                        Ok(0) => {
                            ran_out = true;
                            break;
                        }
                        Err(_) => {
                            broke = true;
                            break;
                        }
                        Ok(_) => {}
                    }
                    if let Some(sound) = kept.as_mut() {
                        let room = most.saturating_sub(sound.len());
                        sound.extend_from_slice(&samples[..samples.len().min(room)]);
                    }
                    let frames = (samples.len() / channels) as u64;
                    decoded += frames;
                    let kept = frames.min(ends - pushed);
                    if !self.push(&samples[..kept as usize * channels]) {
                        return;
                    }
                    pushed += kept;
                }
                // The rest of a sound longer than its pictures is cut: the pass's FFmpeg is ended.
                drop(reading);
                // A first pass that ran out before the pass's end, FFmpeg dying part way or not
                // ending well, isn't played again; nor is one FFmpeg gave no sound for, or whose
                // reading failed: each pass after it gets its own FFmpeg.
                if kept.is_some() && ran_out && !self.ended_whole(decoded, length, sound_length) {
                    kept = None;
                }
                self.end_pass();
                if broke || decoded == 0 {
                    kept = None;
                }
                replaying = kept.is_some();
            }
            let silent = ends - pushed;
            let silence = vec![0.0f32; 4096 * channels];
            while pushed < ends {
                if !replaying {
                    self.start_next(&mut next, &mut starts, (ffmpeg, path, length));
                }
                let frames = (ends - pushed).min(4096);
                if !self.push(&silence[..frames as usize * channels]) {
                    return;
                }
                pushed += frames;
            }
            if tracing() {
                let seconds = |frames: u64| frames as f64 / f64::from(self.rate);
                trace(format!(
                    "sync sound pass {pass}: FFmpeg gave {:.4}s of its {:.4}s ({:.4}s of silence after it){}",
                    seconds(decoded),
                    seconds(ends - pass_begins(pass, length, self.rate)),
                    seconds(silent),
                    if replaying && pass > 0 { ", the first pass's kept sound played again" } else { "" }
                ));
            }
            pass += 1;
            out = next.take();
        }
    }

    /// Whether the first pass of a looping video's sound, which ran out before the pass's end,
    /// came whole: it gave the file's sound to within [`PASS_SHORT_BY`] (`decoded` frames of a
    /// sound `sound_length` seconds long, under pictures `length` seconds long), and its FFmpeg
    /// (the first of those running) ended by itself, well, within [`PASS_END_WAIT`]. An FFmpeg that died part
    /// way (killed, crashed) closes its output as one whose sound is short does: played again,
    /// that pass would cut every pass short.
    fn ended_whole(&self, decoded: u64, length: f64, sound_length: Option<f64>) -> bool {
        let wanted = sound_length.map_or(length, |sound| sound.min(length)) - PASS_SHORT_BY.as_secs_f64();
        if (decoded as f64) < wanted * f64::from(self.rate) {
            return false;
        }
        let waited = Instant::now();
        loop {
            let ended = self.passes.lock().unwrap_or_else(PoisonError::into_inner).first_mut().map(Child::try_wait);
            match ended {
                Some(Ok(Some(status))) => return status.success(),
                Some(Ok(None)) if waited.elapsed() < PASS_END_WAIT => std::thread::sleep(Duration::from_millis(5)),
                _ => return false,
            }
        }
    }

    /// Starts FFmpeg for a looping video's next sound pass (`ffmpeg`, the video at `path`, a pass
    /// `length` seconds long; see [`Sound::read_passes`]), unless it is started already or it
    /// failed a moment ago: it is tried again [`PASS_RETRY_FIRST`] after a failure, the wait
    /// doubling up to [`PASS_RETRY_MOST`]. The log is told once when it can't be started, and
    /// once when it can again.
    fn start_next(
        &self,
        next: &mut Option<SoundReader>,
        starts: &mut PassStarts,
        (ffmpeg, path, length): (&Path, &Path, f64),
    ) {
        if next.is_some() || starts.again_at.is_some_and(|at| Instant::now() < at) {
            return;
        }
        match self.start_pass(ffmpeg, path, length) {
            Ok(reader) => {
                if starts.failed > 0 {
                    self.say(format!(
                        "FFmpeg started again for the sound of {}'s next pass after {} failed tries: its sound comes back \
                         from that pass",
                        shown_name(path),
                        starts.failed
                    ));
                }
                *starts = PassStarts::default();
                *next = Some(reader);
            }
            // The run is ending.
            Err(None) => {}
            Err(Some(why)) => {
                if starts.failed == 0 {
                    self.say(format!(
                        "FFmpeg couldn't be started for the sound of {}'s next pass ({why}): that pass is silent while it \
                         is tried again",
                        shown_name(path)
                    ));
                }
                starts.failed += 1;
                let wait = PASS_RETRY_FIRST.saturating_mul(1 << (starts.failed - 1).min(8)).min(PASS_RETRY_MOST);
                starts.again_at = Some(Instant::now() + wait);
            }
        }
    }

    /// Starts FFmpeg decoding the next pass of a looping video's sound (see
    /// [`Sound::read_passes`]): `Err(Some(why))` if it couldn't be started, `Err(None)` if the run
    /// is stopped.
    fn start_pass(&self, ffmpeg: &Path, path: &Path, length: f64) -> Result<SoundReader, Option<String>> {
        let mut passes = self.passes.lock().unwrap_or_else(PoisonError::into_inner);
        if self.stop.load(Ordering::Relaxed) {
            return Err(None);
        }
        let mut child = sound_command(ffmpeg, path, 0.0, false, self.rate, Some(length))
            .spawn()
            .map_err(|e| Some(e.to_string()))?;
        let out = child.stdout.take().ok_or_else(|| Some("it gave no output to read".to_owned()))?;
        passes.push(child);
        Ok(SoundReader::new(out))
    }

    /// Keeps a line for the log (see [`Sound::said`]).
    fn say(&self, line: String) {
        self.said.lock().unwrap_or_else(PoisonError::into_inner).push(line);
    }

    /// Ends the FFmpeg of the pass that has just been read (the first of those running).
    fn end_pass(&self) {
        let child = self.passes.lock().ok().filter(|passes| !passes.is_empty()).map(|mut passes| passes.remove(0));
        if let Some(mut child) = child {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Ends every FFmpeg decoding a looping video's sound pass by pass, which ends the reads
    /// waiting on them.
    fn end_passes(&self) {
        let children = self.passes.lock().map(|mut passes| std::mem::take(&mut *passes)).unwrap_or_default();
        for mut child in children {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Whether the run's sound may start now (see [`sound_may_start`]).
    fn may_start(&self) -> bool {
        let picture_out = self.clock.has_picture();
        #[cfg(target_os = "linux")]
        if self.drm_attempt {
            return picture_out;
        }
        sound_may_start(picture_out, self.began.elapsed(), self.waits)
    }
}

/// How much later than the clock says a picture is put out for the screens, in seconds: where
/// the sound card's own delay is known (`heard_after`, a Room box, from when the card takes a
/// block), the sound is heard that long after the card takes it, which is `handed_behind` after
/// the clock counts it (see [`SoundSource::note_block`]); the picture reaches the display
/// `shown_after` after it is put out, as the screens say (`None` before they have: for a video
/// with a picture for each of the display's refreshes, how long before the refresh nearest its
/// sound a picture is put out, and else the way's smoothed length; `sp_kms::plan::Lead`).
/// So the picture waits for the difference, and both arrive together. Where the sound is heard
/// sooner than the picture can be shown, the picture goes out that much early (less than zero):
/// the clock counts this computer's time and the card plays at its own, and the two part (on a
/// Raspberry Pi 4 the sound ran 52 ms further ahead of the clock in 36 minutes of a looping
/// video, and with no picture going out early it was heard 47 ms before its picture).
/// Nothing waits elsewhere, where the card's delay isn't known, nor by more than a quarter of
/// a second either way.
/// Says in the sync trace (`SOFTPRESENTER_TRACE_SYNC`) that a picture due `due` seconds in is
/// put out now, `wait` seconds after its time (see [`picture_wait`]).
fn trace_picture(due: f64, clock: &Clock, wait: f64, heard_after: Option<Duration>) {
    let now = clock.elapsed().unwrap_or(0.0);
    let waits = match heard_after {
        Some(heard_after) => format!(
            " (put out {:.1} ms after: the sound is heard {:.1} ms after the clock, the picture shown {} after it is put out)",
            wait * 1000.0,
            (heard_after.as_secs_f64() + clock.handed_behind().unwrap_or(0.0)) * 1000.0,
            crate::live::shown_after(false)
                .map_or("an unmeasured time".to_owned(), |after| format!("{:.1} ms", after.as_secs_f64() * 1000.0)),
        ),
        None => String::new(),
    };
    trace(format!("sync picture {due:.3}s clock {now:.3}s{waits}"));
}

fn picture_wait(heard_after: Option<Duration>, handed_behind: Option<f64>, shown_after: Option<Duration>) -> f64 {
    let Some(heard_after) = heard_after else { return 0.0 };
    let shown_after = shown_after.unwrap_or(Duration::ZERO).as_secs_f64();
    (heard_after.as_secs_f64() + handed_behind.unwrap_or(0.0) - shown_after).clamp(-0.25, 0.25)
}

/// How long a run's sound waits for its first picture at most (see [`sound_may_start`]), but where its
/// pictures are read from far back ([`sound_waits`]).
const SOUND_WAITS_FOR_PICTURE: Duration = Duration::from_secs(2);

/// How long the sound of a run waits for its first picture at most, its pictures read from `back` seconds
/// before its place (see [`read_from`]). All between is decoded first: 29 s of a 1080p film took a fast
/// Mac's graphics chip 3.4 s, and the sound began without its picture. So a quarter of what is far back is
/// added, for a decoder of four times the film's speed.
fn sound_waits(back: f64) -> Duration {
    /// Nearer than this (a key picture up to 3 s back, and a little before it) nothing is added.
    const FAR: f64 = 4.0;
    SOUND_WAITS_FOR_PICTURE + Duration::from_secs_f64(if back > FAR { back / 4.0 } else { 0.0 })
}

/// Whether a run of FFmpeg may start playing its sound, and so its clock: once its first
/// picture is out, so the clock starts with that picture on the screens and the next pictures
/// each wait for their time. (With the sound first, the clock was 110 to 200 ms on when the
/// first picture came, on a tester's PC: the pictures due meanwhile went out together, and
/// most were never shown.) Or, as before, without the picture, once it has waited for as long
/// as it `waits` ([`sound_waits`]): for pictures that are slow to come, or never come (a run whose
/// pictures fail is replaced, or said to fail, sooner). Long enough for a first picture after a
/// start or a seek (about 250 ms on that PC), short enough that a video whose pictures don't
/// come is silent no longer than that.
fn sound_may_start(picture_out: bool, waited: Duration, waits: Duration) -> bool {
    picture_out || waited >= waits
}

/// What the sound output plays: the decoded sound, as it comes. It plays silence and takes
/// nothing until the run's first picture is out (see [`sound_may_start`]), nor while a lost
/// output's gap is let go (see [`crate::sound::catching_up`]), then starts the clock
/// with its first sample, and plays silence for a moment if FFmpeg falls behind. That silence
/// is made up for: as much of the sound that comes after it is skipped, so the sound is where
/// the clock is again, with the pictures (before, it stayed behind them by that much until
/// FFmpeg was next started).
struct SoundSource {
    sound: Arc<Sound>,
    taken: VecDeque<f32>,
    started: bool,
    /// The second sample of the stereo frame, with the same silence or gain as the first.
    right: Option<f32>,
    /// How loud it is beside its volume: paused, it goes to 0 within [`crate::sound::FADE`], and
    /// played on back to 1, so that neither clicks.
    level: f32,
    /// How many frames were asked for before it began.
    asked_early: u32,
    /// Decoded frames played.
    frames_played: u64,
    /// Frames of silence played since the start because FFmpeg's sound hadn't come, and not yet
    /// made up for, and those made up for (skipped).
    owed: u64,
    skipped: u64,
    /// For the sync trace: when a sample was last asked for, and the last whole second of
    /// sound it has said a line for.
    traced: (Option<Instant>, u64),
    /// Where the card's delay is known (a Room box): how long after the card takes a block its
    /// first sample is heard; and when a sample was last asked for, to find where each block
    /// the card takes begins (see `note_block`).
    heard_block: Option<Duration>,
    asked: Option<Instant>,
    /// Which video's sound it is ([`Frames::feed`]).
    feed: u64,
    /// Whoever shows pictures by itself (a Room box's displays), asked in `starts_in_step`.
    display: Option<Arc<dyn crate::PictureSink>>,
    /// Before the start, on a Room box (see `starts_in_step`): when this was made; how many
    /// frames of silence the card has taken from it; how long after `made` the card would have
    /// taken the first of them, smoothed over the blocks; since when the sound might start;
    /// and, once that is settled, how many more frames of silence come before it does.
    made: Instant,
    silent: u64,
    silent_from: Option<f64>,
    might_since: Option<Instant>,
    silent_left: Option<u64>,
}

/// How long a video's sound waits at most, on a Room box, for a display to say that it shows
/// the video's first picture (see `SoundSource::starts_in_step`).
const SOUND_WAITS_FOR_DISPLAY: Duration = Duration::from_millis(400);

/// How many frames of silence come before a video's sound so that it starts with one of the
/// display's refreshes: a sample handed to the card now is heard at `heard` seconds, the
/// display's refreshes are `period` seconds apart and one was at `refresh` seconds (on one
/// clock), and the card plays `rate` frames a second. Less than a refresh of them.
fn silence_to_refresh(heard: f64, refresh: f64, period: f64, rate: u32) -> u64 {
    if period <= 0.0 || !(heard - refresh).is_finite() {
        return 0;
    }
    ((refresh - heard).rem_euclid(period) * f64::from(rate)).round() as u64
}

impl SoundSource {
    fn new(sound: Arc<Sound>) -> Self {
        Self {
            sound,
            taken: VecDeque::new(),
            started: false,
            right: None,
            level: 1.0,
            asked_early: 0,
            frames_played: 0,
            owed: 0,
            skipped: 0,
            traced: (None, 0),
            heard_block: None,
            asked: None,
            feed: 0,
            display: crate::room::sink().cloned(),
            made: crate::sound::now(),
            silent: 0,
            silent_from: None,
            might_since: None,
            silent_left: None,
        }
    }

    /// Before the start, on a Room box: counts a frame of silence, and says whether the card
    /// begins taking a block with it. When each block is taken says when the card would have
    /// taken the first frame, smoothed as `note_block` smooths it after the start.
    fn note_silence(&mut self) -> bool {
        let now = crate::sound::now();
        let begins = self.asked.replace(now).is_none_or(|last| now.duration_since(last) > BLOCK_PAUSE);
        if begins {
            let from = now.duration_since(self.made).as_secs_f64() - self.silent as f64 / f64::from(self.sound.rate);
            self.silent_from = Some(self.silent_from.map_or(from, |before| before + (from - before) / 8.0));
        }
        self.silent += 1;
        begins
    }

    /// Whether nobody would hear it begin now, and a moment later they will: its first picture
    /// stands meanwhile.
    fn waits_to_begin(&self) -> bool {
        crate::sound::waits_to_begin(f32::from_bits(self.sound.volume.load(Ordering::Relaxed)) > 0.0)
    }

    /// On a Room box, whether the sound starts with this frame, once it may (`may_start`).
    ///
    /// A display shows a picture at its refreshes only. So that each picture's sound is heard
    /// as a refresh shows it, the sound starts to be heard with a refresh: where a display
    /// shows the video's pictures by itself, the sound waits until the display has the first
    /// one on it (`PictureSink::shown`), and then for less than one refresh more of silence.
    /// (Started whenever the first picture was out, the sound lay anywhere between two
    /// refreshes for as long as the video played: -20 to +19 ms from its pictures on a display
    /// of 23.976 refreshes a second. And the pictures that came while the screens' thread was
    /// still putting the first one on its plane were shown up to two and a half refreshes
    /// late, until some were passed over.)
    ///
    /// A display another thread is busy with says "not yet" too, and is asked again with the
    /// next block: the refresh it starts with is worked out as it is told, however late that is.
    ///
    /// It doesn't wait where the screens paint the video's pictures, nor longer than
    /// [`SOUND_WAITS_FOR_DISPLAY`]; and a display whose last refresh is long past says no time.
    /// The card's delay isn't known elsewhere, and nothing waits there.
    fn starts_in_step(&mut self, block_begins: bool) -> bool {
        let Some(heard_block) = self.heard_block else { return true };
        if let Some(left) = &mut self.silent_left {
            *left = left.saturating_sub(1);
            return *left == 0;
        }
        // (Looked at as the card begins a block: a hundred times a second.)
        let (true, Some(from)) = (block_begins, self.silent_from) else { return false };
        let now = crate::sound::now();
        let since = *self.might_since.get_or_insert(now);
        let shown = self.display.as_ref().map(|display| display.shown(self.feed));
        let refreshes = match shown {
            Some(Some(refreshes)) => refreshes,
            Some(None)
                if !crate::live::is_shown_painted(self.feed) && now.duration_since(since) < SOUND_WAITS_FOR_DISPLAY =>
            {
                return false;
            }
            _ => None,
        };
        // This frame is the `silent`th: the card takes it that long after the first, and it is
        // heard `heard_block` after that.
        let taken = from + (self.silent - 1) as f64 / f64::from(self.sound.rate);
        let left = refreshes.map_or(0, |refreshes| {
            // (The pictures are put out for these refreshes from the second on.)
            crate::live::set_shown_after(false, refreshes.lead);
            let refresh = match refreshes.last.checked_duration_since(self.made) {
                Some(after) => after.as_secs_f64(),
                None => -self.made.duration_since(refreshes.last).as_secs_f64(),
            };
            let period = refreshes.period.as_secs_f64();
            silence_to_refresh(taken + heard_block.as_secs_f64(), refresh, period, self.sound.rate)
        });
        if tracing() {
            let waited = now.duration_since(since).as_secs_f64() * 1000.0;
            let why = match shown {
                Some(Some(_)) => "a display shows its first picture",
                Some(None) if crate::live::is_shown_painted(self.feed) => "its pictures are painted",
                Some(None) => "no display said that it shows its pictures",
                None => "no display takes pictures",
            };
            let frames = self.silent;
            trace(match refreshes {
                Some(crate::Refreshes { last: refresh, period, .. }) => format!(
                    "sync sound of video {} starts with a refresh: {left} frames of silence more, after {frames} \
                     and {waited:.1} ms of waiting ({why}; a refresh is {:.3} ms, the last was {:.1} ms ago)",
                    self.feed,
                    period.as_secs_f64() * 1000.0,
                    now.saturating_duration_since(refresh).as_secs_f64() * 1000.0
                ),
                None => format!(
                    "sync sound of video {} starts with no refresh known, after {frames} frames of silence and \
                     {waited:.1} ms of waiting ({why})",
                    self.feed
                ),
            });
        }
        self.silent_left = Some(left);
        left == 0
    }

    /// Where the card's delay is known (a Room box), as the card begins taking a block: how far
    /// the clock is past the sound handed over so far, smoothed over a few blocks, for the
    /// pictures to be timed by (see `picture_wait`). The card's delay counts from when a block
    /// is taken; but the clock started at the run's first sample, which may have been part way
    /// into its block, and the card may have taken that block with more or less room than it
    /// usually does: so the clock and the sound handed over stand apart by up to a block or two
    /// for the whole run (9 ms on the Raspberry Pi 4 at one start).
    fn note_block(&mut self) {
        let now = crate::sound::now();
        let begins = self.asked.replace(now).is_none_or(|last| now.duration_since(last) > BLOCK_PAUSE);
        if !begins || self.frames_played == 0 {
            return;
        }
        let Some(clock) = self.sound.clock.elapsed() else { return };
        let behind = clock - self.played_seconds();
        let clock = &self.sound.clock;
        let smoothed = match clock.handed_behind() {
            Some(before) => before + (behind - before) / 8.0,
            None => behind,
        };
        clock.handed_behind.store((smoothed * 1e6) as i64, Ordering::Relaxed);
        clock.handed_known.store(true, Ordering::Relaxed);
    }

    /// The next frame's loudness, on its way to silence or back.
    fn fade(&mut self, paused: bool) {
        let step = 1.0 / (crate::sound::FADE.as_secs_f32() * self.sound.rate as f32).max(1.0);
        self.level = if paused { (self.level - step).max(0.0) } else { (self.level + step).min(1.0) };
    }

    /// How far into the run's sound it is: played, and skipped to make up for silence.
    fn played_seconds(&self) -> f64 {
        (self.frames_played + self.skipped) as f64 / f64::from(self.sound.rate)
    }

    /// Before it begins: tells the clock now and then that the output takes it (see
    /// [`Clock::sound_is_asked_for`]).
    fn note_asked_early(&mut self) {
        if self.asked_early.is_multiple_of(128) {
            self.sound.clock.sound_is_asked_for();
        }
        self.asked_early = self.asked_early.wrapping_add(1);
    }

    /// With its next sample it meets a clock that waited for it, or went by itself: what it is
    /// behind that one by is skipped, and it comes in from silence.
    fn meets_clock(&mut self) {
        let rate = f64::from(self.sound.rate);
        // (With what is still owed: the clock counted that silence.)
        let behind = self.sound.clock.meet(self.played_seconds() + self.owed as f64 / rate, self.level <= 0.0);
        self.started = true;
        if behind.is_zero() {
            return;
        }
        self.level = 0.0;
        self.owed += (behind.as_secs_f64() * rate).round() as u64;
        let channels = usize::from(CHANNELS);
        let skip = (self.taken.len() / channels).min(usize::try_from(self.owed).unwrap_or(usize::MAX));
        self.taken.drain(..skip * channels);
        self.owed -= skip as u64;
        self.skipped += skip as u64;
    }

    /// Skips as much of what waits as the silence played for want of it (see [`SoundSource`]).
    fn make_up(&mut self, waiting: &mut VecDeque<f32>) {
        let channels = usize::from(CHANNELS);
        let skip = (waiting.len() / channels).min(usize::try_from(self.owed).unwrap_or(usize::MAX));
        if skip == 0 {
            return;
        }
        waiting.drain(..skip * channels);
        self.owed -= skip as u64;
        self.skipped += skip as u64;
        if tracing() {
            let clock = self.sound.clock.elapsed().unwrap_or(0.0);
            let ms = skip as f64 * 1000.0 / f64::from(self.sound.rate);
            trace(format!(
                "sync sound skipped {ms:.1} ms at clock {clock:.3}s, for the silence played while it hadn't come"
            ));
        }
    }

    /// The sync trace's line for the sound, once a second: how far into the sound it is and
    /// what the clock says, both as the output starts taking a block of samples (a sample asked
    /// for after a pause). The output takes its samples a block at a time, tens of
    /// milliseconds of them at once, so a line said part way through a block compared the
    /// clock at the block's start with a count from later in it: where a second's samples are
    /// not a whole number of blocks, that difference slid from line to line and stepped back
    /// by a block's length every minute or two, with the sound itself steady.
    fn trace_block_start(&mut self) {
        let now = Instant::now();
        let starts = self.traced.0.replace(now).is_none_or(|last| now.duration_since(last) > BLOCK_PAUSE);
        let second = (self.frames_played + self.skipped) / u64::from(self.sound.rate.max(1));
        if starts && second > self.traced.1 {
            self.traced.1 = second;
            let clock = self.sound.clock.elapsed().unwrap_or(0.0);
            trace(format!("sync sound {:.3}s clock {clock:.3}s", self.played_seconds()));
        }
    }
}

/// A wait this long between two samples asked for is the sound output between two blocks.
const BLOCK_PAUSE: Duration = Duration::from_millis(1);

/// Testing aid: SOFTPRESENTER_TRACE_SYNC prints, once a second, how far the sound and the
/// pictures have got against the clock, to check they keep in step.
pub(crate) fn tracing() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("SOFTPRESENTER_TRACE_SYNC").is_some())
}

/// A write of a trace line that took this long is said in the trace too.
const SLOW_TRACE_WRITE: Duration = Duration::from_millis(10);

/// Says a line of the sync trace, without waiting for it to be written: a thread of its own
/// writes the lines to stderr, in the order they were said. The sound output's thread and the
/// pictures' thread say them, and neither may wait: on a tester's PC a write to stderr (a
/// file) took 10 to 100 ms once every five seconds, and written from those threads that held
/// the sound output past its buffer (Windows played a gap, and the sound stayed 20 to 50 ms
/// behind the pictures each time) or skipped a picture, so the trace showed a slip it had
/// made. A write that slow is said in a line of its own.
pub(crate) fn trace(line: String) {
    static LINES: std::sync::OnceLock<std::sync::mpsc::Sender<String>> = std::sync::OnceLock::new();
    let lines = LINES.get_or_init(|| {
        let (said, lines) = std::sync::mpsc::channel::<String>();
        let writer = std::thread::Builder::new().name("sync trace".to_owned());
        let _ = writer.spawn(move || {
            use std::io::Write;
            for line in lines {
                let began = Instant::now();
                let mut out = std::io::stderr().lock();
                let _ = writeln!(out, "{line}");
                let took = began.elapsed();
                if took >= SLOW_TRACE_WRITE {
                    let _ = writeln!(out, "sync trace: writing the line before took {} ms", took.as_millis());
                }
            }
        });
        said
    });
    let _ = lines.send(line);
}

impl Iterator for SoundSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if let Some(right) = self.right.take() {
            return Some(right);
        }
        if self.sound.stop.load(Ordering::Relaxed) {
            return None;
        }
        let block_begins = !self.started && self.heard_block.is_some() && self.note_silence();
        let paused = self.sound.paused.load(Ordering::Relaxed);
        let silent = if self.started {
            paused && self.level <= 0.0
        } else {
            paused || !self.sound.may_start() || self.waits_to_begin() || !self.starts_in_step(block_begins)
        };
        // Played on, it begins as it did at first: not in what nobody hears.
        let asks = !paused && self.sound.clock.asks.load(Ordering::Relaxed);
        if silent || (asks && self.waits_to_begin()) {
            if self.started {
                self.level = 0.0;
            } else if !paused {
                self.note_asked_early();
            }
            self.right = Some(0.0);
            return Some(0.0);
        }
        if asks {
            self.meets_clock();
        }
        if self.started {
            self.fade(paused);
        }
        if self.taken.is_empty() {
            // Its own handle, so that what waits can be held while what was owed is skipped.
            let sound = Arc::clone(&self.sound);
            if let Ok(mut waiting) = sound.waiting.lock() {
                if self.owed > 0 {
                    self.make_up(&mut waiting);
                }
                let take = waiting.len().min(4096);
                if take == 0 && sound.done.load(Ordering::Acquire) {
                    return None;
                }
                self.taken.extend(waiting.drain(..take));
                sound.room.notify_one();
            }
        }
        match self.taken.pop_front() {
            Some(sample) => {
                if !self.started {
                    self.started = true;
                    self.sound.clock.start_with_sound();
                    // On a Room box, the blocks of silence say when the card takes this frame:
                    // the clock, which starts now, is that far past the sound handed over
                    // (`note_block` goes on from it), and the pictures are timed by it from
                    // the first.
                    if let Some(from) = self.silent_from {
                        let taken = from + self.silent.saturating_sub(1) as f64 / f64::from(self.sound.rate);
                        let behind = taken - crate::sound::now().duration_since(self.made).as_secs_f64();
                        self.sound.clock.handed_behind.store((behind * 1e6) as i64, Ordering::Relaxed);
                        self.sound.clock.handed_known.store(true, Ordering::Relaxed);
                    }
                }
                let volume = f32::from_bits(self.sound.volume.load(Ordering::Relaxed)) * self.level;
                self.right = Some(self.taken.pop_front().unwrap_or(0.0) * volume);
                if tracing() {
                    self.trace_block_start();
                }
                if self.heard_block.is_some() {
                    self.note_block();
                }
                self.frames_played += 1;
                Some(sample * volume)
            }
            None => {
                if self.started {
                    self.owed += 1;
                    // Coming in from silence, it still does once there is some.
                    if self.level < 1.0 {
                        self.level = 0.0;
                    }
                } else {
                    self.note_asked_early();
                }
                self.right = Some(0.0);
                Some(0.0)
            }
        }
    }
}

impl Drop for SoundSource {
    fn drop(&mut self) {
        self.sound.clock.sound_ended();
    }
}

impl rodio::Source for SoundSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> rodio::ChannelCount {
        CHANNELS
    }
    fn sample_rate(&self) -> rodio::SampleRate {
        self.sound.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

/// Where a playing video's newest picture waits for the screens. It can be sent to another
/// thread.
#[derive(Clone)]
pub struct Frames {
    slot: Arc<Mutex<Slot>>,
    pace: Arc<crate::pace::Pace>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlaneLayout {
    Nv12,
    Yuv420p,
    /// [`PlaneLayout::Yuv420p`] written as FFmpeg's `yuv4mpegpipe`: a line before the first
    /// picture and one before each ([`PicturePipe`] takes them out). FFmpeg writes those
    /// pictures out of the decoder's own memory; its `rawvideo` copies each one first, and a
    /// Raspberry Pi 5 spent half as much again on that copy as on decoding a 1080p60 video.
    Yuv420pFramed,
    /// NV12 as a decoder lays it out: the colour pairs not right after the shown lines of
    /// brightness but at this place (after the lines it decoded: 1088 for a 1080-line video).
    Nv12At(usize),
    /// A decoder's picture packed its own way, in a room a display shows
    /// ([`crate::ChipPicture::packed`]): lent as [`crate::Packed`], never read here.
    Packed,
}

impl PlaneLayout {
    /// NV12 from the graphics chip's decoder, and wherever a display that shows the planes
    /// from its own memory ([`crate::lend_planes_from`]) takes no other layout; else 8-bit
    /// 4:2:0's own three planes, which FFmpeg's decoder gives with nothing to convert.
    fn for_run(info: &Info, hardware: Option<&str>) -> Self {
        let lent = crate::room::planes_lent().then(|| crate::room::lent_take_three_planes() && !two_planes_forced());
        Self::choose(info.planar_420 && hardware.is_none(), lent, framed_available)
    }

    /// See [`PlaneLayout::for_run`]. `decoders_own`: FFmpeg's decoder gives the three planes;
    /// `lent`: the planes are read into lent rooms, which take three planes or don't;
    /// `framed`: this FFmpeg writes `yuv4mpegpipe` (asked only where it matters).
    fn choose(decoders_own: bool, lent: Option<bool>, framed: impl FnOnce() -> bool) -> Self {
        match (decoders_own, lent) {
            (true, None) => Self::Yuv420p,
            (true, Some(true)) if framed() => Self::Yuv420pFramed,
            (true, Some(true)) => Self::Yuv420p,
            _ => Self::Nv12,
        }
    }

    fn pixel_format(self) -> &'static str {
        match self {
            Self::Nv12 | Self::Nv12At(_) | Self::Packed => "nv12",
            Self::Yuv420p | Self::Yuv420pFramed => "yuv420p",
        }
    }

    /// The same pictures one after another, with nothing between them.
    fn unframed(self) -> Self {
        if self == Self::Yuv420pFramed { Self::Yuv420p } else { self }
    }

    /// Three planes, not two.
    fn three(self) -> bool {
        matches!(self, Self::Yuv420p | Self::Yuv420pFramed)
    }

    fn read(self, width: u32, height: u32, bytes: &[u8], colours: Colours) -> Option<Planes<'_>> {
        if self == Self::Packed {
            return None;
        }
        let luma_len = width as usize * height as usize;
        if let Self::Nv12At(at) = self {
            let colour_len = Planes::bytes(width, height) - luma_len;
            if at < luma_len || bytes.len() != at + colour_len {
                return None;
            }
            let chroma = Chroma::Interleaved(&bytes[at..]);
            return Some(Planes { width, height, luma: &bytes[..luma_len], chroma, colours, room: None });
        }
        if bytes.len() != Planes::bytes(width, height) {
            return None;
        }
        let (luma, colour) = bytes.split_at(luma_len);
        let chroma = match self {
            Self::Nv12 | Self::Nv12At(_) | Self::Packed => Chroma::Interleaved(colour),
            Self::Yuv420p | Self::Yuv420pFramed => {
                let (cb, cr) = colour.split_at(colour.len() / 2);
                Chroma::Separate { cb, cr }
            }
        };
        Some(Planes { width, height, luma, chroma, colours, room: None })
    }
}

type PlaneFormat = (PlaneLayout, Colours);

fn needs_downscaling(info: &Info) -> bool {
    info.width > MAX_W || info.height > MAX_H
}

fn scale_on_chip(
    windows: bool,
    info: &Info,
    hardware: Option<&str>,
    planes: Option<PlaneFormat>,
    patched_and_available: impl FnOnce() -> bool,
) -> bool {
    windows
        && hardware == Some("d3d11va")
        && info.codec.on_chip("d3d11va") == Some(true)
        && needs_downscaling(info)
        && !info.turned
        && matches!(planes, Some((PlaneLayout::Nv12, Colours { full_range: false, .. })))
        && patched_and_available()
}

/// FFmpeg's pictures as it writes them to its pipe, read as the pictures' bytes alone. Raw
/// pictures are that already. Framed ones ([`PlaneLayout::Yuv420pFramed`], each of `picture`
/// bytes) come after FFmpeg's `yuv4mpegpipe` lines, which are taken out here: one that begins
/// `YUV4MPEG2` before the first picture, and one that begins `FRAME` before each. A picture's
/// bytes are read straight into the caller's memory, as raw ones are.
struct PicturePipe<R = std::process::ChildStdout> {
    out: R,
    /// How many bytes a framed picture has, and how many of the one being read are still to
    /// come; `None` for raw pictures.
    framed: Option<(usize, usize)>,
}

impl<R: Read> PicturePipe<R> {
    fn new(out: R, framed: Option<usize>) -> Self {
        PicturePipe { out, framed: framed.map(|picture| (picture, 0)) }
    }

    /// Reads past the lines before the next picture. False at the end of what FFmpeg wrote.
    fn next_picture(&mut self) -> std::io::Result<bool> {
        let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "not a picture of FFmpeg's yuv4mpegpipe");
        loop {
            // "FRAME" and the end of its line, as FFmpeg writes it; a longer line (the first
            // one, or a picture's with something said after "FRAME") is read to its end.
            let mut line = [0u8; 6];
            let mut got = 0;
            while got < line.len() {
                match self.out.read(&mut line[got..]) {
                    Ok(0) if got == 0 => return Ok(false),
                    Ok(0) => return Err(std::io::ErrorKind::UnexpectedEof.into()),
                    Ok(n) => got += n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                    Err(e) => return Err(e),
                }
            }
            let picture = line.starts_with(b"FRAME") && matches!(line[5], b'\n' | b' ');
            if !picture && &line != b"YUV4MP" {
                return Err(bad());
            }
            let mut last = line[5];
            // (A line is a few dozen bytes; this bound only keeps bytes that are no line at
            // all from being read for ever.)
            let mut most = 1024;
            while last != b'\n' {
                let mut byte = [0u8; 1];
                self.out.read_exact(&mut byte)?;
                last = byte[0];
                most -= 1;
                if most == 0 {
                    return Err(bad());
                }
            }
            if picture {
                return Ok(true);
            }
        }
    }
}

impl<R: Read> Read for PicturePipe<R> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let Some((picture, left)) = self.framed else { return self.out.read(into) };
        if into.is_empty() {
            return Ok(0);
        }
        let left = if left == 0 {
            if !self.next_picture()? {
                return Ok(0);
            }
            picture
        } else {
            left
        };
        self.framed = Some((picture, left));
        let most = into.len().min(left);
        let read = self.out.read(&mut into[..most])?;
        if read == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        self.framed = Some((picture, left - read));
        Ok(read)
    }
}

/// Whether FFmpeg's list of what it writes (`-muxers`) has `yuv4mpegpipe`.
fn lists_framed(muxers: &str) -> bool {
    muxers.lines().any(|line| {
        let mut words = line.split_whitespace();
        words.next().is_some_and(|does| does.contains('E')) && words.next() == Some("yuv4mpegpipe")
    })
}

/// Whether the FFmpeg playback uses writes `yuv4mpegpipe` ([`PlaneLayout::Yuv420pFramed`]):
/// asked of it once. The app's own builds for the desktop don't (they are built with
/// `rawvideo` alone); a Raspberry Pi's does.
fn framed_available() -> bool {
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        let Some(ffmpeg) = tool("ffmpeg") else { return false };
        quiet(ffmpeg)
            .args(["-hide_banner", "-muxers"])
            .stdin(Stdio::null())
            .output()
            .is_ok_and(|out| out.status.success() && lists_framed(&String::from_utf8_lossy(&out.stdout)))
    })
}

/// `SOFTPRESENTER_VIDEO_PLANES=nv12` keeps the pictures read into a display's memory in two
/// planes, as they were before that memory took three: to compare the two.
fn two_planes_forced() -> bool {
    static FORCED: OnceLock<bool> = OnceLock::new();
    *FORCED.get_or_init(|| {
        std::env::var("SOFTPRESENTER_VIDEO_PLANES").is_ok_and(|value| value.trim().eq_ignore_ascii_case("nv12"))
    })
}

struct Pictures {
    size: (u32, u32),
    planes: Option<PlaneFormat>,
    on_chip: bool,
    /// How much of the decoding is left out, for a decoder that can't keep up.
    light: Light,
    /// The run goes on part way in from one that stopped there, for the chip gave no more pictures:
    /// it may begin inside a damaged stretch.
    after_a_stop: bool,
}

impl Pictures {
    fn command(
        &self,
        ffmpeg: &Path,
        path: &Path,
        info: &Info,
        hardware: Option<&str>,
        (from, goes_round, limit): (f64, bool, Option<f64>),
    ) -> Command {
        self.command_read_from(read_from(path, info, from), ffmpeg, path, info, hardware, (from, goes_round, limit))
    }

    /// [`Pictures::command`], where the file is read from ([`read_from`]) being known.
    fn command_read_from(
        &self,
        read: f64,
        ffmpeg: &Path,
        path: &Path,
        info: &Info,
        hardware: Option<&str>,
        (from, goes_round, limit): (f64, bool, Option<f64>),
    ) -> Command {
        let (w, h) = self.size;
        let (scale, format) = match self.planes {
            Some(_) if self.on_chip => (format!("scale_d3d11={w}:{h}:format=nv12,hwdownload,format=nv12"), "nv12"),
            // (Framed pictures of a video in the limited range are asked for with no range
            // named: they come in it, and naming it makes FFmpeg 5.1 pass every picture through
            // its scaler though there is nothing to change, an eighth more work on a Pi 5.)
            Some((PlaneLayout::Yuv420pFramed, Colours { full_range: false, .. })) => {
                (format!("scale={w}:{h}"), "yuv420p")
            }
            Some((layout, colours)) => {
                let range = if colours.full_range { "pc" } else { "tv" };
                (format!("scale={w}:{h}:out_range={range}"), layout.pixel_format())
            }
            // (Told the standard of a video that names none, where it is not the one FFmpeg
            // would take: the same colours as the video's planes are read with.)
            None if info.unnamed_hd => (format!("scale={w}:{h}:in_color_matrix=bt709"), "rgba"),
            None => (format!("scale={w}:{h}"), "rgba"),
        };
        let mut command = if self.on_chip {
            let mut command = quiet(ffmpeg);
            if let Some(decoder) = hardware {
                command.args(hwaccel_args(decoder));
            }
            command.args(["-hwaccel_output_format", "d3d11"]);
            command.args(self.light.arguments());
            if info.codec == Codec::Av1 && no_av1_aid() {
                command.args(["-c:v", "av1"]);
            }
            input(&mut command, path, (from, read), goes_round);
            command
        } else {
            picture_input(ffmpeg, path, ((from, read), goes_round), info, hardware, self.light)
        };
        #[cfg(test)]
        if hardware.is_some() && path.to_string_lossy().contains(tests::STOPS_ON_THE_CHIP) {
            command.arg("-xerror");
        }
        if let Some(limit) = limit {
            command.args(["-t", &format!("{limit:.6}")]);
        }
        let written = match self.planes {
            Some((PlaneLayout::Yuv420pFramed, _)) => "yuv4mpegpipe",
            _ => "rawvideo",
        };
        // Pictures are counted from the run's first. A run that begins inside a damaged stretch gets
        // its first from after it, and a film with pictures alone would go on that much ahead of its
        // time (with a sound, FFmpeg fills it): after a stop they are counted from where the run
        // starts, and the first is held from there.
        let start = if self.after_a_stop { ":start_time=0" } else { "" };
        command
            .args(["-an", "-sn", "-vf", &format!("fps={:.4}{start},{scale},setsar=1", info.fps)])
            .args(["-pix_fmt", format, "-f", written, "pipe:1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }
}

/// FFmpeg's decoding threads for a video taller than 1080 rows, on Linux: its own choice (one
/// more than the processor's threads, at most 16), but at most four with a chip's decoder, and
/// on the processor six for a run from the start and twelve for a run that jumps in part way
/// (`jumping`: a seek, a start point, a run started again where it was), whose first picture
/// waits while FFmpeg decodes from the keyframe before it ([`fewer_threads`]). A run keeps its
/// threads until it ends, so one that jumped holds the memory of twelve until the video ends or
/// its loop goes round. `None` on the Mac and Windows, which keep FFmpeg's own choice there: not
/// measured.
///
/// On r1 (a 16-core Ryzen, so FFmpeg's own 16; step1.2.md and the 16 Dec review fixes have the
/// measurements, at 4K on the processor):
/// - NVIDIA's decoder decodes 4K as fast with four as with FFmpeg's own number, holds 600 MB
///   against 740-850, and gives its first picture after a seek far sooner (601 ms against 1454
///   for a 4K HEVC video whose keyframe is 5 s back).
/// - The processor, after a seek to 5 s in a 4K30 HEVC video whose keyframe is at 0, gives its
///   first picture in 893 ms with six threads, 791 with eight, 740 with ten, 688 with twelve
///   and 672 with FFmpeg's own; playing, it holds 373, 411, 462, 530 and 624 MB. Videos whose
///   keyframes are closer (4K60 HEVC and H.264, 4K VP9) jump as fast with six as with more.
/// - Six decode 4K60 HEVC 3.4 times as fast as it plays (4.4 with FFmpeg's own), twelve 4.3.
fn threads_above_1080(hardware: Option<&str>, jumping: bool) -> Option<usize> {
    let processors = std::thread::available_parallelism().map_or(1, usize::from);
    cfg!(target_os = "linux").then(|| fewer_threads(processors, hardware.is_some(), jumping))
}

/// FFmpeg's own number of decoding threads for this many processor threads, but at most four
/// with a chip's decoder (`on_chip`), and without, six for a run from the start and twelve for
/// one that jumps in part way (`jumping`).
fn fewer_threads(processors: usize, on_chip: bool, jumping: bool) -> usize {
    let most = match (on_chip, jumping) {
        (true, _) => 4,
        (false, false) => 6,
        (false, true) => 12,
    };
    (processors + 1).min(most)
}

/// The first picture and the filter's startup errors arrive on different pipes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScaleStart {
    Waiting,
    Picture,
    Failed(&'static str),
}

impl ScaleStart {
    /// With no line, FFmpeg closed the picture pipe before a complete picture.
    fn failed(&mut self, line: Option<&str>) {
        if *self != Self::Waiting {
            return;
        }
        let why = match line {
            Some(line) => {
                ["Failed to configure output pad", "Failed to create input view", "Could not create the texture"]
                    .into_iter()
                    .find(|&message| line.contains(message))
            }
            None => Some("FFmpeg stopped before its first picture"),
        };
        if let Some(why) = why {
            *self = Self::Failed(why);
        }
    }
}

fn scale_failure(start: &Mutex<ScaleStart>) -> Option<&'static str> {
    match *start.lock().unwrap_or_else(PoisonError::into_inner) {
        ScaleStart::Failed(why) => Some(why),
        _ => None,
    }
}

/// A picture as FFmpeg gave it: RGBA pixels or planes with their layout and colours; its time in
/// the video, and when it was due on screen.
struct Decoded {
    width: u32,
    height: u32,
    bytes: Room,
    planes: Option<PlaneFormat>,
    at: f64,
    due: Instant,
}

/// The newest picture, waiting to be taken, and the room of one already shown, to fill again.
struct Slot {
    /// Its number among all the slots made: the video's name for whoever shows its pictures
    /// ([`Frames::feed`], [`crate::PictureSink::put_out`]).
    feed: u64,
    frame: Option<Decoded>,
    spare: Option<Room>,
    /// What the picture in `spare` was, while that is the last one lent and nothing has filled
    /// its room since: its size, its plane format, and its time in the video (see
    /// `again`).
    lent: Option<(u32, u32, Option<PlaneFormat>, f64)>,
    /// The picture in `frame` is the last one lent, made the newest again (see `again`): one
    /// the screens have had already.
    lent_again: bool,
    /// When the picture last lent was due on the screens.
    lent_due: Option<Instant>,
    /// A display took the picture in `frame` by itself when it was put out (`put`).
    frame_out: bool,
}

impl Default for Slot {
    fn default() -> Slot {
        static FEEDS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Slot {
            feed: FEEDS.fetch_add(1, Ordering::Relaxed),
            frame: None,
            spare: None,
            lent: None,
            lent_again: false,
            lent_due: None,
            frame_out: false,
        }
    }
}

impl Slot {
    /// Puts the newest picture in, keeping the room of one never taken to fill again. True when
    /// it replaced one the screens never had. A picture in a lent room is also put out to
    /// whoever shows such pictures by itself ([`crate::put_pictures_out_through`]), here, on
    /// the thread that timed it: a display shows it without waiting for the screens' thread.
    /// One a display took so is not one the screens never had.
    fn put(&mut self, frame: Decoded) -> bool {
        let out = match (frame.bytes.lent(), frame.planes, crate::room::sink()) {
            // (In whichever layout: a room is lent for three planes only where they are shown.)
            (Some(room), Some(_), Some(sink)) => sink.put_out(self.feed, room, (frame.width, frame.height), frame.due),
            _ => false,
        };
        let out_before = std::mem::replace(&mut self.frame_out, out);
        let lent_again = std::mem::take(&mut self.lent_again);
        let Some(missed) = self.frame.replace(frame) else { return false };
        self.spare = Some(missed.bytes);
        self.lent = None;
        !lent_again && !out_before
    }

    /// As [`Slot::put`], with the video's counts kept: a picture a display took by itself is
    /// shown, counted here once (and not again when the screens' thread takes it too); one
    /// that replaced a picture the screens never had says so. True for that last.
    fn put_counted(&mut self, frame: Decoded, pace: &crate::pace::Pace) -> bool {
        let (at, due) = (frame.at, frame.due);
        let replaced = self.put(frame);
        if replaced {
            pace.replaced_untaken();
        }
        if self.frame_out {
            pace.taken(at, due);
        }
        replaced
    }

    /// Makes the last picture lent the newest again, if no later one has come and its room has
    /// not been filled: a video that is paused, or stands on its last picture, has given the
    /// only picture it will give until it moves.
    fn again(&mut self, now: Instant) {
        if self.frame.is_none()
            && let Some((width, height, planes, at)) = self.lent.take()
            && let Some(bytes) = self.spare.take()
        {
            self.frame = Some(Decoded { width, height, bytes, planes, at, due: now });
            self.frame_out = false;
            self.lent_again = true;
        }
    }

    /// Room for a picture of `len` bytes: a picture's that has been shown, or new (`planes`:
    /// for a picture that comes as planes, three of them or two, which may be read into lent
    /// memory).
    fn room(&mut self, len: usize, planes: Option<PlaneLayout>) -> Room {
        // Lent memory that holds the picture last lent is the display's own, and the display
        // may show it still: it is left as it is, and stays the picture to lend again.
        let shown = self.lent.is_some() && self.spare.as_ref().is_some_and(|spare| spare.lent().is_some());
        if !shown {
            self.lent = None;
            // (A lent room is not filled again from here, though nobody took its picture: a
            // display may have shown it by itself, `put`. Let go, it is back with its lender,
            // which lends only a room no display shows.)
            let plain = |spare: &Room| spare.len() == len && !spare.is_decoded() && spare.lent().is_none();
            if let Some(spare) = self.spare.take().filter(plain) {
                return spare;
            }
        }
        match planes {
            Some(layout) => Room::for_planes(len, layout.three()),
            None => Room::of(len),
        }
    }
}

impl Frames {
    /// The newest picture, if one has come since the last was taken, as RGBA pixels. Pictures
    /// that come as planes (a player opened to lend them) are only lent, by
    /// [`Frames::next_with`]: this takes them and gives nothing.
    pub fn next(&self) -> Option<Frame> {
        self.pace.looked();
        let (decoded, counted) = {
            let mut slot = self.slot.lock().ok()?;
            (slot.frame.take()?, std::mem::take(&mut slot.frame_out))
        };
        // (One a display took by itself as it was put out was counted then.)
        if !counted {
            self.pace.taken(decoded.at, decoded.due);
        }
        decoded.planes.is_none().then_some(Frame {
            width: decoded.width,
            height: decoded.height,
            rgba: decoded.bytes.into_bytes(),
        })
    }

    pub(crate) fn pace(&self) -> Arc<crate::pace::Pace> {
        self.pace.clone()
    }

    /// Lends the newest picture, as [`crate::Frames::next_with`] says; its room is then filled
    /// with a later picture, not let go.
    pub fn next_with<R>(&self, show: impl FnOnce(Lending<'_>) -> R) -> Option<R> {
        self.pace.looked();
        let (decoded, counted) = {
            let mut slot = self.slot.lock().ok()?;
            (slot.frame.take()?, std::mem::take(&mut slot.frame_out))
        };
        // (One a display took by itself as it was put out was counted then.)
        if !counted {
            self.pace.taken(decoded.at, decoded.due);
        }
        let (width, height) = (decoded.width, decoded.height);
        let made = match decoded.planes {
            None => show(Lending::Rows(&crate::Lent::rgba(width, height, &decoded.bytes))),
            Some((PlaneLayout::Packed, colours)) => {
                let room = decoded.bytes.lent()?;
                let unpack = |into: &mut Vec<u8>| decoded.bytes.unpack(into);
                let line = |y, luma: &mut [u8], pairs: &mut [u8]| decoded.bytes.line(y, luma, pairs);
                let packed = crate::Packed { width, height, colours, room, unpack: &unpack, line: &line };
                show(Lending::Packed(&packed))
            }
            Some((layout, colours)) => {
                let planes = layout.read(width, height, &decoded.bytes, colours)?;
                show(Lending::Planes(&Planes { room: decoded.bytes.lent(), ..planes }))
            }
        };
        if let Ok(mut slot) = self.slot.lock() {
            slot.spare = Some(decoded.bytes);
            slot.lent = Some((width, height, decoded.planes, decoded.at));
            slot.lent_due = Some(decoded.due);
        }
        Some(made)
    }

    /// When the picture last lent was due on the screens.
    pub fn lent_due(&self) -> Option<Instant> {
        self.slot.lock().ok()?.lent_due
    }

    /// Whether the video has given a picture yet: one waits to be taken, or one was lent.
    pub fn has_picture(&self) -> bool {
        self.slot.lock().is_ok_and(|slot| slot.frame.is_some() || slot.lent_due.is_some())
    }

    /// The video's number, as its pictures are put out under ([`crate::PictureSink::put_out`]).
    pub fn feed(&self) -> Option<u64> {
        Some(self.slot.lock().ok()?.feed)
    }

    /// The picture last lent is lent once more by the next [`Frames::next_with`], unless a
    /// later one has come (see [`crate::Frames::lend_again`]).
    pub fn lend_again(&self) {
        if let Ok(mut slot) = self.slot.lock() {
            slot.again(Instant::now());
        }
    }
}

/// Testing aid: SOFTPRESENTER_VIDEO_RGBA=1 has FFmpeg give videos requested as planes as RGBA
/// pixels it converts on the processor, as before, rather than as planes the GPU turns into
/// colours: to compare the two ways, or to go back to the old one with no new build.
fn rgba_forced() -> bool {
    static FORCED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FORCED.get_or_init(|| std::env::var_os("SOFTPRESENTER_VIDEO_RGBA").is_some_and(|value| value != "0"))
}

/// How a run of FFmpeg's place in the video is read from its clock.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Course {
    /// FFmpeg takes the video round and round by itself (`-stream_loop`, see
    /// [`Info::loops_itself_from`]): the place goes round at `length`. Any other run stops at
    /// its end, and so does its place (a looping video's next pass is a run of its own).
    goes_round: bool,
    /// What the place stays within: the pictures' length for a looping video, which goes round
    /// where its pictures do; the whole file's otherwise.
    length: Option<f64>,
    /// The place until the run's clock starts, with its first picture: where it begins; for a
    /// looping video's next pass, the end of the pass before, whose last picture is still on
    /// the screens meanwhile.
    waiting_at: f64,
}

impl Course {
    /// The place of a run begun `from` seconds in, timed by `clock`.
    fn at(self, from: f64, clock: &Clock) -> f64 {
        match clock.elapsed() {
            Some(played) => within(from + played, self.length, self.goes_round),
            None => self.waiting_at,
        }
    }
}

/// A run's pictures being started again beside the ones still shown (see [`crate::behind`]).
struct Starting {
    /// The first picture and the rest, from the thread waiting for it, with how many seconds
    /// of pictures a second the decoder gave before it (a try; without end otherwise);
    /// nothing, if none came.
    coming: std::sync::mpsc::Receiver<(Vec<u8>, PicturePipe, f64)>,
    first: Option<(Vec<u8>, PicturePipe, f64)>,
    /// A try of fuller decoding ([`Verdict::TryFuller`]): the pictures before go on at their
    /// own pace, and it takes over only if it was fast enough and in time.
    trial: bool,
    /// Whether that was looked at.
    judged: bool,
    light: Light,
    /// When on the clock the first picture is due, and the next pass's time (see [`Again`]).
    due: f64,
    next_pass: Option<f64>,
}

/// Ends programs started for a run's pictures, and waits for each to be gone.
fn end_all(children: &mut Vec<Child>) {
    for mut child in children.drain(..) {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Where in a video FFmpeg stopped part way, kept from run to run.
#[derive(Default)]
struct Stops {
    /// The last such place, gone on from.
    last: Option<f64>,
    /// One after which there was nothing more, or not a second of it, as in a file damaged there:
    /// stopped there once more, the video goes round or ends at once.
    nothing_after: Option<f64>,
}

impl Stops {
    /// A run stopped part way at `at`: whether the video is to go on from there. `spent`: that run went
    /// on from a stop itself, and gave less than a second.
    fn goes_on(&mut self, at: f64, spent: bool) -> bool {
        if spent {
            self.nothing_after = self.last.take().or(self.nothing_after);
            return false;
        }
        let again = self.nothing_after.is_some_and(|place| (at - place).abs() < 1.0);
        self.last = (!again).then_some(at);
        !again
    }
}

/// Where a run's pictures are started again to be with the clock (see [`crate::behind`]): the
/// place in the video for FFmpeg (where from, whether it goes round by itself, and how much at
/// most), when on the clock the first picture is due, and, started part way through a pass of a
/// looping video FFmpeg was taking round, when on the clock the next pass begins.
struct Again {
    place: (f64, bool, Option<f64>),
    due: f64,
    next_pass: Option<f64>,
}

impl Again {
    /// Where pictures started again begin, to be with the clock when it reads `at`, in a run
    /// begun `from` seconds into the video: the place in the video for FFmpeg, the clock's time
    /// its first picture is due at (on the pictures' own times, `fps` a second), and, for a
    /// looping video FFmpeg was taking round (`round`: the length of a pass; by itself from the
    /// video's start, or from part way in with a second FFmpeg from the start following it),
    /// when its next pass begins: started part way through a pass FFmpeg plays to the pass's
    /// end, and is started going round again there. Any other run plays `limit` seconds at
    /// most, of a video `length` long. `None` in a video's last second.
    fn at(at: f64, fps: f64, from: f64, round: Option<f64>, limit: Option<f64>, length: Option<f64>) -> Option<Again> {
        let at = (at * fps).ceil() / fps;
        if let Some(length) = round {
            let place = from + at;
            let pass = (place / length).floor();
            let (into, next) = (place - pass * length, (pass + 1.0) * length - from);
            return Some(if length - into < 1.0 {
                Again { place: (0.0, true, None), due: next, next_pass: None }
            } else {
                Again { place: (into, false, None), due: at, next_pass: Some(next) }
            });
        }
        let left = limit.map(|limit| limit - at).or(length.map(|length| length - from - at));
        if left.is_some_and(|left| left < 1.0) {
            return None;
        }
        Some(Again { place: (from + at, false, limit.map(|limit| limit - at)), due: at, next_pass: None })
    }

    /// The same, with FFmpeg giving `before` seconds of pictures ahead of the first (for its
    /// speed to be measured on them); `None` where there aren't that many before it.
    fn with_before(self, before: f64) -> Option<Again> {
        let (from, goes_round, most) = self.place;
        (!goes_round && from >= before)
            .then(|| Again { place: (from - before, false, most.map(|most| most + before)), ..self })
    }
}

/// One run of FFmpeg from a point in the video: its programs and the threads reading them.
struct Run {
    from: f64,
    course: Course,
    clock: Arc<Clock>,
    stop: Arc<AtomicBool>,
    ended: Arc<AtomicBool>,
    /// A looping video's pictures ran out: FFmpeg could not start the file again by itself
    /// (it can't for one it can't seek in, such as many FLV files), so the player does.
    ran_out: Arc<AtomicBool>,
    /// FFmpeg stopped part way through the video (see [`stopped_part_way`]) after giving pictures,
    /// and nothing says that the graphics chip is why: it is started again from there.
    cut_off: Arc<AtomicBool>,
    /// Begun later than the video's very start, it gave no picture and FFmpeg named nothing wrong,
    /// and the video has given none before, or this is its start point: whether it plays at all is
    /// for a run from its start to say.
    none_there: Arc<AtomicBool>,
    /// FFmpeg, asked to decode on the graphics chip, stopped before its first picture (most
    /// likely the chip's decoder couldn't be set up), or gives no more pictures (see
    /// [`Fruitless`]), or stopped with errors in the middle of the video: the player asks again
    /// without it.
    hardware_failed: Arc<AtomicBool>,
    /// With `hardware_failed`, on a run the computer's own H.264 decoder was asked for: it had
    /// no place for the video.
    chip_refused: Arc<AtomicBool>,
    /// The run's pictures come from one of the computer's own decoders, and which.
    on_own_decoder: bool,
    own: Option<Own>,
    /// Decoding on the processor, FFmpeg gives no pictures of a video that has given none (see
    /// [`Fruitless`]): it is stopped, with a problem.
    given_up: Arc<AtomicBool>,
    /// It goes on without a decoder that gave up in the middle of the video (see
    /// `Direct::went_on`).
    went_on: bool,
    /// What FFmpeg said of the chip decoder's device (see [`DeviceWords`]).
    device: Arc<Mutex<DeviceWords>>,
    /// Present on runs that use the Direct3D 11 scaler.
    scale_start: Option<Arc<Mutex<ScaleStart>>>,
    #[cfg(target_os = "linux")]
    drm_start: Option<(Instant, Arc<OnceLock<bool>>)>,
    /// FFmpeg said it went on decoding without the graphics chip, and why (see
    /// [`fell_back_to_processor`]).
    fallback: Arc<Mutex<Option<String>>>,
    /// The first line FFmpeg's pictures program said, if any (for the log, when it stops).
    said: Arc<Mutex<String>>,
    problem: Arc<Mutex<Option<String>>>,
    children: Vec<Child>,
    /// The FFmpeg giving the pictures now: the pictures' thread ends it and starts another
    /// when the pictures fall behind the sound (see [`crate::behind`]).
    pictures: Arc<Mutex<Vec<Child>>>,
    /// How light the pictures are decoded now (a [`Light`]'s step).
    light: Arc<AtomicU8>,
    threads: Vec<JoinHandle<()>>,
    sound: Option<Arc<Sound>>,
}

impl Run {
    /// How light its pictures are decoded now.
    fn light(&self) -> Light {
        Light::from_step(self.light.load(Ordering::Relaxed))
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // Ending the programs closes their pipes, which ends the threads reading them.
        for child in &mut self.children {
            let _ = child.kill();
            let _ = child.wait();
        }
        // With the lock held: the pictures' thread starts no other after this (it looks at
        // `stop` with the lock held too).
        for mut child in self.pictures.lock().unwrap_or_else(PoisonError::into_inner).drain(..) {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(sound) = &self.sound {
            sound.end_passes();
        }
        // A run whose decoder (the computer's own) has stopped answering is not waited for:
        // its thread may be held in the kernel for many seconds, opening or closing the
        // decoder, and ends by itself after that. The video goes on without it meanwhile.
        if self.own.is_some_and(|own| crate::chip::stopped(own).is_some()) {
            self.threads.clear();
        }
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// A video playing through FFmpeg, with its sound, as the player's own thread holds it (see
/// [`Player`]): everything here that waits (FFmpeg's programs being started and ended, the
/// sound output being opened) is done on that thread only.
struct Direct {
    path: PathBuf,
    info: Info,
    size: (u32, u32),
    /// The colours of its pictures when they come as planes; `None` when they come as RGBA.
    planes: Option<Colours>,
    looping: bool,
    range: crate::PlaybackRange,
    paused: bool,
    volume: f32,
    /// The hardware decoder FFmpeg is asked to use, until it has failed for this video.
    hardware: Option<&'static str>,
    /// How light its pictures are decoded: as videos of its kind last had to be, and lighter
    /// once its own fall behind its sound (see [`crate::behind`]); kept through seeks and loops.
    light: Light,
    /// The choice after the first start, kept through seeks and loops.
    scale_on_chip: Option<bool>,
    /// The video as it was when GPU scaling was tried.
    scale_stamp: Option<Stamp>,
    /// The next start is a software retry from the point where DRM gave no picture.
    #[cfg(target_os = "linux")]
    drm_retry: bool,
    /// Something to say in the log once, such as that the graphics chip couldn't decode it.
    note: Option<String>,
    /// The kind of video the graphics chip's decoder failed on before this video gave any
    /// picture: remembered (see [`DECODER_FAILED`]) once FFmpeg's own decoder gives its first.
    fell_back: Option<DecoderKind>,
    /// The next run goes on in the middle of the video without the chip's decoder, which gave no
    /// more pictures there.
    went_on: bool,
    /// The start point found to be past the video's last picture: it is as none
    /// ([`crate::PlaybackRange::played`]).
    start_past: Option<f64>,
    /// Where the video was asked to go before it had given a picture, and gave none: gone to again
    /// once a run from its start has given one.
    then_to: Option<f64>,
    stops: Arc<Mutex<Stops>>,
    /// Another player gave pictures of the video before this one took over in the middle: where no
    /// more come, it has ended (see [`Player::open`]).
    played: bool,
    /// What asked for the start of FFmpeg still to be made, in the order asked, for the log
    /// (see [`started_again_words`]).
    why: Vec<String>,
    /// The start still to be made begins a looping video's next pass, the run before having
    /// reached its end (see [`Direct::start_again_from`]).
    going_round: bool,
    /// A looping run from part way in is followed by the video from its start
    /// ([`joins_start`]): asked for by whoever opened it ([`Player::join_start`]).
    joins_start: bool,
    /// The computer's own H.264 decoder this video has, between two of its runs (a seek, a
    /// going round): the next run goes on with it.
    kept_decoder: crate::chip::KeptDecoder,
    slot: Arc<Mutex<Slot>>,
    /// When the first picture of all came (see [`Player::ready`]).
    first: Arc<OnceLock<Instant>>,
    /// How its pictures reach the screens (see [`crate::pace`]).
    pace: Arc<crate::pace::Pace>,
    /// The sound output, tapped for the screens that send sound (see [`crate::sound`]).
    stream: Option<crate::sound::Output>,
    run: Option<Run>,
}

impl Direct {
    /// A video FFmpeg has said `info` of, not started yet (see [`Direct::start_at`]), paused at
    /// its start: its pictures as planes where `planes` asks for them and the video allows
    /// (see [`colours_of`]). Opens the sound output, for a video with sound.
    fn new(
        path: &Path,
        info: Info,
        planes: bool,
        hardware: Option<&'static str>,
        begin: Begin,
        (slot, first, pace): (Arc<Mutex<Slot>>, Arc<OnceLock<Instant>>, Arc<crate::pace::Pace>),
    ) -> Direct {
        let stream = if info.sound { crate::sound::Output::open().ok() } else { None };
        let planes = info.colours.filter(|_| planes && !rgba_forced());
        // Planes take any size, odd sides too; one that fits is asked for as it is, so FFmpeg
        // has nothing to scale.
        let size = match planes {
            Some(_) if info.width <= MAX_W && info.height <= MAX_H => (info.width, info.height),
            _ => fitted(&info, MAX_W, MAX_H),
        };
        Direct {
            path: path.to_owned(),
            info,
            size,
            planes,
            looping: begin.engine_looping(),
            range: begin.range,
            paused: true,
            volume: 1.0,
            hardware,
            light: light_at_start(
                stays_with_sound(ON_PI, crate::room::planes_lent()),
                remembered_light(&LIGHT, LightKind::of(hardware, &info, planes.is_some())),
            ),
            scale_on_chip: None,
            scale_stamp: None,
            #[cfg(target_os = "linux")]
            drm_retry: false,
            note: None,
            fell_back: None,
            went_on: false,
            start_past: None,
            then_to: None,
            stops: Arc::default(),
            played: false,
            why: Vec::new(),
            going_round: false,
            joins_start: false,
            kept_decoder: Arc::default(),
            slot,
            first,
            pace,
            stream,
            run: None,
        }
    }

    /// Starts FFmpeg from a point, in place of any run before.
    fn start_at(&mut self, from: f64, #[cfg(target_os = "linux")] told: &Arc<Mutex<Told>>) -> Result<(), String> {
        // A looping video's next pass: its last picture stays on the screens until this run's
        // first comes, and the place stays at its end meanwhile; that while counts in the pace.
        let going_round = std::mem::take(&mut self.going_round);
        let ended_at = self.position();
        let scale_start = self.run.as_ref().and_then(|run| run.scale_start.clone());
        if let Some(run) = &self.run {
            self.light = run.light();
        }
        self.leave_declined_chip();
        self.run = None;
        // (A decoder of the computer's own left by the run before is for a run on it only.)
        if chip::own(self.hardware).is_none()
            && let Ok(mut kept) = self.kept_decoder.lock()
        {
            *kept = None;
        }
        // A seek can arrive just as the run it replaces reports a scaler failure.
        if let Some(why) = scale_start.as_deref().and_then(scale_failure) {
            self.remember_scale_failure(why);
        }
        if going_round {
            self.pace.went_round();
        } else {
            self.pace.break_run();
        }
        let ffmpeg = tool("ffmpeg").ok_or_else(|| missing(&self.path))?;
        #[cfg(target_os = "linux")]
        let drm_retry = {
            if self.hardware == Some(DRM) && DRM_FAILED.load(Ordering::Relaxed) {
                self.hardware = None;
            }
            std::mem::take(&mut self.drm_retry).then(|| (Arc::clone(told), shown_name(&self.path)))
        };
        #[cfg(target_os = "linux")]
        let drm_first = (self.hardware == Some(DRM)).then(|| Arc::new(OnceLock::new()));
        let (start_point, end_point) = self.range.played(self.start_past).bounds(self.info.duration);
        let from = if self.range.starts_at == Some(from) { start_point } else { from.max(start_point) };
        let from = if self.looping {
            end_point.map_or(from, |end| from.min((end - 0.05).max(start_point)))
        } else {
            within_its_pictures(from, start_point, end_point, self.info.pictures, self.info.fps)
        };
        // A looping video asked to go to within its last two pictures goes round from its start
        // now: FFmpeg gives one picture from there, or none from part way into the last.
        let last_two = |length: f64| from > length - 2.0 / self.info.fps.max(1.0);
        let from = if self.looping && self.info.pictures.is_some_and(last_two) { start_point } else { from };
        let limit = end_point
            .filter(|end| self.range.ends_at.is_some() && self.info.duration.is_none_or(|length| *end < length))
            .map(|end| end - from);
        // Only a run from the very start of a looping video is taken round by FFmpeg itself; any
        // other plays to its end once, and the next pass starts from the start
        // (`start_again_from`).
        let goes_round = self.looping && self.info.loops_itself_from(from);
        let joins = self.joins_start
            && self.looping
            && joins_start(&self.info, from, start_point, limit.is_some() || self.range.ends_at.is_some());
        let sound_limit = self.info.sound_limit(self.looping, from, limit);
        let course = Course {
            goes_round,
            length: if self.looping { self.info.pictures } else { self.info.duration },
            waiting_at: if going_round { ended_at } else { from },
        };
        let clock = Arc::new(Clock::default());
        clock.set_paused(self.paused);
        let stop = Arc::new(AtomicBool::new(false));
        let ended = Arc::new(AtomicBool::new(false));
        let ran_out = Arc::new(AtomicBool::new(false));
        let cut_off = Arc::new(AtomicBool::new(false));
        let none_there = Arc::new(AtomicBool::new(false));
        let hardware_failed = Arc::new(AtomicBool::new(false));
        let chip_refused = Arc::new(AtomicBool::new(false));
        let given_up = Arc::new(AtomicBool::new(false));
        // Goes on without the chip's decoder in the middle of the video.
        let went_on = std::mem::take(&mut self.went_on);
        // Such a one that ends there (a file cut short) has only ended, as has one another player
        // gave pictures of.
        let has_played = went_on || self.played;
        let device_words: Arc<Mutex<DeviceWords>> = Arc::default();
        let planes = self.planes.map(|colours| (PlaneLayout::for_run(&self.info, self.hardware), colours));
        let on_chip = scale_on_chip(cfg!(windows), &self.info, self.hardware, planes, || {
            if self.scale_on_chip == Some(false) || !patched_ffmpeg(&ffmpeg) {
                return false;
            }
            if self.scale_on_chip == Some(true) {
                return true;
            }
            self.scale_stamp = Stamp::of(&self.path);
            self.scale_stamp.is_none_or(|stamp| SCALE_FAILED.lock().get(&self.path, stamp).is_none())
        });
        self.scale_on_chip = Some(on_chip);
        let scale_start = on_chip.then(|| Arc::new(Mutex::new(ScaleStart::Waiting)));
        let fallback: Arc<Mutex<Option<String>>> = Arc::default();
        let first_error: Arc<Mutex<String>> = Arc::default();
        let problem = Arc::new(Mutex::new(None));
        let mut run = Run {
            from,
            course,
            clock: clock.clone(),
            stop: stop.clone(),
            ended: ended.clone(),
            ran_out: ran_out.clone(),
            cut_off: cut_off.clone(),
            none_there: none_there.clone(),
            hardware_failed: hardware_failed.clone(),
            chip_refused: chip_refused.clone(),
            on_own_decoder: chip::own(self.hardware).is_some(),
            own: chip::own(self.hardware),
            given_up: given_up.clone(),
            went_on,
            device: device_words.clone(),
            scale_start: scale_start.clone(),
            #[cfg(target_os = "linux")]
            drm_start: drm_first.as_ref().map(|first| (Instant::now(), Arc::clone(first))),
            fallback: fallback.clone(),
            said: first_error.clone(),
            problem: problem.clone(),
            children: Vec::new(),
            pictures: Arc::default(),
            light: Arc::new(AtomicU8::new(self.light.step())),
            threads: Vec::new(),
            sound: None,
        };
        // The pictures: a fixed rate and size, so each picture's time and length are known.
        // Planes are asked for in the range their colours are taken in: the one the video says,
        // so FFmpeg has nothing to convert (a picture in another is converted to it).
        let (w, h) = self.size;
        let frame_len = if planes.is_some() { Planes::bytes(w, h) } else { (w as usize) * (h as usize) * 4 };
        let fps = self.info.fps;
        let light = self.light;
        // The computer's own decoder takes only the video's access units, untouched.
        let decoded_here = planes.map(|(_, colours)| colours).zip(chip::own(self.hardware));
        // From the very start there is no damage before its first picture that a stop could have met.
        let after_a_stop = went_on && from > 0.0;
        let read = read_from(&self.path, &self.info, from);
        let mut pictures = match decoded_here {
            Some((_, own)) => chip::command(&ffmpeg, &self.path, (from, read), goes_round, limit, own),
            None => Pictures { size: self.size, planes, on_chip, light, after_a_stop }.command_read_from(
                read,
                &ffmpeg,
                &self.path,
                &self.info,
                self.hardware,
                (from, goes_round, limit),
            ),
        };
        #[cfg(test)]
        if tests::refuses_a_start(&self.path) {
            return Err("FFmpeg could not be started: refused, as the test says".to_owned());
        }
        let mut child = pictures.spawn().map_err(|e| format!("FFmpeg could not be started: {e}"))?;
        let (Some(out), Some(errors)) = (child.stdout.take(), child.stderr.take()) else {
            return Err("FFmpeg could not be started.".to_owned());
        };
        // FFmpeg's own pictures are the pictures' thread's to end and start again, when they
        // fall behind the sound (see `crate::behind`); the computer's own decoder's are not.
        let keep = |run: &mut Run, child: Child| match decoded_here {
            Some(_) => run.children.push(child),
            None => run.pictures.lock().unwrap_or_else(PoisonError::into_inner).push(child),
        };
        keep(&mut run, child);
        // The same from its start, going round by itself, to follow this run's last picture
        // (`joins_start`). It decodes its first pictures and waits with its pipe full. One
        // that can't be started is done without: the run ends at the video's end as before.
        let mut then = None;
        if joins {
            let read = read_from(&self.path, &self.info, start_point);
            let mut round = match decoded_here {
                Some((_, own)) => chip::command(&ffmpeg, &self.path, (start_point, read), true, None, own),
                None => Pictures { size: self.size, planes, on_chip, light, after_a_stop: false }.command_read_from(
                    read,
                    &ffmpeg,
                    &self.path,
                    &self.info,
                    self.hardware,
                    (start_point, true, None),
                ),
            };
            round.stderr(Stdio::null());
            if let Ok(mut child) = round.spawn() {
                then = child.stdout.take();
                keep(&mut run, child);
            }
        }
        let joined = then.is_some();
        run.course.goes_round = goes_round || joined;
        // What FFmpeg says is read as it says it, keeping only the first line, and whether it
        // said it went on without the graphics chip: left unread, a video that keeps logging
        // errors would fill the pipe and stop FFmpeg, and the video.
        let kept_error = first_error.clone();
        let (scale_errors, stop_errors) = (scale_start.clone(), stop.clone());
        let device_said = device_words;
        let name_errors = shown_name(&self.path);
        let on_hardware = self.hardware.is_some();
        let fruitless = Fruitless::of_a_run(decoded_here.is_some());
        let (fruitless_errors, given_up_v) = (fruitless.clone(), given_up.clone());
        let (clock_e, played) = (clock.clone(), self.played);
        let (failed_errors, problem_errors, first_picture) =
            (hardware_failed.clone(), problem.clone(), self.first.clone());
        let drained = std::thread::spawn(move || {
            let mut errors = std::io::BufReader::new(errors);
            let (mut line, mut previous) = (Vec::new(), String::new());
            while std::io::BufRead::read_until(&mut errors, b'\n', &mut line).is_ok_and(|read| read > 0) {
                let said = String::from_utf8_lossy(&line);
                if let Some(start) = &scale_errors {
                    let mut start = start.lock().unwrap_or_else(PoisonError::into_inner);
                    if !stop_errors.load(Ordering::Relaxed) {
                        start.failed(Some(&said));
                    }
                }
                if let Ok(mut first) = kept_error.lock()
                    && first.is_empty()
                    && !said.trim().is_empty()
                {
                    *first = said.trim().chars().take(300).collect();
                }
                if let Some(fruitless) = &fruitless_errors
                    && !said.trim().is_empty()
                    && !stop_errors.load(Ordering::Relaxed)
                    && !given_up_v.load(Ordering::Relaxed)
                    && fruitless.lock().unwrap_or_else(PoisonError::into_inner).line(
                        &said,
                        Instant::now(),
                        Fruitless::most(
                            on_hardware,
                            (played || first_picture.get().is_some()) && (!goes_round || clock_e.has_picture()),
                        ),
                    )
                {
                    if on_hardware {
                        failed_errors.store(true, Ordering::Relaxed);
                    } else {
                        let first = kept_error.lock().map(|first| first.clone()).unwrap_or_default();
                        if let Ok(mut problem) = problem_errors.lock() {
                            problem.get_or_insert(unplayable(&name_errors, &first));
                        }
                        given_up_v.store(true, Ordering::Relaxed);
                    }
                }
                if !said.trim().is_empty() {
                    if let Some(why) = fell_back_to_processor(&previous, &said)
                        && let Ok(mut kept) = fallback.lock()
                    {
                        kept.get_or_insert(why);
                    }
                    device_said.lock().unwrap_or_else(PoisonError::into_inner).read(&said);
                    previous.clear();
                    previous.push_str(said.trim());
                }
                line.clear();
            }
        });
        let sound_drives = self.info.sound && self.stream.is_some();
        // Where the sound card's own delay is known (a Room box), the pictures wait for the
        // sound's way to the speakers less their own way to the display (see `picture_wait`).
        let heard_after = self
            .stream
            .as_ref()
            .and_then(crate::sound::Output::heard_after)
            .filter(|_| sound_drives)
            .map(|heard| heard.block);
        let slot = self.slot.clone();
        let pace = self.pace.clone();
        let looping = self.looping;
        let (clock_v, stop_v, ended_v) = (clock.clone(), stop.clone(), ended.clone());
        let name = shown_name(&self.path);
        let first = self.first.clone();
        // Where the run's pictures end, the first time round where it is taken round without the player: one
        // that stops with errors before that has given up in the middle, and started again from its
        // start with the same decoder it would show its first part over and over.
        let end = limit.map(|limit| from + limit).or(self.info.pictures);
        let began = Instant::now();
        let later = from > start_point;
        let gave_before = self.first.get().is_some();
        let near_end = begins_at_their_end(from, self.info.pictures, fps);
        // How long its last picture stands, for a run that begins in it.
        let left = end.map(|end| end - from);
        if let Some((colours, own)) = decoded_here {
            let run_of = chip::ChipRun {
                hardware_failed,
                refused: chip_refused,
                stop: stop_v,
                ended: ended_v,
                ran_out,
                none_there,
                clock: clock_v,
                slot,
                pace,
                first,
                heard_after,
                sound_drives,
                from,
                later,
                has_played,
                left,
                start: self.info.start,
                limit,
                looping,
                fps,
                colours,
                own,
                kept: self.kept_decoder.clone(),
            };
            chip::spawn(out, then, run_of, &mut run.threads);
        } else {
            // (Each FFmpeg's pictures are read as it writes them: see `PicturePipe`.)
            let framed = planes.is_some_and(|(layout, _)| layout == PlaneLayout::Yuv420pFramed).then_some(frame_len);
            let pipe = move |out: std::process::ChildStdout| PicturePipe::new(out, framed);
            let mut out: Box<dyn Read + Send> = match then {
                Some(then) => Box::new(pipe(out).chain(pipe(then))),
                None => Box::new(pipe(out)),
            };
            #[cfg(test)]
            {
                out = tests::cut_short(&self.path, out, frame_len);
            }
            // Starts the pictures' FFmpeg again from a place in the video, decoded as said, ending
            // the ones before unless they are to be kept (the one giving pictures, while the next
            // pass's gets ready): for pictures that fell behind the sound (see `crate::behind`).
            // What it says is not read (a start that gives no picture is seen by that).
            let again = {
                let (ffmpeg, path, info, hardware, size) =
                    (ffmpeg.clone(), self.path.clone(), self.info, self.hardware, self.size);
                let (stop, children) = (stop.clone(), run.pictures.clone());
                move |light: Light, place: (f64, bool, Option<f64>), keep: bool| -> Option<PicturePipe> {
                    // (Of a run that goes on after a stop, these too may begin inside the damage.)
                    let after_a_stop = after_a_stop && place.0 > 0.0;
                    let mut command = Pictures { size, planes, on_chip, light, after_a_stop }
                        .command(&ffmpeg, &path, &info, hardware, place);
                    command.stderr(Stdio::null());
                    let mut children = children.lock().unwrap_or_else(PoisonError::into_inner);
                    if !keep {
                        end_all(&mut children);
                    }
                    if stop.load(Ordering::Relaxed) {
                        return None;
                    }
                    let mut child = command.spawn().ok()?;
                    let out = child.stdout.take().map(pipe);
                    children.push(child);
                    out
                }
            };
            // Where pictures started again begin, to be with the clock when it reads `at` (see
            // `Again::at`). A run FFmpeg takes round, by itself or joined by a second from the
            // start, goes round every `length` from where it began.
            let round = course.length.filter(|length| (goes_round || joined) && limit.is_none() && *length > 0.0);
            let stops = self.stops.clone();
            // Where its pictures end: at its end point, if they last that long.
            let pictures_end = end.into_iter().chain(self.info.pictures).reduce(f64::min);
            let again_from = move |at: f64| Again::at(at, fps, from, round, limit, course.length);
            // The pictures' FFmpeg before the newest has given its last picture: it is ended.
            let only_newest = {
                let children = run.pictures.clone();
                move || {
                    let mut children = children.lock().unwrap_or_else(PoisonError::into_inner);
                    let newest = children.pop();
                    end_all(&mut children);
                    children.extend(newest);
                }
            };
            // The pictures' FFmpeg started last, for a try that isn't taken, is ended.
            let end_newest = {
                let children = run.pictures.clone();
                move || {
                    let mut children = children.lock().unwrap_or_else(PoisonError::into_inner);
                    if children.len() > 1
                        && let Some(mut newest) = children.pop()
                    {
                        let _ = newest.kill();
                        let _ = newest.wait();
                    }
                }
            };
            let lighter = run.light.clone();
            let kind = LightKind::of(self.hardware, &self.info, self.planes.is_some());
            run.threads.push(std::thread::spawn(move || {
                let mut shown: u64 = 0;
                let mut drained = Some(drained);
                let feed = slot.lock().map_or(0, |slot| slot.feed);
                // The FFmpeg giving the pictures now: how many it has given, and when on the clock
                // its first is due (the run's first FFmpeg, when the clock starts; one started
                // again, where the clock was to be by then).
                let (mut given, mut begins): (u64, f64) = (0, 0.0);
                let (mut started_again, mut next_pass) = (false, None::<f64>);
                // The next pass's FFmpeg, started ahead of the pass's time so that its first picture
                // is ready then (started at the end of this pass's, its first pictures came after
                // their time: 0.4 s after, on a 2014 Mac mini).
                let mut ahead: Option<PicturePipe> = None;
                // Pictures being started again, while the ones before go on being shown: the
                // screens stood for 1.5 s on a 2014 Mac mini while the FFmpeg before was ended first.
                let mut starting: Option<Starting> = None;
                let stays = stays_with_sound(ON_PI, crate::room::planes_lent());
                let mut behind = Behind::on(stays, fps, light);
                // (For `Behind::early`: FFmpeg was started just before this thread.)
                let thread_began = Instant::now();
                // The room of a picture skipped, for the next.
                let mut room: Option<Room> = None;
                // How long after its time on the clock a picture is put out, where the sound card's
                // delay is known (see `picture_wait`): the rule is told the clock less this, so a
                // picture put out at its time and its wait is in time. As of the last picture.
                let mut wait = 0.0;
                loop {
                    let mut bytes = room.take().unwrap_or_else(|| {
                        slot.lock().map_or_else(
                            |_| Room::of(frame_len),
                            |mut slot| slot.room(frame_len, planes.map(|(layout, _)| layout)),
                        )
                    });
                    // The pictures started again take over once their first has come and its time
                    // is near; until then the ones before are shown as they come.
                    let mut took_over = false;
                    // Meanwhile the pictures before are taken five a second only: their FFmpeg waits
                    // with the rest, which leaves the computer to the one starting (both decoding at
                    // full pace on a 2014 Mac mini, the start took 4 s instead of 1.5 s, the
                    // pictures 2 s behind by then).
                    if let Some(start) = starting.as_mut().filter(|start| !start.trial) {
                        let until = Instant::now() + Duration::from_millis(200);
                        while start.first.is_none() && Instant::now() < until && !stop_v.load(Ordering::Relaxed) {
                            match start.coming.recv_timeout(Duration::from_millis(10)) {
                                Ok(first) => start.first = Some(first),
                                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                            }
                        }
                        // Its first picture is there before its time: the wait is for that time.
                        while start.first.is_some()
                            && !stop_v.load(Ordering::Relaxed)
                            && clock_v.elapsed().is_some_and(|now| now - wait + 1.0 / fps < start.due)
                            && Instant::now() < until
                        {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                    }
                    if let Some(start) = &mut starting
                        && start.first.is_none()
                    {
                        match start.coming.try_recv() {
                            Ok(first) => start.first = Some(first),
                            Err(std::sync::mpsc::TryRecvError::Empty) => {}
                            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                                // It gave no picture: the ones before go on, and nothing is
                                // started again after that.
                                if tracing() {
                                    trace("sync pictures started again gave none: the ones before go on".to_owned());
                                }
                                if start.trial {
                                    end_newest();
                                } else {
                                    behind.give_up();
                                }
                                starting = None;
                            }
                        }
                    }
                    // A try of fuller decoding has given its first picture: it takes over only if
                    // its decoder was fast enough, and the picture is there before its time.
                    if let Some(start) = starting.as_mut().filter(|start| start.trial && !start.judged)
                        && let Some((_, _, speed)) = start.first
                    {
                        start.judged = true;
                        let now = clock_v.elapsed().map(|now| now - wait);
                        let taken = behind.roomy(speed) && now.is_some_and(|now| now <= start.due);
                        if tracing() {
                            trace(format!(
                                "sync pictures tried fuller gave {speed:.2}s of pictures a second, the first at clock \
                                 {:.3}s for {:.3}s: {}",
                                now.unwrap_or(0.0),
                                start.due,
                                if taken { "they take over" } else { "left as they are" }
                            ));
                        }
                        if !taken {
                            end_newest();
                            starting = None;
                        }
                    }
                    if let Some(start) = starting.take_if(|start| {
                        start.first.is_some()
                            && clock_v.elapsed().is_some_and(|now| now - wait + 1.0 / fps >= start.due)
                    }) && let Some((first, next, _)) = start.first
                    {
                        only_newest();
                        let now = clock_v.elapsed().map_or(start.due, |now| now - wait);
                        if tracing() {
                            trace(format!(
                                "sync pictures started again took over at clock {now:.3}s, their first due at {:.3}s",
                                start.due
                            ));
                        }
                        if start.light != behind.light() {
                            lighter.store(start.light.step(), Ordering::Relaxed);
                            // Behind while other videos were being checked, it is lighter for now only.
                            let lately = Instant::now().checked_sub(LIGHT_IS_ITS_OWN);
                            let checking = lately.is_some_and(crate::check::under_way_since);
                            if start.light == Light::Whole || !checking {
                                remember_light(&LIGHT, kind, start.light);
                            }
                        }
                        behind.started_again(start.light, now);
                        // (Its first picture was read into memory of its own, which may not be the
                        // display's: copied into this picture's room.)
                        bytes.copy_from_slice(&first);
                        (out, given, begins, next_pass, started_again) =
                            (Box::new(next), 0, start.due, start.next_pass, true);
                        took_over = true;
                    }
                    let read = took_over || out.read_exact(&mut bytes).is_ok();
                    // When it was there to be taken, for whether the decoder has room to spare.
                    let came = clock_v.elapsed().filter(|_| read && !took_over);
                    if !read {
                        // The pictures before have ended while others were being started: their
                        // first is waited for.
                        if let Some(start) = &mut starting
                            && !stop_v.load(Ordering::Relaxed)
                        {
                            while start.first.is_none() && !stop_v.load(Ordering::Relaxed) {
                                match start.coming.recv_timeout(Duration::from_millis(20)) {
                                    Ok(first) => start.first = Some(first),
                                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                                }
                            }
                            if start.first.is_some() {
                                // Taken over at the top, once its time is near.
                                start.due =
                                    start.due.min(clock_v.elapsed().map_or(start.due, |now| now - wait) + 1.0 / fps);
                                room = Some(bytes);
                                continue;
                            }
                            behind.give_up();
                            starting = None;
                        }
                        let stopped_at = from + begins + given as f64 / fps;
                        let part_way = stopped_part_way(stopped_at, pictures_end, round);
                        // Pictures started again part way through a looping video's pass have
                        // reached its end: from its start again, going round, at the next pass's time.
                        if let Some(pass) = next_pass.take().filter(|_| !part_way && !stop_v.load(Ordering::Relaxed))
                            && let Some(next) = ahead.take().or_else(|| again(behind.light(), (0.0, true, None), false))
                        {
                            only_newest();
                            (out, given, begins) = (Box::new(next), 0, pass);
                            room = Some(bytes);
                            continue;
                        }
                        // Pictures started again that gave none: once more, decoded as the run began,
                        // and nothing is started again after that.
                        if started_again && given == 0 && !behind.gave_up() && !stop_v.load(Ordering::Relaxed) {
                            behind.give_up();
                            ahead = None;
                            if tracing() {
                                trace("sync pictures started again gave none: started as they began".to_owned());
                            }
                            if let Some(start) = clock_v.elapsed().and_then(|now| again_from(now - wait + 1.0))
                                && let Some(next) = again(light, start.place, false)
                            {
                                (out, given, begins, next_pass) = (Box::new(next), 0, start.due, start.next_pass);
                                room = Some(bytes);
                                continue;
                            }
                        }
                        // FFmpeg has stopped, so what it said is all read in a moment.
                        if let Some(drained) = drained.take() {
                            let _ = drained.join();
                        }
                        if given_up.load(Ordering::Relaxed) {
                            ended_v.store(true, Ordering::Relaxed);
                            return;
                        }
                        if on_hardware
                            && shown > 0
                            && !stop_v.load(Ordering::Relaxed)
                            && part_way
                            // (What pictures started again say is not read.)
                            && (started_again || first_error.lock().is_ok_and(|first| !first.is_empty()))
                        {
                            hardware_failed.store(true, Ordering::Relaxed);
                            return;
                        }
                        // Stopped part way, it goes on from there, unless there is nothing more to
                        // give, as in a file cut short (see `Stops`).
                        if part_way
                            && (shown > 0 || went_on)
                            && !stop_v.load(Ordering::Relaxed)
                            && stops.lock().unwrap_or_else(PoisonError::into_inner).goes_on(
                                round.map_or(stopped_at, |length| stopped_at % length),
                                went_on && (shown as f64) < fps,
                            )
                        {
                            cut_off.store(true, Ordering::Relaxed);
                            return;
                        }
                        // Begun past its last picture, or in it, it is at its end, as if it had played
                        // there: that says nothing of the chip's decoder or scaler. (Where the scaler
                        // said itself that it failed, the run is made again without it.)
                        let said = first_error.lock().map(|first| first.clone()).unwrap_or_default();
                        let at_its_end = shown == 0
                            && is_at_its_end(later, near_end, gave_before, &said)
                            && scale_start.as_deref().and_then(scale_failure).is_none();
                        // The same of a run from its start point, or of the first the video was asked
                        // for: with no picture to stand on, one from its start is to give it, or to
                        // say what is wrong. (A looping video goes round, which asks the same; one that
                        // another player gave pictures of has ended.)
                        if shown == 0
                            && !at_its_end
                            && !looping
                            && !went_on
                            && (!later || !has_played)
                            && from > 0.0
                            && named_nothing_wrong(&said)
                            && scale_start.as_deref().and_then(scale_failure).is_none()
                            && !stop_v.load(Ordering::Relaxed)
                        {
                            #[cfg(target_os = "linux")]
                            if drm_first.as_ref().is_some_and(|first| first.set(true).is_err()) {
                                return;
                            }
                            none_there.store(true, Ordering::Relaxed);
                            return;
                        }
                        // Away from a known end, a chip that stopped without a word looks the same: the
                        // processor is asked once, and its silence is the end. (A looping video goes
                        // round now, and keeps the chip.)
                        if at_its_end && on_hardware && !near_end && !looping && !stop_v.load(Ordering::Relaxed) {
                            hardware_failed.store(true, Ordering::Relaxed);
                            return;
                        }
                        if shown == 0 && !at_its_end && !stop_v.load(Ordering::Relaxed) {
                            if let Some(start) = &scale_start {
                                if !stop_v.load(Ordering::Relaxed) {
                                    start.lock().unwrap_or_else(PoisonError::into_inner).failed(None);
                                }
                                return;
                            }
                            #[cfg(target_os = "linux")]
                            if drm_first.is_some() {
                                hardware_failed.store(true, Ordering::Relaxed);
                                return;
                            }
                            if on_hardware && !said.is_empty() {
                                // Most likely the graphics chip's decoder couldn't be set up: neither
                                // ended nor a problem yet, as the player asks again without it.
                                hardware_failed.store(true, Ordering::Relaxed);
                                return;
                            }
                            if has_played && !looping {
                                ended_v.store(true, Ordering::Relaxed);
                                return;
                            }
                            if looping && !goes_round && from > 0.0 {
                                // A looping video's run from part way in that gave no picture began
                                // past its pictures' end (sought there, in a file that doesn't say
                                // how long they are): it goes round, and a run from the start says
                                // what's wrong, if anything is.
                                ran_out.store(true, Ordering::Relaxed);
                                return;
                            }
                            let first = if said.is_empty() { "it could not decode the video".to_owned() } else { said };
                            if let Ok(mut problem) = problem.lock() {
                                *problem = Some(unplayable(&name, &first));
                            }
                            ended_v.store(!looping, Ordering::Relaxed);
                            return;
                        }
                        if at_its_end && !stop_v.load(Ordering::Relaxed) {
                            // (No picture is waited for any more: see `drm_retry_needed`.)
                            #[cfg(target_os = "linux")]
                            if drm_first.as_ref().is_some_and(|first| first.set(true).is_err()) {
                                return;
                            }
                            if looping {
                                ran_out.store(true, Ordering::Relaxed);
                                return;
                            }
                            // The picture on the screens is its last: what is left of its sound, and
                            // its time, go on from here.
                            clock_v.picture_is_out();
                            if !sound_drives {
                                clock_v.start();
                            }
                        }
                        // The clock (and the sound) can still have part of the last frame left. And a
                        // video paused on its last picture, or moved there paused, has not played to
                        // its end: it has once it plays on. (One that went on after the chip and found
                        // nothing more was cut short: it doesn't stand for what is missing.)
                        let limit = if at_its_end { left.filter(|_| !went_on) } else { limit };
                        while !stop_v.load(Ordering::Relaxed)
                            && (clock_v.paused()
                                || limit.is_some_and(|limit| clock_v.elapsed().is_none_or(|elapsed| elapsed < limit)))
                        {
                            let ms = if clock_v.paused() { 30 } else { 2 };
                            std::thread::sleep(Duration::from_millis(ms));
                        }
                        // Stopped by the player, to start it elsewhere or decoded otherwise: that is no
                        // end of the video. The player's holder still reads this run until the next
                        // has started, and would take the video off the screens, or go on to the next.
                        if stop_v.load(Ordering::Relaxed) {
                            return;
                        }
                        if !looping {
                            ended_v.store(true, Ordering::Relaxed);
                        } else {
                            // Meant to go round, and it has stopped after showing pictures: at its
                            // end, or where FFmpeg couldn't take it round by itself.
                            ran_out.store(true, Ordering::Relaxed);
                        }
                        return;
                    }
                    if let Some(fruitless) = &fruitless {
                        fruitless.lock().unwrap_or_else(PoisonError::into_inner).picture();
                    }
                    if shown == 0
                        && let Some(start) = &scale_start
                    {
                        let mut start = start.lock().unwrap_or_else(PoisonError::into_inner);
                        if matches!(*start, ScaleStart::Failed(_)) {
                            return;
                        }
                        *start = ScaleStart::Picture;
                    }
                    #[cfg(target_os = "linux")]
                    if shown == 0 && drm_first.as_ref().is_some_and(|first| first.set(true).is_err()) {
                        return;
                    }
                    // Where the rule is in force, a decoder plainly too slow is given up on early, and
                    // a start is asked as far ahead as this one took.
                    if shown == 0 {
                        behind.early(thread_began.elapsed().as_secs_f64());
                    }
                    if !sound_drives {
                        clock_v.start();
                    }
                    // Each picture waits for its time on the clock. The first is put out at once, before
                    // the clock starts (with the sound, which waits for this picture): a paused video
                    // shows it, and one lined up to follow another has it ready when it takes over.
                    let due = begins + given as f64 / fps;
                    let mut known;
                    (wait, known) = clock_v.picture_timing(heard_after, crate::live::shown_after(false));
                    if let Some(at) = came.filter(|_| known).map(|at| at - wait) {
                        behind.came(due, at);
                        // The pictures shown come late while fuller ones are tried: no more of that.
                        if at > due && starting.as_ref().is_some_and(|start| start.trial) {
                            if tracing() {
                                trace(format!(
                                    "sync pictures tried fuller: given up, the ones shown came late at {at:.3}s"
                                ));
                            }
                            end_newest();
                            starting = None;
                        }
                    }
                    given += 1;
                    shown += 1;
                    loop {
                        if stop_v.load(Ordering::Relaxed) {
                            return;
                        }
                        // (As it stands now: the sound, as it starts, says how far the clock
                        // is past the sound handed over, and for which refreshes the pictures
                        // are put out.)
                        (wait, known) = clock_v.picture_timing(heard_after, crate::live::shown_after(false));
                        match clock_v.elapsed() {
                            _ if due <= 0.0 => break,
                            Some(now) if now + 0.002 >= due + wait => break,
                            // Paused: nothing is due; look again a little later.
                            Some(_) if clock_v.paused() => std::thread::sleep(Duration::from_millis(30)),
                            Some(now) => std::thread::sleep(Duration::from_secs_f64((due + wait - now).min(0.01))),
                            None => std::thread::sleep(Duration::from_millis(5)),
                        }
                    }
                    if tracing() && shown.is_multiple_of(fps.round().max(1.0) as u64) {
                        trace_picture(due, &clock_v, wait, heard_after);
                    }
                    pace.decoded();
                    // On a Pi's Room box a picture that comes after its time has wholly passed is not shown, and
                    // pictures that stay behind are started again where the clock is, decoded lighter if the
                    // decoder can't keep up (see `crate::behind`): the sound is the clock, and the
                    // pictures stay with it. The run's first picture is out before the clock starts.
                    let now = clock_v.elapsed().map(|now| now - wait);
                    if ahead.is_none()
                        && let (Some(pass), Some(now)) = (next_pass, now)
                        && now >= pass - behind.lead()
                    {
                        ahead = again(behind.light(), (0.0, true, None), true);
                    }
                    // While others are being started, the pictures are shown as they come; and while the
                    // wait isn't known, none is late.
                    let verdict = now
                        .filter(|_| shown > 1 && starting.is_none() && known)
                        .map_or(Verdict::Show, |now| behind.picture(due, now));
                    match (verdict, now) {
                        (Verdict::Show, _) => {}
                        (Verdict::StartAgain { light: asked, lead }, Some(now)) => {
                            // Started beside the FFmpeg giving pictures, which goes on until the new
                            // one's first picture is there: this picture is shown, and the ones
                            // after it. A next pass started ahead is ended with the one before.
                            (ahead, next_pass) = (None, None);
                            let start = again_from(now + lead);
                            match start
                                .and_then(|start| Some((again(asked, start.place, true)?, start.due, start.next_pass)))
                            {
                                Some((mut next, first_due, pass)) => {
                                    if tracing() {
                                        trace(format!(
                                            "sync pictures {:.3}s behind at clock {now:.3}s: started again to be at \
                                             {first_due:.3}s; {}",
                                            now - due,
                                            asked.words()
                                        ));
                                    }
                                    let (first, coming) = std::sync::mpsc::channel();
                                    std::thread::spawn(move || {
                                        let mut picture = vec![0u8; frame_len];
                                        if next.read_exact(&mut picture).is_ok() {
                                            let _ = first.send((picture, next, f64::INFINITY));
                                        }
                                    });
                                    starting = Some(Starting {
                                        coming,
                                        first: None,
                                        trial: false,
                                        judged: false,
                                        light: asked,
                                        due: first_due,
                                        next_pass: pass,
                                    });
                                }
                                None => behind.let_be(now),
                            }
                        }
                        (Verdict::TryFuller { light: asked, lead }, Some(now)) => {
                            // Tried beside the FFmpeg giving pictures, which goes on at its own pace:
                            // the try's FFmpeg begins half a second of pictures before its first, and
                            // how fast it gives those, taken as fast as they come, is its speed. Not
                            // while a pass's end is waited for (the next pass's FFmpeg is the one
                            // started then).
                            let before = (fps / 2.0).ceil().max(8.0);
                            let start = again_from(now + lead)
                                .filter(|_| next_pass.is_none() && ahead.is_none())
                                .and_then(|start| start.with_before(before / fps))
                                .and_then(|start| Some((again(asked, start.place, true)?, start.due, start.next_pass)));
                            behind.tried(start.is_some(), now);
                            if let Some((mut next, first_due, pass)) = start {
                                if tracing() {
                                    trace(format!(
                                        "sync pictures with room to spare at clock {now:.3}s: tried fuller to be at \
                                         {first_due:.3}s; {}",
                                        asked.words()
                                    ));
                                }
                                let (first, coming) = std::sync::mpsc::channel();
                                std::thread::spawn(move || {
                                    let mut picture = vec![0u8; frame_len];
                                    if next.read_exact(&mut picture).is_err() {
                                        return;
                                    }
                                    let began = Instant::now();
                                    for _ in 0..before as usize {
                                        if next.read_exact(&mut picture).is_err() {
                                            return;
                                        }
                                    }
                                    let speed = before / fps / began.elapsed().as_secs_f64().max(0.001);
                                    let _ = first.send((picture, next, speed));
                                });
                                starting = Some(Starting {
                                    coming,
                                    first: None,
                                    trial: true,
                                    judged: false,
                                    light: asked,
                                    due: first_due,
                                    next_pass: pass,
                                });
                            }
                        }
                        (Verdict::Skip | Verdict::StartAgain { .. } | Verdict::TryFuller { .. }, _) => {
                            room = Some(bytes);
                            continue;
                        }
                    }
                    // When it was due on screen: as long ago as the clock is past its time.
                    let late = now.map_or(0.0, |now| (now - due).max(0.0));
                    if let Some(heard_after) = heard_after {
                        crate::live::note_put_out_late(feed, late);
                        // (Not of the run's first, which goes out before the clock starts.)
                        if due > 0.0 {
                            let heard = heard_after.as_secs_f64() + clock_v.handed_behind().unwrap_or(0.0);
                            crate::live::note_heard_after_due(feed, heard - wait);
                        }
                    }
                    let due_at = Instant::now().checked_sub(Duration::from_secs_f64(late)).unwrap_or_else(Instant::now);
                    // One the screens never took is counted with the slot held, so none is taken
                    // between the two (nothing takes the pace's lock and then the slot's).
                    if let Ok(mut slot) = slot.lock() {
                        let picture = Decoded { width: w, height: h, bytes, planes, at: from + due, due: due_at };
                        let _ = slot.put_counted(picture, &pace);
                    }
                    if shown == 1 {
                        clock_v.picture_is_out();
                        #[cfg(target_os = "linux")]
                        if let Some((told, name)) = &drm_retry
                            && !DRM_FAILED.swap(true, Ordering::Relaxed)
                        {
                            tell(told, |told| {
                                told.notes.push_back(format!(
                                    "FFmpeg gave no picture for {name} with DRM hardware decoding. \
                                 Software decoding worked, so DRM is disabled until SoftPresenter restarts."
                                ));
                            });
                        }
                    }
                    let _ = first.set(Instant::now());
                }
            }));
        }

        // The sound goes directly to the device-rate mixer. A rodio Sink's queue can
        // advertise a different rate before its first sound and trigger resampling.
        if let Some(stream) = self.stream.as_ref().filter(|_| self.info.sound) {
            let mut sound = Sound::new(stream.rate(), clock, began, stop, self.paused, self.volume);
            sound.waits = sound_waits(from - read);
            #[cfg(target_os = "linux")]
            {
                sound.drm_attempt = self.hardware == Some(DRM);
            }
            let sound = Arc::new(sound);
            // (A run joined by a second from the start is not FFmpeg's own going round: its
            // sound follows as its pictures do, below.)
            let pass_length = self
                .info
                .pictures
                .filter(|_| goes_round && !joined && limit.is_none() && self.info.sound_goes_round_with_pictures());
            let reader = sound.clone();
            if let Some(length) = pass_length {
                let (child, out) = sound.decode(&ffmpeg, &self.path, from, false, Some(length))?;
                if let Ok(mut passes) = sound.passes.lock() {
                    passes.push(child);
                }
                let (path, sound_length) = (self.path.clone(), self.info.sound_length);
                run.threads
                    .push(std::thread::spawn(move || reader.read_passes(&ffmpeg, &path, length, sound_length, out)));
            } else {
                let (child, mut out) = sound.decode(&ffmpeg, &self.path, from, goes_round, sound_limit)?;
                run.children.push(child);
                if joined {
                    // Its sound from the start follows this run's, as its pictures do.
                    let (child, round) = sound.decode(&ffmpeg, &self.path, start_point, true, None)?;
                    run.children.push(child);
                    out = SoundReader::new(out.out.chain(round.out));
                }
                run.threads.push(std::thread::spawn(move || reader.read(out)));
            }
            let mut source = SoundSource::new(sound.clone());
            source.heard_block = stream.heard_after().map(|heard| heard.block);
            source.feed = self.slot.lock().map_or(0, |slot| slot.feed);
            stream.mixer().add(source);
            run.sound = Some(sound);
        }
        self.run = Some(run);
        Ok(())
    }

    /// Carries out one thing asked of the video. A new start of FFmpeg it calls for is only
    /// noted in `start` (where from), for the thread to make once it has taken everything asked
    /// so far.
    fn take(&mut self, ask: Ask, start: &mut Option<f64>, seeks: &mut u64) {
        match ask {
            Ask::Play => {
                // One that has played to its end starts again from its beginning.
                if self.ended() && start.is_none() {
                    *start = Some(0.0);
                    self.why.push("Play after it had played to its end".to_owned());
                }
                self.set_paused(false);
            }
            Ask::Pause => self.set_paused(true),
            Ask::Seek(to) => {
                let to = to.max(0.0);
                *seeks += 1;
                self.then_to = None;
                // Where it already is: FFmpeg goes on, and the seek is made all the same (the
                // thread tells the holder so). Starting FFmpeg there would only hold the pictures
                // up while it starts.
                if start.is_none() && self.lands_where_it_is(to) {
                    return;
                }
                self.why.push(format!("a seek to {to:.3} s (it was at {:.3} s)", self.position()));
                *start = Some(to);
            }
            // Looping is part of how FFmpeg is started, so a change starts it again where it is;
            // one that has played to its end stays on its last picture (it is for the next end:
            // Play starts it again from its beginning, as it is set then).
            // (For its next start: asked before the seek that places it.)
            Ask::JoinsStart => self.joins_start = true,
            Ask::Looping(looping) => {
                if self.looping != looping {
                    self.looping = looping;
                    if !self.ended() {
                        start.get_or_insert_with(|| self.position());
                        self.why.push(format!("looping turned {}", if looping { "on" } else { "off" }));
                    }
                }
            }
            // (One that has played to its end stays there, as for looping: its new points are for
            // when it is played again.)
            Ask::Range(range) => {
                if self.range.ends_at != range.ends_at && !self.ended() {
                    start.get_or_insert_with(|| self.position());
                    let point = |end: Option<f64>| end.map_or("none".to_owned(), |end| format!("{end:.3} s"));
                    self.why.push(format!(
                        "its end point moved from {} to {}",
                        point(self.range.ends_at),
                        point(range.ends_at)
                    ));
                }
                self.range = range;
            }
            Ask::Volume(volume) => {
                self.volume = volume.clamp(0.0, 1.0);
                if let Some(sound) = self.run.as_ref().and_then(|run| run.sound.as_ref()) {
                    sound.volume.store(self.volume.to_bits(), Ordering::Relaxed);
                }
            }
        }
    }

    fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        if let Some(run) = &self.run {
            run.clock.set_paused(paused);
            if let Some(sound) = &run.sound {
                sound.paused.store(paused, Ordering::Relaxed);
            }
        }
    }

    /// How far in it is, in seconds.
    fn position(&self) -> f64 {
        self.run.as_ref().map_or(0.0, |run| run.course.at(run.from, &run.clock))
    }

    /// Where a `run` of its that stopped is gone on from: where it is, once its clock has started;
    /// the run's start before that.
    fn stopped_at(&self, run: &Run) -> f64 {
        if run.clock.elapsed().is_some() { self.position() } else { run.from }
    }

    /// How long the player's thread waits for something asked before it looks at the video
    /// again: a moment, in the last moments of a looping video's run that FFmpeg doesn't take
    /// round by itself, so its next pass starts as soon as it has ended (see
    /// [`Direct::start_again_from`]); otherwise 50 ms.
    fn look_again(&self) -> Duration {
        let ending = |run: &Run| {
            let ends = run.course.length.filter(|_| !run.course.goes_round);
            let at = run.clock.elapsed().map(|played| run.from + played);
            matches!((ends, at), (Some(end), Some(at)) if at > end - 0.25 && at < end + 1.0)
        };
        let soon = self.looping && !self.paused && self.run.as_ref().is_some_and(ending);
        Duration::from_millis(if soon { 5 } else { 50 })
    }

    fn ended(&self) -> bool {
        self.run.as_ref().is_some_and(|run| run.ended.load(Ordering::Relaxed))
    }

    /// Whether a seek to `to` lands where the video is now (see [`within_a_picture`]): with a run
    /// under way that hasn't ended, and no points of its own (a video between two points that
    /// loops is sought back to its start each time round, which a short one may be near).
    fn lands_where_it_is(&self, to: f64) -> bool {
        self.run.is_some()
            && !self.ended()
            && self.range == crate::PlaybackRange::default()
            && within_a_picture(to, self.position(), self.info.fps)
    }

    /// What FFmpeg is asked for, for the log: to decode on the graphics chip (where the codec
    /// allows) or with its own decoder on the processor, and the pictures it gives.
    fn asked(&self) -> String {
        let decoding = match self.hardware {
            #[cfg(target_os = "linux")]
            Some(DRM) => "DRM hardware decoding requested for HEVC".to_owned(),
            Some(decoder @ (CHIP | CHIP_HEVC)) => format!(
                "decoding on the computer's own {} decoder ({decoder}) into the display's memory, FFmpeg only \
                 taking the video out of its file",
                chip::own(Some(decoder)).map_or("", Own::words)
            ),
            Some(decoder) => format!("decoding asked of the graphics chip ({decoder}) where the codec allows"),
            None => "decoding on the processor".to_owned(),
        };
        let (w, h) = pictures_size(chip::own(self.hardware), (self.info.width, self.info.height), self.size);
        let pictures = match self.planes {
            Some(Colours { matrix, full_range }) => {
                let range = if full_range { "full" } else { "limited" };
                let layout = PlaneLayout::for_run(&self.info, self.hardware);
                let format = layout.pixel_format().to_ascii_uppercase();
                format!("pictures {w} x {h} as {format} planes the GPU turns into colours ({matrix:?}, {range} range)")
            }
            None => format!("pictures {w} x {h} as RGBA, converted by FFmpeg"),
        };
        if cfg!(windows) && needs_downscaling(&self.info) {
            let scaler = if self.scale_on_chip == Some(true) { "graphics chip (scale_d3d11)" } else { "processor" };
            format!("{decoding}; {pictures}; scaling on the {scaler}")
        } else {
            format!("{decoding}; {pictures}")
        }
    }

    /// How its pictures are decoded, for the log, when the graphics chip's decoder was asked for
    /// (see [`decoding_words`]); `None` when it wasn't.
    fn decoding(&self) -> Option<String> {
        let decoder = self.hardware?;
        let fallback = self.run.as_ref().and_then(|run| run.fallback.lock().ok().and_then(|said| said.clone()));
        if chip::own(Some(decoder)).is_some() {
            // The opening line says how; nothing falls back part way.
            return None;
        }
        #[cfg(target_os = "linux")]
        if decoder == DRM && fallback.is_none() {
            // The opening line already says DRM was requested.
            return None;
        }
        Some(decoding_words(&shown_name(&self.path), decoder, self.info.codec, fallback.as_deref()))
    }

    /// Something to say in the log when the run's pictures have just had to be decoded lighter
    /// to keep up with its sound, or are decoded fuller again.
    fn decoded_lighter(&mut self) -> Option<String> {
        let now = self.run.as_ref().map(Run::light).filter(|now| *now != self.light)?;
        let lighter = now > self.light;
        self.light = now;
        Some(if lighter {
            format!(
                "the pictures of {} fell behind its sound, the decoder not keeping up: from now on {}, so they stay \
                 with the sound",
                shown_name(&self.path),
                now.words()
            )
        } else {
            format!(
                "the pictures of {} came with room to spare, and the decoder was fast enough with more: from now on \
                 {}",
                shown_name(&self.path),
                now.words()
            )
        })
    }

    /// FFmpeg loops by itself from a video's start; this says where it must be started again
    /// all the same, if it must: a looping video's run that FFmpeg doesn't take round by itself
    /// goes round here, at its end.
    fn start_again_from(&mut self) -> Option<f64> {
        // Try the same point with the processor's scaler before blaming the chip's decoder.
        if let Some(run) = &self.run
            && let Some(why) = run.scale_start.as_deref().and_then(scale_failure)
        {
            let from = made_again_from(run.from, &self.first, &mut self.start_past);
            self.went_on = run.went_on;
            self.remember_scale_failure(why);
            self.why.push("retrying with the processor's scaler".to_owned());
            return Some(from);
        }
        // Its own decoder gives no pictures: stopped, not left running on (the thread
        // reading its pictures then ends, and the video has a problem).
        if let Some(run) = self.run.as_mut().filter(|run| run.given_up.load(Ordering::Relaxed)) {
            for child in &mut run.children {
                let _ = child.kill();
            }
            end_all(&mut run.pictures.lock().unwrap_or_else(PoisonError::into_inner));
            if let Some(sound) = &run.sound {
                sound.end_passes();
            }
            return None;
        }
        #[cfg(target_os = "linux")]
        if let Some(run) = &self.run
            && let Some((began, first)) = &run.drm_start
            && drm_retry_needed(
                first,
                run.hardware_failed.load(Ordering::Relaxed),
                began.elapsed(),
                crate::open_limit(),
            )
        {
            self.hardware = None;
            self.went_on = run.went_on;
            self.drm_retry = true;
            self.why.push("the DRM hardware decoder gave no picture".to_owned());
            return Some(made_again_from(run.from, &self.first, &mut self.start_past));
        }
        // FFmpeg, asked to decode on the graphics chip, stopped before its first picture or gives no
        // more: asked again, from the same place, with its own decoder.
        // A run on the computer's own H.264 decoder also when that decoder has stopped answering
        // (`ChipDecoders::stopped`, which never waits): the run's thread may be held in the
        // kernel, and the video does not wait for it.
        let stopped = self.run.as_ref().and_then(|run| run.own).and_then(crate::chip::stopped);
        if let Some(run) =
            self.run.as_ref().filter(|run| run.hardware_failed.load(Ordering::Relaxed) || stopped.is_some())
        {
            let gave = run.clock.has_picture();
            self.went_on = gave || run.went_on;
            let from = made_again_from(self.stopped_at(run), &self.first, &mut self.start_past);
            let refused = run.chip_refused.load(Ordering::Relaxed);
            let decoder = self.hardware.take().unwrap_or_default();
            // An HEVC video the app's own use of the computer's decoder did not take goes on
            // with FFmpeg's use of it where it can, not on the processor at once.
            #[cfg(target_os = "linux")]
            {
                self.hardware = after_own_decoder(decoder, stopped.is_none(), drm_available);
            }
            let name = chip::own(Some(decoder)).map_or("", Own::words);
            let instead = match self.hardware {
                Some(_) => "FFmpeg decodes it with the same chip, copying each picture".to_owned(),
                None => "FFmpeg decodes it on the processor".to_owned(),
            };
            // A decoder of Linux's that FFmpeg could make no device for: why (see
            // `DEVICE_FAILED`). That says nothing of videos of this kind.
            let no_device = linux_decoder::DECODERS
                .contains(&decoder)
                .then(|| run.device.lock().unwrap_or_else(PoisonError::into_inner).no_device(decoder))
                .flatten();
            // Only a video that has given no picture with the chip's decoder: one that has (a
            // seek since) shows the decoder works for its kind. Nor one the decoder had no
            // place for, or left when it stopped answering: that says nothing of its kind.
            if self.first.get().is_none() && !refused && stopped.is_none() && no_device.is_none() {
                self.fell_back = Some(DecoderKind::of(decoder, &self.info));
            }
            let later = match no_device.map(|why| (why, remember_device_failed(&DEVICE_FAILED, decoder, why))) {
                Some((_, true)) => ", and so do later videos while the app runs",
                Some((NoDevice::ForNow, false)) => {
                    " (its device couldn't be made this time, as when the chip's memory is full: the next video asks \
                     for it again)"
                }
                _ => "",
            };
            let at = if gave { format!(" from {from:.3} s on") } else { String::new() };
            self.note = Some(if let Some(why) = &stopped {
                format!(
                    "The computer's own {name} decoder ({decoder}) stopped answering ({why}); FFmpeg decodes {} on \
                     the processor instead, and every video after it, until the computer is restarted",
                    shown_name(&self.path)
                )
            } else if refused {
                format!(
                    "The computer's own {name} decoder ({decoder}) has no place for one more video ({}); {instead}",
                    shown_name(&self.path)
                )
            } else if chip::own(Some(decoder)).is_some() {
                format!(
                    "The computer's own {name} decoder ({decoder}) couldn't decode {} in the app{at}; {instead}",
                    shown_name(&self.path)
                )
            } else {
                let said = run.said.lock().map(|said| said.clone()).unwrap_or_default();
                format!(
                    "FFmpeg couldn't decode {} on the graphics chip ({decoder}){at}; it decodes on the processor \
                     instead{later} (FFmpeg's first words: {said})",
                    shown_name(&self.path)
                )
            });
            let gave = if gave { "gave no more pictures" } else { "gave no picture" };
            self.why.push(format!("the graphics chip's decoder ({decoder}) {gave}"));
            return Some(from);
        }
        // FFmpeg stopped part way: pictures and sound go on together from where the video is.
        if let Some(run) = self.run.as_ref().filter(|run| run.cut_off.load(Ordering::Relaxed)) {
            let from = self.stopped_at(run);
            let said = run.said.lock().map(|said| said.clone()).unwrap_or_default();
            let said = if said.is_empty() { "nothing".to_owned() } else { format!("first: {said}") };
            self.went_on = true;
            self.why.push(format!("its pictures stopped part way (FFmpeg said {said})"));
            return Some(from);
        }
        // No picture from a later place, and none to stand on: from the video's start, which says
        // whether it plays. (What the chip's decoder did there says nothing of videos of its kind.)
        if let Some(run) = self.run.as_ref().filter(|run| run.none_there.load(Ordering::Relaxed)) {
            let from = run.from;
            self.fell_back = None;
            if self.range.starts_at == Some(from) {
                self.start_past = Some(from);
                self.why.push(format!("its start point, {from:.3} s, is past its last picture"));
            } else {
                self.then_to = Some(from);
                self.why.push(format!("it has no picture at {from:.3} s, and has shown none yet"));
            }
            return Some(0.0);
        }
        // Its first picture is there: to where it was asked to go before it.
        if self.run.as_ref().is_some_and(|run| run.clock.has_picture())
            && let Some(to) = self.then_to.take()
        {
            self.why.push(format!("its first picture is there, and it was asked to go to {to:.3} s"));
            return Some(to);
        }
        // A looping video's run that reached its end, or that FFmpeg couldn't start again by
        // itself, is started again from its beginning here (one from the start that gave no
        // pictures at all is left with its problem said).
        let run = self.run.as_ref().filter(|run| self.looping && run.ran_out.load(Ordering::Relaxed))?;
        let said = run.said.lock().map(|said| said.clone()).unwrap_or_default();
        self.why.push(if !run.course.goes_round {
            "it reached its end, and goes round from its start".to_owned()
        } else if said.is_empty() {
            "its pictures ran out while it loops (FFmpeg said nothing)".to_owned()
        } else {
            format!("its pictures ran out while it loops (FFmpeg's first words: {said})")
        });
        self.going_round = true;
        Some(0.0)
    }

    /// Once FFmpeg has said it went on without Linux's chip decoder for this video (see
    /// [`fell_back_to_processor`]: a chip that can't decode its codec, profile or colours), the
    /// runs after ask for none. They decode on the processor as that run did, but with the
    /// processor's threads ([`threads_above_1080`]), not the chip's fewer, which held a 4K video
    /// to 2.2 times as fast as it plays and its first picture after a seek to 1.2 s on r1. Other
    /// systems ask for their chip's decoder as before (their scaling on the chip goes with it).
    fn leave_declined_chip(&mut self) {
        let fallback = self.run.as_ref().and_then(|run| run.fallback.lock().ok().and_then(|said| said.clone()));
        if let Some((decoder, why)) = declined_chip(self.hardware, fallback) {
            self.hardware = None;
            self.note = Some(format!(
                "{} is started on the processor from now on, with the processor's threads: FFmpeg went on without \
                 the graphics chip ({decoder}) and said: {why}",
                shown_name(&self.path)
            ));
        }
    }

    fn remember_scale_failure(&mut self, why: &str) {
        if self.scale_on_chip != Some(true) {
            return;
        }
        self.scale_on_chip = Some(false);
        if let Some(stamp) = self.scale_stamp {
            SCALE_FAILED.lock().keep(self.path.clone(), stamp, true);
        }
        self.note = Some(format!("{}: FFmpeg switched to scaling on the processor ({why})", shown_name(&self.path)));
    }

    /// The run under way, as the holder of the player sees it.
    fn seen(&self) -> Option<Seen> {
        self.run.as_ref().map(|run| Seen {
            from: run.from,
            course: run.course,
            on_own_decoder: run.on_own_decoder,
            clock: run.clock.clone(),
            ended: run.ended.clone(),
            problem: run.problem.clone(),
        })
    }
}

/// Where a run whose decoder or scaler failed is made again: at `from`, or at the start point taken for
/// one past the last picture (`start_past`, which is taken back) while the video has given no picture
/// (`first`), as what failed may be why there was none.
fn made_again_from(from: f64, first: &OnceLock<Instant>, start_past: &mut Option<f64>) -> f64 {
    if first.get().is_some() { from } else { start_past.take().unwrap_or(from) }
}

/// Whether a time `to` is less than one picture's time from `at`, in a video of `fps` pictures a
/// second: going there would show the picture shown now, or the next.
fn within_a_picture(to: f64, at: f64, fps: f64) -> bool {
    (to - at).abs() < 1.0 / fps.max(1.0)
}

/// How many starts of FFmpeg after a video's first the log says one by one: a video between two
/// points that loops starts FFmpeg again every time round.
const STARTS_SAID: u32 = 20;

/// The log's line for FFmpeg started again for the video `name`: its start `number` (the first,
/// as it opened, is 1), `after` the video was asked for, from `from` seconds into it, and what
/// asked for it (`why`, in the order asked; several asks taken together start FFmpeg once).
/// `None` past the starts said one by one ([`STARTS_SAID`]); the last of those says so.
fn started_again_words(name: &str, number: u32, after: Duration, from: f64, why: &[String]) -> Option<String> {
    if !(2..=STARTS_SAID + 1).contains(&number) {
        return None;
    }
    let why = if why.is_empty() { "nothing said why".to_owned() } else { why.join("; ") };
    let last =
        if number == STARTS_SAID + 1 { "; FFmpeg's later starts for this video aren't said one by one" } else { "" };
    Some(format!(
        "FFmpeg started again for {name} (start {number}), {:.2} s after the video was asked for, from {from:.3} s, \
         for {why}{last}",
        after.as_secs_f64()
    ))
}

/// A time in a video of this length: within it, going round in one that loops.
fn within(at: f64, duration: Option<f64>, looping: bool) -> f64 {
    match duration {
        Some(length) if looping && length > 0.0 => at % length,
        Some(length) => at.min(length),
        None => at,
    }
}

/// What a player's holder asks of its thread.
enum Ask {
    Play,
    Pause,
    Seek(f64),
    Looping(bool),
    Range(crate::PlaybackRange),
    Volume(f32),
    JoinsStart,
}

/// What a player's thread has found out and done, for its holder to read.
#[derive(Default)]
struct Told {
    /// What the video is, once FFmpeg has said.
    info: Option<Info>,
    /// Whether a sound output was opened for it.
    sound_output: bool,
    /// What FFmpeg was asked for, for the log (see [`Direct::asked`]); empty until it is started.
    asked: String,
    /// The run of FFmpeg under way.
    run: Option<Seen>,
    /// Why the video can't be played at all.
    problem: Option<String>,
    /// Lines for the log, each said once.
    notes: VecDeque<String>,
    /// How many of the seeks asked for have been made.
    seeks: u64,
    /// How many times FFmpeg has been started for it.
    starts: u32,
    /// See `Direct::start_past`.
    start_past: Option<f64>,
}

/// A run of FFmpeg as the player's holder sees it: where in the video it began, its clock, and
/// what its threads say of it.
struct Seen {
    from: f64,
    course: Course,
    /// Its pictures come from one of the computer's own decoders.
    on_own_decoder: bool,
    clock: Arc<Clock>,
    ended: Arc<AtomicBool>,
    problem: Arc<Mutex<Option<String>>>,
}

/// What a player's thread is given to open the video with.
struct Opening {
    path: PathBuf,
    planes: bool,
    hardware: Option<&'static str>,
    begin: Begin,
    /// How long to wait first (see [`slow_open`]).
    wait: Duration,
    slot: Arc<Mutex<Slot>>,
    first: Arc<OnceLock<Instant>>,
    pace: Arc<crate::pace::Pace>,
    /// See [`Player::open`].
    played: bool,
}

/// Testing aid: SOFTPRESENTER_VIDEO_OPEN_SLOW=<ms> makes every video FFmpeg plays that many
/// milliseconds slower to open, before FFmpeg is asked what the video is (and every video the
/// system's player plays on a Mac, before its file is read), as on a computer where
/// starting FFmpeg's programs is slow (a virus scanner reading them, a busy processor): to see
/// that the window, `sp` and the screens never wait for a video to open. `<ms>@<words>` holds
/// back only a file whose name holds the words, so one video can be slow while another plays.
pub(crate) fn slow_open(path: &Path) -> Duration {
    let Some(said) = crate::testing_aid("SOFTPRESENTER_VIDEO_OPEN_SLOW") else { return Duration::ZERO };
    slow_open_for(&said, path)
}

/// How long [`slow_open`]'s words (`<ms>` or `<ms>@<words>`) hold back opening this file.
fn slow_open_for(said: &str, path: &Path) -> Duration {
    let (ms, only) = match said.split_once('@') {
        Some((ms, words)) => (ms, Some(words)),
        None => (said, None),
    };
    let named = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    match ms.trim().parse::<u64>() {
        Ok(ms) if only.is_none_or(|words| named.contains(words)) => Duration::from_millis(ms),
        _ => Duration::ZERO,
    }
}

fn tell<R>(told: &Mutex<Told>, change: impl FnOnce(&mut Told) -> R) -> R {
    change(&mut told.lock().unwrap_or_else(PoisonError::into_inner))
}

/// How long a video that has played rests before FFmpeg, which the computer just refused to start
/// for it (busy, or with no files left to open for a moment), is asked once more.
const REST_AFTER_REFUSED: Duration = Duration::from_millis(300);

/// A player's own thread: asks FFmpeg what the video is, opens the sound output, starts FFmpeg,
/// and then carries out what the holder asks until the player is let go, which ends FFmpeg.
/// Everything that can wait on the computer (two programs started, a sound device opened,
/// programs ended and their threads joined) waits here, never on the thread that asked.
fn play_on_this_thread(opening: Opening, asks: &Receiver<Ask>, told: &Arc<Mutex<Told>>) {
    let asked_at = Instant::now();
    let Opening { path, planes, hardware, begin, wait, slot, first, pace, played } = opening;
    std::thread::sleep(wait);
    let waited = asked_at.elapsed();
    let (info, how_known) = match probe_remembered(&path) {
        Ok(probed) => probed,
        Err(problem) => {
            tell(told, |told| told.problem = Some(problem.said));
            // Kept until the player is let go, with nothing more to do.
            while asks.recv().is_ok() {}
            return;
        }
    };
    let hardware = playing_decoder(hardware, &info, planes);
    let probed = asked_at.elapsed();
    let (hardware, refused) = decoder_for(hardware, &info, false);
    let mut direct = Direct::new(&path, info, planes, hardware, begin, (slot, first, pace));
    direct.played = played;
    direct.note = refused.map(|refused| match refused {
        Refused::Kind(kind) => format!(
            "{} is decoded on the processor: the graphics chip ({}) couldn't decode an earlier video of its kind \
             ({}, {}) since the app started",
            shown_name(&path),
            kind.decoder,
            kind.codec.name(),
            kind.size_words()
        ),
        Refused::Device(decoder) => format!(
            "{} is decoded on the processor: FFmpeg couldn't set up the graphics chip's decoder ({decoder}) on this \
             computer since the app started",
            shown_name(&path)
        ),
    });
    let sound_opened = asked_at.elapsed();
    tell(told, |told| {
        told.info = Some(info);
        told.sound_output = direct.stream.as_ref().is_some_and(|output| output.gone().is_none());
    });
    let (mut start, mut seeks, mut starts, mut told_seeks) = (Some(0.0), 0u64, 0u32, 0u64);
    let (mut said_opened, mut said_first, mut said_decoding) = (false, false, false);
    // Whether FFmpeg has been started for it, and until when a start refused since rests before
    // the one more try it gets (`start` keeps it meanwhile, and all that is asked is taken).
    let (mut has_started, mut resting) = (false, None::<Instant>);
    loop {
        // Everything asked so far is taken together, so FFmpeg is started once for all of it.
        loop {
            match asks.try_recv() {
                Ok(ask) => direct.take(ask, &mut start, &mut seeks),
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            }
        }
        if start.is_none() {
            start = direct.start_again_from();
        }
        let due = start.take_if(|_| resting.is_none_or(|until| Instant::now() >= until));
        let made = due.and_then(|from| {
            let starting = Instant::now();
            let why = std::mem::take(&mut direct.why);
            let went_on = direct.went_on;
            let started = direct.start_at(
                from,
                #[cfg(target_os = "linux")]
                told,
            );
            if has_started
                && resting.is_none()
                && let Err(problem) = &started
            {
                // The holder still reads the run before, whose last picture stays on the screens.
                direct.why = why;
                direct.why.push(format!("a start that was refused ({problem})"));
                direct.went_on = went_on;
                start = Some(from);
                resting = Some(Instant::now() + REST_AFTER_REFUSED);
                return None;
            }
            has_started |= started.is_ok();
            resting = None;
            Some((from, starting, why, started))
        });
        if let Some((from, starting, why, started)) = made {
            starts += 1;
            // Every start after the first is said, with what asked for it: one nobody can see
            // the reason for holds the pictures up for as long as FFmpeg takes to start.
            let from = direct.run.as_ref().map_or(from, |run| run.from);
            let again = started_again_words(&shown_name(&path), starts, asked_at.elapsed(), from, &why);
            let note = (!said_opened).then(|| {
                let ms = |time: Duration| format!("{:.0} ms", time.as_secs_f64() * 1000.0);
                let held = if wait.is_zero() { String::new() } else { format!("{} held back to test, ", ms(waited)) };
                let remembered = answer_words(how_known);
                format!(
                    "opened {} with FFmpeg ({}) in {}: {held}{} for FFmpeg to say what it is{remembered}, {} to open \
                     the sound output, {} to start FFmpeg; {} fps",
                    path.display(),
                    direct.asked(),
                    ms(asked_at.elapsed()),
                    ms(probed.saturating_sub(waited)),
                    ms(sound_opened.saturating_sub(probed)),
                    ms(starting.elapsed()),
                    crate::fps_words(info.fps),
                )
            });
            said_opened = true;
            told_seeks = seeks;
            tell(told, |told| {
                told.run = direct.seen();
                told.start_past = direct.start_past;
                told.asked = direct.asked();
                told.seeks = seeks;
                told.starts += 1;
                told.notes.extend(note);
                told.notes.extend(again);
                if let Err(problem) = started {
                    told.problem.get_or_insert(problem);
                }
            });
        } else if start.is_none() && seeks != told_seeks {
            // A seek to where it already was, made without starting FFmpeg: the holder is told it
            // is made, or it would take the video to be on its way there for good.
            told_seeks = seeks;
            tell(told, |told| told.seeks = seeks);
        }
        if let Some(note) = direct.note.take() {
            tell(told, |told| told.notes.push_back(note));
        }
        if let Some(note) = direct.decoded_lighter() {
            tell(told, |told| told.notes.push_back(note));
        }
        // What the thread reading a looping video's sound pass by pass had to say.
        if let Some(sound) = direct.run.as_ref().and_then(|run| run.sound.as_ref()) {
            let said = std::mem::take(&mut *sound.said.lock().unwrap_or_else(PoisonError::into_inner));
            if !said.is_empty() {
                tell(told, |told| told.notes.extend(said));
            }
        }
        // The chip's decoder failed, and FFmpeg's own has given the video's first picture: it was
        // the decoder, not the file.
        if let Some(kind) = direct.fell_back.filter(|_| direct.first.get().is_some()) {
            direct.fell_back = None;
            remember_decoder_failed(&DECODER_FAILED, kind);
        }
        if !said_first && let Some(came) = direct.first.get() {
            said_first = true;
            // The chip's decoder had its device: failures to make one that can pass count from
            // none again (see `DEVICE_FAILED`).
            if let Some(decoder) = direct.hardware {
                remember_device_worked(&DEVICE_FAILED, decoder);
            }
            let note = format!(
                "the first picture of {} came {:.0} ms after the video was asked for",
                shown_name(&path),
                came.saturating_duration_since(asked_at).as_secs_f64() * 1000.0
            );
            tell(told, |told| told.notes.push_back(note));
        }
        // How it is decoded, once, a moment after its first picture: what FFmpeg says of falling
        // back to the processor comes before the picture, but is read on another thread.
        if !said_decoding && direct.first.get().is_some_and(|came| came.elapsed() >= Duration::from_millis(200)) {
            said_decoding = true;
            if let Some(note) = direct.decoding() {
                tell(told, |told| told.notes.push_back(note));
            }
        }
        match asks.recv_timeout(direct.look_again()) {
            Ok(ask) => direct.take(ask, &mut start, &mut seeks),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// The threads of players let go that may still be ending FFmpeg (one still asking FFmpeg
/// what its video is, or starting it, finishes that first): looked at only by
/// [`wait_for_players_let_go`], as the app quits, so FFmpeg's programs never outlive it.
static LET_GO: Mutex<Vec<Receiver<()>>> = Mutex::new(Vec::new());

/// Waits, for at most `within`, until every player let go has ended its FFmpeg (as the app
/// quits). Says how many hadn't by then.
pub fn wait_for_players_let_go(within: Duration) -> usize {
    let until = Instant::now() + within;
    let mut left = std::mem::take(&mut *LET_GO.lock().unwrap_or_else(PoisonError::into_inner));
    left.retain(|gone| {
        let wait = until.saturating_duration_since(Instant::now());
        matches!(gone.recv_timeout(wait), Err(RecvTimeoutError::Timeout))
    });
    left.len()
}

/// A video playing through FFmpeg, with its sound.
///
/// Nothing here waits for FFmpeg. Opening a video only starts a thread of the player's own,
/// which asks FFmpeg what the video is, opens the sound output and starts FFmpeg, and then
/// carries out what is asked of the player (playing, pausing, going to a time, looping): on a
/// computer where starting a program takes seconds (a virus scanner reading it, a processor
/// kept busy by something else), the thread that opened the video, the operator's window's,
/// goes on at once. What the video is (its pictures a second, its length) is known a moment
/// after it is opened, not when [`Player::open`] returns; a video that turns out not to be
/// one says so through [`Player::problem`]. [`Player::ready`] says when its first picture has
/// come.
pub struct Player {
    looping: bool,
    paused: bool,
    /// How many times it was asked to go to a time, and where the last time: until the thread
    /// has started FFmpeg there, that is where the video is.
    seeks: u64,
    sought: f64,
    told: Arc<Mutex<Told>>,
    slot: Arc<Mutex<Slot>>,
    first: Arc<OnceLock<Instant>>,
    pace: Arc<crate::pace::Pace>,
    /// `None` only while the player is let go.
    asks: Option<Sender<Ask>>,
    /// Closed when the thread has ended.
    gone: Receiver<()>,
}

impl Drop for Player {
    /// Never waits: the thread ends FFmpeg's programs by itself once nobody can ask it anything
    /// more, a moment later (after the prober, or FFmpeg starting, if it is in one). Letting go
    /// happens on the window's thread, which must go on at once (a Clear reaches the screens
    /// straight away); the app waits for the threads only as it quits
    /// ([`wait_for_players_let_go`]).
    fn drop(&mut self) {
        self.asks = None;
        let (_, gone) = std::sync::mpsc::channel();
        let gone = std::mem::replace(&mut self.gone, gone);
        let mut let_go = LET_GO.lock().unwrap_or_else(PoisonError::into_inner);
        // Those that have ended are forgotten.
        let_go.retain(|kept| matches!(kept.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty)));
        let_go.push(gone);
    }
}

impl Player {
    /// Opens a video, paused at its start, without waiting for FFmpeg: its pictures as planes
    /// where `planes` asks for them and the video allows (see [`colours_of`]). The error (FFmpeg
    /// isn't on this computer) is a sentence for the operator; a file FFmpeg can't play says so
    /// later, through [`Player::problem`]. `played`: it goes on with a video another player gave
    /// pictures of, so one with no more to give from there has ended.
    pub fn open(
        path: &Path,
        planes: bool,
        pace: Arc<crate::pace::Pace>,
        begin: Begin,
        played: bool,
    ) -> Result<Player, String> {
        Player::start(path, planes, pace, begin, HARDWARE, slow_open(path), played)
    }

    /// [`Player::open`], asking FFmpeg to decode with `hardware`, after waiting `wait` first on
    /// the player's thread.
    #[cfg(test)]
    pub(crate) fn open_with(
        path: &Path,
        planes: bool,
        pace: Arc<crate::pace::Pace>,
        begin: Begin,
        hardware: Option<&'static str>,
        wait: Duration,
    ) -> Result<Player, String> {
        Player::start(path, planes, pace, begin, hardware, wait, false)
    }

    fn start(
        path: &Path,
        planes: bool,
        pace: Arc<crate::pace::Pace>,
        begin: Begin,
        hardware: Option<&'static str>,
        wait: Duration,
        played: bool,
    ) -> Result<Player, String> {
        if tool("ffmpeg").is_none() || tool("ffprobe").is_none() {
            return Err(missing(path));
        }
        let slot: Arc<Mutex<Slot>> = Arc::default();
        let first: Arc<OnceLock<Instant>> = Arc::default();
        let told: Arc<Mutex<Told>> = Arc::default();
        let opening = Opening {
            path: path.to_owned(),
            planes,
            hardware,
            begin,
            wait,
            slot: slot.clone(),
            first: first.clone(),
            pace: pace.clone(),
            played,
        };
        let (asks, asked) = std::sync::mpsc::channel();
        let (going, gone) = std::sync::mpsc::channel::<()>();
        let for_thread = told.clone();
        std::thread::Builder::new()
            .name("video player".to_owned())
            .spawn(move || {
                // Let go last, once FFmpeg has been ended: it tells the holder the thread is done.
                let _going = going;
                play_on_this_thread(opening, &asked, &for_thread);
            })
            .map_err(|e| format!("{}: a thread to play the video could not be started ({e}).", shown_name(path)))?;
        Ok(Player {
            looping: begin.engine_looping(),
            paused: true,
            seeks: 0,
            sought: 0.0,
            told,
            slot,
            first,
            pace,
            asks: Some(asks),
            gone,
        })
    }

    fn ask(&self, ask: Ask) {
        if let Some(asks) = &self.asks {
            let _ = asks.send(ask);
        }
    }

    fn told<R>(&self, read: impl FnOnce(&Told) -> R) -> R {
        read(&self.told.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// Its pictures a second, as the file says (0 when it doesn't, or isn't known yet).
    pub fn fps(&self) -> f64 {
        self.told(|told| told.info.map_or(0.0, |info| info.fps))
    }

    /// Its pictures' width and height, and whether they are H.264; `None` until FFmpeg has said.
    pub fn coded(&self) -> Option<(u32, u32, bool)> {
        self.told(|told| told.info.map(|info| (info.stored.0, info.stored.1, info.codec == Codec::H264)))
    }

    /// The size its pictures are shown in ([`Info::width`]); `None` until FFmpeg has said.
    pub fn shown_size(&self) -> Option<(u32, u32)> {
        self.told(|told| told.info.map(|info| (info.width, info.height)))
    }

    /// True once its first picture has come, or it is known that none will (it has a problem).
    pub fn ready(&self) -> bool {
        self.gave_picture() || self.problem().is_some()
    }

    /// Whether its first picture has come.
    pub fn gave_picture(&self) -> bool {
        self.first.get().is_some()
    }

    pub fn frames(&self) -> Frames {
        Frames { slot: self.slot.clone(), pace: self.pace.clone() }
    }

    pub fn play(&mut self) {
        self.paused = false;
        self.ask(Ask::Play);
    }

    pub fn pause(&mut self) {
        self.paused = true;
        self.ask(Ask::Pause);
    }

    pub fn playing(&self) -> bool {
        !self.paused && !self.ended()
    }

    pub fn seek(&mut self, to: f64) {
        self.seeks += 1;
        self.sought = to.max(0.0);
        self.ask(Ask::Seek(self.sought));
    }

    /// How far in it is, in seconds.
    pub fn position(&self) -> f64 {
        self.told(|told| {
            let duration = told.info.and_then(|info| info.duration);
            match &told.run {
                // On its way to a time it was asked to go to.
                _ if told.seeks < self.seeks => within(self.sought, duration, false),
                // As its run goes: one that played to its end is there, though it is set to loop
                // since, and a looping video goes round where its pictures do.
                Some(run) => run.course.at(run.from, &run.clock),
                None => 0.0,
            }
        })
    }

    /// Its start point, once found to be past its last picture (see [`crate::Player::start_past`]).
    pub fn start_past(&self) -> Option<f64> {
        self.told(|told| told.start_past)
    }

    /// Whether its file has sound, heard or not, once that is known.
    pub fn has_sound(&self) -> bool {
        self.told(|told| told.info.is_some_and(|info| info.sound))
    }

    /// How long it is, once that is known.
    pub fn duration(&self) -> Option<f64> {
        self.told(|told| told.info.and_then(|info| info.duration))
    }

    /// Whether the video, set to loop, plays to its end once as it runs now and has FFmpeg
    /// started again there, the picture standing until the new start's first comes: a run
    /// from part way in (FFmpeg takes only one from the start round by itself). Not one
    /// decoded by the computer's own H.264 decoder, which is kept for the next start.
    pub fn restarts_at_end(&self) -> bool {
        self.looping
            && self.told(|told| {
                told.seeks >= self.seeks
                    && told.run.as_ref().is_some_and(|run| !run.course.goes_round && !run.on_own_decoder)
            })
    }

    pub fn set_looping(&mut self, looping: bool) {
        if self.looping != looping {
            self.looping = looping;
            self.ask(Ask::Looping(looping));
        }
    }

    /// From its next start on, a looping run from part way in is followed by the video from
    /// its start without FFmpeg being started again at the end (see [`joins_start`]).
    pub fn join_start(&mut self) {
        self.ask(Ask::JoinsStart);
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.ask(Ask::Volume(volume));
    }

    pub fn set_playback_range(&self, range: crate::PlaybackRange) {
        self.ask(Ask::Range(range));
    }

    /// True once a video that doesn't loop has played to its end; not while it is on its way
    /// to a time it was asked to go to (the thread starts FFmpeg there a moment later).
    pub fn ended(&self) -> bool {
        self.told(|told| {
            told.seeks >= self.seeks && told.run.as_ref().is_some_and(|run| run.ended.load(Ordering::Relaxed))
        })
    }

    /// Why the video can't play, once that is known.
    pub fn problem(&self) -> Option<String> {
        self.told(|told| {
            told.problem.clone().or_else(|| {
                told.run.as_ref().and_then(|run| run.problem.lock().ok().and_then(|problem| problem.clone()))
            })
        })
    }

    /// What FFmpeg is asked for, for the log: to decode on the graphics chip (where the codec
    /// allows) or with its own decoder on the processor, and the pictures it gives. Empty until
    /// FFmpeg has been started.
    pub fn asked(&self) -> String {
        self.told(|told| told.asked.clone())
    }

    /// Something to say in the log once, if there is something new: that the video was opened
    /// and how long each step took, when its first picture came, that the graphics chip
    /// couldn't decode it.
    pub fn take_note(&mut self) -> Option<String> {
        self.told.lock().unwrap_or_else(PoisonError::into_inner).notes.pop_front()
    }

    /// The player's thread keeps the video going; this only says when to look again: soon
    /// while its first picture is still to come.
    pub fn tick(&mut self) -> Duration {
        Duration::from_millis(if self.ready() { 200 } else { 20 })
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn large_h264() -> Info {
        info_from(&serde_json::json!({
            "streams": [{
                "codec_type": "video",
                "codec_name": "h264",
                "width": 3840,
                "height": 2160,
                "avg_frame_rate": "30/1",
                "pix_fmt": "yuv420p",
                "color_space": "bt709",
                "color_range": "tv"
            }]
        }))
        .unwrap()
    }

    /// H.264 of more than 8 bits isn't asked of a Mac's chip, which can spoil it and say nothing.
    #[test]
    fn a_macs_chip_is_not_asked_for_h264_it_can_spoil() {
        let (devices, kinds) = (Mutex::new(DeviceFailures::new()), Mutex::new(Vec::new()));
        let deep = Info { deep: true, ..large_h264() };
        for still in [false, true] {
            let decoder = |info: &Info, chip| decoder_for_in(Some(chip), info, still, (&devices, &kinds)).0;
            assert_eq!(decoder(&large_h264(), "videotoolbox"), Some("videotoolbox"));
            assert_eq!(decoder(&deep, "videotoolbox"), None);
            assert_eq!(decoder(&Info { codec: Codec::Hevc, ..deep }, "videotoolbox"), Some("videotoolbox"));
            assert_eq!(decoder(&deep, "d3d11va"), Some("d3d11va"));
        }
        for (format, more) in [
            ("yuv420p", false),
            ("yuvj420p", false),
            ("nv12", false),
            ("yuv422p", false),
            ("rgba", false),
            ("yuv420p10le", true),
            ("yuv422p12be", true),
            ("yuv444p10le", true),
            ("p010le", true),
        ] {
            assert_eq!(more_than_8_bits(format), more, "{format}");
        }
    }

    #[test]
    fn picture_arguments_select_scaler() {
        let large = large_h264();
        let wide = Info { width: 2560, height: MAX_H, stored: (2560, MAX_H), ..large };
        let hd = Info { width: MAX_W, height: MAX_H, stored: (MAX_W, MAX_H), ..large };
        let unsupported = Info { codec: Codec::ProRes, ..large };
        let limited = large.colours.unwrap();
        let full = Colours { full_range: true, ..limited };
        let nv12 = Some((PlaneLayout::Nv12, limited));
        let yuv420p = Some((PlaneLayout::Yuv420p, limited));
        let d3d = Some("d3d11va");
        let gpu = "fps=30.0000,scale_d3d11=1920:1080:format=nv12,hwdownload,format=nv12,setsar=1";
        let cpu = "fps=30.0000,scale=1920:1080:out_range=tv,setsar=1";
        let gpu_args = &["-hwaccel", "d3d11va", "-hwaccel_output_format", "d3d11"][..];
        let d3d_args = &["-hwaccel", "d3d11va"][..];
        let mut direct = Direct::new(
            Path::new("movie.mp4"),
            large,
            true,
            d3d,
            Begin::default(),
            (Arc::default(), Arc::default(), Arc::default()),
        );
        direct.scale_on_chip = Some(true);
        direct.remember_scale_failure("FFmpeg stopped before its first picture");
        assert_eq!(direct.hardware, d3d);
        let scaler_available = direct.scale_on_chip != Some(false);
        for (case, windows, info, hardware, planes, patched, available, prefix, filter, pixel_format) in [
            ("enabled", true, large, d3d, nv12, true, true, gpu_args, gpu, "nv12"),
            (
                "wide only",
                true,
                wide,
                d3d,
                nv12,
                true,
                true,
                gpu_args,
                "fps=30.0000,scale_d3d11=1920:810:format=nv12,hwdownload,format=nv12,setsar=1",
                "nv12",
            ),
            ("at the cap", true, hd, d3d, nv12, true, true, &["-hwaccel", "d3d11va", "-threads", "2"], cpu, "nv12"),
            ("not Windows", false, large, d3d, nv12, true, true, d3d_args, cpu, "nv12"),
            ("software decoder", true, large, None, yuv420p, true, true, &[], cpu, "yuv420p"),
            (
                "other hardware decoder",
                true,
                large,
                Some("dxva2"),
                nv12,
                true,
                true,
                &["-hwaccel", "dxva2"],
                cpu,
                "nv12",
            ),
            ("unsupported codec", true, unsupported, d3d, nv12, true, true, d3d_args, cpu, "nv12"),
            ("other planes", true, large, d3d, yuv420p, true, true, d3d_args, cpu, "yuv420p"),
            (
                "full range",
                true,
                large,
                d3d,
                Some((PlaneLayout::Nv12, full)),
                true,
                true,
                d3d_args,
                "fps=30.0000,scale=1920:1080:out_range=pc,setsar=1",
                "nv12",
            ),
            ("RGBA", true, large, d3d, None, true, true, d3d_args, "fps=30.0000,scale=1920:1080,setsar=1", "rgba"),
            (
                "RGBA of a video that names no standard",
                true,
                Info { unnamed_hd: true, ..large },
                d3d,
                None,
                true,
                true,
                d3d_args,
                "fps=30.0000,scale=1920:1080:in_color_matrix=bt709,setsar=1",
                "rgba",
            ),
            ("unpatched executable", true, large, d3d, nv12, false, true, d3d_args, cpu, "nv12"),
            ("fallback", true, large, direct.hardware, nv12, true, scaler_available, d3d_args, cpu, "nv12"),
            // Linux's decoders: NVDEC's and VA-API's pictures come down as NV12, and are asked
            // for so (`PlaneLayout::for_run`); the processor's shrink, as for the Mac.
            ("NVIDIA's decoder", false, large, Some("cuda"), nv12, true, true, &["-hwaccel", "cuda"], cpu, "nv12"),
            ("VA-API", false, large, Some("vaapi"), nv12, true, true, &["-hwaccel", "vaapi"], cpu, "nv12"),
            (
                "NVIDIA's at 1080p",
                false,
                hd,
                Some("cuda"),
                nv12,
                true,
                true,
                &["-hwaccel", "cuda", "-threads", "2"],
                cpu,
                "nv12",
            ),
        ] {
            let on_chip = scale_on_chip(windows, &info, hardware, planes, || patched && available);
            let command = Pictures {
                size: fitted(&info, MAX_W, MAX_H),
                planes,
                on_chip,
                light: Light::Whole,
                after_a_stop: false,
            }
            .command(Path::new("ffmpeg"), Path::new("movie.mp4"), &info, hardware, (0.0, true, None));
            let mut expected = [&MOST_PIXELS[..], prefix].concat();
            let threads = threads_above_1080(hardware, false).map(|threads| threads.to_string());
            if let Some(threads) = threads.as_deref().filter(|_| !on_chip && info.stored.1 > MAX_H) {
                expected.extend(["-threads", threads]);
            }
            expected.extend([
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "error",
                "-stream_loop",
                "-1",
                "-i",
                "movie.mp4",
                "-an",
                "-sn",
                "-vf",
                filter,
                "-pix_fmt",
                pixel_format,
                "-f",
                "rawvideo",
                "pipe:1",
            ]);
            assert_eq!(command.get_args().map(|arg| arg.to_str().unwrap()).collect::<Vec<_>>(), expected, "{case}");
        }
    }

    #[test]
    fn d3d11_scaler_preserves_seek_and_range_arguments() {
        let info = large_h264();
        let command = Pictures {
            size: (MAX_W, MAX_H),
            planes: info.colours.map(|colours| (PlaneLayout::Nv12, colours)),
            on_chip: true,
            light: Light::Whole,
            after_a_stop: false,
        }
        .command(Path::new("ffmpeg"), Path::new("movie.mp4"), &info, Some("d3d11va"), (2.5, false, Some(3.0)));
        assert_eq!(
            command.get_args().map(|arg| arg.to_str().unwrap()).collect::<Vec<_>>(),
            [
                "-max_pixels",
                "134217728",
                "-hwaccel",
                "d3d11va",
                "-hwaccel_output_format",
                "d3d11",
                "-nostdin",
                "-hide_banner",
                "-loglevel",
                "error",
                "-ss",
                "2.500",
                "-i",
                "movie.mp4",
                "-t",
                "3.000000",
                "-an",
                "-sn",
                "-vf",
                "fps=30.0000,scale_d3d11=1920:1080:format=nv12,hwdownload,format=nv12,setsar=1",
                "-pix_fmt",
                "nv12",
                "-f",
                "rawvideo",
                "pipe:1",
            ]
        );
    }

    #[test]
    fn d3d11_scaler_falls_back_only_before_the_first_picture() {
        for message in ["Failed to configure output pad", "Failed to create input view", "Could not create the texture"]
        {
            let line = format!("[Parsed_scale_d3d11_1 @ 00000000] {message} on scale_d3d11");
            let mut startup = ScaleStart::Waiting;
            startup.failed(Some(&line));
            startup.failed(None);
            assert_eq!(startup, ScaleStart::Failed(message));
            let mut started = ScaleStart::Picture;
            started.failed(Some(&line));
            started.failed(None);
            assert_eq!(started, ScaleStart::Picture);
        }
        let mut startup = ScaleStart::Waiting;
        startup.failed(Some("another error"));
        assert_eq!(startup, ScaleStart::Waiting);
        startup.failed(None);
        assert_eq!(startup, ScaleStart::Failed("FFmpeg stopped before its first picture"));
    }

    #[test]
    fn tick_backs_off_while_the_first_picture_is_still_missing() {
        // A player whose worker has yet to publish a picture or report a problem.
        let pace = Arc::default();
        let (going, gone) = std::sync::mpsc::channel();
        let engine = Player {
            looping: false,
            paused: true,
            seeks: 0,
            sought: 0.0,
            told: Arc::default(),
            slot: Arc::default(),
            first: Arc::default(),
            pace: Arc::clone(&pace),
            asks: None,
            gone,
        };
        let first = Arc::clone(&engine.first);
        let mut player = crate::Player::with(
            crate::Engine::Ffmpeg(Box::new(engine)),
            Path::new("slow.mkv"),
            crate::Lend::Rows,
            pace,
            Begin::default(),
        );
        assert!(!player.ready());
        assert_eq!(player.tick(), Duration::from_millis(20));
        player.opened -= crate::LOOK_OFTEN_FOR;
        assert_eq!(player.tick(), crate::LOOK_SELDOM_EVERY);
        first.set(Instant::now()).unwrap();
        assert!(player.ready());
        assert_eq!(player.tick(), Duration::from_millis(200), "back to the engine's interval");
        drop(going);
    }

    /// A picture put in counts as replacing one never taken only over one the screens never
    /// had: not into an empty slot, nor over one lent before and made the newest again (a
    /// paused video's).
    #[test]
    fn only_a_picture_the_screens_never_had_counts_as_replaced_untaken() {
        let frames = Frames { slot: Arc::default(), pace: Arc::default() };
        let put = |at: f64| {
            let picture = Decoded { width: 2, height: 1, bytes: Room::of(8), planes: None, at, due: Instant::now() };
            frames.slot.lock().unwrap().put(picture)
        };
        assert!(!put(0.0), "into an empty slot");
        assert!(put(0.1), "over one never taken");
        assert!(frames.next_with(|_| ()).is_some());
        assert!(!put(0.2), "the last was taken");
        assert!(frames.next_with(|_| ()).is_some());
        frames.lend_again();
        assert!(!put(0.3), "over one lent before, made the newest again");
        assert!(put(0.4), "over one never taken");
    }

    #[test]
    fn a_picture_lent_is_lent_again_only_while_it_is_still_the_videos_newest() {
        let frames = Frames { slot: Arc::default(), pace: Arc::default() };
        let put = |fill: u8, at: f64| {
            let mut slot = frames.slot.lock().unwrap();
            let mut bytes = slot.room(8, None);
            bytes.fill(fill);
            slot.put(Decoded { width: 2, height: 1, bytes, planes: None, at, due: Instant::now() });
        };
        let taken = || frames.next_with(|lending| lending.rows().map(|lent| lent.bytes.to_vec())).flatten();
        // A paused video: its one picture was taken, and nothing new comes.
        put(7, 1.0);
        assert_eq!(taken(), Some(vec![7; 8]));
        assert_eq!(taken(), None);
        // Asked for again (the screens' thread started over), it is lent once more, once.
        frames.lend_again();
        assert_eq!(taken(), Some(vec![7; 8]));
        assert_eq!(taken(), None);
        // Asked for again with nothing ever lent, or twice: nothing is made up.
        frames.lend_again();
        frames.lend_again();
        assert_eq!(taken(), Some(vec![7; 8]));
        assert_eq!(taken(), None);
        // A later picture come meanwhile is the one lent, not the old one.
        put(8, 2.0);
        frames.lend_again();
        assert_eq!(taken(), Some(vec![8; 8]));
        // Its room filled by the decoder (the video plays on): the old picture is gone, and
        // nothing stale is lent in place of the one being decoded.
        let filling = frames.slot.lock().unwrap().room(8, None);
        frames.lend_again();
        assert_eq!(taken(), None);
        drop(filling);
        // A picture missed (never lent) is not lent as if it had been.
        put(1, 3.0);
        put(2, 4.0);
        assert_eq!(taken(), Some(vec![2; 8]));
        let never = Frames { slot: Arc::default(), pace: Arc::default() };
        never.lend_again();
        assert!(never.next_with(|_| ()).is_none());
    }

    #[test]
    fn key_pictures_are_read_from_ffprobes_packets_from_the_place_asked() {
        let said = "3.966667,K_\n3.983333,__\n5.050000,K_\n5.066667,__\nN/A,K_\n7.033333,K__\n\n";
        assert_eq!(key_times(said, 0.0, 4.5), vec![5.05, 7.033333]);
        assert_eq!(key_times(said, 0.0, 0.0), vec![3.966667, 5.05, 7.033333]);
        // (A file whose own time starts past zero: the player counts from its start.)
        assert_eq!(key_times("1.5,K_\n3.5,K_\n", 1.5, 0.0), vec![0.0, 2.0]);
        assert!(key_times("", 0.0, 0.0).is_empty());
        assert!(key_times("5.0,__\n", 0.0, 0.0).is_empty());
    }

    #[test]
    fn rates_sizes_and_what_ffprobe_says_are_read() {
        assert_eq!(rate("30000/1001").map(|r| (r * 100.0).round()), Some(2997.0));
        assert_eq!(rate("0/0"), None);
        let json: serde_json::Value = serde_json::json!({
            "streams": [
                {"codec_type": "video", "codec_name": "hevc", "width": 3840, "height": 2160, "avg_frame_rate": "0/0", "r_frame_rate": "25/1"},
                {"codec_type": "audio"}
            ],
            "format": {"duration": "12.5"}
        });
        let info = info_from(&json).unwrap();
        assert_eq!(
            info,
            Info {
                width: 3840,
                height: 2160,
                stored: (3840, 2160),
                turned: false,
                fps: 25.0,
                duration: Some(12.5),
                pictures: Some(12.5),
                sound_length: Some(12.5),
                sound: true,
                colours: None,
                planar_420: false,
                deep: false,
                codec: Codec::Hevc,
                interlaced: false,
                start: 0.0,
                // (It names no colour standard, and has 2160 lines.)
                unnamed_hd: true,
                names_no_keys: false,
                keeps_no_times: false,
                later_passes_lack_a_start: false,
                pictures_length_unsaid: true,
            }
        );
        assert_eq!(fitted(&info, MAX_W, MAX_H), (1920, 1080));
        // A tall video fits the box by its height, with even sides.
        let tall = Info { width: 1081, height: 1921, stored: (1081, 1921), ..info };
        assert_eq!(fitted(&tall, MAX_W, MAX_H), (608, 1080));
        // A cover picture is not the video.
        let cover = serde_json::json!({"streams": [{"codec_type": "video", "width": 600, "height": 600, "disposition": {"attached_pic": 1}}]});
        assert!(info_from(&cover).is_none());
    }

    /// A video the camera turned, or whose pixels aren't square, has the size it is shown in, as
    /// FFmpeg turns its pictures before anything is asked of them; the scaler on the graphics chip,
    /// which can't turn them, isn't asked for it.
    #[test]
    fn a_turned_video_and_one_of_wide_pixels_have_the_size_they_are_shown_in() {
        let info = |width: u32, height: u32, turn: serde_json::Value, pixels: &str| {
            info_from(&serde_json::json!({"streams": [{
                "codec_type": "video", "codec_name": "h264", "width": width, "height": height, "avg_frame_rate": "30/1",
                "pix_fmt": "yuv420p", "sample_aspect_ratio": pixels, "side_data_list": [{"side_data_type": "Other"}, turn]
            }]}))
            .unwrap()
        };
        let turn = |by: i64| serde_json::json!({"side_data_type": "Display Matrix", "rotation": by});
        let size = |info: Info| (info.width, info.height);
        for by in [-90, 90, 270, -270] {
            assert_eq!(size(info(1920, 1080, turn(by), "1:1")), (1080, 1920), "{by}");
        }
        for by in [0, 180, -180, 45] {
            assert_eq!(size(info(1920, 1080, turn(by), "1:1")), (1920, 1080), "{by}");
        }
        for (width, height, pixels, shown) in [
            (720, 576, "64:45", (1024, 576)),
            (720, 480, "8:9", (640, 480)),
            (1440, 1080, "4:3", (1920, 1080)),
            (1920, 1080, "0:1", (1920, 1080)),
            (1920, 1080, "N/A", (1920, 1080)),
            (640, 480, "1000:1001", (640, 480)),
        ] {
            assert_eq!(size(info(width, height, turn(0), pixels)), shown, "{width}x{height} {pixels}");
            assert_eq!(size(info(width, height, turn(-90), pixels)), (shown.1, shown.0), "{width}x{height} {pixels}");
        }
        let planes = Some((PlaneLayout::Nv12, Colours { matrix: Matrix::Bt709, full_range: false }));
        let on_chip = |turn| scale_on_chip(true, &info(3840, 2160, turn, "1:1"), Some("d3d11va"), planes, || true);
        assert!(on_chip(serde_json::json!({})));
        for by in [0, 90, -90, 180] {
            assert!(!on_chip(turn(by)), "{by}");
        }
    }

    /// What FFmpeg gives of turned videos and one of wide pixels, playing and as a still, is the right
    /// way up and not stretched: a video red on its left half and blue on its right.
    #[test]
    fn a_turned_video_plays_and_gives_its_still_the_right_way_up() {
        let Some(ffmpeg) = tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: a turned video wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-turned-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let run = |args: &[&str], file: &Path| {
            let status = Command::new(&ffmpeg).args(["-nostdin", "-v", "error", "-y"]).args(args).arg(file).status();
            status.is_ok_and(|status| status.success())
        };
        let halves = "color=red:s=320x180:r=30:d=1,drawbox=x=160:w=160:h=180:color=blue:t=fill";
        let (flat, wide) = (dir.join("flat.mp4"), dir.join("wide.mp4"));
        assert!(run(&["-f", "lavfi", "-i", halves, "-pix_fmt", "yuv420p", "-c:v", "mpeg4", "-q:v", "2"], &flat));
        let pixels = ["-vf", "scale=240:180,setsar=4/3", "-c:v", "mpeg4", "-q:v", "2"];
        assert!(run(&[&["-i", flat.to_str().unwrap()][..], &pixels].concat(), &wide));
        // The colour at the first of the two ends of the picture (left, or top), and at the other.
        let ends = |rgba: &[u8], (w, h): (u32, u32), upright: bool| {
            let at = |x: u32, y: u32| {
                let from = ((y * w + x) * 4) as usize;
                if rgba[from] > rgba[from + 2] { "red" } else { "blue" }
            };
            if upright { [at(w / 2, h / 8), at(w / 2, h * 7 / 8)] } else { [at(w / 8, h / 2), at(w * 7 / 8, h / 2)] }
        };
        let mirrored = "-display_hflip:v:0";
        for (from, turn, by, shown, colours) in [
            (&flat, "-display_rotation:v:0", "0", (320, 180), ["red", "blue"]),
            (&flat, "-display_rotation:v:0", "90", (180, 320), ["blue", "red"]),
            (&flat, "-display_rotation:v:0", "-90", (180, 320), ["red", "blue"]),
            (&flat, "-display_rotation:v:0", "180", (320, 180), ["blue", "red"]),
            (&flat, mirrored, "", (320, 180), ["blue", "red"]),
            (&wide, "-display_rotation:v:0", "0", (320, 180), ["red", "blue"]),
            (&wide, "-display_rotation:v:0", "-90", (180, 320), ["red", "blue"]),
        ] {
            let path = dir.join(format!("{}-turned{by}.mp4", from.file_stem().unwrap().to_string_lossy()));
            let mut args = vec![turn, by, "-i", from.to_str().unwrap(), "-c", "copy"];
            args.retain(|arg| !arg.is_empty());
            if !run(&args, &path) {
                crate::skipped("this computer's FFmpeg can't mark a video as turned: it wasn't checked");
                break;
            }
            let still = still(&path, 320, 0.2).expect("a still");
            assert_eq!((still.width, still.height), shown, "{path:?}: the still");
            assert_eq!(ends(&still.rgba, shown, shown.1 > shown.0), colours, "{path:?}: the still");
            // A Mac's own still, which the screens' pictures there are held to.
            let still = crate::still(&path, 320).expect("a still");
            let size = (still.width, still.height);
            assert_eq!(ends(&still.rgba, size, size.1 > size.0), colours, "{path:?}: the bin's still");
            #[cfg(target_os = "macos")]
            assert_eq!(crate::mac::Loaded::read_now(&path).shown_size, Some(shown), "{path:?}: as the system says");
            let info = probe(&path).expect("a video");
            assert_eq!((info.width, info.height), shown, "{path:?}: as FFmpeg says");
            let size = fitted(&info, MAX_W, MAX_H);
            assert_eq!(size, shown, "{path:?}");
            let out = Pictures { size, planes: None, on_chip: false, light: Light::Whole, after_a_stop: false }
                .command(&ffmpeg, &path, &info, None, (0.0, false, None))
                .output()
                .expect("FFmpeg runs");
            let picture = &out.stdout[..(size.0 * size.1 * 4) as usize];
            assert_eq!(ends(picture, size, size.1 > size.0), colours, "{path:?}: playing");
            // A Mac's own decoder leaves the pixels as they are stored, and gives pictures before they are
            // turned: it is asked for square ones, in the shape they have then.
            #[cfg(target_os = "macos")]
            assert_eq!(
                crate::mac::Loaded::read_now(&path).smaller,
                (from == &wide).then_some((320, 180)),
                "{path:?}: what the system's decoder is asked for"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A video's pictures and sound are timed by their own streams, as an MP4 says them or as
    /// Matroska tags them, the whole file's length standing in where a stream says none; and
    /// whether FFmpeg may take a looping run round by itself, and how much sound it decodes.
    #[test]
    fn a_videos_pictures_and_sound_are_timed_by_their_own_streams() {
        let video = |video: serde_json::Value, audio: Option<serde_json::Value>| {
            let mut streams = vec![video];
            streams.extend(audio);
            info_from(&serde_json::json!({"streams": streams, "format": {"duration": "5.000000"}})).unwrap()
        };
        let picture = |more: serde_json::Value| {
            let mut stream =
                serde_json::json!({"codec_type": "video", "width": 64, "height": 36, "avg_frame_rate": "30/1"});
            stream.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            stream
        };
        let mp4 = video(
            picture(serde_json::json!({"duration": "3.000000"})),
            Some(serde_json::json!({"codec_type": "audio", "duration": "5.000000"})),
        );
        assert_eq!((mp4.pictures, mp4.sound_length, mp4.duration), (Some(3.0), Some(5.0), Some(5.0)));
        let mkv = video(
            picture(serde_json::json!({"tags": {"DURATION": "00:00:03.000000000"}})),
            Some(serde_json::json!({"codec_type": "audio", "tags": {"DURATION": "00:01:05.500000000"}})),
        );
        assert_eq!((mkv.pictures, mkv.sound_length), (Some(3.0), Some(65.5)));
        // The tag is where the stream ends, as FFmpeg writes it, and its length as mkvmerge does.
        let late = |app: serde_json::Value| {
            let tags = serde_json::json!({"DURATION": "00:00:12.021000000", "_STATISTICS_WRITING_APP": app});
            let pictures = video(picture(serde_json::json!({"start_time": "0.021000", "tags": tags})), None).pictures;
            (pictures.unwrap() * 1000.0).round()
        };
        assert_eq!((late(serde_json::Value::Null), late("mkvmerge v90".into())), (12_000.0, 12_021.0));
        let untimed = video(picture(serde_json::json!({"tags": {"DURATION": "soon"}})), None);
        assert_eq!((untimed.pictures, untimed.sound_length, untimed.sound), (Some(5.0), None, false));
        // A file that doesn't say how long its pictures last (.flv) is taken round by FFmpeg only without
        // sound, or where the passes are too short to start each again.
        assert!(untimed.loops_itself_from(0.0));
        let unsaid = video(picture(serde_json::json!({})), Some(serde_json::json!({"codec_type": "audio"})));
        assert!(!unsaid.loops_itself_from(0.0) && !unsaid.sound_outlasts_pictures());
        assert!(Info { pictures: Some(0.9), ..unsaid }.loops_itself_from(0.0));

        // Sound longer than the pictures by more than a picture: FFmpeg never takes it round by
        // itself, and its sound is cut at the pictures' end, from wherever a run starts.
        assert!(mp4.sound_outlasts_pictures() && !mp4.loops_itself_from(0.0));
        assert_eq!(mp4.sound_limit(true, 0.0, None), Some(3.0));
        assert_eq!(mp4.sound_limit(true, 1.0, None), Some(2.0));
        assert_eq!(mp4.sound_limit(true, 1.0, Some(1.5)), Some(1.5), "an end point before the pictures' end");
        assert_eq!(mp4.sound_limit(false, 0.0, None), None, "a video that doesn't loop plays all its sound");
        // A coder's padding at the end, or sound a little shorter: FFmpeg goes round by itself
        // from the start, and only from the start.
        for (sound, fps) in [(3.04, 60.0), (3.02, 30.0), (2.5, 30.0)] {
            let near = Info { sound_length: Some(sound), fps, ..mp4 };
            assert!(!near.sound_outlasts_pictures(), "{sound} s of sound at {fps} fps");
            assert!(near.loops_itself_from(0.0) && !near.loops_itself_from(0.5));
            assert_eq!(near.sound_limit(true, 0.0, None), None);
        }
        assert!(Info { sound_length: Some(3.06), ..mp4 }.sound_outlasts_pictures());
        assert!(!Info { sound_length: Some(3.08), fps: 10.0, ..mp4 }.sound_outlasts_pictures(), "within a picture");
        assert!(Info { sound_length: Some(3.12), fps: 10.0, ..mp4 }.sound_outlasts_pictures(), "over a picture");
        assert!(!Info { sound: false, ..mp4 }.sound_outlasts_pictures(), "no sound, nothing to outlast them");
        // Pictures that go round under a song twice their length or more, and pictures too
        // short to start afresh each time, are taken round by FFmpeg as before.
        for (pictures, sound) in [(3.0, 6.0), (2.0, 180.0), (0.04, 180.0), (0.9, 1.5)] {
            let under = Info { pictures: Some(pictures), sound_length: Some(sound), ..mp4 };
            assert!(!under.sound_outlasts_pictures() && under.loops_itself_from(0.0), "{pictures} s, {sound} s");
        }
        assert!(Info { pictures: Some(12.0), sound_length: Some(20.0), ..mp4 }.sound_outlasts_pictures());
    }

    /// The arguments FFmpeg's programs start with: `-stream_loop -1` only when asked (a run from
    /// a looping video's start), before where to start and the file; and the sound's program
    /// decodes no more than its limit.
    #[test]
    fn ffmpeg_goes_round_by_itself_only_when_asked_and_the_sound_stops_at_its_limit() {
        let args =
            |command: &Command| command.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect::<Vec<_>>();
        let mut pictures = Command::new("ffmpeg");
        input(&mut pictures, Path::new("clip.mkv"), (0.0, 0.0), true);
        assert_eq!(
            args(&pictures),
            ["-nostdin", "-hide_banner", "-loglevel", "error", "-stream_loop", "-1", "-i", "clip.mkv"]
        );
        let mut later = Command::new("ffmpeg");
        input(&mut later, Path::new("clip.mkv"), (2.5, 2.5), false);
        assert_eq!(args(&later), ["-nostdin", "-hide_banner", "-loglevel", "error", "-ss", "2.500", "-i", "clip.mkv"]);
        let mut near = Command::new("ffmpeg");
        input(&mut near, Path::new("clip.mkv"), (0.1, 0.0), false);
        assert_eq!(args(&near), ["-nostdin", "-hide_banner", "-loglevel", "error", "-i", "clip.mkv", "-ss", "0.100"]);
        let sound = args(&sound_command(Path::new("ffmpeg"), Path::new("clip.mkv"), 0.0, false, 48_000, Some(3.0)));
        assert!(!sound.iter().any(|arg| arg == "-stream_loop"), "{sound:?}");
        assert!(sound.windows(2).any(|two| two == ["-t", "3.000000"]), "{sound:?}");
        let round = args(&sound_command(Path::new("ffmpeg"), Path::new("clip.mkv"), 0.0, true, 48_000, None));
        assert!(round.windows(2).any(|two| two == ["-stream_loop", "-1"]) && !round.contains(&"-t".to_owned()));
        assert!(!sound.contains(&"-ss".to_owned()) && !round.contains(&"-ss".to_owned()), "{sound:?} {round:?}");
        let seek = args(&sound_command(Path::new("ffmpeg"), Path::new("clip.mkv"), 2.5, false, 48_000, None));
        assert!(seek.windows(2).any(|two| two == ["-ss", "2.500"]), "{seek:?}");
    }

    /// Films in files that keep no times of their own for B-pictures give each picture from the start on,
    /// from a place just after it, and where FFmpeg takes them round, each time round. (Made by us: 50 pictures, 25 a second, each
    /// lighter than the one before by four of 219 steps.)
    #[test]
    fn a_film_with_b_pictures_in_an_avi_or_flv_file_begins_with_its_first_picture() {
        let Some(ffmpeg) = tool("ffmpeg").filter(|_| tool("ffprobe").is_some()) else {
            crate::skipped("FFmpeg isn't on this computer: the start of films with B-pictures wasn't checked");
            return;
        };
        for name in ["b-pictures.avi", "b-pictures.flv"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata").join(name);
            let info = probe(&path).unwrap();
            let numbers = |from: f64, goes_round: bool| {
                let place = (from, read_from(&path, &info, from));
                let out = picture_input(&ffmpeg, &path, (place, goes_round), &info, None, Light::Whole)
                    .args(["-frames:v", "70", "-an", "-vf", "fps=25,scale=1:1", "-pix_fmt", "gray"])
                    .args(["-f", "rawvideo", "pipe:1"])
                    .output()
                    .expect("FFmpeg runs");
                out.stdout.iter().map(|light| (f32::from(*light) * 219.0 / 255.0 / 4.0).round() as i32).collect()
            };
            // (An AVI's pictures lie two later than it says.)
            for (from, first) in [(0.0, 0), (0.04, 1), (0.08, 2), (0.2, 5), (0.24, 6), (0.28, 7), (0.52, 13)] {
                let came: Vec<i32> = numbers(from, false);
                let begins = came.first().is_some_and(|number| (first - 2..=first).contains(number));
                assert!(begins && came.last() == Some(&49), "{name} from {from} s: {came:?}");
            }
            // (An AVI keeps no times for these pictures: the player starts each pass itself.)
            assert_eq!(info.loops_itself_from(0.0), name.ends_with(".flv"), "{name}");
            if info.loops_itself_from(0.0) {
                let round: Vec<i32> = numbers(0.0, true);
                assert!(round.starts_with(&[0, 1, 2]) && round.len() == 70, "{name} going round: {round:?}");
                assert_eq!(round.iter().filter(|number| **number == 10).count(), 2, "{name} going round: {round:?}");
            }
            let still = still_with(&path, 64, 0.0, None).unwrap();
            assert!(still.rgba[0] < 5, "{name}: its still is its first picture, not {}", still.rgba[0]);
            let checked = measuring::first_picture(&path, &AtomicBool::new(false));
            assert!(checked.is_ok(), "{name}: {checked:?}");
        }
    }

    /// A film whose file names no key pictures begins at the place asked for, not at the next key picture.
    /// (Made by us: 200 pictures, 25 a second, a key picture every 3 s; lighter by four of 219 steps from
    /// picture to picture, and dark again after 50.)
    #[test]
    fn a_film_in_a_transport_stream_or_an_mpeg_file_begins_where_it_is_asked_to() {
        let Some(ffmpeg) = tool("ffmpeg").filter(|_| tool("ffprobe").is_some()) else {
            crate::skipped("FFmpeg isn't on this computer: later starts in .ts and .vob files weren't checked");
            return;
        };
        for name in ["keys-far-apart.ts", "keys-far-apart.vob"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata").join(name);
            let info = probe(&path).unwrap();
            assert!(info.names_no_keys, "{name}");
            for from in [0.0, 0.2, 0.52, 1.52, 2.88, 3.2, 5.0, 7.6] {
                let place = (from, read_from(&path, &info, from));
                let out = picture_input(&ffmpeg, &path, (place, false), &info, None, Light::Whole)
                    .args(["-an", "-vf", "fps=25,scale=1:1", "-pix_fmt", "gray", "-f", "rawvideo", "pipe:1"])
                    .output()
                    .expect("FFmpeg runs");
                let numbers: Vec<i32> =
                    out.stdout.iter().map(|light| (f32::from(*light) * 219.0 / 255.0 / 4.0).round() as i32).collect();
                let asked = (from * 25.0).round() as usize;
                let near = |number: i32| (asked as i32 - 1..=asked as i32 + 1).any(|near| near % 50 == number);
                assert!(numbers.first().is_some_and(|number| near(*number)), "{name} from {from} s: {numbers:?}");
                assert!(numbers.len().abs_diff(200 - asked) <= 2, "{name} from {from} s: {} pictures", numbers.len());
            }
        }
    }

    /// Where FFmpeg takes such a film round by itself, every pass has all its pictures.
    #[test]
    fn a_film_whose_later_passes_would_lack_their_start_is_started_again() {
        let Some(ffmpeg) = tool("ffmpeg").filter(|_| tool("ffprobe").is_some()) else {
            crate::skipped("FFmpeg isn't on this computer: looping .ts and .vob films weren't checked");
            return;
        };
        for name in ["keys-far-apart.ts", "keys-far-apart.vob"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata").join(name);
            let info = probe(&path).unwrap();
            let round = info.loops_itself_from(0.0);
            assert_eq!(round, name.ends_with(".vob"), "{name}");
            let place = (0.0, read_from(&path, &info, 0.0));
            let out = picture_input(&ffmpeg, &path, (place, round), &info, None, Light::Whole)
                .args(["-frames:v", "400", "-an", "-vf", "scale=1:1", "-pix_fmt", "gray", "-f", "rawvideo", "pipe:1"])
                .output()
                .expect("FFmpeg runs");
            let number = |light: &u8| (f32::from(*light) * 219.0 / 255.0 / 4.0).round() as i32;
            let numbers: Vec<i32> = out.stdout.iter().map(number).collect();
            assert_eq!(numbers.len(), if round { 400 } else { 200 }, "{name}");
            assert!(!round || numbers[200..205].iter().zip(0..).all(|(came, at)| *came == at), "{name}: {numbers:?}");
        }
    }

    /// A file that says no lengths is read for them: pictures under a longer song go round under it, and
    /// pictures and sound of one length go round together, in one run. (Made by us: 2 s of pictures.)
    #[test]
    fn a_film_whose_file_says_no_lengths_goes_round_as_any_other() {
        if tool("ffprobe").is_none() {
            crate::skipped("FFmpeg isn't on this computer: films whose files say no lengths weren't checked");
            return;
        }
        for (name, sound) in
            [("short-under-a-song.flv", 7.0), ("short-under-a-song.mkv", 7.0), ("says-no-lengths.mkv", 2.0)]
        {
            let info = probe(&Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata").join(name)).unwrap();
            let near = |length: Option<f64>, wanted: f64| length.is_some_and(|length| (length - wanted).abs() < 0.06);
            assert!(near(info.pictures, 2.0) && near(info.sound_length, sound), "{name}: {info:?}");
            assert!(info.duration.is_some_and(|length| (length - sound).abs() < 0.1), "{name}: {info:?}");
            assert!(info.loops_itself_from(0.0), "{name}: {info:?}");
            assert_eq!(info.sound_goes_round_with_pictures(), sound < 4.0, "{name}: {info:?}");
        }
    }

    #[test]
    fn a_streams_length_is_read_from_the_times_of_all_it_holds() {
        let said = "0,0.067,0.040\n1,0.044,0.023\n0,0.147,0.040\n0,0.107,0.040\n1,0.900,N/A\n1,N/A,N/A\n\n";
        let length = |stream| length_in(said, stream).map(|length| (length * 1000.0).round());
        assert_eq!((length(0), length(1), length(2)), (Some(120.0), Some(856.0), None));
    }

    /// A recording with no key picture but its first is looked through once, not at every start and jump.
    /// (Made by us: 46 s, two pictures a second.)
    #[test]
    fn a_recording_without_key_pictures_is_looked_through_once() {
        if tool("ffprobe").is_none() {
            crate::skipped("FFmpeg isn't on this computer: a recording without key pictures wasn't checked");
            return;
        }
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata").join("one-key.ts");
        let (info, stamp) = (probe(&path).unwrap(), Stamp::of(&path).unwrap());
        assert_eq!(read_from(&path, &info, 30.0), 0.0, "its first picture is near enough");
        assert!(KEYLESS.lock().get(&path, stamp).is_none());
        assert_eq!(read_from(&path, &info, 44.0), 44.0);
        assert!(KEYLESS.lock().get(&path, stamp).is_some());
        assert_eq!(read_from(&path, &info, 45.0), 45.0);
        assert_eq!(read_from(&path, &info, 30.0), 0.0, "its first picture still is");
    }

    #[test]
    fn the_last_key_picture_before_a_place_is_found_in_what_ffprobe_says() {
        let said = "1.400,1.320,K__\n1.440,1.360,___\n4.400,4.320,K__\n7.400,7.320,K__\nN/A,N/A,K__\n";
        assert_eq!(last_key_in(said, 1.4, 5.0).map(|at| (at * 1000.0).round()), Some(3000.0));
        assert_eq!(last_key_in(said, 1.4, 2.9).map(|at| (at * 1000.0).round()), Some(0.0));
        assert_eq!(last_key_in("N/A,3.420,K__,\n", 0.54, 3.5).map(|at| (at * 1000.0).round()), Some(2980.0));
        assert_eq!(last_key_in("4.4,4.4,___\n", 1.4, 5.0), None);
    }

    /// A Matroska file's AAC sound, decoded from its start as a video's sound is, keeps its first
    /// packet (whose time is before 0): its click doesn't come 21 ms early. Only "not early" is
    /// asked, as an FFmpeg that doesn't skip the encoder's priming would put it later.
    #[test]
    fn a_videos_sound_from_its_start_keeps_its_first_packet() {
        let Some(ffmpeg) = tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: the sound's first packet wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-sound-start-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("start.mkv");
        let made = quiet(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("aevalsrc=if(between(t\\,0.5\\,0.502)\\,0.9\\,0):s=48000:d=1")
            .args(["-c:a", "aac", "-b:a", "128k"])
            .arg(&path)
            .status();
        if !made.is_ok_and(|status| status.success()) {
            let _ = std::fs::remove_dir_all(&dir);
            crate::skipped("This FFmpeg can't make the test file: the sound's first packet wasn't checked");
            return;
        }
        let decoded = sound_command(&ffmpeg, &path, 0.0, false, 48_000, None).output().expect("FFmpeg runs");
        let _ = std::fs::remove_dir_all(&dir);
        let samples: Vec<f32> =
            decoded.stdout.as_chunks::<4>().0.iter().map(|four| f32::from_le_bytes(*four)).collect();
        let click = samples.iter().step_by(2).position(|sample| sample.abs() > 0.5).expect("the click is heard");
        assert!(
            click + 48 >= 24_000,
            "the click at frame {click}, ahead of 24000 (0.5 s): the first packet was dropped"
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_supported_hevc_playback_asks_for_drm_before_input() {
        let hd = Info { width: 1920, height: 1080, stored: (1920, 1080), ..large_h264() };
        let args = |codec, override_value, available| {
            let decoder = drm_decoder(Codec::named(codec), override_value, || available);
            picture_input(Path::new("ffmpeg"), Path::new("clip.mkv"), ((2.5, 2.5), false), &hd, decoder, Light::Whole)
                .get_args()
                .map(|arg| arg.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        let software = args("hevc", None, false);
        let hardware = args("hevc", None, true);
        assert_eq!(hardware[2..4], ["-hwaccel", "drm"]);
        assert_eq!([&hardware[..2], &hardware[4..]].concat(), software);
        assert!(software.iter().any(|arg| arg == "-i"));
        assert!(!software.iter().any(|arg| arg == "-hwaccel"));
        assert_eq!(args("h264", None, true), software);
        assert_eq!(args("hevc", Some("off"), true), software);
        assert_eq!(drm_decoder(Codec::Hevc, Some("off"), || panic!("override skips the probe")), None);
    }

    /// What plays a video on a Room box, and so what the check of an added one goes by: the
    /// computer's own decoders first, where a display lends its memory; FFmpeg's use of the
    /// HEVC one; and the drawing graphics' only then.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_computers_own_decoder_plays_a_video_before_the_drawing_graphics_does() {
        let hevc = Info { codec: Codec::Hevc, ..large_h264() };
        let hd = Info { width: 1920, height: 1080, stored: (1920, 1080), ..large_h264() };
        let choice =
            |info: &Info, lent, said, own, drm| playing_decoder_in(Some(MACHINE), info, lent, said, |_| own, || drm);
        assert_eq!(choice(&hevc, true, None, true, true), Some(CHIP_HEVC));
        assert_eq!(choice(&hd, true, None, true, true), Some(CHIP));
        // Not onto a display's planes, or with no decoder of the app's own that answers.
        assert_eq!(choice(&hevc, false, None, true, true), Some(DRM));
        assert_eq!(choice(&hevc, true, None, false, true), Some(DRM));
        assert_eq!(choice(&hevc, true, None, false, false), Some(MACHINE));
        assert_eq!(choice(&hd, false, None, true, true), Some(MACHINE));
        // The testing switch: off, or a decoder it names, which is `linux_decoder`'s to read.
        assert_eq!(choice(&hevc, true, Some("off"), true, true), Some(MACHINE));
        assert_eq!(choice(&hevc, true, Some("vaapi"), true, true), Some(MACHINE));
        // One asked for by name stays.
        assert_eq!(playing_decoder_in(Some("cuda"), &hevc, true, None, |_| true, || true), Some("cuda"));
    }

    /// The computer's own H.264 decoder takes a video only where a display shows its pictures
    /// from its own memory, and only the H.264 it can decode: 8-bit 4:2:0, not interlaced, up to
    /// 1920 x 1088. Anything else, and anything with `SOFTPRESENTER_VIDEO_HWACCEL=off`, is
    /// FFmpeg's to decode, as before.
    #[cfg(target_os = "linux")]
    #[test]
    fn only_h264_the_decoder_takes_goes_to_it_and_only_onto_planes() {
        let video = |codec: &str, width: u32, height: u32, pix_fmt: &str, field_order: &str| {
            info_from(&serde_json::json!({
                "streams": [{
                    "codec_type": "video",
                    "codec_name": codec,
                    "width": width,
                    "height": height,
                    "avg_frame_rate": "60/1",
                    "pix_fmt": pix_fmt,
                    "field_order": field_order
                }],
                "format": {"start_time": "0.033000"}
            }))
            .unwrap()
        };
        let hd = video("h264", 1920, 1080, "yuv420p", "progressive");
        assert_eq!(hd.start, 0.033);
        assert_eq!(chip_decoder(&hd, true, None, || true), Some(CHIP));
        assert_eq!(chip_decoder(&hd, false, None, || panic!("not onto planes: nothing asked")), None);
        assert_eq!(chip_decoder(&hd, true, None, || false), None, "no decoder");
        assert_eq!(chip_decoder(&hd, true, Some(" OFF "), || panic!("off asks nothing")), None);
        assert_eq!(chip_decoder(&video("h264", 1280, 720, "yuv420p", "unknown"), true, None, || true), Some(CHIP));
        // The HEVC decoder: 8-bit 4:2:0 up to 2160p, of any even size, onto planes only.
        let hevc = video("hevc", 3840, 2160, "yuv420p", "progressive");
        assert_eq!(hevc_chip_decoder(&hevc, true, None, || true), Some(CHIP_HEVC));
        assert_eq!(
            hevc_chip_decoder(&video("hevc", 1366, 768, "yuv420p", "unknown"), true, None, || true),
            Some(CHIP_HEVC)
        );
        assert_eq!(hevc_chip_decoder(&hevc, false, None, || panic!("not onto planes: nothing asked")), None);
        assert_eq!(hevc_chip_decoder(&hevc, true, None, || false), None, "no decoder");
        assert_eq!(hevc_chip_decoder(&hevc, true, Some("off"), || panic!("off asks nothing")), None);
        for (why, info) in [
            ("ten bits", video("hevc", 1920, 1080, "yuv420p10le", "progressive")),
            ("4:2:2", video("hevc", 1920, 1080, "yuv422p", "progressive")),
            ("larger than the decoder takes", video("hevc", 7680, 4320, "yuv420p", "progressive")),
            ("an odd width", video("hevc", 853, 480, "yuv420p", "progressive")),
            ("interlaced", video("hevc", 1920, 1080, "yuv420p", "tt")),
            ("H.264", video("h264", 1920, 1080, "yuv420p", "progressive")),
        ] {
            assert_eq!(hevc_chip_decoder(&info, true, None, || true), None, "{why}");
        }
        // One that is shown another way than it is stored: turned (a phone's, filmed upright),
        // turned half round or mirrored, which leaves its size as it was, or of pixels that
        // aren't square. The decoder gives its pictures as they are stored: it is FFmpeg's.
        for (why, turned, shown) in [
            ("upright", true, (1080, 1920)),
            ("upside down", true, (1920, 1080)),
            ("pixels that aren't square", false, (1920, 810)),
        ] {
            let change = |info: Info| Info { turned, width: shown.0, height: shown.1, ..info };
            assert_eq!(chip_decoder(&change(hd), true, None, || panic!("{why}: nothing asked")), None);
            let hevc = video("hevc", 1920, 1080, "yuv420p", "progressive");
            assert_eq!(hevc_chip_decoder(&hevc, true, None, || true), Some(CHIP_HEVC));
            assert_eq!(hevc_chip_decoder(&change(hevc), true, None, || panic!("{why}: nothing asked")), None);
        }
        // What a video goes on with after the computer's own decoder: FFmpeg's use of the
        // HEVC one while it answers and FFmpeg has it, else the processor.
        // The own decoder's pictures are the video's size, FFmpeg's the size asked of it.
        assert_eq!(pictures_size(Some(Own::Hevc), (3840, 2160), (1920, 1080)), (3840, 2160));
        assert_eq!(pictures_size(None, (3840, 2160), (1920, 1080)), (1920, 1080));
        assert_eq!(after_own_decoder(CHIP_HEVC, true, || true), Some(DRM));
        assert_eq!(after_own_decoder(CHIP_HEVC, false, || panic!("stopped: nothing asked")), None);
        assert_eq!(after_own_decoder(CHIP_HEVC, true, || false), None);
        assert_eq!(after_own_decoder(CHIP, true, || panic!("H.264: nothing asked")), None);
        for (why, info) in [
            ("High 10", video("h264", 1920, 1080, "yuv420p10le", "progressive")),
            ("4:2:2", video("h264", 1920, 1080, "yuv422p", "progressive")),
            ("larger than 1080p", video("h264", 2560, 1440, "yuv420p", "progressive")),
            ("lines the decoder pads", video("h264", 1366, 768, "yuv420p", "progressive")),
            ("SD lines the decoder pads", video("h264", 720, 576, "yuv420p", "progressive")),
            ("taller than 1088", video("h264", 1080, 1920, "yuv420p", "progressive")),
            ("interlaced", video("h264", 1920, 1080, "yuv420p", "tt")),
            ("HEVC", video("hevc", 1920, 1080, "yuv420p", "progressive")),
            ("another codec", video("vp9", 1920, 1080, "yuv420p", "progressive")),
        ] {
            assert!(info.interlaced == (why == "interlaced"), "{why}");
            assert_eq!(chip_decoder(&info, true, None, || true), None, "{why}");
        }
    }

    /// A decoder's NV12, its colour pairs after the lines it decoded (1088 for 1080), is read
    /// as the picture's planes: the shown lines, then the colour pairs where they are.
    #[test]
    fn a_decoders_nv12_is_read_with_its_colours_where_the_decoder_put_them() {
        let (width, height) = (4, 2);
        // Four lines decoded, two shown: the colour pairs after the fourth.
        let (luma, padding, chroma) = ([16u8; 8], [0u8; 8], [128u8, 64, 130, 66]);
        let bytes = [&luma[..], &padding[..], &chroma[..]].concat();
        let colours = Colours { matrix: Matrix::Bt709, full_range: false };
        let planes = PlaneLayout::Nv12At(16).read(width, height, &bytes, colours).expect("NV12 with its colours at 16");
        assert_eq!(planes.luma, &luma);
        let Chroma::Interleaved(pairs) = planes.chroma else { panic!("colour pairs") };
        assert_eq!(pairs, &chroma);
        assert_eq!(planes.colours, colours);
        assert!(PlaneLayout::Nv12At(16).read(width, height, &bytes[..19], colours).is_none(), "cut short");
        assert!(PlaneLayout::Nv12At(4).read(width, height, &bytes[..8], colours).is_none(), "colours inside the lines");
        assert_eq!(PlaneLayout::Nv12At(16).pixel_format(), "nv12");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn drm_and_hevc_are_detected_in_probe_text() {
        assert!(lists_drm("Hardware acceleration methods:\r\nvdpau\r\n drm \r\n"));
        assert!(!lists_drm("Hardware acceleration methods:\nvaapi\ndrm_prime\n"));
        assert!(!lists_drm(""));
        assert!(names_hevc_decoder("rpi-hevc-dec\n"));
        assert!(names_hevc_decoder("HEVC decoder\n"));
        assert!(!names_hevc_decoder("bcm2835-codec-decode\n"));
        assert!(!names_hevc_decoder(""));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn drm_retries_an_early_exit_or_a_missing_picture_once() {
        let limit = Duration::from_secs(10);
        let first = OnceLock::new();
        assert!(!drm_retry_needed(&first, false, Duration::from_secs(1), limit));
        assert!(drm_retry_needed(&first, true, Duration::from_secs(1), limit));
        assert!(!drm_retry_needed(&first, true, limit, limit));

        let first = OnceLock::new();
        assert!(!drm_retry_needed(&first, false, limit - Duration::from_millis(1), limit));
        assert!(drm_retry_needed(&first, false, limit, limit));
        assert!(first.set(true).is_err(), "a late DRM picture is discarded");

        let first = OnceLock::from(true);
        assert!(!drm_retry_needed(&first, true, limit, limit), "playback already gave a picture");
    }

    /// A program that was ended has said nothing of the file, one that couldn't be started neither; what
    /// is no video is refused by FFmpeg's own word.
    #[cfg(unix)]
    #[test]
    fn what_a_program_that_was_ended_leaves_is_no_answer() {
        let path = Path::new("/videos/Welcome.mkv");
        let sh = |words: &str| run_about(Command::new("/bin/sh").args(["-c", words]), path).expect("it runs");
        let of = |words: &str| refusal(&sh(words), path, "no".to_owned());
        assert_eq!(sh("echo so").stdout, b"so\n");
        assert_eq!(of("echo Invalid data found when processing input >&2; exit 1"), "no".to_owned().into());
        for ended in ["echo half; kill -9 $$", "echo Invalid data found >&2; exit 255", "exit 1"] {
            let why = of(ended);
            assert!(why.unanswered && why.passing && why.said.starts_with("Welcome.mkv: "), "{ended}: {why:?}");
        }
        assert!(run_about(&mut Command::new("/no/such/ffmpeg"), path).is_err_and(|why| why.unanswered));
        if tool("ffprobe").is_none() {
            return;
        }
        let broken = crate::test_folder::folder().join(format!("sp-broken-{}.mkv", std::process::id()));
        std::fs::write(&broken, [7u8; 4096]).expect("a broken file");
        let why = probe(&broken).expect_err("no video");
        let _ = std::fs::remove_file(&broken);
        assert!(!why.unanswered && !why.passing, "{why:?}");
    }

    /// A file looked at once isn't looked at again while it stays as it was; one changed (its
    /// length or its time of change) is, and so is one whose look failed. The oldest used goes
    /// past the bound.
    #[test]
    fn what_a_file_is_is_asked_once_until_the_file_changes() {
        use std::time::UNIX_EPOCH;
        let asked = std::cell::Cell::new(0u32);
        let ask = |answer: Result<u32, String>| {
            let asked = &asked;
            move |_: &Path| {
                asked.set(asked.get() + 1);
                answer
            }
        };
        let stamp = |len: u64, secs: u64| Some(Stamp { len, modified: UNIX_EPOCH + Duration::from_secs(secs) });
        let memory = Memory::new(3);
        const NO_WAIT: Duration = Duration::ZERO;
        let file = Path::new("/videos/Welcome.mkv");
        assert_eq!(remembered(&memory, file, stamp(100, 7), NO_WAIT, ask(Ok(1))), Ok((1, Answer::Asked)));
        assert_eq!(
            remembered(&memory, file, stamp(100, 7), NO_WAIT, ask(Ok(2))),
            Ok((1, Answer::Remembered)),
            "asked once"
        );
        assert_eq!(asked.get(), 1);
        // Written again: longer, or the same length at another time.
        assert_eq!(remembered(&memory, file, stamp(101, 7), NO_WAIT, ask(Ok(3))), Ok((3, Answer::Asked)));
        assert_eq!(remembered(&memory, file, stamp(101, 8), NO_WAIT, ask(Ok(4))), Ok((4, Answer::Asked)));
        assert_eq!(remembered(&memory, file, stamp(101, 8), NO_WAIT, ask(Ok(5))), Ok((4, Answer::Remembered)));
        assert_eq!(asked.get(), 3);
        // A look that failed isn't kept: the next one asks again.
        let other = Path::new("/videos/Broken.mkv");
        assert!(remembered(&memory, other, stamp(5, 1), NO_WAIT, ask(Err("no".to_owned()))).is_err());
        assert_eq!(remembered(&memory, other, stamp(5, 1), NO_WAIT, ask(Ok(6))), Ok((6, Answer::Asked)));
        assert_eq!(asked.get(), 5);
        // A file whose stamp can't be read is asked every time.
        assert_eq!(remembered(&memory, Path::new("/gone.mkv"), None, NO_WAIT, ask(Ok(7))), Ok((7, Answer::Asked)));
        assert_eq!(remembered(&memory, Path::new("/gone.mkv"), None, NO_WAIT, ask(Ok(8))), Ok((8, Answer::Asked)));
        // The bound: three kept. Welcome (used last) stays; Broken, used longest ago, goes.
        assert_eq!(remembered(&memory, file, stamp(101, 8), NO_WAIT, ask(Ok(9))), Ok((4, Answer::Remembered)));
        for (n, name) in ["/a.mkv", "/b.mkv"].into_iter().enumerate() {
            remembered(&memory, Path::new(name), stamp(1, 1), NO_WAIT, ask(Ok(10 + n as u32))).unwrap();
        }
        assert_eq!(memory.lock().kept.len(), 3);
        assert_eq!(remembered(&memory, file, stamp(101, 8), NO_WAIT, ask(Ok(12))), Ok((4, Answer::Remembered)));
        assert_eq!(remembered(&memory, other, stamp(5, 1), NO_WAIT, ask(Ok(13))), Ok((13, Answer::Asked)), "forgotten");
        assert_eq!(memory.lock().kept.len(), 3);
        // The app's own memory keeps 256, for as long as it runs.
        assert_eq!(PROBED.lock().most, 256);
        assert!(memory.lock().asking.is_empty() && memory.lock().waiting == 0, "nothing is left being asked");
    }

    /// Two threads that want to know what the same file is at the same moment (the media bin's
    /// reader taking a new video's still, and the player showing it at once) ask once: the
    /// second waits for the first's answer. It asks for itself, and says what it is told, when
    /// the first has no answer, when the first's thread panics, and when the first takes longer
    /// than the wait allowed; a file that has changed since the first asked is asked anew.
    #[test]
    fn threads_asking_what_one_file_is_at_once_ask_once() {
        use std::sync::atomic::AtomicU32;
        use std::sync::mpsc::channel;
        use std::time::UNIX_EPOCH;
        const LONG: Duration = Duration::from_secs(30);
        let stamp = |len: u64| Some(Stamp { len, modified: UNIX_EPOCH + Duration::from_secs(7) });
        let file = Path::new("/videos/Welcome.mkv");
        // The first thread's asking, held until the test lets it answer.
        struct First {
            answer: Sender<Result<u32, String>>,
            thread: JoinHandle<std::thread::Result<Result<(u32, Answer), String>>>,
        }
        let first = |memory: &'static Memory<u32>, len: u64| {
            let (began, has_begun) = channel::<()>();
            let (answer, answers) = channel::<Result<u32, String>>();
            let stamp = stamp(len);
            let thread = std::thread::spawn(move || {
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    remembered(memory, file, stamp, LONG, |_| {
                        began.send(()).unwrap();
                        // Let go with no answer sent: the asking panics.
                        answers.recv().expect("an answer")
                    })
                }))
            });
            has_begun.recv_timeout(LONG).expect("the first thread asks");
            First { answer, thread }
        };
        // A second thread asking while the first still is; `waits` until it is seen waiting.
        let asks = Arc::new(AtomicU32::new(0));
        let second = |memory: &'static Memory<u32>, len: u64, wait: Duration, own: Result<u32, String>| {
            let (asks, stamp) = (asks.clone(), stamp(len));
            std::thread::spawn(move || {
                remembered(memory, file, stamp, wait, |_| {
                    asks.fetch_add(1, Ordering::Relaxed);
                    own
                })
            })
        };
        let memory = |most: usize| -> &'static Memory<u32> { Box::leak(Box::new(Memory::new(most))) };
        // Until that many threads wait for another's answer.
        let waiting = |memory: &Memory<u32>, threads: usize| {
            let began = Instant::now();
            while memory.lock().waiting != threads {
                assert!(began.elapsed() < LONG, "{threads} threads never waited");
                std::thread::sleep(Duration::from_millis(2));
            }
        };

        // The first answers: the second takes its answer, and never asks.
        let shared = memory(3);
        let leader = first(shared, 100);
        let (a, b) = (second(shared, 100, LONG, Ok(2)), second(shared, 100, LONG, Ok(3)));
        waiting(shared, 2);
        assert!(!a.is_finished() && !b.is_finished(), "both wait for the first");
        leader.answer.send(Ok(1)).unwrap();
        assert_eq!(leader.thread.join().unwrap().unwrap(), Ok((1, Answer::Asked)));
        assert_eq!(a.join().unwrap(), Ok((1, Answer::Shared)));
        assert_eq!(b.join().unwrap(), Ok((1, Answer::Shared)));
        assert_eq!(asks.load(Ordering::Relaxed), 0, "asked once, by the first");
        assert_eq!(remembered(shared, file, stamp(100), LONG, |_| Ok::<_, String>(9)), Ok((1, Answer::Remembered)));
        assert!(shared.lock().asking.is_empty());

        // The first has no answer (not a video): the second asks for itself and says its own.
        let refused = memory(3);
        let leader = first(refused, 100);
        let waiter = second(refused, 100, LONG, Err("Welcome.mkv: not a video SoftPresenter can open.".to_owned()));
        waiting(refused, 1);
        assert!(!waiter.is_finished());
        leader.answer.send(Err("the first's words".to_owned())).unwrap();
        assert_eq!(leader.thread.join().unwrap().unwrap(), Err("the first's words".to_owned()));
        assert_eq!(waiter.join().unwrap(), Err("Welcome.mkv: not a video SoftPresenter can open.".to_owned()));
        assert_eq!(asks.swap(0, Ordering::Relaxed), 1);
        assert!(refused.lock().asking.is_empty() && refused.lock().kept.is_empty(), "nothing kept of a failure");

        // The first's thread panics while asking: the second is woken, and asks for itself.
        let broken = memory(3);
        let leader = first(broken, 100);
        let waiter = second(broken, 100, LONG, Ok(5));
        waiting(broken, 1);
        assert!(!waiter.is_finished());
        drop(leader.answer);
        assert!(leader.thread.join().unwrap().is_err(), "the first panicked");
        assert_eq!(waiter.join().unwrap(), Ok((5, Answer::Asked)));
        assert_eq!(asks.swap(0, Ordering::Relaxed), 1);
        assert!(broken.lock().asking.is_empty());
        assert_eq!(remembered(broken, file, stamp(100), LONG, |_| Ok::<_, String>(9)), Ok((5, Answer::Remembered)));

        // The first takes longer than the second may wait: the second asks for itself, and the
        // first's asking is still noted for those who come after, until it is done.
        let slow = memory(3);
        let leader = first(slow, 100);
        let waited = Instant::now();
        assert_eq!(second(slow, 100, Duration::from_millis(60), Ok(6)).join().unwrap(), Ok((6, Answer::Asked)));
        assert!(waited.elapsed() >= Duration::from_millis(60) && waited.elapsed() < LONG, "{:?}", waited.elapsed());
        assert_eq!(asks.swap(0, Ordering::Relaxed), 1);
        assert_eq!(slow.lock().asking.len(), 1, "the first is still asking");
        // One that came before that answer and waits longer is woken by it, and takes it.
        let slower = memory(3);
        let late = first(slower, 100);
        let patient = second(slower, 100, LONG, Ok(60));
        waiting(slower, 1);
        assert_eq!(second(slower, 100, Duration::from_millis(60), Ok(6)).join().unwrap(), Ok((6, Answer::Asked)));
        assert_eq!(patient.join().unwrap(), Ok((6, Answer::Shared)), "woken by the answer, not by the first");
        assert_eq!(asks.swap(0, Ordering::Relaxed), 1);
        late.answer.send(Ok(7)).unwrap();
        let _ = late.thread.join();
        leader.answer.send(Ok(7)).unwrap();
        assert_eq!(leader.thread.join().unwrap().unwrap(), Ok((7, Answer::Asked)));
        assert!(slow.lock().asking.is_empty());

        // A file written again since the first asked is another question: asked at once.
        let changed = memory(3);
        let leader = first(changed, 100);
        assert_eq!(second(changed, 101, LONG, Ok(8)).join().unwrap(), Ok((8, Answer::Asked)));
        assert_eq!(asks.swap(0, Ordering::Relaxed), 1);
        // One whose stamp can't be read is asked every time, and waits for nobody.
        let unread = remembered(changed, file, None, LONG, |_| Ok::<_, String>(4));
        assert_eq!(unread, Ok((4, Answer::Asked)));
        leader.answer.send(Ok(1)).unwrap();
        let _ = leader.thread.join();
        assert!(changed.lock().asking.is_empty());
    }

    /// The log's line about a video opened says how FFmpeg's answer was come by: nothing more
    /// when it was asked now, and the words the measurements look for otherwise.
    #[test]
    fn the_log_says_whether_ffmpeg_was_asked_what_a_video_is() {
        assert_eq!(answer_words(Answer::Asked), "");
        assert_eq!(answer_words(Answer::Remembered), " (remembered)");
        assert_eq!(answer_words(Answer::Shared), " (asked once, with another reader of the file)");
    }

    /// A file's stamp changes when it is written again, longer or at another time.
    #[test]
    fn a_files_stamp_is_its_length_and_its_time_of_change() {
        let dir = crate::test_folder::folder().join(format!("softpresenter-stamp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("clip.mkv");
        std::fs::write(&path, b"four").unwrap();
        let first = Stamp::of(&path).expect("a stamp");
        assert_eq!(first.len, 4);
        assert_eq!(Stamp::of(&path), Some(first), "unchanged");
        std::fs::write(&path, b"fives").unwrap();
        assert_eq!(Stamp::of(&path).map(|stamp| stamp.len), Some(5));
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        let later = first.modified + Duration::from_secs(3600);
        file.set_modified(later).unwrap();
        drop(file);
        assert_eq!(Stamp::of(&path), Some(Stamp { len: 5, modified: later }));
        assert_eq!(Stamp::of(&dir.join("none.mkv")), None, "no file, no stamp");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A run stopped after its last picture, while it waits for the end point set for it, which lies in
    /// the sound that goes on after the pictures, says nothing of the video having ended.
    #[test]
    fn a_run_stopped_before_its_end_point_is_not_the_videos_end() {
        let Some((dir, path)) = numbered_video("stopped-before-its-point", 2, Some(10), false) else { return };
        let info = probe(&path).expect("ffprobe reads it");
        assert!(info.pictures.is_some_and(|length| (length - 2.0).abs() < 0.01), "{info:?}");
        assert!(info.duration.is_some_and(|length| (length - 10.0).abs() < 0.1), "{info:?}");
        let begin = Begin { range: crate::PlaybackRange { starts_at: None, ends_at: Some(8.0) }, ..Begin::default() };
        let mut direct = Direct::new(&path, info, false, None, begin, (Arc::default(), Arc::default(), Arc::default()));
        // By the pictures' clock, whatever sound outputs the computer has.
        direct.stream = None;
        direct.set_paused(false);
        direct
            .start_at(
                0.0,
                #[cfg(target_os = "linux")]
                &Arc::default(),
            )
            .expect("FFmpeg starts");
        let began = Instant::now();
        while direct.position() < 3.0 && began.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(5));
        }
        let (at, ended) = (direct.position(), direct.run.as_ref().expect("a run").ended.clone());
        let before = ended.load(Ordering::Relaxed);
        direct.run = None;
        let _ = std::fs::remove_dir_all(&dir);
        assert!((3.0..8.0).contains(&at) && !before, "stopped at {at} s, before its end point");
        assert!(!ended.load(Ordering::Relaxed), "it hasn't ended");
    }

    /// Each failed hardware start is retried on the processor. After two such failures,
    /// the next video of that kind starts on the processor and the log says why.
    #[test]
    fn a_run_whose_hardware_decoder_fails_is_asked_for_again_without_it() {
        let Some((dir, path)) = grey_video("hwfallback", 1) else { return };
        let kind = DecoderKind { decoder: "no-such-decoder", codec: Codec::Other, size: 0 };
        let open = || {
            Player::open_with(&path, false, Arc::default(), Begin::default(), Some(kind.decoder), Duration::ZERO)
                .expect("FFmpeg opens the video")
        };
        for repeated in [false, true] {
            let mut player = open();
            let (started, mut notes, mut picture) = (Instant::now(), Vec::new(), None);
            // The first-picture note is written after the worker records the failure.
            while started.elapsed() < Duration::from_secs(10) {
                std::thread::sleep(player.tick().min(Duration::from_millis(20)));
                notes.extend(std::iter::from_fn(|| player.take_note()));
                picture = picture.or_else(|| player.frames().next());
                if picture.is_some() && notes.iter().any(|note| note.starts_with("the first picture")) {
                    break;
                }
            }
            assert!(picture.is_some(), "a picture came with FFmpeg's own decoder");
            assert!(notes.iter().any(|note| note.starts_with("the first picture")), "{notes:?}");
            assert_eq!(player.problem(), None);
            assert!(notes.iter().any(|note| note.contains("no-such-decoder")), "the log was told: {notes:?}");
            assert!(player.asked().starts_with("decoding on the processor;"), "{}", player.asked());
            assert_eq!(player.told(|told| told.starts), 2, "asked with the decoder, then without");
            assert_eq!(decoder_failed_before(&DECODER_FAILED, kind), repeated);
        }
        let mut next = open();
        let (began, mut notes) = (Instant::now(), Vec::new());
        while began.elapsed() < Duration::from_secs(10) && !next.ready() {
            std::thread::sleep(next.tick().min(Duration::from_millis(20)));
            notes.extend(next.take_note());
        }
        std::thread::sleep(Duration::from_millis(100));
        notes.extend(std::iter::from_fn(|| next.take_note()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(next.ready() && next.problem().is_none(), "{:?}", next.problem());
        assert_eq!(next.told(|told| told.starts), 1, "FFmpeg started once, without the decoder");
        assert!(next.asked().starts_with("decoding on the processor;"), "{}", next.asked());
        assert!(
            notes
                .iter()
                .any(|note| note.contains("couldn't decode an earlier video of its kind (other codec, up to 1080p)")),
            "{notes:?}"
        );
    }

    /// What FFmpeg 9.0.2 writes when the chip's decoder can't take a video and it goes on with
    /// its own (libavcodec/decode.c, and dxva2.c's reason before it) is read as falling back,
    /// with the reason; anything else is not.
    #[test]
    fn ffmpeg_saying_it_went_on_without_the_chip_is_read_with_its_reason() {
        let failed = "[hevc @ 000001d6f1a2c340] Failed setup for format d3d11: hwaccel initialisation returned error.";
        let reason = "[hevc @ 000001d6f1a2c340] Failed to create D3D11VA video decoder";
        assert_eq!(speaker(reason), (Some("hevc @ 000001d6f1a2c340"), "Failed to create D3D11VA video decoder"));
        assert_eq!(speaker("  Conversion failed!\r\n"), (None, "Conversion failed!"));
        assert_eq!(speaker("[out#0] nothing"), (None, "[out#0] nothing"), "no ' @ ': not a decoder's");
        assert_eq!(
            fell_back_to_processor(reason, failed).as_deref(),
            Some(
                "Failed to create D3D11VA video decoder; Failed setup for format d3d11: hwaccel initialisation \
                 returned error."
            )
        );
        // The line before from someone else is not its reason.
        let other = "[matroska,webm @ 000001d6f19e0b40] Read error";
        assert_eq!(
            fell_back_to_processor(other, failed).as_deref(),
            Some("Failed setup for format d3d11: hwaccel initialisation returned error.")
        );
        assert_eq!(
            fell_back_to_processor("", failed).as_deref(),
            Some("Failed setup for format d3d11: hwaccel initialisation returned error.")
        );
        // Errors that aren't a fall back.
        for line in [reason, other, "[h264 @ 0x7f8] corrupted macroblock 3 7 (total_coeff=-1)", ""] {
            assert_eq!(fell_back_to_processor("", line), None, "{line}");
        }
        // A long reason is cut.
        let long = format!("[h264 @ 1] {}", "x".repeat(400));
        let said = fell_back_to_processor(&long, "[h264 @ 1] Failed setup for format d3d11: x").unwrap();
        assert_eq!(said.chars().count(), 160 + 2 + "Failed setup for format d3d11: x".len());
    }

    /// The log's line for how a video was decoded with the chip's decoder asked for.
    #[test]
    fn how_a_video_was_decoded_is_said_as_ffmpeg_showed_it() {
        assert_eq!(
            decoding_words("Clip.webm", "d3d11va", Codec::named("vp8"), None),
            "Clip.webm is decoded on the processor: FFmpeg has no d3d11va decoder for its codec"
        );
        assert_eq!(
            decoding_words("Talk.mov", "d3d11va", Codec::named("prores"), Some("ignored")),
            "Talk.mov is decoded on the processor: FFmpeg has no d3d11va decoder for its codec (prores)"
        );
        assert_eq!(
            decoding_words("Song.mp4", "d3d11va", Codec::named("hevc"), Some("Failed setup for format d3d11: x")),
            "Song.mp4 is decoded on the processor: FFmpeg couldn't use the graphics chip (d3d11va) for it and said: \
             Failed setup for format d3d11: x"
        );
        assert_eq!(
            decoding_words("Song.mp4", "d3d11va", Codec::named("h264"), None),
            "Song.mp4: decoding was asked of the graphics chip (d3d11va), and FFmpeg reported no fallback to the \
             processor"
        );
        // ProRes is on a Mac's chip; a decoder FFmpeg's list doesn't name isn't judged.
        assert_eq!(Codec::ProRes.on_chip("videotoolbox"), Some(true));
        assert_eq!(Codec::Hevc.on_chip("cuda"), Some(true));
        assert_eq!(Codec::H263.on_chip("cuda"), Some(false));
        assert_eq!(Codec::H263.on_chip("vaapi"), Some(true));
        assert_eq!(Codec::ProRes.on_chip("vaapi"), Some(false));
        assert_eq!(Codec::Vc1.on_chip("videotoolbox"), Some(false));
        assert_eq!(Codec::Av1.on_chip("d3d11va"), Some(true));
        assert_eq!(Codec::Other.on_chip("no-such-decoder"), None);
        assert!(decoding_words("A.mkv", "no-such-decoder", Codec::Other, None).contains("reported no fallback"));
    }

    /// Above 1080 rows, Linux asks FFmpeg for its own number of decoding threads, but at most
    /// four with a chip's decoder, and on the processor six for a run from the start and twelve
    /// for a run that jumps in part way (the Pi 5's four cores keep their four or five, a
    /// two-thread computer its three); the Mac and Windows leave it to FFmpeg.
    #[test]
    fn large_videos_get_fewer_decoding_threads_on_linux() {
        let cores = [1, 2, 3, 4, 5, 8, 12, 16, 32];
        for jumping in [false, true] {
            assert_eq!(cores.map(|cores| fewer_threads(cores, true, jumping)), [2, 3, 4, 4, 4, 4, 4, 4, 4]);
        }
        assert_eq!(cores.map(|cores| fewer_threads(cores, false, false)), [2, 3, 4, 5, 6, 6, 6, 6, 6]);
        assert_eq!(cores.map(|cores| fewer_threads(cores, false, true)), [2, 3, 4, 5, 6, 9, 12, 12, 12]);
        for hardware in [Some("cuda"), None] {
            for from in [0.0, 2.5] {
                let jumping = from > 0.0;
                assert_eq!(threads_above_1080(hardware, jumping).is_some(), cfg!(target_os = "linux"));
                let command = Pictures {
                    size: (1920, 1080),
                    planes: None,
                    on_chip: false,
                    light: Light::Whole,
                    after_a_stop: false,
                }
                .command(
                    Path::new("ffmpeg"),
                    Path::new("movie.mp4"),
                    &large_h264(),
                    hardware,
                    (from, false, None),
                );
                let args: Vec<_> = command.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect();
                let threads = args.iter().position(|arg| arg == "-threads").map(|at| args[at + 1].clone());
                let wanted = threads_above_1080(hardware, jumping).map(|threads| threads.to_string());
                assert_eq!(threads, wanted, "{hardware:?} from {from}");
            }
        }
    }

    /// Once FFmpeg has gone on without Linux's chip decoder for a video, the runs after ask for
    /// none, and so get the processor's threads above 1080 rows, not the chip's fewer; other
    /// systems keep asking for theirs (their scaling on the chip goes with it), and a run FFmpeg
    /// said nothing of keeps its decoder.
    #[test]
    fn a_video_the_chip_declined_gets_the_processors_threads_from_its_next_run() {
        let said = || Some("Failed setup for format cuda: hwaccel initialisation returned error.".to_owned());
        for decoder in ["cuda", "vaapi"] {
            let (left, why) = declined_chip(Some(decoder), said()).expect("declined");
            assert_eq!((left, why.as_str()), (decoder, said().unwrap().as_str()));
            assert_eq!(declined_chip(Some(decoder), None), None, "nothing said");
        }
        for decoder in [Some("d3d11va"), Some("videotoolbox"), None] {
            assert_eq!(declined_chip(decoder, said()), None, "{decoder:?}");
        }
        // The next run asks for no decoder, and is given the processor's threads.
        if cfg!(target_os = "linux") {
            let processors = std::thread::available_parallelism().map_or(1, usize::from);
            assert_eq!(threads_above_1080(None, true), Some(fewer_threads(processors, false, true)));
            assert_eq!(threads_above_1080(Some("cuda"), true), Some(fewer_threads(processors, true, true)));
        }
    }

    /// A video decoded on the chip comes as NV12 planes, two of them, whatever decoder; on the
    /// processor, 8-bit 4:2:0 keeps its three. The device a decoder is opened on goes after it.
    #[test]
    fn a_video_decoded_on_the_chip_is_read_as_nv12_with_its_device() {
        let info = large_h264();
        for decoder in ["cuda", "vaapi", "videotoolbox", "d3d11va"] {
            assert_eq!(PlaneLayout::for_run(&info, Some(decoder)), PlaneLayout::Nv12, "{decoder}");
        }
        assert_eq!(PlaneLayout::for_run(&info, None), PlaneLayout::Yuv420p);
        let colours = info.colours.unwrap();
        let bytes = vec![7u8; Planes::bytes(4, 2)];
        let planes = PlaneLayout::Nv12.read(4, 2, &bytes, colours).expect("NV12 of 4 x 2");
        assert!(matches!(planes.chroma, Chroma::Interleaved(colour) if colour.len() == 4));
        assert_eq!(hwaccel_args_on("cuda", None), ["-hwaccel", "cuda"]);
        assert_eq!(
            hwaccel_args_on("vaapi", Some("/dev/dri/renderD128")),
            ["-hwaccel", "vaapi", "-hwaccel_device", "/dev/dri/renderD128"]
        );
        // Nothing in the tests says which graphics draw, so a Linux machine's own decoder is
        // never asked for (only a test copy's switch could force one).
        if std::env::var_os("SOFTPRESENTER_VIDEO_HWACCEL").is_none() {
            assert_eq!(decoder_for(Some(MACHINE), &info, false), (None, None));
        }
    }

    /// What FFmpeg says when it can make no device for the chip's decoder, as 9.0.2 wrote it on r1
    /// (a CUDA device that isn't there, a VA-API render node that isn't, one it may not open, and
    /// plain VA-API with no render node it may open), is read as a device that isn't there. CUDA
    /// out of memory (the line as FFmpeg's `cuda_check.h` and `hwcontext_cuda.c` write it, not
    /// provoked: r1's card also draws its desktop), and CUDA's failures FFmpeg says no more of,
    /// are read as passing.
    #[test]
    fn what_ffmpeg_says_of_a_missing_device_is_told_from_one_that_can_pass() {
        let read = |lines: &[&str]| {
            let mut words = DeviceWords::default();
            for line in lines {
                words.read(line);
            }
            words
        };
        let after = "[vist#0:0/hevc @ 0x5d80424c6b80] [dec:hevc @ 0x5d804246cb80] No device available for decoder: \
                     device type cuda needed for codec hevc.";
        let missing: [(&str, &[&str]); 5] = [
            (
                "cuda",
                &[
                    "[CUDA @ 0x5d804246bb40] cu->cuDeviceGet(&hwctx->internal->cuda_device, device_idx) failed -> \
                 CUDA_ERROR_INVALID_DEVICE: invalid device ordinal",
                    "Device creation failed: -542398533.",
                    after,
                ],
            ),
            (
                "vaapi",
                &[
                    "[VAAPI @ 0x614c72541b40] No VA display found for device /dev/dri/renderD999.",
                    "Device creation failed: -22.",
                ],
            ),
            ("vaapi", &["Device creation failed: -542398533.", after]),
            ("cuda", &["[AVHWDeviceContext @ 0x1] Cannot load libcuda.so.1", "Device creation failed: -1."]),
            ("cuda", &["Device creation failed: -22."]),
        ];
        for (decoder, lines) in missing {
            assert_eq!(read(lines).no_device(decoder), Some(NoDevice::Missing), "{decoder}: {lines:?}");
        }
        let for_now: [(&str, &[&str]); 4] = [
            (
                "cuda",
                &[
                    "[CUDA @ 0x5c39096f0b40] cu->cuCtxCreate(&hwctx->cuda_ctx, desired_flags, \
                 hwctx->internal->cuda_device) failed -> CUDA_ERROR_OUT_OF_MEMORY: out of memory",
                    "Device creation failed: -542398533.",
                    after,
                ],
            ),
            ("cuda", &["Device creation failed: -542398533.", after]),
            ("cuda", &[after]),
            ("vaapi", &["Device creation failed: -12."]),
        ];
        for (decoder, lines) in for_now {
            assert_eq!(read(lines).no_device(decoder), Some(NoDevice::ForNow), "{decoder}: {lines:?}");
        }
        for lines in [
            &["[h264 @ 1] Failed setup for format cuda: hwaccel initialisation returned error."][..],
            &["[h264 @ 1] Invalid NAL unit size."],
            &[""],
        ] {
            assert_eq!(read(lines).no_device("cuda"), None, "{lines:?}");
        }
    }

    /// A decoder of Linux's whose device isn't there is given up at once, for every kind of video;
    /// one whose device couldn't be made this time is asked for again by the next video, and given
    /// up only after [`DEVICE_TRIES`] such failures in a row: a video that got the device starts
    /// the count again. Other systems' decoders are left to the memory by kind. The test keeps its
    /// own memory, so later tests of the chip's decoder (`SOFTPRESENTER_VIDEO_HWACCEL=cuda` on
    /// r1) still ask for it.
    #[test]
    fn a_linux_decoder_whose_device_is_missing_is_not_asked_for_again_but_one_that_can_pass_is() {
        let (devices, kinds) = (Mutex::new(DeviceFailures::new()), Mutex::new(Vec::new()));
        let memory = (&devices, &kinds);
        assert!(!remember_device_failed(&devices, "d3d11va", NoDevice::Missing));
        assert!(!remember_device_failed(&devices, "no-such-decoder", NoDevice::Missing));
        assert!(!device_failed_before(&devices, "d3d11va"), "other systems' decoders by kind only");
        assert!(remember_device_failed(&devices, "vaapi", NoDevice::Missing));
        assert!(remember_device_failed(&devices, "vaapi", NoDevice::Missing));
        assert!(device_failed_before(&devices, "vaapi") && !device_failed_before(&devices, "cuda"));
        assert_eq!(devices.lock().unwrap().missing.len(), 1, "once");
        let other = Info { width: 1280, height: 720, stored: (1280, 720), codec: Codec::Hevc, ..large_h264() };
        for info in [large_h264(), other] {
            assert_eq!(decoder_for_in(Some("vaapi"), &info, false, memory), (None, Some(Refused::Device("vaapi"))));
            assert_eq!(decoder_for_in(Some("vaapi"), &info, true, memory), (None, Some(Refused::Device("vaapi"))));
        }
        // CUDA out of memory, twice: the next video asks for the chip again each time.
        for _ in 1..DEVICE_TRIES {
            assert!(!remember_device_failed(&devices, "cuda", NoDevice::ForNow));
            assert_eq!(decoder_for_in(Some("cuda"), &large_h264(), false, memory), (Some("cuda"), None));
        }
        // A video got the device: the count starts again.
        remember_device_worked(&devices, "cuda");
        for _ in 1..DEVICE_TRIES {
            assert!(!remember_device_failed(&devices, "cuda", NoDevice::ForNow));
        }
        assert_eq!(decoder_for_in(Some("cuda"), &large_h264(), false, memory), (Some("cuda"), None));
        // The third in a row gives it up.
        assert!(remember_device_failed(&devices, "cuda", NoDevice::ForNow));
        assert_eq!(decoder_for_in(Some("cuda"), &large_h264(), false, memory), (None, Some(Refused::Device("cuda"))));
    }

    /// The log says how a video FFmpeg plays was decoded, once, with the chip's decoder asked
    /// for: here (a lossless grey video, whose codec no chip decodes) on the processor, or, where
    /// the chip's decoder can't be set up at all, the fallback is said instead. On Linux, the
    /// grey video's codec doesn't qualify for hardware decoding.
    #[cfg(any(target_os = "macos", windows))]
    #[test]
    fn the_log_says_once_how_a_video_was_decoded() {
        let decoder = HARDWARE.expect("a Mac and Windows ask for the chip's decoder");
        let Some((dir, path)) = grey_video("decoding-line", 1) else { return };
        let mut player =
            Player::open_with(&path, false, Arc::default(), Begin::default(), HARDWARE, Duration::ZERO).expect("opens");
        let (began, mut notes) = (Instant::now(), Vec::new());
        let said =
            |notes: &[String]| notes.iter().any(|note| note.contains("decoded") || note.contains("couldn't decode"));
        while began.elapsed() < Duration::from_secs(10) && !said(&notes) {
            std::thread::sleep(player.tick().min(Duration::from_millis(20)));
            notes.extend(player.take_note());
        }
        std::thread::sleep(Duration::from_millis(400));
        notes.extend(std::iter::from_fn(|| player.take_note()));
        let _ = std::fs::remove_dir_all(&dir);
        let line = format!("grey.mkv is decoded on the processor: FFmpeg has no {decoder} decoder for its codec");
        let decoding: Vec<&String> = notes
            .iter()
            .filter(|note| note.contains("is decoded on the processor: FFmpeg") || note.contains("decoding was asked"))
            .collect();
        if notes.iter().any(|note| note.contains("couldn't decode")) {
            // The chip's decoder couldn't be set up (or did not before): that is what is said.
            assert!(decoding.is_empty(), "{notes:?}");
        } else {
            assert_eq!(decoding, [&line], "said once: {notes:?}");
        }
    }

    /// Which videos are of one kind for the graphics chip's decoder, and what is remembered of
    /// them: only what was put there, by decoder, codec and size, and no more than the bound.
    #[test]
    fn the_decoders_failures_are_remembered_by_decoder_codec_and_size() {
        let info = |width: u32, height: u32, codec: &str| Info {
            width,
            height,
            stored: (width, height),
            turned: false,
            fps: 30.0,
            duration: None,
            pictures: None,
            sound_length: None,
            sound: false,
            colours: None,
            planar_420: false,
            deep: false,
            codec: Codec::named(codec),
            interlaced: false,
            start: 0.0,
            unnamed_hd: false,
            names_no_keys: false,
            keeps_no_times: false,
            later_passes_lack_a_start: false,
            pictures_length_unsaid: false,
        };
        let hd = DecoderKind::of("d3d11va", &info(1920, 1080, "h264"));
        assert_eq!(hd, DecoderKind { decoder: "d3d11va", codec: Codec::H264, size: 0 });
        assert_eq!(DecoderKind::of("d3d11va", &info(1080, 1920, "h264")).size, 0, "upright, the same size");
        assert_eq!(DecoderKind::of("d3d11va", &info(3840, 2160, "hevc")).size, 1);
        assert_eq!(DecoderKind::of("d3d11va", &info(4096, 2160, "hevc")).size, 1);
        assert_eq!(DecoderKind::of("d3d11va", &info(7680, 4320, "hevc")).size, 2);
        assert_eq!(DecoderKind::of("d3d11va", &info(640, 360, "vp8")).codec, Codec::Other);
        let memory = Mutex::new(Vec::new());
        assert!(!decoder_failed_before(&memory, hd));
        remember_decoder_failed(&memory, hd);
        assert!(!decoder_failed_before(&memory, hd), "one playback failure leaves the decoder available");
        remember_decoder_failed(&memory, hd);
        assert!(decoder_failed_before(&memory, hd));
        assert_eq!(memory.lock().unwrap().len(), 1, "once");
        for other in [
            DecoderKind { size: 1, ..hd },
            DecoderKind { codec: Codec::Hevc, ..hd },
            DecoderKind { decoder: "videotoolbox", ..hd },
        ] {
            assert!(!decoder_failed_before(&memory, other), "{other:?} is another kind");
        }
        for size in 0..=255u8 {
            remember_decoder_failed(&memory, DecoderKind { codec: Codec::Other, size, ..hd });
        }
        assert_eq!(memory.lock().unwrap().len(), DECODER_FAILURES, "the bound holds");
        assert!(decoder_failed_before(&memory, hd), "the first kept stay");
    }

    /// Whether the FFmpeg here has one of the decoders `named`. (The app's own builds are made with
    /// few, and not the same few for every system.)
    fn decodes_with(named: &[&str]) -> bool {
        tool("ffmpeg").is_some_and(|ffmpeg| {
            let said = Command::new(ffmpeg).args(["-hide_banner", "-decoders"]).output().expect("FFmpeg runs");
            // (A line each: what it can do, its name, and what it is.)
            let said = String::from_utf8_lossy(&said.stdout).into_owned();
            said.lines().filter_map(|line| line.split_whitespace().nth(1)).any(|name| named.contains(&name))
        })
    }

    /// An AV1 clip, written to a folder of the test's own; `None` (said) where the FFmpeg here
    /// can't decode AV1 on the processor. The clips in `testdata` are test patterns FFmpeg drew.
    fn av1_video(test: &str, clip: &[u8]) -> Option<(PathBuf, PathBuf)> {
        if !decodes_with(&["libdav1d", "libaom-av1"]) {
            crate::skipped(&format!("no FFmpeg that decodes AV1 on the processor here: {test} wasn't checked"));
            return None;
        }
        let dir = crate::test_folder::folder().join(format!("softpresenter-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("av1.mkv");
        std::fs::write(&path, clip).unwrap();
        Some((dir, path))
    }

    /// A tenth of a second in 4:4:4, which no graphics chip's decoder takes.
    const AV1_444: &[u8] = include_bytes!("../testdata/av1-444.mkv");
    /// A tenth of a second in 4:2:0.
    const AV1_420: &[u8] = include_bytes!("../testdata/av1-420.mkv");
    /// A second and a half in 4:2:0, which a chip with AV1 takes, then the same again in 4:4:4.
    const AV1_CHANGES: &[u8] = include_bytes!("../testdata/av1-changes.mkv");

    /// Plays a video as the app does until it has ended, has a problem or `within` is over: the
    /// pictures that came, and the player.
    fn watched(path: &Path, looping: bool, within: Duration, enough: usize) -> (usize, Player) {
        let begin = Begin { looping, ..Begin::default() };
        let mut player =
            Player::open_with(path, false, Arc::default(), begin, HARDWARE, Duration::ZERO).expect("it opens");
        player.play();
        let (started, mut pictures) = (Instant::now(), 0);
        while started.elapsed() < within && pictures < enough && !player.ended() && player.problem().is_none() {
            std::thread::sleep(player.tick().min(Duration::from_millis(5)));
            pictures += usize::from(player.frames().next().is_some());
        }
        (pictures, player)
    }

    /// Says so, and why, when a video didn't go from the chip's decoder to the processor's, by the notes
    /// of its player: the test of that then only shows that it plays.
    fn left_the_chip(what: &str, said: &[String]) {
        let has = |words: &str| said.iter().any(|note| note.contains(words));
        let why = if has("FFmpeg couldn't use the graphics chip") {
            "FFmpeg decoded it on the processor though it was asked for the chip"
        } else if has("it decodes on the processor instead") {
            return;
        } else if has("decoding was asked of the graphics chip") {
            "it stayed with the chip"
        } else if cfg!(target_os = "linux") {
            "the chip wasn't asked for it (in a test on Linux it is only by its name, where FFmpeg can set it up)"
        } else {
            "the chip wasn't asked for it (it refused such a video before)"
        };
        crate::skipped_in_part(&format!("{what}: {why}"));
    }

    /// A looping video the graphics chip's decoder refuses plays on the processor. FFmpeg, asked
    /// for the chip, goes round it for ever with no picture, and never stops.
    #[test]
    fn a_looping_video_the_chip_refuses_plays_on_the_processor() {
        let Some((dir, path)) = av1_video("av1-refused", AV1_444) else { return };
        let (pictures, mut player) = watched(&path, true, Duration::from_secs(10), 3);
        let (problem, asked) = (player.problem(), player.asked());
        let said: Vec<_> = std::iter::from_fn(|| player.take_note()).collect();
        drop(player);
        left_the_chip("a looping video the graphics chip refuses", &said);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(pictures, 3, "{problem:?}, {asked}");
        assert!(HARDWARE.is_none() || asked.starts_with("decoding on the processor;"), "{asked}");
    }

    /// FFmpeg asked for the graphics chip as the app asks it takes its own `av1` decoder, the one
    /// that has the chip's, though dav1d comes before it in FFmpeg; not asked for the chip, it takes
    /// a decoder for the processor.
    #[test]
    fn av1_goes_to_the_chips_decoder_where_the_chip_is_asked_for() {
        let Some((dir, path)) = av1_video("av1-chosen", AV1_420) else { return };
        let info = probe(&path).expect("ffprobe reads it");
        assert_eq!(info.codec, Codec::Av1);
        let said = |hardware: Option<&str>| {
            let pictures =
                Pictures { size: (64, 36), planes: None, on_chip: false, light: Light::Whole, after_a_stop: false };
            let command = pictures.command(&tool("ffmpeg").unwrap(), &path, &info, hardware, (0.0, false, None));
            let args: Vec<_> = command.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect();
            assert!(!args.iter().any(|arg| arg == "-c:v"), "no decoder is named: {args:?}");
            let loud = args.iter().map(|arg| if arg == "error" { "verbose" } else { arg.as_str() });
            let out = Command::new(command.get_program()).args(loud).output().expect("FFmpeg runs");
            String::from_utf8_lossy(&out.stderr).into_owned()
        };
        let processor = said(None);
        // Linux's chip decoder depends on the graphics that draw, so it isn't asked here.
        let chip = HARDWARE.filter(|_| !cfg!(target_os = "linux")).map(|decoder| said(Some(decoder)));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(!processor.contains("Selecting decoder"), "{processor}");
        assert!(processor.contains("libdav1d") || processor.contains("libaom-av1"), "{processor}");
        if let Some(chip) = chip {
            assert!(chip.contains("Selecting decoder 'av1' because of requested hwaccel"), "{chip}");
        }
    }

    /// A video the chip's decoder gives up in the middle goes on on the processor, to its end.
    /// (Where the chip has no AV1 at all, it is the processor's from the start.)
    #[test]
    fn a_video_the_chip_gives_up_in_the_middle_goes_on_to_its_end() {
        let Some((dir, path)) = av1_video("av1-changes", AV1_CHANGES) else { return };
        let began = Instant::now();
        let (pictures, mut player) = watched(&path, false, Duration::from_secs(15), usize::MAX);
        let (problem, ended, took) = (player.problem(), player.ended(), began.elapsed());
        let said: Vec<_> = std::iter::from_fn(|| player.take_note()).collect();
        drop(player);
        left_the_chip("a video the graphics chip gives up in the middle", &said);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(problem.is_none() && ended, "{problem:?} {said:?}");
        assert!(took >= Duration::from_millis(2800), "it played its 3 seconds, not {took:?}: {said:?}");
        assert!(pictures > 50, "{pictures} pictures: {said:?}");
    }

    /// Part of the name of a file FFmpeg stops at the first damaged picture of when asked for the
    /// graphics chip (`-xerror`, see [`Pictures::command`]): a run that ends part way with errors.
    pub(super) const STOPS_ON_THE_CHIP: &str = "stops on the chip";

    /// The graphics chip's decoder a test asks for. On Linux the graphics that draw choose it, and none
    /// draw in a test: there it is the first that FFmpeg can set up, by its name.
    fn chips_decoder() -> Option<&'static str> {
        static FOUND: OnceLock<Option<&str>> = OnceLock::new();
        let find = || linux_decoder::DECODERS.into_iter().find(sets_up);
        if cfg!(target_os = "linux") { *FOUND.get_or_init(find) } else { HARDWARE }
    }

    /// Whether FFmpeg can set `decoder` up on this computer.
    fn sets_up(decoder: &&'static str) -> bool {
        let Some(ffmpeg) = tool("ffmpeg") else { return false };
        let mut command = Command::new(ffmpeg);
        command.args(["-v", "error", "-init_hw_device", *decoder, "-f", "lavfi", "-i", "color=s=64x36:d=0.1"]);
        command.args(["-f", "null", "-"]).stdin(Stdio::null());
        command.output().is_ok_and(|out| out.status.success())
    }

    /// A video that loops from its start, and that FFmpeg gives up on the chip part way through, goes on
    /// on the processor from there: its first part isn't shown over and over.
    #[test]
    fn a_looping_video_the_chip_gives_up_in_the_middle_goes_on_past_it() {
        // Three seconds; the first damaged picture is the 21st.
        const DAMAGED: &[u8] = include_bytes!("../testdata/h264-damaged.mkv");
        if tool("ffmpeg").is_none() {
            crate::skipped("FFmpeg isn't on this computer: a looping video the chip gives up wasn't checked");
            return;
        }
        let chip = chips_decoder();
        if chip.is_none() {
            crate::skipped_in_part(
                "a looping video the graphics chip gives up in the middle: FFmpeg can set up no chip's decoder here",
            );
            return;
        }
        let dir = crate::test_folder::folder().join(format!("softpresenter-loop-given-up-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("Loop that {STOPS_ON_THE_CHIP}.mkv"));
        std::fs::write(&path, DAMAGED).unwrap();
        let begin = Begin { looping: true, ..Begin::default() };
        let mut player =
            Player::open_with(&path, false, Arc::default(), begin, chip, Duration::ZERO).expect("it opens");
        player.play();
        let (began, mut furthest) = (Instant::now(), 0.0_f64);
        while began.elapsed() < Duration::from_secs(12) && furthest < 2.5 && player.problem().is_none() {
            std::thread::sleep(player.tick().min(Duration::from_millis(5)));
            let came = player.slot.lock().unwrap().frame.take().map(|frame| frame.at);
            furthest = furthest.max(came.unwrap_or_default());
        }
        let (problem, asked) = (player.problem(), player.asked());
        let said: Vec<_> = std::iter::from_fn(|| player.take_note()).collect();
        drop(player);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(problem.is_none() && furthest >= 2.5, "it came to {furthest:.2} of 3 s: {problem:?} {said:?}");
        assert!(asked.starts_with("decoding on the processor;"), "{asked}");
        // Where no chip decodes at all (a computer without one), it is the processor's from the start.
        let opened = said.iter().find(|note| note.starts_with("opened ")).expect("it says how it was opened");
        let on_a_chip = !opened.contains("(decoding on the processor;");
        if !on_a_chip {
            crate::skipped("no chip decodes here: only that the damaged video plays to its end was checked");
        }
        let given_up = said.iter().any(|note| note.contains("it decodes on the processor instead"));
        assert_eq!(given_up, on_a_chip, "{said:?}");
    }

    /// [`AV1_444`] with every picture spoilt, and what the file says of itself whole.
    fn spoilt_clip() -> Vec<u8> {
        let mut clip = AV1_444.to_vec();
        let (mut at, mut spoilt) = (clip.windows(4).position(|id| id == [0x1f, 0x43, 0xb6, 0x75]).unwrap() + 4, 0);
        while let Some(found) = clip[at..].iter().position(|&byte| byte == 0xa3).map(|found| at + found) {
            let (length, header) = match clip[found + 1] {
                byte if byte & 0x80 != 0 => (usize::from(byte & 0x7f), 2),
                byte if byte & 0x40 != 0 => (usize::from(byte & 0x3f) << 8 | usize::from(clip[found + 2]), 3),
                _ => (0, 0),
            };
            let end = found + header + length;
            if length < 5 || end > clip.len() {
                at = found + 1;
                continue;
            }
            clip[found + header + 4..end].fill(0xff);
            (at, spoilt) = (end, spoilt + 1);
        }
        assert_eq!(spoilt, 3, "its pictures");
        clip
    }

    /// A video no decoder can decode ends with its reason, FFmpeg's first words, soon and with
    /// FFmpeg stopped, looping or not.
    #[test]
    fn a_video_nothing_decodes_stops_with_a_reason() {
        let clip = spoilt_clip();
        let Some((dir, path)) = av1_video("av1-spoilt", &clip) else { return };
        for looping in [true, false] {
            let (pictures, mut player) = watched(&path, looping, Duration::from_secs(20), usize::MAX);
            let problem = player.problem().unwrap_or_default();
            assert!(pictures == 0 && problem.starts_with("av1.mkv: FFmpeg could not play the video: ["), "{problem}");
            let began = Instant::now();
            while !player.ended() && began.elapsed() < Duration::from_secs(5) {
                std::thread::sleep(player.tick().min(Duration::from_millis(20)));
            }
            assert!(!looping || player.ended(), "FFmpeg was stopped");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Nor does a start point, or a place it is moved to as it opens, hide that: it still says why.
    #[test]
    fn a_video_nothing_decodes_says_so_from_a_later_place_too() {
        let Some((dir, path)) = av1_video("av1-spoilt-later", &spoilt_clip()) else { return };
        for (starts_at, to) in [(Some(0.05), None), (Some(10.0), None), (None, Some(0.05)), (None, Some(10.0))] {
            let begin = Begin { range: crate::PlaybackRange { starts_at, ends_at: None }, ..Begin::default() };
            let mut player =
                Player::open_with(&path, false, Arc::default(), begin, HARDWARE, Duration::ZERO).expect("it opens");
            if let Some(to) = to {
                player.seek(to);
            }
            player.play();
            look_until(&mut player, |player, _| player.problem().is_some());
            let problem = player.problem().unwrap_or_default();
            assert!(
                problem.starts_with("av1.mkv: FFmpeg could not play the video: ["),
                "from {starts_at:?}, moved to {to:?}: {problem:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A video with a few damaged pictures plays on past each of them to its end, in one run and
    /// with the decoder it began with, though FFmpeg writes errors for them.
    #[test]
    fn a_video_with_a_few_damaged_pictures_plays_on_to_its_end() {
        // Three seconds, 90 pictures in H.264; the 21st, 22nd, 41st and 66th are damaged.
        const DAMAGED: &[u8] = include_bytes!("../testdata/h264-damaged.mkv");
        let Some(ffmpeg) = tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: a video with damaged pictures wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-damaged-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("Damaged.mkv");
        std::fs::write(&path, DAMAGED).unwrap();
        let strict = Command::new(ffmpeg)
            .args(["-nostdin", "-loglevel", "error", "-xerror", "-i"])
            .arg(&path)
            .args(["-f", "null", "-"])
            .output()
            .expect("FFmpeg runs");
        assert!(!strict.status.success(), "its damaged pictures are errors to FFmpeg");
        let began = Instant::now();
        let mut player = Player::open_with(&path, false, Arc::default(), Begin::default(), HARDWARE, Duration::ZERO)
            .expect("it opens");
        player.play();
        // Where in the film each picture is that was caught: how many are follows how busy the computer is.
        let mut caught = Vec::new();
        while began.elapsed() < Duration::from_secs(15) && !player.ended() && player.problem().is_none() {
            std::thread::sleep(player.tick().min(Duration::from_millis(5)));
            caught.extend(player.slot.lock().unwrap().frame.take().map(|frame| frame.at));
        }
        let (problem, ended, took, asked) = (player.problem(), player.ended(), began.elapsed(), player.asked());
        let said: Vec<_> = std::iter::from_fn(|| player.take_note()).collect();
        drop(player);
        let still = still(&path, 320, 0.7);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(problem.is_none() && ended, "{problem:?} {said:?}");
        assert!(took >= Duration::from_millis(2800), "it played its 3 seconds, not {took:?}: {said:?}");
        // Some from before the damage, and some after each damaged picture and before the next: the 23rd to the
        // 40th, the 42nd to the 65th, and the 67th to the last.
        for (from, to) in [(0.0, 0.66), (0.72, 1.32), (1.35, 2.15), (2.18, 3.0)] {
            let some = caught.iter().any(|at| (from..to).contains(at));
            assert!(some, "none from {from} s to {to} s: {caught:?} {said:?}");
        }
        assert!(caught.is_sorted(), "each in its place: {caught:?}");
        #[cfg(target_os = "macos")]
        assert!(!asked.starts_with("decoding on the processor;"), "it left the chip's decoder: {asked} {said:?}");
        #[cfg(not(target_os = "macos"))]
        let _ = asked;
        assert!(still.is_ok(), "a still at a damaged picture: {:?}", still.err());
    }

    /// Part of the name of a file FFmpeg reads only as fast as it plays, as from a slow disk (see
    /// [`input`]): a damaged stretch then takes as long to read as it is.
    pub(crate) const ON_A_SLOW_DISK: &str = "on a slow disk";

    /// A video's first picture as RGBA, asked for as the app asks, but decoded on the processor.
    pub(crate) fn first_rgba_on_the_processor(path: &Path, size: (u32, u32)) -> Vec<u8> {
        let ffmpeg = tool("ffmpeg").expect("FFmpeg");
        let out = Pictures { size, planes: None, on_chip: false, light: Light::Whole, after_a_stop: false }
            .command(&ffmpeg, path, &probe(path).expect("a video"), None, (0.0, false, Some(0.1)))
            .output()
            .expect("FFmpeg runs");
        let one = size.0 as usize * size.1 as usize * 4;
        assert!(out.stdout.len() >= one, "a whole picture: {}", String::from_utf8_lossy(&out.stderr));
        out.stdout[..one].to_vec()
    }

    /// How a film with a damaged stretch played.
    struct Played {
        /// When each picture that came is in the film, and where the player said it was then.
        pictures: Vec<(f64, f64)>,
        problem: Option<String>,
        ended: bool,
        /// It has sound, and an output that took it.
        heard: bool,
        /// What the player told the log.
        said: Vec<String>,
    }

    impl Played {
        fn last(&self) -> f64 {
            self.pictures.last().map_or(-1.0, |&(at, _)| at)
        }

        fn in_order(&self) -> bool {
            self.pictures.is_sorted_by(|(one, _), (next, _)| one <= next)
        }
    }

    impl std::fmt::Display for Played {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            let (came, first) = (self.pictures.len(), self.pictures.first().map_or(-1.0, |&(at, _)| at));
            write!(f, "{came} pictures from {first:.2} to {:.2} s, ended {}, ", self.last(), self.ended)?;
            write!(f, "problem {:?}, log {:?}", self.problem, self.said)
        }
    }

    /// Plays a film with a damaged stretch, its file's name ending in `disk`, to its end or to a
    /// problem.
    fn damaged_film(film: &[u8], disk: &str, begin: Begin, within: Duration) -> Option<Played> {
        static FILMS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        if tool("ffmpeg").is_none() {
            crate::skipped("FFmpeg isn't on this computer: a film with a damaged stretch wasn't checked");
            return None;
        }
        let film_number = FILMS.fetch_add(1, Ordering::Relaxed);
        let dir = crate::test_folder::folder()
            .join(format!("softpresenter-damaged-film-{}-{film_number}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("Film {disk}.mkv"));
        std::fs::write(&path, film).unwrap();
        let mut player =
            Player::open_with(&path, false, Arc::default(), begin, chips_decoder(), Duration::ZERO).expect("it opens");
        player.set_volume(0.0);
        player.play();
        let (started, mut pictures) = (Instant::now(), Vec::new());
        while started.elapsed() < within && !player.ended() && player.problem().is_none() {
            std::thread::sleep(player.tick().min(Duration::from_millis(5)));
            let came = player.slot.lock().unwrap().frame.take().map(|frame| frame.at);
            pictures.extend(came.map(|at| (at, player.position())));
        }
        let played = Played {
            pictures,
            problem: player.problem(),
            ended: player.ended(),
            heard: player.has_sound() && player.told(|told| told.sound_output),
            said: std::iter::from_fn(|| player.take_note()).collect(),
        };
        drop(player);
        let _ = std::fs::remove_dir_all(&dir);
        Some(played)
    }

    /// Three seconds of a film, six seconds with every picture's data overwritten, and three more
    /// (made by `testdata/damaged-films.py`, as the next two).
    const DAMAGED_FOR_6: &[u8] = include_bytes!("../testdata/film-damaged-6.mkv");
    /// The same with a sound track, which is whole.
    const DAMAGED_FOR_6_WITH_SOUND: &[u8] = include_bytes!("../testdata/film-damaged-6-with-sound.mkv");
    /// Three seconds, and then eight overwritten, to its end.
    const DAMAGED_TO_THE_END: &[u8] = include_bytes!("../testdata/film-damaged-to-its-end.mkv");

    /// A film stands on its last picture while a damaged stretch is read, however long that takes, and
    /// goes on after it, in its place. On a slow disk, six seconds of damage took it off the screens;
    /// and where the chip's decoder was left inside the damage, what came after it was shown early.
    #[test]
    fn a_film_goes_on_after_a_long_damaged_stretch() {
        let played = damaged_film(DAMAGED_FOR_6, ON_A_SLOW_DISK, Begin::default(), Duration::from_secs(40));
        let Some(played) = played else { return };
        left_the_chip("a film with a long damaged stretch", &played.said);
        assert!(played.problem.is_none() && played.ended, "{played}");
        let after = played.pictures.iter().filter(|&&(at, _)| at > 9.1).count();
        assert!(after > 45 && played.last() > 11.8, "{after} after it: {played}");
        assert!(played.in_order(), "nothing is shown twice: {played}");
    }

    /// One with sound: the sound plays on through the damage, and the pictures after it are in step
    /// with it, to the end.
    #[test]
    fn a_films_sound_and_pictures_are_in_step_after_a_damaged_stretch() {
        let whole = Duration::from_secs(40);
        let played = damaged_film(DAMAGED_FOR_6_WITH_SOUND, ON_A_SLOW_DISK, Begin::default(), whole);
        let Some(played) = played else { return };
        left_the_chip("a film with sound and a long damaged stretch", &played.said);
        if !played.heard {
            crate::skipped_in_part("a film's sound over a damaged stretch: no output on this computer took it");
        }
        assert!(played.problem.is_none() && played.ended && played.last() > 11.8, "{played}");
        // From a second and a half after the damage on: the pictures have caught up by then.
        let after = played.pictures.iter().filter(|&&(at, _)| at > 10.5);
        let mut off: Vec<f64> = after.map(|(at, sound)| (at - sound).abs()).collect();
        off.sort_by(f64::total_cmp);
        // The middle one: a busy computer can hold a few of them up.
        let middle = off.get(off.len() / 2).copied().unwrap_or(f64::MAX);
        assert!(off.len() > 20 && middle < 0.1, "{} after it, the middle one {middle:.3} s off: {played}", off.len());
    }

    /// Only a run that goes on from one that stopped part way counts its pictures from where it starts;
    /// an ordinary start, a seek and a loop ask FFmpeg what 1.0.1 asked.
    #[test]
    fn only_a_run_after_a_stop_counts_its_pictures_from_where_it_starts() {
        let line = |after_a_stop, run| {
            let command =
                Pictures { size: (1920, 1080), planes: None, on_chip: false, light: Light::Whole, after_a_stop }
                    .command(Path::new("ffmpeg"), Path::new("movie.mp4"), &large_h264(), None, run);
            let args: Vec<_> = command.get_args().map(|arg| arg.to_string_lossy().into_owned()).collect();
            args[args.iter().position(|arg| arg == "-vf").expect("its filters") + 1].clone()
        };
        for run in [(0.0, false, None), (2.5, false, None), (0.0, true, None), (2.5, false, Some(3.0))] {
            assert_eq!(line(false, run), "fps=30.0000,scale=1920:1080,setsar=1", "{run:?}");
        }
        assert_eq!(line(true, (2.5, false, None)), "fps=30.0000:start_time=0,scale=1920:1080,setsar=1");
    }

    /// Such a run, begun inside the damage: its first picture, from after it, is held until its time.
    #[test]
    fn a_run_after_a_stop_inside_damage_keeps_its_place() {
        let Some(ffmpeg) = tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: a run begun inside damage wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-inside-damage-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("film.mkv");
        std::fs::write(&path, DAMAGED_FOR_6).unwrap();
        let out = Pictures { size: (64, 36), planes: None, on_chip: false, light: Light::Whole, after_a_stop: true }
            .command(&ffmpeg, &path, &probe(&path).expect("a video"), None, (4.0, false, None))
            .output()
            .expect("FFmpeg runs");
        let pictures = out.stdout.len() / (64 * 36 * 4);
        let _ = std::fs::remove_dir_all(&dir);
        assert!((239..=241).contains(&pictures), "eight seconds of them from 4 s to 12 s: {pictures}");
    }

    /// One with nothing after the damage has only ended, as one cut short has; looping, it goes round.
    #[test]
    fn a_film_damaged_to_its_end_has_ended() {
        let played = damaged_film(DAMAGED_TO_THE_END, ON_A_SLOW_DISK, Begin::default(), Duration::from_secs(40));
        let Some(played) = played else { return };
        left_the_chip("a film damaged to its end", &played.said);
        // Its good part ends at 2.97 s. The chip's decoder still holds the last few pictures of it when
        // it is given up inside the damage, and what follows begins after them: up to a third of a
        // second is missing from a film that stands still there anyway.
        let gave_up = played.said.iter().any(|note| note.contains("it decodes on the processor instead"));
        let shown = if gave_up { 2.6 } else { 2.8 };
        assert!(played.problem.is_none() && played.ended && played.last() > shown, "{played}");
        let begin = Begin { looping: true, ..Begin::default() };
        let played = damaged_film(DAMAGED_TO_THE_END, ON_A_SLOW_DISK, begin, Duration::from_secs(20));
        let Some(played) = played else { return };
        left_the_chip("a looping film damaged to its end", &played.said);
        assert_eq!(played.problem, None);
        // FFmpeg takes it round by itself, or is started again from its start.
        assert!(!played.in_order() || played.last() > 11.5, "it showed its good part again: {played}");
    }

    /// Every film in the folder SOFTPRESENTER_DAMAGED_FILMS names: goes on to its last picture.
    #[test]
    #[ignore = "for films made by hand with testdata/damaged-films.py"]
    fn damaged_films_go_on_to_their_ends() {
        let folder = std::env::var_os("SOFTPRESENTER_DAMAGED_FILMS").expect("the folder's name");
        for film in std::fs::read_dir(folder).unwrap().map(|film| film.unwrap().path()) {
            let read = std::fs::read(&film).unwrap();
            let played = damaged_film(&read, ON_A_SLOW_DISK, Begin::default(), Duration::from_secs(120));
            let Some(played) = played else { return };
            println!("{}: {played}", film.display());
        }
    }

    #[test]
    fn errors_with_no_picture_for_long_give_a_run_up() {
        let began = Instant::now();
        let at = |ms: u64| began + Duration::from_millis(ms);
        let error = "[h264 @ 0x7f8] hardware accelerator failed to decode picture";
        // Lines every 10 ms: given up after a second on the chip, after five on the processor.
        for (on_chip, most) in [(true, 1000), (false, 5000)] {
            let mut said = Fruitless::default();
            let gave_up =
                (0..1000).map(|n| n * 10).find(|&ms| said.line(error, at(ms), Fruitless::most(on_chip, false)));
            assert_eq!(gave_up, Some(most));
        }
        // Damaged in the middle: the chip's decoder is given up all the same, FFmpeg's own never.
        assert_eq!(Fruitless::most(true, true), Some(Duration::from_secs(1)));
        let mut said = Fruitless::default();
        assert!((0..100_000).all(|n| !said.line(error, at(n * 10), Fruitless::most(false, true))));
        let chip = Fruitless::most(true, false);
        // Broken packets at a video's start: thousands of lines in a moment, then its pictures.
        let mut said = Fruitless::default();
        assert!((0..4000).all(|n| !said.line(error, at(n / 5), chip)));
        said.picture();
        assert!((0..4000).all(|n| !said.line(error, at(900 + n / 5), chip)));
        // An error now and then isn't FFmpeg running on.
        let mut said = Fruitless::default();
        assert!((0..100).all(|n| !said.line(error, at(n * 600), chip)));
        // FFmpeg's own words for AV1 with no decoder but the chip's: at once.
        let av1 = "[av1 @ 0x7f8] Your platform doesn't support hardware accelerated AV1 decoding.";
        assert!([chip, Fruitless::most(false, true)].iter().all(|&most| Fruitless::default().line(av1, at(0), most)));
    }

    #[test]
    fn a_run_that_stops_well_before_its_end_stopped_in_the_middle() {
        assert!(stopped_in_the_middle(1.5, Some(3.0)));
        assert!(!stopped_in_the_middle(2.9, Some(3.0)) && !stopped_in_the_middle(3.0, Some(3.0)));
        assert!(!stopped_in_the_middle(1.5, None), "a file that doesn't say its length");
    }

    /// In a run taken round, only a stop away from both sides of a pass's end is part way.
    #[test]
    fn a_run_taken_round_stops_part_way_only_away_from_a_passs_end() {
        for (at, part_way) in
            [(0.3, true), (4.0, true), (9.5, false), (10.0, false), (10.4, false), (14.0, true), (29.5, false)]
        {
            assert_eq!(stopped_part_way(at, None, Some(10.0)), part_way, "at {at} s of passes of 10 s");
        }
        assert!(stopped_part_way(4.0, Some(10.0), None) && !stopped_part_way(9.5, Some(10.0), None));
        assert!(!stopped_part_way(4.0, None, None), "a file that doesn't say its length");
    }

    /// What a stand-in for a decoder of the computer's own does ([`StandIn`]).
    #[derive(Clone, Copy, PartialEq)]
    enum Does {
        /// Gives a picture for each unit.
        All,
        /// Fails after so many pictures.
        FailsAfter(u32),
        /// Gives no more after so many, and says nothing.
        StopsAfter(u32),
        /// Says after so many that it has ended, with units still coming.
        EndsAfter(u32),
    }

    static DOES: Mutex<Does> = Mutex::new(Does::All);

    /// Opens [`StandIn`]s.
    struct StandIns;

    impl crate::ChipDecoders for StandIns {
        fn open(&self) -> std::io::Result<Box<dyn crate::ChipDecoder>> {
            let does = *DOES.lock().unwrap_or_else(PoisonError::into_inner);
            Ok(Box::new(StandIn { does, times: VecDeque::new(), gave: 0, finished: false }))
        }
    }

    /// A stand-in for a Raspberry Pi's own decoder: grey pictures of 64 x 36, one for each unit.
    struct StandIn {
        does: Does,
        times: VecDeque<i64>,
        gave: u32,
        finished: bool,
    }

    struct Grey(Vec<u8>);

    impl crate::LentRoom for Grey {
        fn bytes(&self) -> &[u8] {
            &self.0
        }
        fn bytes_mut(&mut self) -> &mut [u8] {
            &mut self.0
        }
        fn number(&self) -> usize {
            0
        }
    }

    impl crate::ChipDecoder for StandIn {
        fn feed(&mut self, _unit: &[u8], micros: i64) -> std::io::Result<bool> {
            let room = self.times.len() < 8;
            if room {
                self.times.push_back(micros);
            }
            Ok(room)
        }
        fn finish(&mut self) -> std::io::Result<()> {
            self.finished = true;
            Ok(())
        }
        fn wait(&mut self, most: Duration) -> std::io::Result<()> {
            std::thread::sleep(most);
            Ok(())
        }
        fn picture(&mut self) -> std::io::Result<Option<crate::ChipPicture>> {
            match self.does {
                Does::FailsAfter(most) if self.gave >= most => return Err(std::io::Error::other("it stopped")),
                Does::StopsAfter(most) if self.gave >= most => {
                    self.times.clear();
                    return Ok(None);
                }
                Does::EndsAfter(most) if self.gave >= most => return Ok(None),
                _ => {}
            }
            let Some(micros) = self.times.pop_front() else { return Ok(None) };
            self.gave += 1;
            let room = Box::new(Grey(vec![128; Planes::bytes(64, 36)]));
            Ok(Some(crate::ChipPicture { room, micros, width: 64, height: 36, chroma_at: 64 * 36, packed: false }))
        }
        fn ended(&self) -> bool {
            matches!(self.does, Does::EndsAfter(most) if self.gave >= most) || self.finished && self.times.is_empty()
        }
    }

    /// A picture as large as the largest allowed is read from a file named as a video, and one a row
    /// higher is not: it is said to be unreadable, not unfinished. (Pictures of one bit a pixel, so that
    /// neither takes much memory where this fails.)
    #[test]
    fn a_picture_past_the_largest_video_is_not_unpacked_by_ffmpeg() {
        const MOST: &[u8] = include_bytes!("../testdata/most-pixels.png");
        const PAST: &[u8] = include_bytes!("../testdata/past-most-pixels.png");
        // (The Windows package's reads none.)
        if !decodes_with(&["png"]) || tool("ffprobe").is_none() {
            return crate::skipped("no FFmpeg that reads a PNG here: a picture past the largest wasn't checked");
        }
        let dir = crate::test_folder::folder().join(format!("softpresenter-most-pixels-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let first = |name: &str, bytes: &[u8]| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            measuring::first_picture(&path, &AtomicBool::new(false))
        };
        assert_eq!(first("most.mp4", MOST), Ok(()));
        assert_eq!(first("past.mp4", PAST), Err(crate::check::Why::Unreadable));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Three seconds of video played with a decoder of the computer's own that `does` so: how
    /// many pictures came, and what was said. `None`, said, where FFmpeg can't make the video.
    /// `spoil` changes the file first. With a start point or `moved_to`, the file says no length;
    /// with the second, the video is moved there once it plays.
    fn played_on_a_stand_in(
        test: &str,
        does: Does,
        (starts_at, moved_to): (Option<f64>, Option<f64>),
        spoil: impl Fn(&mut Vec<u8>),
    ) -> Option<(usize, String)> {
        // One at a time: what the stand-in does is one for the process.
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
        crate::decode_on_chip_with(Arc::new(StandIns));
        *DOES.lock().unwrap_or_else(PoisonError::into_inner) = does;
        let dir = crate::test_folder::folder().join(format!("softpresenter-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("clip.mkv");
        let made = tool("ffmpeg").is_some_and(|ffmpeg| {
            let mut make = Command::new(ffmpeg);
            make.args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=64x36:r=30:d=3", "-pix_fmt", "yuv420p"])
                .args(["-c:v", "libx264", "-bf", "0", "-g", "15"]);
            // (Written to a pipe, a Matroska file has no lengths in it.)
            match starts_at.or(moved_to) {
                Some(_) => make.args(["-f", "matroska", "pipe:1"]).stdout(std::fs::File::create(&path).unwrap()),
                None => make.arg(&path),
            };
            make.status().is_ok_and(|status| status.success())
        });
        if !made {
            crate::skipped(&format!("FFmpeg isn't here, or can't make H.264: {test} wasn't checked"));
            return None;
        }
        let mut bytes = std::fs::read(&path).unwrap();
        spoil(&mut bytes);
        std::fs::write(&path, bytes).unwrap();
        let begin = Begin { range: crate::PlaybackRange { starts_at, ends_at: None }, ..Begin::default() };
        let mut player =
            Player::open_with(&path, true, Arc::default(), begin, Some(CHIP), Duration::ZERO).expect("it opens");
        player.play();
        let (began, mut pictures, mut to_come) = (Instant::now(), 0, moved_to);
        while began.elapsed() < Duration::from_secs(30) && !player.ended() && player.problem().is_none() {
            if player.position() >= 0.3
                && let Some(to) = to_come.take()
            {
                player.seek(to);
            }
            std::thread::sleep(player.tick().min(Duration::from_millis(5)));
            // (Lent as the screens take them: such a decoder's pictures are planes, never pixels.)
            let seen = player.frames().next_with(
                |lending| matches!(lending, Lending::Planes(planes) if (planes.width, planes.height) == (64, 36)),
            );
            pictures += usize::from(seen == Some(true));
        }
        let (problem, ended) = (player.problem(), player.ended());
        let said: Vec<_> = std::iter::from_fn(|| player.take_note()).collect();
        drop(player);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(problem.is_none() && ended, "{problem:?}, {pictures} pictures: {said:?}");
        Some((pictures, said.join("\n")))
    }

    /// A video whose decoder (a Raspberry Pi's own) stops in the middle, saying so or not, goes on
    /// from there with FFmpeg's to its end: not from its start, and not taken to have ended.
    #[test]
    fn a_video_the_computers_own_decoder_gives_up_in_the_middle_goes_on_from_there() {
        let gives_up = [
            ("own-fails", Does::FailsAfter(45)),
            ("own-stops", Does::StopsAfter(45)),
            ("own-ends", Does::EndsAfter(45)),
        ];
        for (test, does) in gives_up {
            let Some((pictures, said)) = played_on_a_stand_in(test, does, (None, None), |_| {}) else { return };
            let from =
                said.split("in the app from ").nth(1).and_then(|rest| rest.split(' ').next()?.parse::<f64>().ok());
            assert!(from.is_some_and(|from| (1.0..2.9).contains(&from)), "{test}: it went on from {from:?}: {said}");
            assert!(pictures > 45, "{test}: {pictures} pictures: {said}");
        }
    }

    /// One whose pictures come from such a decoder plays on through a damaged place in the file,
    /// and one cut short has only ended: neither is taken from its decoder. What FFmpeg says of
    /// the file isn't counted there, as nobody tells the count of the pictures that come.
    #[test]
    fn a_damaged_file_stays_with_the_computers_own_decoder() {
        assert!(Fruitless::of_a_run(true).is_none() && Fruitless::of_a_run(false).is_some());
        let whole = played_on_a_stand_in("own-whole", Does::All, (None, None), |_| {});
        let damaged = played_on_a_stand_in("own-damaged", Does::All, (None, None), |bytes| {
            let middle = bytes.len() / 2;
            bytes[middle..middle + 300].fill(0x5a);
        });
        let short = played_on_a_stand_in("own-short", Does::All, (None, None), |bytes| bytes.truncate(bytes.len() / 2));
        for (what, played) in [("whole", whole), ("damaged", damaged), ("cut short", short)] {
            let Some((pictures, said)) = played else { return };
            println!("{what}: {pictures} pictures");
            assert!(pictures > 10 && !said.contains("couldn't decode"), "{what}: {pictures} pictures: {said}");
        }
    }

    /// Moved past its last picture, such a video has ended too, with nothing said to be wrong.
    #[test]
    fn a_video_on_the_computers_own_decoder_moved_past_its_last_picture_is_at_its_end() {
        let Some((_, said)) = played_on_a_stand_in("own-past", Does::All, (None, Some(10.0)), |_| {}) else { return };
        assert!(said.contains("a seek to 10.000 s"), "it was moved: {said}");
    }

    /// With a start point past its last picture such a video plays from its start, and later videos
    /// of its kind are not taken from the decoder for it.
    #[test]
    fn a_start_point_past_the_end_is_not_held_against_the_computers_own_decoder() {
        let played = played_on_a_stand_in("own-start-past", Does::All, (Some(10.0), None), |_| {});
        let Some((pictures, said)) = played else { return };
        assert!(pictures > 45, "it played from its start: {pictures} pictures: {said}");
        let kind = DecoderKind { decoder: CHIP, codec: Codec::H264, size: 0 };
        assert!(!decoder_failed_before(&DECODER_FAILED, kind), "{said}");
    }

    /// As the app quits, an FFmpeg reading a still is ended, whoever waits for it goes on, and no
    /// other is started.
    #[test]
    fn an_ffmpeg_reading_a_still_is_ended_as_the_app_quits() {
        let Some(ffmpeg) = tool("ffmpeg") else {
            println!("no FFmpeg here: not checked");
            return;
        };
        let answers = Answers::new();
        // One that goes on for half a minute if it isn't ended.
        let long = || {
            let mut command = quiet(&ffmpeg);
            command.args(["-nostdin", "-loglevel", "error", "-re", "-f", "lavfi", "-i", "testsrc2=s=64x36:r=25:d=30"]);
            command.args(["-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"]);
            command
        };
        let reading = || answers.running.lock().unwrap().as_ref().map(Vec::len);
        std::thread::scope(|scope| {
            let reader = scope.spawn(|| answers.output(&mut long()));
            let began = Instant::now();
            while reading() != Some(1) {
                assert!(began.elapsed() < Duration::from_secs(20), "it was never started");
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(!reader.is_finished());
            let ended = Instant::now();
            answers.end();
            assert!(ended.elapsed() < Duration::from_secs(1), "quitting waits for none: {:?}", ended.elapsed());
            while !reader.is_finished() {
                assert!(ended.elapsed() < Duration::from_secs(10), "FFmpeg goes on after the app");
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(reader.join().expect("no panic").is_err(), "cut short, it is no answer");
        });
        assert!(answers.output(&mut long()).is_err());
        assert_eq!((reading(), answers.started.load(Ordering::Relaxed)), (None, 1), "no other is started");
        // One that ends is taken off the list, with all it wrote.
        let answers = Answers::new();
        let mut one = quiet(&ffmpeg);
        one.args(["-nostdin", "-loglevel", "error", "-f", "lavfi", "-i", "testsrc2=s=64x36:r=25", "-frames:v", "1"]);
        one.args(["-pix_fmt", "rgba", "-f", "rawvideo", "pipe:1"]);
        assert_eq!(answers.output(&mut one).expect("FFmpeg runs").stdout.len(), 64 * 36 * 4);
        assert_eq!(answers.running.lock().unwrap().as_ref().map(Vec::len), Some(0));
    }

    /// A still retries on the processor without recording a playback failure.
    #[test]
    fn a_still_the_decoder_fails_on_is_taken_without_recording_a_failure() {
        let Some((dir, path)) = grey_video("still-fallback", 1) else { return };
        let kind = DecoderKind { decoder: "no-such-still-decoder", codec: Codec::Other, size: 0 };
        assert!(!decoder_failed_before(&DECODER_FAILED, kind));
        let frame = still_with(&path, 32, 0.5, Some("no-such-still-decoder")).expect("a still");
        assert_eq!((frame.width, frame.height), (32, 18));
        assert!(still_with(&path, 32, 0.5, Some("no-such-still-decoder")).is_ok());
        assert!(!decoder_failed_before(&DECODER_FAILED, kind));
        assert!(DECODER_FAILED.lock().unwrap().iter().all(|failure| failure.kind != kind), "no failure recorded");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A short grey video FFmpeg plays, in a folder of the test's own; `None` (said) on a
    /// computer without FFmpeg.
    fn grey_video(test: &str, seconds: u32) -> Option<(PathBuf, PathBuf)> {
        let Some(ffmpeg) = tool("ffmpeg") else {
            crate::skipped(&format!("FFmpeg isn't on this computer: {test} wasn't checked"));
            return None;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("grey.mkv");
        let made = Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", &format!("color=c=gray:s=64x36:r=30:d={seconds}")])
            .args(["-c:v", "ffv1"])
            .arg(&path)
            .status()
            .expect("FFmpeg runs");
        assert!(made.success(), "the video is made");
        Some((dir, path))
    }

    #[test]
    fn a_loop_with_playback_points_starts_ffmpeg_once_at_its_start_point() {
        let Some((dir, path)) = grey_video("initial-loop-range", 2) else { return };
        let open = |begin| Player::open_with(&path, false, Arc::default(), begin, None, Duration::ZERO).expect("opens");
        let wait_for_start = |player: &Player, starts| {
            let until = Instant::now() + Duration::from_secs(10);
            while (!player.ready() || player.told(|told| told.starts) < starts) && Instant::now() < until {
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(player.ready() && player.problem().is_none(), "{:?}", player.problem());
            assert_eq!(player.told(|told| told.starts), starts);
        };
        // Reproduce the old ordering by delivering the looping ask after the first start.
        let mut late = open(Begin::default());
        wait_for_start(&late, 1);
        late.set_looping(true);
        wait_for_start(&late, 2);
        assert!(std::iter::from_fn(|| late.take_note()).any(|note| note.ends_with("for looping turned on")));
        drop(late);

        let range = crate::PlaybackRange { starts_at: Some(0.5), ends_at: Some(1.0) };
        let begin = Begin { looping: true, range };
        let engine = open(begin);
        wait_for_start(&engine, 1);
        let (slot, told, pace) = (engine.slot.clone(), engine.told.clone(), engine.pace.clone());
        let picture_at = || slot.lock().unwrap().frame.take().map(|frame| frame.at);
        assert_eq!(picture_at(), range.starts_at, "the first picture is at the start point");
        let mut player =
            crate::Player::with(crate::Engine::Ffmpeg(Box::new(engine)), &path, crate::Lend::Rows, pace, begin);
        player.play();
        let until = Instant::now() + Duration::from_secs(10);
        let mut played = false;
        loop {
            let ended = player.ended();
            if let Some(at) = picture_at() {
                assert!((0.5..1.0).contains(&at), "a picture outside the playback points: {at}");
                played |= at >= 0.75;
            }
            if ended || Instant::now() >= until {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(played && player.ended(), "the first pass played to its end point");
        assert_eq!(tell(&told, |told| told.starts), 1);
        player.tick();
        let until = Instant::now() + Duration::from_secs(10);
        while tell(&told, |told| told.starts) < 2 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        // The next pass starts at the range's start, as shown by the new run.
        let (starts, from) = tell(&told, |told| (told.starts, told.run.as_ref().map(|run| run.from)));
        assert_eq!((starts, from), (2, range.starts_at));
        assert!(!player.ended());
        drop(player);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Opening a video, and everything asked of it after, never waits for FFmpeg: with FFmpeg
    /// a second and a half slow to answer, the calls return at once, the video says nothing of
    /// itself yet, and it plays once FFmpeg has answered, started once for all that was asked.
    #[test]
    fn opening_a_video_never_waits_for_ffmpeg() {
        let Some((dir, path)) = grey_video("slow-open", 2) else { return };
        const SLOW: Duration = Duration::from_millis(1500);
        let asked = Instant::now();
        let begin = Begin { looping: true, ..Default::default() };
        let mut player =
            Player::open_with(&path, false, Arc::default(), begin, HARDWARE, SLOW).expect("the video opens");
        player.set_volume(0.0);
        player.play();
        let (fps, length, position, playing) = (player.fps(), player.duration(), player.position(), player.playing());
        let _ = (player.ended(), player.problem(), player.asked(), player.take_note(), player.tick());
        let took = asked.elapsed();
        assert!(took < Duration::from_millis(250), "opening and asking took {took:?}, with FFmpeg {SLOW:?} slow");
        assert!(!player.ready(), "no picture has come yet");
        assert_eq!((fps, length, position, playing), (0.0, None, 0.0, true), "nothing is known of it yet");
        assert!(player.frames().next().is_none());
        while !player.ready() && asked.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(player.tick());
        }
        let came = asked.elapsed();
        assert!(player.ready() && came >= SLOW, "its first picture came after FFmpeg answered: {came:?}");
        assert_eq!(player.problem(), None);
        assert_eq!(player.fps(), 30.0);
        assert!(player.duration().is_some_and(|length| (length - 2.0).abs() < 0.1), "{:?}", player.duration());
        assert!(player.frames().next().is_some(), "a picture is there to take");
        assert_eq!(player.told(|told| told.starts), 1, "FFmpeg was started once for opening, looping and playing");
        let notes: Vec<String> = std::iter::from_fn(|| player.take_note()).collect();
        assert!(notes.iter().any(|note| note.starts_with("opened ") && note.contains("to start FFmpeg")), "{notes:?}");
        // Going to a time is where it is at once, and FFmpeg follows.
        player.seek(1.0);
        assert!((player.position() - 1.0).abs() < 0.001, "{}", player.position());
        // Letting it go ends FFmpeg without holding the caller.
        let letting_go = Instant::now();
        drop(player);
        assert!(letting_go.elapsed() < Duration::from_millis(50), "{:?}", letting_go.elapsed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A video opened a second time, unchanged, starts FFmpeg without asking ffprobe again, and
    /// the log says so; written again, it is asked again.
    #[test]
    fn a_video_opened_again_is_not_asked_what_it_is_again() {
        let Some((dir, path)) = grey_video("open-again", 1) else { return };
        let opened = |path: &Path| {
            let mut player =
                Player::open_with(path, false, Arc::default(), Begin::default(), None, Duration::ZERO).expect("opens");
            let asked = Instant::now();
            while !player.ready() && asked.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(player.tick().min(Duration::from_millis(20)));
            }
            assert!(player.ready() && player.problem().is_none(), "{:?}", player.problem());
            let notes: Vec<String> = std::iter::from_fn(|| player.take_note()).collect();
            notes.into_iter().find(|note| note.starts_with("opened ")).expect("the open is logged")
        };
        let first = opened(&path);
        assert!(first.contains("for FFmpeg to say what it is, ") && !first.contains("remembered"), "{first}");
        let again = opened(&path);
        assert!(again.contains("for FFmpeg to say what it is (remembered), "), "{again}");
        // Written again (a second longer): asked again.
        let ffmpeg = tool("ffmpeg").expect("made the video");
        let made = Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=64x36:r=30:d=2", "-c:v", "ffv1"])
            .arg(&path)
            .status()
            .expect("FFmpeg runs");
        assert!(made.success());
        let changed = opened(&path);
        assert!(!changed.contains("remembered"), "{changed}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A video that has played to its end stays on its last picture when it is set to loop after
    /// (what happens at the end is chosen for the next end): FFmpeg isn't started again and the
    /// place stays at the end. Play then starts it again from its beginning, going round.
    #[test]
    fn a_loop_chosen_after_the_end_waits_for_play() {
        let Some((dir, path)) = grey_video("loop-after-end", 1) else { return };
        let mut player = Player::open_with(&path, false, Arc::default(), Begin::default(), None, Duration::ZERO)
            .expect("the video opens");
        player.set_volume(0.0);
        player.play();
        let began = Instant::now();
        while !player.ended() && began.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(player.tick().min(Duration::from_millis(20)));
        }
        assert!(player.ended(), "it played to its end");
        let starts = player.told(|told| told.starts);
        player.set_looping(true);
        let set = Instant::now();
        while set.elapsed() < Duration::from_millis(800) {
            std::thread::sleep(player.tick().min(Duration::from_millis(20)));
        }
        assert!(player.ended() && !player.playing(), "it stays at its end");
        assert_eq!(player.told(|told| told.starts), starts, "FFmpeg wasn't started again");
        assert!((player.position() - 1.0).abs() < 0.1, "still at its end: {}", player.position());
        player.play();
        let again = Instant::now();
        while again.elapsed() < Duration::from_millis(1500) {
            std::thread::sleep(player.tick().min(Duration::from_millis(20)));
        }
        assert!(player.playing() && !player.ended(), "Play starts it again, and it goes round now");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Each start of FFmpeg after a video's first is said with what asked for it, all of what
    /// was taken together, up to [`STARTS_SAID`] of them; the first, as it opens, isn't.
    #[test]
    fn a_start_of_ffmpeg_after_the_first_says_what_asked_for_it() {
        let after = Duration::from_millis(1234);
        assert_eq!(started_again_words("clip.mkv", 1, after, 0.0, &[]), None, "the open says itself");
        let why = ["a seek to 1.500 s (it was at 0.533 s)".to_owned(), "looping turned on".to_owned()];
        assert_eq!(
            started_again_words("clip.mkv", 2, after, 1.5, &why).as_deref(),
            Some(
                "FFmpeg started again for clip.mkv (start 2), 1.23 s after the video was asked for, from 1.500 s, for \
                 a seek to 1.500 s (it was at 0.533 s); looping turned on"
            )
        );
        let last = started_again_words("clip.mkv", STARTS_SAID + 1, after, 0.0, &why[1..]).expect("said");
        assert!(last.ends_with("for looping turned on; FFmpeg's later starts for this video aren't said one by one"));
        assert_eq!(started_again_words("clip.mkv", STARTS_SAID + 2, after, 0.0, &why), None);
        assert!(started_again_words("clip.mkv", 3, after, 0.0, &[]).expect("said").ends_with("for nothing said why"));
    }

    /// A playing video sought to another time, then set to loop, says each start of FFmpeg it
    /// made and why; opening it, looping and playing at once is one start and says none.
    #[test]
    fn a_video_sought_and_set_to_loop_says_why_ffmpeg_started_again() {
        let Some((dir, path)) = grey_video("started-again", 3) else { return };
        let mut player =
            Player::open_with(&path, false, Arc::default(), Begin::default(), None, Duration::ZERO).expect("opens");
        player.set_volume(0.0);
        player.play();
        let mut notes = Vec::new();
        let mut gather = |player: &mut Player, until: &dyn Fn(&[String]) -> bool| {
            let began = Instant::now();
            while !until(&notes) && began.elapsed() < Duration::from_secs(20) {
                std::thread::sleep(player.tick().min(Duration::from_millis(20)));
                notes.extend(std::iter::from_fn(|| player.take_note()));
            }
            notes.clone()
        };
        let seen =
            gather(&mut player, &|notes: &[String]| notes.iter().any(|note| note.starts_with("the first picture")));
        assert!(!seen.iter().any(|note| note.starts_with("FFmpeg started again")), "{seen:?}");
        player.seek(1.5);
        let again = |notes: &[String], n: u32| {
            notes.iter().any(|note| note.starts_with(&format!("FFmpeg started again for grey.mkv (start {n})")))
        };
        let seen = gather(&mut player, &|notes: &[String]| again(notes, 2));
        let sought = seen.iter().find(|note| note.contains("(start 2)")).expect("the seek's start is said");
        assert!(sought.contains("from 1.500 s, for a seek to 1.500 s (it was at "), "{sought}");
        player.set_looping(true);
        let seen = gather(&mut player, &|notes: &[String]| again(notes, 3));
        let looped = seen.iter().find(|note| note.contains("(start 3)")).expect("the loop's start is said");
        assert!(looped.ends_with("for looping turned on"), "{looped}");
        assert_eq!(player.told(|told| told.starts), 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_time_less_than_a_picture_away_is_where_the_video_is() {
        assert!(within_a_picture(1.0, 1.0, 25.0));
        assert!(within_a_picture(1.0, 1.039, 25.0) && within_a_picture(1.039, 1.0, 25.0));
        assert!(!within_a_picture(1.0, 1.041, 25.0));
        assert!(within_a_picture(5.0, 5.9, 0.0), "no rate known: a second");
        assert!(!within_a_picture(5.0, 6.1, 0.0));
    }

    /// A seek to where a video is doesn't start FFmpeg again, and leaves nothing waiting: the
    /// video goes on from there and still plays to its end. Setting it not to loop, as it
    /// already doesn't, starts nothing either. A seek elsewhere does start it again. Paused for
    /// the seek, so where it is stays put however slowly this computer takes the ask.
    #[test]
    fn a_seek_to_where_the_video_is_goes_on_without_starting_ffmpeg_again() {
        let Some((dir, path)) = grey_video("seek-where-it-is", 2) else { return };
        let mut player =
            Player::open_with(&path, false, Arc::default(), Begin::default(), None, Duration::ZERO).expect("opens");
        player.set_volume(0.0);
        player.play();
        let began = Instant::now();
        while !player.ready() && began.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(player.tick().min(Duration::from_millis(20)));
        }
        assert!(player.ready() && player.problem().is_none(), "{:?}", player.problem());
        std::thread::sleep(Duration::from_millis(300));
        player.pause();
        let (paused, mut at) = (Instant::now(), player.position());
        loop {
            std::thread::sleep(Duration::from_millis(50));
            let now = player.position();
            if (now - at).abs() < 1e-9 || paused.elapsed() > Duration::from_secs(10) {
                break;
            }
            at = now;
        }
        assert!(at > 0.2, "it played before the pause: at {at}");
        player.seek(at);
        player.set_looping(false);
        let sought = Instant::now();
        while player.told(|told| told.seeks) < 1 && sought.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(player.told(|told| (told.starts, told.seeks)), (1, 1), "the seek was made, and FFmpeg not started");
        assert!((player.position() - at).abs() < 0.001, "still where it was: {} after {at}", player.position());
        player.play();
        let until = Instant::now();
        while !player.ended() && until.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(player.tick().min(Duration::from_millis(20)));
        }
        assert!(player.ended(), "it went on and played to its end: at {}", player.position());
        assert_eq!(player.told(|told| told.starts), 1);
        player.seek(0.5);
        let sought = Instant::now();
        while player.told(|told| told.starts) < 2 && sought.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(player.told(|told| told.starts), 2, "a seek elsewhere starts FFmpeg there");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A video sought before it ever played, then played, as the second copy of an
    /// announcement's video is: its place moves on from where it was sought to.
    #[test]
    fn a_video_sought_before_it_played_moves_on_from_there_once_played() {
        let Some((dir, path)) = grey_video("sought-then-played", 4) else { return };
        let begin = Begin { looping: true, ..Begin::default() };
        let mut player = Player::open_with(&path, false, Arc::default(), begin, None, Duration::ZERO).expect("opens");
        player.set_volume(0.0);
        player.seek(1.0);
        let began = Instant::now();
        while !player.ready() && began.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(player.tick().min(Duration::from_millis(20)));
        }
        assert!(player.ready() && player.problem().is_none(), "{:?}", player.problem());
        std::thread::sleep(Duration::from_millis(300));
        assert!((player.position() - 1.0).abs() < 0.05, "it waits where it was sought to: {}", player.position());
        player.play();
        std::thread::sleep(Duration::from_millis(800));
        let (at, said) = (player.position(), player.told(|told| (told.starts, told.seeks)));
        assert!(at > 1.3 && at < 2.5, "played, it moves on from there: at {at} ({said:?})");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A video for the looping checks, in a folder of the test's own: `seconds` long at 30
    /// pictures a second, each as red as twice its number (stored losslessly), so a picture
    /// says which it is; with `sound` seconds of silence beside it when asked, and with no
    /// lengths in it at all when `piped` (written as a program writing to a pipe does). `None`
    /// (said) on a computer without FFmpeg.
    fn numbered_video(test: &str, seconds: u32, sound: Option<u32>, piped: bool) -> Option<(PathBuf, PathBuf)> {
        let Some(ffmpeg) = tool("ffmpeg") else {
            crate::skipped(&format!("FFmpeg isn't on this computer: {test} wasn't checked"));
            return None;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-{test}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("numbered.mkv");
        let mut make = Command::new(ffmpeg);
        make.args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("color=c=black:s=64x36:r=30:d={seconds},format=rgb24,geq=r='N*2':g='128':b='0'"));
        if let Some(sound) = sound {
            make.args(["-f", "lavfi", "-t", &sound.to_string(), "-i", "anullsrc=r=48000:cl=stereo", "-c:a", "flac"]);
        }
        make.args(["-c:v", "ffv1"]);
        let made = if piped {
            make.args(["-f", "matroska", "pipe:1"]).stdout(std::fs::File::create(&path).unwrap()).status()
        } else {
            make.arg(&path).status()
        };
        assert!(made.expect("FFmpeg runs").success(), "the video is made");
        Some((dir, path))
    }

    /// The number of a numbered video's picture (see [`numbered_video`]).
    fn number(frame: &Frame) -> u32 {
        let middle = (frame.height as usize / 2 * frame.width as usize + frame.width as usize / 2) * 4;
        u32::from(frame.rgba[middle]) / 2
    }

    /// What the screens saw of a numbered video, looked at every 2 ms.
    struct Watched {
        /// Each new picture's number, and when it came.
        pictures: Vec<(Duration, u32)>,
        /// The longest while the player's place read more than 0.1 s before the picture on
        /// screen.
        behind: Duration,
        /// The furthest the place read.
        furthest: f64,
    }

    impl Watched {
        /// The passes the pictures made: a pass ends where the next picture's number is lower.
        fn passes(&self) -> Vec<&[(Duration, u32)]> {
            self.pictures.chunk_by(|a, b| b.1 >= a.1).collect()
        }

        /// How long the last picture of each pass stayed up before the next pass's first came.
        fn holds(&self) -> Vec<Duration> {
            self.passes().windows(2).map(|two| two[1][0].0 - two[0][two[0].len() - 1].0).collect()
        }
    }

    /// Looks at a video for `watch`: `look` is given the time since the start, does what it
    /// will, and says where the player is and the newest picture, if one came.
    fn watch(watch: Duration, mut look: impl FnMut(Duration) -> (f64, Option<Frame>)) -> Watched {
        let began = Instant::now();
        let mut seen = Watched { pictures: Vec::new(), behind: Duration::ZERO, furthest: 0.0 };
        let mut behind_since: Option<Instant> = None;
        while began.elapsed() < watch {
            let (at, frame) = look(began.elapsed());
            if let Some(frame) = frame {
                seen.pictures.push((began.elapsed(), number(&frame)));
            }
            seen.furthest = seen.furthest.max(at);
            if let Some(&(_, shown)) = seen.pictures.last() {
                if at + 0.1 < f64::from(shown) / 30.0 {
                    let since = *behind_since.get_or_insert_with(Instant::now);
                    seen.behind = seen.behind.max(since.elapsed());
                } else {
                    behind_since = None;
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        seen
    }

    /// Plays a looping video of 4 s with sound on a computer whose sound output is `first` (or
    /// none): what there was is gone at 1 s, the video goes round, is sought at 6 s, and another
    /// output comes at 8 s. Its pictures keep to the computer's clock throughout: in one run of up to
    /// three, as a busy computer alone holds a picture up now and then. All else must be right in every run.
    fn plays_on_with_no_sound_output(test: &str, first: Option<u32>) {
        let mut late = Vec::new();
        while late.len() < 3 {
            match played_with_no_sound_output(test, first) {
                Ok(()) => return,
                Err(why) => late.push(why),
            }
        }
        panic!("three runs of three were late: {late:#?}");
    }

    /// One run of it: an error is a picture that stood or came off the clock.
    fn played_with_no_sound_output(test: &str, first: Option<u32>) -> Result<(), String> {
        let Some((dir, path)) = numbered_video(test, 4, Some(4), false) else { return Ok(()) };
        let _plays = crate::sound::tests::plays_into_the_mix();
        let outputs = crate::sound::tests::Fake::default();
        outputs.change(first, None);
        let stop = AtomicBool::new(false);
        let (asks, asked) = std::sync::mpsc::channel();
        let (going, gone) = std::sync::mpsc::channel::<()>();
        let (told, slot): (Arc<Mutex<Told>>, Arc<Mutex<Slot>>) = Default::default();
        let (came, pace): (Arc<OnceLock<Instant>>, Arc<crate::pace::Pace>) = Default::default();
        let opening = Opening {
            path: path.clone(),
            planes: false,
            hardware: None,
            begin: Begin { looping: true, ..Default::default() },
            wait: Duration::ZERO,
            slot: slot.clone(),
            first: came.clone(),
            pace: pace.clone(),
            played: false,
        };
        let mut player = Player {
            looping: true,
            paused: true,
            seeks: 0,
            sought: 0.0,
            told: told.clone(),
            slot,
            first: came,
            pace,
            asks: Some(asks),
            gone,
        };
        let (seen, sought_at, by_first, by_second, still_gone) = std::thread::scope(|scope| {
            let stops = crate::sound::tests::Stops(&stop);
            scope.spawn(|| outputs.play_on(&stop));
            let stand_in = outputs.clone();
            scope.spawn(move || {
                let _going = going;
                crate::sound::tests::STAND_IN.set(Some(stand_in));
                play_on_this_thread(opening, &asked, &told);
            });
            let frames = player.frames();
            player.play();
            let (mut lost, mut sought, mut back) = (false, None, false);
            let seen = watch(Duration::from_secs(10), |at| {
                if !lost && at >= Duration::from_secs(1) {
                    outputs.change(None, first);
                    lost = true;
                }
                if sought.is_none() && at >= Duration::from_secs(6) {
                    player.seek(1.0);
                    sought = Some(at);
                }
                if !back && at >= Duration::from_secs(8) {
                    outputs.change(Some(2), None);
                    back = true;
                }
                (player.position(), frames.next())
            });
            let still_gone = player.told(|told| told.problem.clone());
            drop(player);
            drop(stops);
            (seen, sought.unwrap(), outputs.played(1), outputs.played(2), still_gone)
        });
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(still_gone, None);
        assert_eq!(by_first > 0, first.is_some(), "the output it began with took its sound");
        assert!(by_second > 24_000, "the output that came later plays it: {by_second} frames");
        let pictures = &seen.pictures;
        assert!(pictures.len() > 200, "it played: {} pictures", pictures.len());
        // Never standing: neither as the output went, nor going round, nor as the next came. The
        // seek starts FFmpeg again, which takes a moment.
        let mut late = None;
        for two in pictures.windows(2) {
            let stood = two[1].0 - two[0].0;
            let said = || format!("it stood on picture {} from {:?} to {:?}", two[0].1, two[0].0, two[1].0);
            if two[1].0 > sought_at && two[0].0 <= sought_at + Duration::from_millis(100) {
                assert!(stood < GO_ROUND_HOLD, "at the seek {}", said());
            } else if stood >= Duration::from_millis(300) {
                late.get_or_insert_with(said);
            }
        }
        // And at the pace of the clock, before the seek and after it.
        let (before, after): (Vec<_>, Vec<_>) =
            pictures.iter().copied().partition(|(at, _)| *at <= sought_at + Duration::from_millis(100));
        let before: Vec<_> = before.into_iter().filter(|(at, _)| *at <= sought_at).collect();
        assert!(after[0].1.abs_diff(30) <= 3, "it went to 1 s: picture {}", after[0].1);
        for (what, pictures) in [("before the seek", before), ("after the seek", after)] {
            let (began, from) = pictures[0];
            for (at, number) in &pictures {
                let due = f64::from(from) / 30.0 + (*at - began).as_secs_f64();
                let off = (f64::from(*number) / 30.0 - due).rem_euclid(4.0);
                let off = off.min(4.0 - off);
                if off >= 0.25 {
                    late.get_or_insert_with(|| {
                        format!("{what}, picture {number} came {off:.2} s off the clock, at {at:?}")
                    });
                }
            }
        }
        late.map_or(Ok(()), Err)
    }

    /// A video keeps playing by the computer's clock while there is no sound output: its pictures
    /// don't wait for a sound card that isn't there, whatever is asked of it meanwhile, and its
    /// sound joins in when an output comes. Here it is opened with none.
    #[test]
    fn a_video_opened_with_no_sound_output_plays_on_by_the_clock() {
        plays_on_with_no_sound_output("no-output", None);
    }

    /// The same for one whose output goes away while it plays. (It stood on its first picture
    /// from the next seek on: its clock starts with its sound, which nothing took.)
    #[test]
    fn a_video_whose_sound_output_goes_away_plays_on_by_the_clock() {
        plays_on_with_no_sound_output("output-gone", Some(1));
    }

    /// The longest a looping video's last picture may stay up while its next pass is started
    /// afresh. Measured on a Mac mini (M4 Pro, FFmpeg 8.1) busy with other builds: 31 to 65 ms
    /// for these small videos, against 29 to 40 ms between two pictures FFmpeg takes round by
    /// itself. The bound leaves room for a slower computer, slower to start FFmpeg, and for
    /// GitHub's.
    const GO_ROUND_HOLD: Duration = Duration::from_millis(1000);

    /// A pass that went round from the very start and was whole: frame 0 first (or the one
    /// after, on a busy computer), the last frames reached, and most pictures between shown.
    fn assert_whole_pass(pass: &[(Duration, u32)], last: u32, what: &str) {
        let numbers: Vec<u32> = pass.iter().map(|(_, n)| *n).collect();
        assert!(numbers[0] <= 1, "{what}: began at picture {}, not at the start: {numbers:?}", numbers[0]);
        assert!(
            numbers[numbers.len() - 1] + 2 >= last,
            "{what}: ended at picture {}: {numbers:?}",
            numbers[numbers.len() - 1]
        );
        assert!(numbers.len() as u32 * 10 >= last * 8, "{what}: only {} pictures: {numbers:?}", numbers.len());
        let long = pass[pass.len() - 1].0 - pass[0].0;
        let expected = Duration::from_secs_f64(f64::from(last) / 30.0);
        assert!(long + Duration::from_millis(200) >= expected, "{what}: lasted {long:?}, not {expected:?}");
    }

    /// A video playing without looping, set to loop part way in, plays to its end and then goes
    /// round from its very first picture, every pass after whole. (Taken round by FFmpeg itself
    /// from part way in, it went on from about where that run began, never from the start, and
    /// its passes after were short; on a long video the screens stood on its last picture for
    /// seconds first.) The place never reads earlier than the picture on screen, and the stand
    /// on the last picture while the next pass starts is counted in the pace.
    #[test]
    fn a_video_set_to_loop_part_way_in_goes_round_from_its_start() {
        let Some((dir, path)) = numbered_video("loop-part-way", 4, None, false) else { return };
        let mut player =
            Player::open_with(&path, false, Arc::default(), Begin::default(), None, Duration::ZERO).expect("opens");
        let (frames, pace) = (player.frames(), player.pace.clone());
        // Told as the video's player tells it, once FFmpeg has said.
        pace.set_fps(30.0);
        player.play();
        let mut set = false;
        let seen = watch(Duration::from_secs(11), |_| {
            if !set && player.position() >= 2.5 {
                player.set_looping(true);
                set = true;
            }
            (player.position(), frames.next())
        });
        let notes: Vec<String> = std::iter::from_fn(|| player.take_note()).collect();
        let (starts, goes_round) =
            player.told(|told| (told.starts, told.run.as_ref().map(|run| run.course.goes_round)));
        let minute = pace.take(true).expect("it played");
        let _ = std::fs::remove_dir_all(&dir);

        let passes = seen.passes();
        assert!(passes.len() >= 3, "it went round twice: {:?}", seen.pictures);
        let first = passes[0];
        assert!(first.iter().any(|(_, n)| (74..=77).contains(n)) && first[first.len() - 1].1 >= 117, "{first:?}");
        assert_whole_pass(passes[1], 119, "the pass after looping was turned on");
        assert!(passes[2][0].1 <= 1, "the next pass began at its start too: {:?}", passes[2]);
        let holds = seen.holds();
        eprintln!("set to loop at 2.5 s: the last picture held {:?} as it went round, then {:?}", holds[0], holds[1]);
        assert!(holds[0] < GO_ROUND_HOLD, "the last picture stood {:?} as the next pass started", holds[0]);
        assert!(holds[1] < Duration::from_millis(250), "FFmpeg took it round by itself after: {:?}", holds[1]);
        assert!(seen.behind < Duration::from_millis(150), "the place read before the picture for {:?}", seen.behind);
        assert!(seen.furthest <= 4.01, "the place went past the end: {}", seen.furthest);
        // Opened, started again for looping, then once more from the start, which FFmpeg takes
        // round by itself.
        assert_eq!((starts, goes_round), (3, Some(true)), "{notes:?}");
        assert!(
            notes.iter().any(|note| note.ends_with("for it reached its end, and goes round from its start")),
            "{notes:?}"
        );
        assert!(minute.longest_gap + Duration::from_millis(5) >= holds[0], "the stand is in the pace: {minute:?}");
    }

    /// A looping video sought part way in plays to its end from there and goes round from its
    /// very first picture, every pass after whole.
    #[test]
    fn a_looping_video_sought_part_way_in_goes_round_from_its_start() {
        let Some((dir, path)) = numbered_video("loop-sought", 4, None, false) else { return };
        let begin = Begin { looping: true, ..Default::default() };
        let mut player = Player::open_with(&path, false, Arc::default(), begin, None, Duration::ZERO).expect("opens");
        let frames = player.frames();
        player.play();
        let mut sought = false;
        let seen = watch(Duration::from_secs(9), |_| {
            if !sought && player.position() >= 0.3 {
                player.seek(2.5);
                sought = true;
            }
            (player.position(), frames.next())
        });
        let starts = player.told(|told| told.starts);
        let _ = std::fs::remove_dir_all(&dir);

        let passes = seen.passes();
        assert!(passes.len() >= 3, "it went round twice: {:?}", seen.pictures);
        assert!(passes[0].iter().any(|(_, n)| (75..=77).contains(n)), "it went to 2.5 s: {:?}", passes[0]);
        assert_whole_pass(passes[1], 119, "the pass after the seek");
        assert!(passes[2][0].1 <= 1, "the next pass began at its start too: {:?}", passes[2]);
        let holds = seen.holds();
        eprintln!("sought to 2.5 s: the last picture held {:?} as it went round, then {:?}", holds[0], holds[1]);
        assert!(holds[0] < GO_ROUND_HOLD && holds[1] < Duration::from_millis(250), "{holds:?}");
        assert!(seen.behind < Duration::from_millis(150), "the place read before the picture for {:?}", seen.behind);
        assert_eq!(starts, 3, "opened, sought, and once more from the start");
    }

    /// A looping video asked to join its start (one opened to take over from another that
    /// plays), sought part way in: it goes round at its end in place, with no new start of
    /// FFmpeg there and no stand, and every pass after is whole.
    #[test]
    fn a_looping_video_that_joins_its_start_goes_round_in_place_from_part_way_in() {
        let Some((dir, path)) = numbered_video("loop-joined", 4, None, false) else { return };
        let begin = Begin { looping: true, ..Default::default() };
        let mut player = Player::open_with(&path, false, Arc::default(), begin, None, Duration::ZERO).expect("opens");
        let frames = player.frames();
        player.join_start();
        player.play();
        let mut sought = false;
        let seen = watch(Duration::from_secs(9), |_| {
            if !sought && player.position() >= 0.3 {
                player.seek(2.5);
                sought = true;
            }
            (player.position(), frames.next())
        });
        let (starts, goes_round) =
            player.told(|told| (told.starts, told.run.as_ref().map(|run| run.course.goes_round)));
        let restarts = player.restarts_at_end();
        let _ = std::fs::remove_dir_all(&dir);

        let passes = seen.passes();
        assert!(passes.len() >= 3, "it went round twice: {:?}", seen.pictures);
        assert!(passes[0].iter().any(|(_, n)| (75..=77).contains(n)), "it went to 2.5 s: {:?}", passes[0]);
        assert!(passes[0][passes[0].len() - 1].1 >= 117, "it played to its end from there: {:?}", passes[0]);
        assert_whole_pass(passes[1], 119, "the pass after the seek");
        assert!(passes[2][0].1 <= 1, "the next pass began at its start too: {:?}", passes[2]);
        let holds = seen.holds();
        eprintln!(
            "joined, sought to 2.5 s: the last picture held {:?} as it went round, then {:?}",
            holds[0], holds[1]
        );
        assert!(holds[0] < Duration::from_millis(250) && holds[1] < Duration::from_millis(250), "{holds:?}");
        assert!(seen.furthest <= 4.01, "the place went past the end: {}", seen.furthest);
        assert_eq!((starts, goes_round), (2, Some(true)), "opened and sought: no start at its end");
        assert!(!restarts);
    }

    /// A video looping from its start is taken round by FFmpeg itself, as before: one start of
    /// FFmpeg, asked to go round, and no stand at its ends; the place goes round with its
    /// pictures.
    #[test]
    fn a_video_looping_from_its_start_is_taken_round_by_ffmpeg_with_no_stand() {
        let Some((dir, path)) = numbered_video("loop-from-start", 4, None, false) else { return };
        let begin = Begin { looping: true, ..Default::default() };
        let mut player = Player::open_with(&path, false, Arc::default(), begin, None, Duration::ZERO).expect("opens");
        let frames = player.frames();
        player.play();
        let seen = watch(Duration::from_secs_f64(9.5), |_| (player.position(), frames.next()));
        let (starts, goes_round) =
            player.told(|told| (told.starts, told.run.as_ref().map(|run| run.course.goes_round)));
        let notes: Vec<String> = std::iter::from_fn(|| player.take_note()).collect();
        let _ = std::fs::remove_dir_all(&dir);

        let passes = seen.passes();
        assert!(passes.len() >= 3, "it went round twice: {:?}", seen.pictures);
        assert_whole_pass(passes[0], 119, "the first pass");
        assert_whole_pass(passes[1], 119, "the second pass");
        assert!(passes[2][0].1 <= 1, "{:?}", passes[2]);
        let holds = seen.holds();
        eprintln!("looping from the start: {holds:?} between the passes");
        assert!(holds.iter().all(|hold| *hold < Duration::from_millis(250)), "{holds:?}");
        assert_eq!((starts, goes_round), (1, Some(true)), "FFmpeg was started once, to go round by itself: {notes:?}");
        assert!(!notes.iter().any(|note| note.starts_with("FFmpeg started again")), "{notes:?}");
        assert!(seen.behind < Duration::from_millis(150), "the place read before the picture for {:?}", seen.behind);
        assert!(seen.furthest < 4.0, "the place goes round at the pictures' end: {}", seen.furthest);
    }

    /// H.264 in an .avi goes round and round too. (Taken round by FFmpeg itself it stood on its last
    /// picture after the first pass, for ever, with a processor core busy.)
    #[test]
    fn a_looping_video_whose_file_keeps_no_times_goes_round() {
        if tool("ffmpeg").is_none() || tool("ffprobe").is_none() {
            crate::skipped("FFmpeg isn't on this computer: a looping .avi wasn't checked");
            return;
        }
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata/b-pictures.avi");
        // (It has 50 pictures and lasts two seconds.)
        let began = Instant::now();
        let (pictures, player) = watched(&path, true, Duration::from_secs(12), 110);
        eprintln!("an .avi looping: {pictures} pictures in {:?}", began.elapsed());
        assert_eq!(pictures, 110, "it went round twice: {:?}, {}", player.problem(), player.asked());
    }

    /// A looping video with a start point goes round from that point every time, its first pass
    /// too, with no long stand on its last picture (the player starts each pass there itself).
    #[test]
    fn a_looping_video_with_a_start_point_goes_round_from_it_every_time() {
        let Some((dir, path)) = numbered_video("loop-start-point", 4, None, false) else { return };
        let range = crate::PlaybackRange { starts_at: Some(1.5), ends_at: None };
        let begin = Begin { looping: true, range };
        let engine = Player::open_with(&path, false, Arc::default(), begin, None, Duration::ZERO).expect("opens");
        let pace = engine.pace.clone();
        let mut player =
            crate::Player::with(crate::Engine::Ffmpeg(Box::new(engine)), &path, crate::Lend::Rows, pace, begin);
        let frames = player.frames();
        player.play();
        let seen = watch(Duration::from_secs(8), |_| {
            player.tick();
            (player.position(), frames.next())
        });
        let problem = player.problem();
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(problem, None);
        let passes = seen.passes();
        assert!(passes.len() >= 3, "it went round twice: {:?}", seen.pictures);
        for pass in &passes[..passes.len() - 1] {
            let numbers: Vec<u32> = pass.iter().map(|(_, n)| *n).collect();
            assert!((45..=46).contains(&numbers[0]), "a pass began at picture {}, not 45: {numbers:?}", numbers[0]);
            assert!(numbers[numbers.len() - 1] >= 117, "a pass ended at picture {}", numbers[numbers.len() - 1]);
        }
        let holds = seen.holds();
        // The place goes to the start point as the next pass is asked for (a seek), a moment
        // before its first picture comes: said, not checked.
        eprintln!(
            "a start point at 1.5 s: the last picture held {holds:?} as it went round; the place read before the \
             picture for {:?} at most",
            seen.behind
        );
        assert!(holds.iter().all(|hold| *hold < GO_ROUND_HOLD), "{holds:?}");
    }

    /// A looping video whose sound goes on two seconds longer than its pictures goes round at
    /// its pictures' end, every pass started afresh with its sound cut there, so the two start
    /// each pass together; the place goes round with the pictures. (Taken round by FFmpeg, its
    /// pictures went round at 3 s and its sound and place at 5 s.)
    #[test]
    fn a_looping_video_whose_sound_outlasts_its_pictures_goes_round_with_its_pictures() {
        let Some((dir, path)) = numbered_video("loop-long-sound", 3, Some(5), false) else { return };
        let info = probe(&path).expect("ffprobe reads it");
        assert!(info.pictures.is_some_and(|length| (length - 3.0).abs() < 0.01), "{info:?}");
        assert!(info.sound_length.is_some_and(|length| (length - 5.0).abs() < 0.01), "{info:?}");
        assert!(info.sound_outlasts_pictures() && !info.loops_itself_from(0.0));
        assert!(info.sound_limit(true, 0.0, None).is_some_and(|limit| (limit - 3.0).abs() < 0.01));
        let begin = Begin { looping: true, ..Default::default() };
        let mut player = Player::open_with(&path, false, Arc::default(), begin, None, Duration::ZERO).expect("opens");
        player.set_volume(0.0);
        let frames = player.frames();
        player.play();
        let seen = watch(Duration::from_secs(8), |_| (player.position(), frames.next()));
        let (starts, sound_output, problem) =
            player.told(|told| (told.starts, told.sound_output, told.problem.clone()));
        let notes: Vec<String> = std::iter::from_fn(|| player.take_note()).collect();
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(problem, None);
        let passes = seen.passes();
        assert!(passes.len() >= 3, "it went round twice: {:?}", seen.pictures);
        assert_whole_pass(passes[0], 89, "the first pass");
        assert_whole_pass(passes[1], 89, "the second pass");
        assert!(passes[2][0].1 <= 1, "{:?}", passes[2]);
        let holds = seen.holds();
        eprintln!("sound 2 s longer than the pictures: {holds:?} as it went round (sound output: {sound_output})");
        assert!(holds.iter().all(|hold| *hold < GO_ROUND_HOLD), "{holds:?}");
        assert!(seen.furthest < 3.05, "the place went round with the pictures, not the sound: {}", seen.furthest);
        assert!(seen.behind < Duration::from_millis(150), "the place read before the picture for {:?}", seen.behind);
        assert!(starts >= 3, "each pass a start of its own: {starts} ({notes:?})");
    }

    /// A looping video sought past its pictures' end (a file whose sound goes on longer, sought
    /// to its whole length, or one that says no length at all, sought far on) goes round from its
    /// start, with nothing said to be wrong: FFmpeg gives no picture from there.
    #[test]
    fn a_looping_video_sought_past_its_pictures_end_goes_round() {
        for (test, sound, piped, to) in
            [("loop-past-sound", Some(5), false, None), ("loop-past-piped", None, true, Some(10.0))]
        {
            let Some((dir, path)) = numbered_video(test, 3, sound, piped) else { return };
            let begin = Begin { looping: true, ..Default::default() };
            let mut player =
                Player::open_with(&path, false, Arc::default(), begin, None, Duration::ZERO).expect("opens");
            player.set_volume(0.0);
            let frames = player.frames();
            player.play();
            let mut sought = false;
            // Its start and the one after the seek take a second or more each on a busy computer.
            let seen = watch(Duration::from_secs(6), |_| {
                if !sought && player.position() >= 0.3 {
                    player.seek(to.or(player.duration()).expect("a length to seek to"));
                    sought = true;
                }
                (player.position(), frames.next())
            });
            let problem = player.problem();
            let _ = std::fs::remove_dir_all(&dir);
            assert_eq!(problem, None, "{test}");
            let passes = seen.passes();
            assert!(passes.len() >= 2 && passes[1][0].1 <= 1, "{test}: it went round from the start: {passes:?}");
            assert!(passes[1].len() > 30, "{test}: and played on: {passes:?}");
        }
    }

    /// Where a video that doesn't loop is started when it is moved to its end: on its last two
    /// pictures, before its end point or its pictures' end, however few it has a second; a run from
    /// there begins at their end.
    #[test]
    fn a_place_past_the_last_picture_is_the_last_picture() {
        let near = |at: f64, wanted: f64| assert!((at - wanted).abs() < 1e-9, "{at}, not {wanted}");
        near(within_its_pictures(12.0, 0.0, Some(12.0), Some(10.0), 25.0), 9.92);
        near(within_its_pictures(10.0, 0.0, Some(10.0), Some(10.0), 10.0), 9.8);
        near(within_its_pictures(10.0, 0.0, Some(10.0), Some(10.0), 60.0), 9.95);
        near(within_its_pictures(9.0, 0.0, Some(5.0), Some(10.0), 10.0), 4.8);
        near(within_its_pictures(7.0, 0.0, Some(12.0), Some(10.0), 25.0), 7.0);
        near(within_its_pictures(40.0, 0.0, None, None, 25.0), 40.0);
        near(within_its_pictures(9.99, 9.99, Some(12.0), Some(10.0), 25.0), 9.99);
        for fps in [1.0, 10.0, 25.0, 60.0] {
            let end = within_its_pictures(100.0, 0.0, Some(100.0), Some(90.0), fps);
            assert!(begins_at_their_end(end, Some(90.0), fps), "at {end}, {fps} a second");
            assert!(!begins_at_their_end(45.0, Some(90.0), fps), "in the middle");
            assert!(!begins_at_their_end(1000.0, None, fps), "no length said");
        }
    }

    /// Which runs that give no picture are their video at its end: begun near it, one that has played
    /// or of which FFmpeg says nothing wrong; begun elsewhere, only one of which both are true.
    #[test]
    fn a_run_without_a_picture_is_the_end_only_of_a_video_that_plays() {
        let nothing = "[out#0/rawvideo @ 0x1] Nothing was written into output file, because at least one of its \
                       streams received no packets.";
        assert!(named_nothing_wrong("") && named_nothing_wrong(nothing));
        let wrong = "clip.mkv: Invalid data found when processing input";
        assert!(!named_nothing_wrong(wrong));
        assert!(is_at_its_end(true, true, false, "") && is_at_its_end(true, true, true, nothing));
        assert!(is_at_its_end(true, true, true, wrong), "its last pictures are damaged");
        assert!(!is_at_its_end(true, true, false, wrong), "it has given no picture, and FFmpeg says why");
        assert!(is_at_its_end(true, false, true, ""), "its last picture stands long, or it says no length");
        assert!(!is_at_its_end(true, false, true, wrong) && !is_at_its_end(true, false, false, ""));
        assert!(!is_at_its_end(false, true, true, ""), "from its start");
    }

    /// Looks at a player until `done` says so, or for 20 s; returns the number of the newest
    /// picture that came, of a numbered video.
    fn look_until(player: &mut Player, mut done: impl FnMut(&Player, Option<u32>) -> bool) -> Option<u32> {
        let (frames, began, mut newest) = (player.frames(), Instant::now(), None);
        loop {
            // (Asked first: a picture put out before the end is then taken below.)
            let over = done(player, newest) || began.elapsed() > Duration::from_secs(20);
            newest = frames.next().map(|frame| number(&frame)).or(newest);
            if over {
                return newest;
            }
            std::thread::sleep(player.tick().min(Duration::from_millis(5)));
        }
    }

    /// A video that doesn't loop, moved to the end of its file, whose sound goes on after its
    /// pictures (or that says no length, moved far on), has played to its end: nothing is said to
    /// be wrong, its last picture stands, and it can be moved back and played.
    #[test]
    fn a_video_moved_past_its_last_picture_is_at_its_end() {
        for (test, sound, piped, to) in
            [("end-past-sound", Some(5), false, None), ("end-past-piped", None, true, Some(10.0))]
        {
            let Some((dir, path)) = numbered_video(test, 3, sound, piped) else { return };
            let mut player =
                Player::open_with(&path, false, Arc::default(), Begin::default(), None, Duration::ZERO).expect("opens");
            player.set_volume(0.0);
            player.play();
            look_until(&mut player, |player, newest| newest.is_some() && player.position() >= 0.3);
            player.seek(to.or(player.duration()).expect("a length to seek to"));
            let last = look_until(&mut player, |player, _| player.ended() || player.problem().is_some());
            assert_eq!(player.problem(), None, "{test}");
            assert!(player.ended() && !player.playing(), "{test}: it is at its end");
            if !piped {
                assert_eq!(last, Some(89), "{test}: its last picture stands");
                assert!((2.9..=5.0).contains(&player.position()), "{test}: at {}", player.position());
            }
            player.seek(1.0);
            let back = look_until(&mut player, |player, newest| {
                newest.is_some_and(|number| (30..89).contains(&number)) || player.problem().is_some()
            });
            assert_eq!(player.problem(), None, "{test}: moved back");
            assert!(back.is_some_and(|number| (30..89).contains(&number)), "{test}: it plays from there: {back:?}");
            drop(player);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// On the graphics chip, a run from a later place that gives nothing and says nothing is made
    /// once more on the processor, whose silence is the video's end; a looping video goes round at
    /// once, still on the chip.
    #[test]
    fn a_silent_run_on_the_chip_is_tried_on_the_processor_unless_it_loops() {
        for looping in [false, true] {
            // (Linux may leave the chip by itself for this file, which FFmpeg says a moment later.)
            if looping && cfg!(target_os = "linux") {
                continue;
            }
            let test = if looping { "silent-chip-loop" } else { "silent-chip" };
            let Some((dir, path)) = numbered_video(test, 3, None, true) else { return };
            let begin = Begin { looping, ..Begin::default() };
            let mut player =
                Player::open_with(&path, false, Arc::default(), begin, HARDWARE, Duration::ZERO).expect("opens");
            player.play();
            look_until(&mut player, |player, newest| newest.is_some() && player.position() >= 0.3);
            let (asked, starts) = (player.asked(), player.told(|told| told.starts));
            player.seek(10.0);
            look_until(&mut player, |player, _| {
                let round = looping && player.told(|told| told.starts) >= starts + 2;
                round || player.ended() || player.problem().is_some()
            });
            assert_eq!(player.problem(), None, "{test}");
            assert_eq!(player.ended(), !looping, "{test}");
            if looping {
                assert_eq!(player.asked(), asked, "it goes round as it was decoded");
            } else {
                assert!(player.asked().starts_with("decoding on the processor;"), "{}", player.asked());
            }
            drop(player);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// Moved to its end while paused, a video hasn't ended, whether it stands on its last picture
    /// or was moved past it in a file that says no length: what is to happen at its end waits until
    /// it plays on.
    #[test]
    fn a_paused_video_moved_to_its_end_ends_once_it_plays() {
        for (test, sound, piped, to) in
            [("end-paused", Some(5), false, None), ("end-paused-piped", None, true, Some(10.0))]
        {
            let Some((dir, path)) = numbered_video(test, 3, sound, piped) else { return };
            let mut player =
                Player::open_with(&path, false, Arc::default(), Begin::default(), None, Duration::ZERO).expect("opens");
            player.set_volume(0.0);
            look_until(&mut player, |player, _| player.ready());
            player.seek(to.or(player.duration()).expect("a length to seek to"));
            let last = look_until(&mut player, |player, newest| {
                let there = if piped { player.told(|told| told.seeks) == 1 } else { newest >= Some(88) };
                there || player.problem().is_some()
            });
            assert!(piped || last >= Some(88), "{test}: one of its last pictures is shown: {last:?}");
            // Time for FFmpeg to stop with no picture: no end, and no problem.
            let looked = Instant::now();
            look_until(&mut player, |player, _| {
                player.ended() || player.problem().is_some() || looked.elapsed() > Duration::from_secs(2)
            });
            assert_eq!(player.problem(), None, "{test}");
            assert!(!player.ended(), "{test}: paused, it hasn't ended");
            player.play();
            look_until(&mut player, |player, _| player.ended() || player.problem().is_some());
            assert_eq!(player.problem(), None, "{test}");
            assert!(player.ended(), "{test}: played on, it has");
            drop(player);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// The videos whose pictures' FFmpeg stops early, and after how many pictures at each of their
    /// next starts.
    static CUT_SHORT: Mutex<Vec<(PathBuf, VecDeque<usize>)>> = Mutex::new(Vec::new());

    /// FFmpeg's pictures up to so many bytes, then none: it is let go there, and stops.
    struct CutShort {
        out: Option<Box<dyn Read + Send>>,
        left: usize,
    }

    impl Read for CutShort {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            let most = into.len().min(self.left);
            if most == 0 {
                self.out = None;
            }
            let read = self.out.as_mut().map_or(Ok(0), |out| out.read(&mut into[..most]))?;
            self.left -= read;
            Ok(read)
        }
    }

    /// The pictures of this start of FFmpeg: only as many as a test asked for, as when FFmpeg stops
    /// part way.
    pub(super) fn cut_short(path: &Path, out: Box<dyn Read + Send>, frame_len: usize) -> Box<dyn Read + Send> {
        let mut cut = CUT_SHORT.lock().unwrap_or_else(PoisonError::into_inner);
        match cut.iter_mut().find(|(of, _)| of == path).and_then(|(_, after)| after.pop_front()) {
            Some(after) => Box::new(CutShort { out: Some(out), left: after * frame_len }),
            None => out,
        }
    }

    /// Plays a video as the app does, on the processor and without sound to be heard, for `seconds`:
    /// what was seen, whether it ended, and how many times FFmpeg was started.
    fn played_as_the_app_does(path: &Path, begin: Begin, seconds: u64) -> (Watched, bool, usize) {
        let engine = Player::open_with(path, false, Arc::default(), begin, None, Duration::ZERO).expect("opens");
        let (told, pace) = (engine.told.clone(), engine.pace.clone());
        let mut player =
            crate::Player::with(crate::Engine::Ffmpeg(Box::new(engine)), path, crate::Lend::Rows, pace, begin);
        player.set_volume(0.0);
        let frames = player.frames();
        player.play();
        let seen = watch(Duration::from_secs(seconds), |_| {
            player.tick();
            (player.position(), frames.next())
        });
        assert_eq!(player.problem(), None, "{begin:?}");
        (seen, player.ended(), tell(&told, |told| told.starts) as usize)
    }

    /// [`played_as_the_app_does`] a numbered video of four seconds, its FFmpeg stopping after so many
    /// pictures at each of its first starts (`cuts`).
    fn played_cut_short(
        test: &str,
        sound: Option<u32>,
        begin: Begin,
        cuts: &[usize],
        seconds: u64,
    ) -> Option<(Watched, bool, usize)> {
        let (dir, path) = numbered_video(test, 4, sound, false)?;
        let cuts = cuts.iter().copied().collect();
        CUT_SHORT.lock().unwrap_or_else(PoisonError::into_inner).push((path.clone(), cuts));
        let played = played_as_the_app_does(&path, begin, seconds);
        let _ = std::fs::remove_dir_all(&dir);
        Some(played)
    }

    /// A looping video whose FFmpeg, decoding on the processor, stops part way through a pass goes
    /// on from there to the pass's end, its place with its pictures, and only then goes round:
    /// stopped in its first pass or a later one, with sound or without, and stopped again later on.
    #[test]
    fn a_looping_video_whose_ffmpeg_stops_part_way_goes_on_from_there() {
        let begin = Begin { looping: true, ..Begin::default() };
        for (test, sound, cuts, seconds, stopped_in) in [
            ("loop-stops", None, &[60][..], 7, 0),
            ("loop-stops-sound", Some(4), &[60][..], 7, 0),
            ("loop-stops-later", None, &[165][..], 11, 1),
            ("loop-stops-twice", None, &[40, 35][..], 7, 0),
        ] {
            let Some((seen, _, starts)) = played_cut_short(test, sound, begin, cuts, seconds) else { return };
            let passes = seen.passes();
            assert!(passes.len() >= stopped_in + 2, "{test}: it went round: {:?}", seen.pictures);
            assert_whole_pass(passes[stopped_in], 119, test);
            assert!(passes[stopped_in + 1][0].1 <= 1, "{test}: then from its start: {:?}", passes[stopped_in + 1]);
            assert!(
                seen.behind < Duration::from_millis(150),
                "{test}: the place before the picture: {:?}",
                seen.behind
            );
            assert_eq!(starts, cuts.len() + 2, "{test}: opened, gone on, and from the start");
        }
    }

    /// One that stops at a pass's end (FFmpeg can't take every file round by itself), or that gives
    /// nothing more from where it stopped (a file cut short), goes round from its start.
    #[test]
    fn a_looping_video_with_no_more_to_give_goes_round_from_its_start() {
        let begin = Begin { looping: true, ..Begin::default() };
        for (test, cuts, last) in [("loop-no-round", &[120][..], 119), ("loop-cut-short", &[60, 0][..], 59)] {
            let Some((seen, _, starts)) = played_cut_short(test, None, begin, cuts, 9) else { return };
            let passes = seen.passes();
            assert!(passes.len() >= 2, "{test}: it went round: {:?}", seen.pictures);
            assert_whole_pass(passes[0], last, test);
            assert_whole_pass(passes[1], 119, test);
            assert_eq!(starts, cuts.len() + 1, "{test}");
        }
    }

    /// The same for a video between two points, which its player takes round, and for one that
    /// doesn't loop: it goes on to its end point, or its end, and has not ended before.
    #[test]
    fn a_video_between_points_whose_ffmpeg_stops_part_way_goes_on_from_there() {
        for (test, looping, starts_at, ends_at, last, seconds) in [
            ("points-stops", true, Some(0.5), None, 119, 5),
            ("points-stops-end", true, Some(0.5), Some(3.5), 104, 5),
            ("once-stops", false, None, None, 119, 8),
        ] {
            let begin = Begin { looping, range: crate::PlaybackRange { starts_at, ends_at } };
            let Some((seen, ended, starts)) = played_cut_short(test, None, begin, &[45], seconds) else { return };
            let passes = seen.passes();
            let first: Vec<u32> = passes[0].iter().map(|(_, n)| *n).collect();
            assert!(first[first.len() - 1] + 2 >= last, "{test}: it went on: {first:?}");
            let most = first.windows(2).map(|two| two[1] - two[0]).max();
            assert!(most < Some(30), "{test}: from where it was: {first:?}");
            assert_eq!(passes.len() > 1, looping, "{test}: {:?}", seen.pictures);
            if looping {
                assert!((15..=16).contains(&passes[1][0].1), "{test}: then from its start point: {:?}", passes[1]);
            }
            assert_eq!((ended, starts), (!looping, if looping { 3 } else { 2 }), "{test}");
        }
    }

    /// A file damaged at one place costs one more start of FFmpeg the first time only: stopped there
    /// again, the next time round, it goes round at once.
    #[test]
    fn a_place_with_nothing_after_it_is_gone_on_from_once() {
        let begin = Begin { looping: true, ..Begin::default() };
        let Some((seen, _, starts)) = played_cut_short("loop-damaged", None, begin, &[60, 0, 60], 11) else { return };
        let passes = seen.passes();
        assert!(passes.len() >= 3, "it went round twice: {:?}", seen.pictures);
        assert_whole_pass(passes[1], 59, "stopped there again");
        assert_whole_pass(passes[2], 119, "from its start");
        assert_eq!(starts, 4, "opened, gone on, and from the start twice");
    }

    #[test]
    fn a_stop_is_gone_on_from_unless_nothing_came_after_it_before() {
        let mut stops = Stops::default();
        assert!(stops.goes_on(20.0, false) && stops.goes_on(31.0, false), "each a stop of its own");
        assert!(!stops.goes_on(31.05, true), "nothing more came");
        assert!(!stops.goes_on(31.0, false) && stops.goes_on(20.0, false), "there it is known, and nowhere else");
        assert!(!stops.goes_on(20.05, true) && !stops.goes_on(20.3, false));
    }

    /// A video that goes on from another player, which gave its pictures, and has nothing more to give,
    /// with no error named (a file that says no length): it has ended, and isn't begun again from its
    /// start.
    #[test]
    fn a_video_taken_over_with_nothing_more_to_give_ends_at_once() {
        let Some((dir, path)) = numbered_video("taken-over-past", 3, None, true) else { return };
        let mut player =
            Player::start(&path, false, Arc::default(), Begin::default(), None, Duration::ZERO, true).expect("opens");
        player.seek(10.0);
        player.play();
        let newest = look_until(&mut player, |player, _| player.ended() || player.problem().is_some());
        let seen = (newest, player.ended(), player.problem(), player.told(|told| told.starts));
        drop(player);
        assert_eq!(seen, (None, true, None, 1), "none of its pictures is shown again");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// With a start point past its last picture, a video's place goes with its pictures, it can be
    /// moved to before that point, and played again it begins at its start.
    #[test]
    fn a_videos_place_is_its_pictures_with_a_start_point_past_them() {
        let Some((dir, path)) = numbered_video("start-past-place", 3, Some(5), false) else { return };
        let begin = Begin { looping: false, range: crate::PlaybackRange { starts_at: Some(3.5), ends_at: None } };
        let engine = Player::open_with(&path, false, Arc::default(), begin, None, Duration::ZERO).expect("opens");
        let pace = engine.pace.clone();
        let mut player =
            crate::Player::with(crate::Engine::Ffmpeg(Box::new(engine)), &path, crate::Lend::Rows, pace, begin);
        player.set_volume(0.0);
        let frames = player.frames();
        player.play();
        // The place when one of these pictures came, and which it was.
        let look = |player: &mut crate::Player, wanted: std::ops::Range<u32>| {
            let began = Instant::now();
            while began.elapsed() < Duration::from_secs(20) {
                player.tick();
                if let Some(number) = frames.next().map(|frame| number(&frame)).filter(|n| wanted.contains(n)) {
                    return (player.position(), number);
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            panic!("none of the pictures {wanted:?} came: {:?}", player.problem());
        };
        let with_it = |(at, number): (f64, u32)| (at - f64::from(number) / 30.0).abs() < 0.3;
        let first = look(&mut player, 10..60);
        assert!(with_it(first), "{first:?}");
        assert_eq!(player.start_past(), Some(3.5));
        player.seek(2.0);
        let moved = look(&mut player, 60..70);
        assert!(with_it(moved), "{moved:?}");
        player.seek(1.0);
        let back = look(&mut player, 30..40);
        assert!(with_it(back), "{back:?}");
        let began = Instant::now();
        while !player.ended() && began.elapsed() < Duration::from_secs(20) {
            player.tick();
            std::thread::sleep(Duration::from_millis(5));
        }
        // (What was left to take of the pass before.)
        while frames.next().is_some() {}
        player.play();
        let again = look(&mut player, 0..60);
        assert!(again.1 <= 5 && with_it(again), "{again:?}");
        drop(player);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A start point is asked for again where the chip's decoder or scaler failed before any picture.
    #[test]
    fn a_start_point_is_taken_back_when_what_failed_may_be_why_it_gave_nothing() {
        let first = OnceLock::new();
        let mut past = Some(3.5);
        assert_eq!((made_again_from(0.0, &first, &mut past), past), (3.5, None));
        assert_eq!(made_again_from(0.0, &first, &mut past), 0.0);
        first.set(Instant::now()).unwrap();
        past = Some(3.5);
        assert_eq!((made_again_from(1.0, &first, &mut past), past), (1.0, Some(3.5)));
    }

    /// A start point past a video's last picture (in what is left of its sound, or in a file that
    /// says no length) is as none, as one past the end of its file is: it plays from its start,
    /// looping or not, with nothing said to be wrong, and FFmpeg is asked past the end only once.
    #[test]
    fn a_start_point_past_the_last_picture_is_as_none() {
        for (test, sound, piped, at) in
            [("start-past-sound", Some(5), false, 3.5), ("start-past-piped", None, true, 10.0)]
        {
            let Some((dir, path)) = numbered_video(test, 3, sound, piped) else { return };
            for looping in [false, true] {
                let begin = Begin { looping, range: crate::PlaybackRange { starts_at: Some(at), ends_at: None } };
                let (seen, ended, starts) = played_as_the_app_does(&path, begin, 8);
                let passes = seen.passes();
                assert!(!passes.is_empty(), "{test}: it plays");
                assert_whole_pass(passes[0], 89, test);
                assert_eq!(passes.len() > 1, looping, "{test}: {:?}", seen.pictures);
                assert!(looping || ended, "{test}: played to its end");
                // (The last pass may be on its way.)
                let most = passes.len() + 1 + usize::from(looping);
                assert!(starts <= most, "{test}: {starts} starts for {} passes", passes.len());
            }
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// A video moved past its last picture before its first has come (a file that says no length)
    /// is at its end, as one moved there a moment later is, with a picture to show.
    #[test]
    fn a_video_moved_past_its_end_as_it_opens_is_at_its_end() {
        let Some((dir, path)) = numbered_video("end-past-opening", 3, None, true) else { return };
        let mut player =
            Player::open_with(&path, false, Arc::default(), Begin::default(), None, Duration::ZERO).expect("opens");
        player.seek(10.0);
        player.play();
        look_until(&mut player, |player, _| player.ended() || player.problem().is_some());
        let (problem, ended, pictured) = (player.problem(), player.ended(), player.gave_picture());
        let starts = player.told(|told| told.starts);
        drop(player);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(problem, None);
        assert!(ended && pictured, "ended: {ended}, a picture: {pictured}");
        assert!(starts <= 3, "there, from its start for a picture, and there again: {starts}");
    }

    /// The videos whose next starts of FFmpeg are refused, and how many of them.
    static REFUSED: Mutex<Vec<(PathBuf, u32)>> = Mutex::new(Vec::new());

    /// Whether this start of the pictures' FFmpeg is refused, as a test asked; it is counted.
    pub(super) fn refuses_a_start(path: &Path) -> bool {
        let mut refused = REFUSED.lock().unwrap_or_else(PoisonError::into_inner);
        let Some((_, left)) = refused.iter_mut().find(|(of, left)| of == path && *left > 0) else { return false };
        *left -= 1;
        true
    }

    /// FFmpeg refused once when a video that has played is moved is asked again, and the video
    /// goes on from there, with nothing said to be wrong; refused twice, or as the video opens, it
    /// can't play.
    #[test]
    fn a_start_of_ffmpeg_refused_in_the_middle_is_tried_once_more() {
        for (test, refused, at_first, plays) in
            [("refused-once", 1, false, true), ("refused-twice", 2, false, false), ("refused-first", 1, true, false)]
        {
            let Some((dir, path)) = numbered_video(test, 3, None, false) else { return };
            let refuse = || REFUSED.lock().unwrap_or_else(PoisonError::into_inner).push((path.clone(), refused));
            if at_first {
                refuse();
            }
            let mut player =
                Player::open_with(&path, false, Arc::default(), Begin::default(), None, Duration::ZERO).expect("opens");
            player.play();
            if !at_first {
                look_until(&mut player, |_, newest| newest.is_some());
                refuse();
                player.seek(2.5);
            }
            let newest = look_until(&mut player, |player, newest| {
                newest.is_some_and(|number| number >= 75) || player.problem().is_some()
            });
            assert_eq!(player.problem().is_none(), plays, "{test}: {:?}", player.problem());
            assert_eq!(newest.is_some_and(|number| number >= 75), plays, "{test}: {newest:?}");
            drop(player);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    /// The testing aid holds back every video, or with `@words` only one whose name holds them.
    #[test]
    fn the_slow_open_aid_can_hold_back_one_file() {
        let (slow, other) = (Path::new("/videos/Slow one.mkv"), Path::new("/videos/Grey.mkv"));
        assert_eq!(slow_open_for("1500", other), Duration::from_millis(1500));
        assert_eq!(slow_open_for("1500@Slow", slow), Duration::from_millis(1500));
        assert_eq!(slow_open_for("1500@Slow", other), Duration::ZERO);
        assert_eq!(slow_open_for("soon", other), Duration::ZERO);
    }

    /// A player let go while it is still opening its video (here held back 3 s before FFmpeg
    /// is asked anything, as on a slow computer) doesn't wait for it: the caller, the window's
    /// thread, is held for no more than a moment. Its thread ends by itself after; waiting for
    /// it as the app quits is bounded.
    #[test]
    fn a_video_let_go_while_it_opens_holds_nobody() {
        let Some((dir, path)) = grey_video("let-go", 1) else { return };
        let player =
            Player::open_with(&path, false, Arc::default(), Begin::default(), HARDWARE, Duration::from_secs(3))
                .expect("opens");
        let letting_go = Instant::now();
        drop(player);
        let took = letting_go.elapsed();
        assert!(took < Duration::from_millis(50), "letting go held the caller {took:?}");
        // (Other tests' players may be in the same wait, under `cargo test`: only its bound is
        // looked at.)
        let waiting = Instant::now();
        wait_for_players_let_go(Duration::from_millis(200));
        assert!(
            waiting.elapsed() < Duration::from_millis(400),
            "the wait at quitting is bounded: {:?}",
            waiting.elapsed()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A file that isn't a video opens all the same (nothing waits to find out), and says what
    /// is wrong with it a moment later.
    #[test]
    fn a_file_that_is_no_video_says_so_once_ffmpeg_has_looked() {
        if tool("ffmpeg").is_none() || tool("ffprobe").is_none() {
            crate::skipped("FFmpeg isn't on this computer: a file that is no video wasn't checked");
            return;
        }
        let dir = crate::test_folder::folder().join(format!("softpresenter-no-video-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("words.mkv");
        std::fs::write(&path, "not a video at all").unwrap();
        let mut player = Player::open(&path, false, Arc::default(), Begin::default(), false)
            .expect("nothing is known against it yet");
        let asked = Instant::now();
        while player.problem().is_none() && asked.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(player.tick());
        }
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(player.problem().as_deref(), Some("words.mkv: not a video SoftPresenter can open."));
        assert!(player.ready(), "nothing more is waited for");
        assert!(!player.ended() && player.fps() == 0.0);
    }

    #[test]
    fn software_decode_keeps_the_separate_planes_of_8_bit_420() {
        for (pix_fmt, software) in [
            ("yuv420p", PlaneLayout::Yuv420p),
            ("yuvj420p", PlaneLayout::Yuv420p),
            ("yuv420p10le", PlaneLayout::Nv12),
            ("nv12", PlaneLayout::Nv12),
        ] {
            let info = info_from(&serde_json::json!({
                "streams": [{"codec_type": "video", "width": 5, "height": 3, "pix_fmt": pix_fmt}]
            }))
            .unwrap();
            assert!(info.colours.is_some(), "{pix_fmt}");
            assert_eq!(PlaneLayout::for_run(&info, Some("d3d11va")), PlaneLayout::Nv12, "{pix_fmt}");
            assert_eq!(PlaneLayout::for_run(&info, None), software, "{pix_fmt}");
        }

        let (luma, cb, cr) = ([16; 15], [70; 6], [150; 6]);
        let bytes = [&luma[..], &cb[..], &cr[..]].concat();
        assert_eq!(Planes::bytes(5, 3), bytes.len());
        let colours = Colours { matrix: Matrix::Bt601, full_range: false };
        let planes = PlaneLayout::Yuv420p.read(5, 3, &bytes, colours).expect("three planes for an odd size");
        assert_eq!(planes.luma, &luma);
        assert_eq!(planes.chroma_row(), 3);
        let Chroma::Separate { cb: read_cb, cr: read_cr } = planes.chroma else { panic!("separate Cb and Cr planes") };
        assert_eq!((read_cb, read_cr), (&cb[..], &cr[..]));
        assert!(PlaneLayout::Yuv420p.read(5, 3, &bytes[..26], colours).is_none());
    }

    /// Which videos come as planes, and in what colours: as FFmpeg's converter takes them.
    #[test]
    fn videos_of_quarter_colour_with_no_alpha_come_as_planes_in_the_colours_they_name() {
        let colours = |stream: serde_json::Value| colours_of(&stream);
        let limited = |matrix| Some(Colours { matrix, full_range: false });
        assert_eq!(
            colours(serde_json::json!({"pix_fmt": "yuv420p", "color_space": "bt709", "color_range": "tv"})),
            limited(Matrix::Bt709)
        );
        // Named nothing: limited range, and BT.709 from 720 lines up, BT.601 below (and for a
        // stream that says no height), as a live source's pictures are taken.
        assert_eq!(colours(serde_json::json!({"pix_fmt": "yuv420p"})), limited(Matrix::Bt601));
        for (height, matrix) in
            [(480, Matrix::Bt601), (576, Matrix::Bt601), (720, Matrix::Bt709), (1080, Matrix::Bt709)]
        {
            for named in ["unknown", "unspecified", "reserved"] {
                assert_eq!(
                    colours(serde_json::json!({"pix_fmt": "yuv420p", "color_space": named, "height": height})),
                    limited(matrix),
                    "{height} lines, {named}"
                );
            }
            assert_eq!(colours(serde_json::json!({"pix_fmt": "nv12", "height": height})), limited(matrix));
        }
        // A standard that is named is the one, whatever the size.
        assert_eq!(
            colours(serde_json::json!({"pix_fmt": "yuv420p", "color_space": "smpte170m", "height": 1080})),
            limited(Matrix::Bt601)
        );
        assert_eq!(colours(serde_json::json!({"pix_fmt": "nv12", "color_space": "smpte170m"})), limited(Matrix::Bt601));
        assert_eq!(
            colours(serde_json::json!({"pix_fmt": "yuv420p10le", "color_space": "bt2020nc"})),
            limited(Matrix::Bt2020)
        );
        assert_eq!(colours(serde_json::json!({"pix_fmt": "p010le", "color_space": "fcc"})), limited(Matrix::Fcc));
        // Full range where the stream says so, or the pixel format is the JPEG one.
        let full = Some(Colours { matrix: Matrix::Bt709, full_range: true });
        assert_eq!(
            colours(serde_json::json!({"pix_fmt": "yuv420p", "color_space": "bt709", "color_range": "pc"})),
            full
        );
        assert_eq!(
            colours(serde_json::json!({"pix_fmt": "yuvj420p"})),
            Some(Colours { matrix: Matrix::Bt601, full_range: true })
        );
        // Clear parts, RGB pixels, more colour than a quarter, or another kind of standard: RGBA.
        for format in ["yuva420p", "rgb24", "gbrp", "bgra", "yuv422p10le", "yuv444p", "pal8", "gray"] {
            assert_eq!(colours(serde_json::json!({"pix_fmt": format})), None, "{format}");
        }
        assert_eq!(colours(serde_json::json!({"pix_fmt": "yuv420p", "color_space": "ycgco"})), None);
        assert_eq!(colours(serde_json::json!({"pix_fmt": "yuv420p", "color_space": "gbr"})), None);
        assert_eq!(colours(serde_json::json!({})), None, "a format FFmpeg doesn't name");
    }

    #[test]
    fn what_ffprobe_says_of_a_sound_file_is_read_and_a_protected_one_is_known() {
        let alac = serde_json::json!({
            "streams": [{"codec_type": "audio", "codec_name": "alac", "codec_tag_string": "alac",
                         "channels": 2, "sample_rate": "48000", "duration": "6.000000"}],
            "format": {"duration": "6.000000"}
        });
        assert_eq!(
            sound_info_from(&alac, ""),
            Ok(SoundInfo { duration: Some(6.0), codec: "alac".to_owned(), channels: 2, rate: 48_000 })
        );
        // Bought from the iTunes Store or kept from Apple Music: FairPlay's sample entry.
        let locked = serde_json::json!({
            "streams": [{"codec_type": "audio", "codec_name": "aac", "codec_tag_string": "drms"}]
        });
        assert_eq!(sound_info_from(&locked, ""), Err(SoundProblem::Protected));
        // A video with no sound, a file FFmpeg can't read (what it said), and a codec it lacks.
        let silent = serde_json::json!({"streams": [{"codec_type": "video", "codec_name": "h264"}]});
        assert_eq!(sound_info_from(&silent, ""), Err(SoundProblem::NoSound));
        assert_eq!(
            sound_info_from(&serde_json::json!({}), "Invalid data found when processing input"),
            Err(SoundProblem::Unreadable("Invalid data found when processing input".to_owned()))
        );
        let unknown = serde_json::json!({"streams": [{"codec_type": "audio", "codec_tag_string": "xyzw"}]});
        assert!(matches!(sound_info_from(&unknown, ""), Err(SoundProblem::Unreadable(said)) if said.contains("xyzw")));
        // The length from the format when the stream doesn't say it.
        let mp3 = serde_json::json!({
            "streams": [{"codec_type": "audio", "codec_name": "mp3", "channels": 1, "sample_rate": "44100"}],
            "format": {"duration": "183.5"}
        });
        assert_eq!(sound_info_from(&mp3, "").map(|info| info.duration), Ok(Some(183.5)));
    }

    /// FFmpeg decodes a sound file's sound to stereo at the rate asked, whole frames at a time,
    /// from a place in it.
    #[test]
    fn a_sound_file_is_decoded_to_stereo_at_the_rate_asked() {
        let Some(ffmpeg) = tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: decoding sound wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-sound-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tone.wav");
        // The app's own FFmpeg has no encoders but WAV's needs none: one second, mono.
        let made = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=1000:duration=1:sample_rate=44100"])
            .args(["-c:a", "pcm_f32le"])
            .arg(&path)
            .status();
        if !made.is_ok_and(|status| status.success()) {
            crate::skipped("This FFmpeg can't make a test tone: decoding sound wasn't checked");
            let _ = std::fs::remove_dir_all(&dir);
            return;
        }
        let info = sound_info(&path).expect("ffprobe reads it");
        assert_eq!((info.channels, info.rate), (1, 44_100));
        assert!(info.duration.is_some_and(|seconds| (seconds - 1.0).abs() < 0.01));
        let (mut child, mut reader) = decode_sound(&path, 0.5, 48_000).expect("FFmpeg starts");
        let mut samples = Vec::new();
        while reader.read(&mut samples).unwrap() > 0 {}
        let _ = child.wait();
        let _ = std::fs::remove_dir_all(&dir);
        // Half a second, stereo, at 48 kHz: the two sides the same.
        assert_eq!(samples.len() % 2, 0);
        let frames = samples.len() / 2;
        assert!(frames.abs_diff(24_000) < 200, "{frames} frames");
        assert!(samples.as_chunks::<2>().0.iter().all(|[left, right]| (left - right).abs() < 1e-6));
        // The tone (at an eighth of full scale, less 3 dB in each side from one channel).
        assert!(samples.iter().any(|sample| sample.abs() > 0.05));
    }

    #[test]
    fn a_minute_of_video_sound_plays_at_the_outputs_rate() {
        let Some(ffmpeg) = tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: video sound at the output rate wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-video-sound-rate-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("minute.wav");
        let made = quiet(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "sine=frequency=500:sample_rate=48000:duration=60"])
            .args(["-c:a", "pcm_f32le"])
            .arg(&path)
            .status();
        if !made.is_ok_and(|status| status.success()) {
            let _ = std::fs::remove_dir_all(&dir);
            crate::skipped("This FFmpeg can't make a test tone: video sound at the output rate wasn't checked");
            return;
        }
        for rate in [44_100, 48_000, 96_000] {
            let sound = Arc::new(Sound::new(rate, Clock::with_picture(), Instant::now(), Arc::default(), false, 1.0));
            let (mut child, mut decoded) = sound.decode(&ffmpeg, &path, 0.0, false, None).unwrap();
            let mut source = SoundSource::new(sound.clone());
            assert_eq!(rodio::Source::sample_rate(&source), rate);
            let channels = usize::from(rodio::Source::channels(&source));
            assert_eq!(channels, 2);
            let mut samples = Vec::new();
            let (mut played, mut peak) = (0usize, 0.0f32);
            loop {
                samples.clear();
                let count = decoded.read(&mut samples).unwrap();
                if count == 0 {
                    break;
                }
                // Give the source one decoded chunk at a time so pulling a minute of
                // samples as fast as possible cannot outrun FFmpeg and count underruns.
                sound.waiting.lock().unwrap().extend(samples.iter().copied());
                for sample in source.by_ref().take(count) {
                    peak = peak.max(sample.abs());
                    played += 1;
                }
            }
            assert!(child.wait().unwrap().success());
            sound.done.store(true, Ordering::Release);
            assert_eq!(source.next(), None);
            assert!(peak > 0.05, "{rate} Hz: the tone is heard");
            assert_eq!(played % channels, 0);
            let frames = played / channels;
            assert!(frames.abs_diff(60 * rate as usize) <= rate as usize / 1000, "{rate} Hz: {frames} frames");
            let seconds = source.played_seconds();
            assert!((seconds - 60.0).abs() <= 0.001, "{rate} Hz: sound clock read {seconds} s");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A video with sound played through FFmpeg: its sound (decoded as the audio player's tracks
    /// are) starts its clock, and it moves on. Needs a sound output (it plays at no volume), and
    /// an FFmpeg that can make the video: `cargo test -p sp-video a_video_with -- --ignored`.
    #[test]
    #[ignore = "needs the computer's sound output"]
    fn a_video_with_sound_moves_on_by_its_sound() {
        let Some(ffmpeg) = tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: the video with sound wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-video-sound-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tone.mkv");
        let made = Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=64x36:r=30:d=4"])
            .args(["-f", "lavfi", "-i", "sine=frequency=500:sample_rate=48000:duration=4"])
            .args(["-c:v", "ffv1", "-c:a", "flac", "-shortest"])
            .arg(&path)
            .status()
            .expect("FFmpeg runs");
        assert!(made.success(), "the video is made");
        let mut player =
            Player::open(&path, false, Arc::default(), Begin::default(), false).expect("FFmpeg opens the video");
        player.set_volume(0.0);
        player.play();
        let asked = Instant::now();
        while !player.ready() && asked.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(player.tick());
        }
        let sound = player.has_sound() && player.told(|told| told.sound_output);
        assert!(sound, "it has sound, and an output to play it");
        std::thread::sleep(Duration::from_millis(1500));
        let position = player.position();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(position > 1.0 && position < 2.0, "{position} s");
        assert_eq!(player.problem(), None);
    }

    /// Which looping videos have their sound taken round pass by pass with their pictures:
    /// sound within half and twice the pictures' length, passes of a second or more.
    #[test]
    fn a_looping_videos_sound_goes_round_with_its_pictures_unless_it_is_a_song_under_them() {
        let mp4 = info_from(&serde_json::json!({"streams": [
            {"codec_type": "video", "width": 1920, "height": 1080, "avg_frame_rate": "30000/1001", "duration": "10.010000"},
            {"codec_type": "audio", "duration": "10.000000"},
        ], "format": {"duration": "10.010000"}}))
        .unwrap();
        assert!(mp4.sound_goes_round_with_pictures() && mp4.loops_itself_from(0.0), "a 29.97 fps clip: {mp4:?}");
        for (pictures, sound, goes) in [
            (12.0, 12.0, true),
            (12.0, 12.03, true),
            (20.0, 12.0, true),
            (12.0, 20.0, true),
            (12.0, 24.0, false),
            (12.0, 30.0, false),
            (20.0, 10.0, false),
            (20.0, 4.0, false),
            (0.5, 0.5, false),
        ] {
            let info = Info { pictures: Some(pictures), sound_length: Some(sound), ..mp4 };
            assert_eq!(info.sound_goes_round_with_pictures(), goes, "{pictures} s of pictures, {sound} s of sound");
        }
        assert!(!Info { sound: false, ..mp4 }.sound_goes_round_with_pictures(), "no sound");
        assert!(!Info { sound_length: None, ..mp4 }.sound_goes_round_with_pictures(), "a sound of no known length");
        assert!(!Info { pictures: None, ..mp4 }.sound_goes_round_with_pictures(), "pictures of no known length");
    }

    /// Each pass of a looping video's sound begins at the frame its pictures' pass does, counted
    /// from the first pass, so rounding to whole frames never adds up.
    #[test]
    fn a_looping_videos_sound_passes_begin_where_its_pictures_passes_do() {
        assert_eq!(pass_begins(0, 10.01, 48_000), 0);
        assert_eq!(pass_begins(1, 10.01, 48_000), 480_480);
        assert_eq!(pass_begins(3, 10.01, 48_000), 1_441_440);
        assert_eq!(pass_begins(1000, 10.01, 44_100), 441_441_000);
        assert_eq!(pass_begins(7, 1.0 / 3.0, 44_100), 102_900);
        let length = 9.009;
        let total: u64 =
            (0..600).map(|pass| pass_begins(pass + 1, length, 44_100) - pass_begins(pass, length, 44_100)).sum();
        assert_eq!(total, pass_begins(600, length, 44_100), "the passes add up to where the 600th ends");
    }

    /// A looping video's sound read pass by pass, as FFmpeg decodes it: a click at the start of
    /// each pass of the sound is at the start of each pass of the pictures, with the sound
    /// shorter than the pictures (followed by silence) and longer (cut). 30 pictures at 29.97 a
    /// second last 1.001 s; FFmpeg taking the sound round by itself put the clicks 1.000 s and
    /// 1.030 s apart. A pass this short is played again from the first pass's sound, with no
    /// FFmpeg started for the passes after it.
    #[test]
    fn a_looping_videos_sound_read_pass_by_pass_keeps_to_its_pictures_passes() {
        let Some(ffmpeg) = tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: a looping video's sound passes weren't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-sound-passes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let rate = 48_000u32;
        for sound_seconds in ["1.0", "1.03"] {
            let path = dir.join(format!("passes-{sound_seconds}.mkv"));
            let made = quiet(&ffmpeg)
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=64x36:r=30000/1001:d=1.001"])
                .args(["-f", "lavfi", "-i"])
                .arg(format!("aevalsrc=if(lt(t\\,0.002)\\,0.9\\,0):s=48000:d={sound_seconds}"))
                .args(["-c:v", "ffv1", "-c:a", "flac"])
                .arg(&path)
                .status();
            if !made.is_ok_and(|status| status.success()) {
                let _ = std::fs::remove_dir_all(&dir);
                crate::skipped("This FFmpeg can't make the test video: a looping video's sound passes weren't checked");
                return;
            }
            let info = probe(&path).expect("ffprobe reads it");
            assert!(info.sound_goes_round_with_pictures() && info.loops_itself_from(0.0), "{info:?}");
            let length = info.pictures.expect("its pictures' length");
            assert!((length - 1.001).abs() < 0.0005, "{length} s of pictures");
            let stop = Arc::new(AtomicBool::new(false));
            let sound = Arc::new(Sound::new(rate, Arc::default(), Instant::now(), stop.clone(), false, 1.0));
            let (child, first) = sound.decode(&ffmpeg, &path, 0.0, false, Some(length)).expect("FFmpeg starts");
            sound.passes.lock().unwrap().push(child);
            let reader = sound.clone();
            let (tool_path, file) = (ffmpeg.clone(), path.clone());
            let sound_length = info.sound_length;
            let reading =
                std::thread::spawn(move || reader.read_passes(&tool_path, &file, length, sound_length, first));
            let passes = 4u64;
            let wanted = usize::try_from(pass_begins(passes, length, rate)).unwrap() * 2;
            let mut heard = Vec::with_capacity(wanted);
            let asked = Instant::now();
            while heard.len() < wanted && asked.elapsed() < Duration::from_secs(30) {
                let mut waiting = sound.waiting.lock().unwrap();
                heard.extend(waiting.drain(..));
                sound.room.notify_one();
                drop(waiting);
                std::thread::sleep(Duration::from_millis(1));
            }
            let running = sound.passes.lock().unwrap().len();
            stop.store(true, Ordering::Relaxed);
            sound.end_passes();
            reading.join().unwrap();
            assert!(heard.len() >= wanted, "{sound_seconds} s of sound: {} of {wanted} samples came", heard.len());
            assert_eq!(running, 0, "{sound_seconds} s of sound: no FFmpeg for the passes after the first");
            let clicks: Vec<u64> = (0..wanted / 2)
                .filter(|&frame| heard[frame * 2] > 0.5 && (frame == 0 || heard[frame * 2 - 2] <= 0.5))
                .map(|frame| frame as u64)
                .collect();
            let begins: Vec<u64> = (0..passes).map(|pass| pass_begins(pass, length, rate)).collect();
            assert_eq!(clicks, begins, "{sound_seconds} s of sound: each pass's click where its pictures' pass begins");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A looping video's next sound pass whose FFmpeg can't be started (here its program isn't
    /// there yet) is silent, not the end of the loop's sound: the passes go on, the log is told
    /// once, FFmpeg is tried again, and once it starts (the program put in place) the sound comes
    /// back with each click still where its pictures' pass begins, and the log is told that too.
    /// Its passes are 6 s, too long to be played again from the first (see
    /// [`REPLAYED_PASS_MOST`]).
    #[test]
    fn a_looping_videos_sound_comes_back_when_ffmpeg_cant_be_started_for_a_pass() {
        let Some(ffmpeg) = tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: a sound pass FFmpeg couldn't start for wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-sound-pass-again-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("passes.mkv");
        let made = quiet(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=64x36:r=30000/1001:d=6.006"])
            .args(["-f", "lavfi", "-i", "aevalsrc=if(lt(t\\,0.002)\\,0.9\\,0):s=48000:d=6.0"])
            .args(["-c:v", "ffv1", "-c:a", "flac"])
            .arg(&path)
            .status();
        if !made.is_ok_and(|status| status.success()) {
            let _ = std::fs::remove_dir_all(&dir);
            crate::skipped(
                "This FFmpeg can't make the test video: a sound pass FFmpeg couldn't start for wasn't checked",
            );
            return;
        }
        let info = probe(&path).expect("ffprobe reads it");
        let (length, sound_length) = (info.pictures.expect("its pictures' length"), info.sound_length);
        let rate = 48_000u32;
        assert!(
            pass_begins(1, length, rate) as usize * 2 > REPLAYED_PASS_MOST,
            "{length} s passes aren't played again"
        );
        let later = dir.join(if cfg!(windows) { "later.exe" } else { "later" });
        let stop = Arc::new(AtomicBool::new(false));
        let sound = Arc::new(Sound::new(rate, Arc::default(), Instant::now(), stop.clone(), false, 1.0));
        let (child, first) = sound.decode(&ffmpeg, &path, 0.0, false, Some(length)).expect("FFmpeg starts");
        sound.passes.lock().unwrap().push(child);
        let reader = sound.clone();
        let (tool_path, file) = (later.clone(), path.clone());
        let reading = std::thread::spawn(move || reader.read_passes(&tool_path, &file, length, sound_length, first));
        // The frames heard, the clicks among them (the frames they start at), and the lines for
        // the log, as they come.
        #[derive(Default)]
        struct Heard {
            frames: u64,
            before: f32,
            clicks: Vec<u64>,
            said: Vec<String>,
        }
        fn listen(sound: &Sound, heard: &mut Heard) {
            let mut waiting = sound.waiting.lock().unwrap();
            for left in waiting.drain(..).step_by(2) {
                if left > 0.5 && heard.before <= 0.5 {
                    heard.clicks.push(heard.frames);
                }
                (heard.before, heard.frames) = (left, heard.frames + 1);
            }
            sound.room.notify_one();
            drop(waiting);
            heard.said.append(&mut sound.said.lock().unwrap());
            std::thread::sleep(Duration::from_millis(1));
        }
        let mut heard = Heard::default();
        let asked = Instant::now();
        while heard.said.is_empty() && asked.elapsed() < Duration::from_secs(30) {
            listen(&sound, &mut heard);
        }
        let said = &heard.said;
        assert_eq!(said.len(), 1, "told once that FFmpeg couldn't be started: {said:?}");
        assert!(said[0].contains("couldn't be started for the sound of passes.mkv's next pass"), "{said:?}");
        // The passes go on in silence while it can't be started.
        let silent_from = heard.frames;
        while heard.frames < silent_from + pass_begins(3, length, rate) && asked.elapsed() < Duration::from_secs(30) {
            listen(&sound, &mut heard);
        }
        assert_eq!(heard.said.len(), 1, "told only once while it can't be started: {:?}", heard.said);
        let back = {
            #[cfg(unix)]
            let put = std::os::unix::fs::symlink(&ffmpeg, &later);
            #[cfg(not(unix))]
            let put = std::fs::copy(&ffmpeg, &later).map(|_| ());
            put.is_ok()
                && quiet(&later).arg("-version").stdout(Stdio::null()).status().is_ok_and(|status| status.success())
        };
        if back {
            while heard.said.len() < 2 && asked.elapsed() < Duration::from_secs(30) {
                listen(&sound, &mut heard);
            }
            let came_back = heard.frames;
            while heard.frames < came_back + pass_begins(4, length, rate) && asked.elapsed() < Duration::from_secs(30) {
                listen(&sound, &mut heard);
            }
        }
        stop.store(true, Ordering::Relaxed);
        sound.end_passes();
        reading.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        // Each click where a pass of the pictures begins: the first pass's, then none while
        // FFmpeg couldn't be started, then every pass's again.
        let (clicks, said) = (&heard.clicks, &heard.said);
        let passes: Vec<u64> =
            clicks.iter().map(|&at| (0..).find(|&pass| pass_begins(pass, length, rate) >= at).unwrap()).collect();
        for (&at, &pass) in clicks.iter().zip(&passes) {
            assert_eq!(at, pass_begins(pass, length, rate), "a click at frame {at}, not where a pass begins");
        }
        assert_eq!(passes.first(), Some(&0), "the first pass's sound: {passes:?}");
        if !back {
            assert_eq!(passes, [0], "silence after the first pass while FFmpeg can't be started");
            crate::skipped("FFmpeg couldn't be put in place here: the sound coming back wasn't checked");
            return;
        }
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[1].contains("FFmpeg started again for the sound of passes.mkv's next pass"), "{said:?}");
        let again = passes[1];
        assert!(again >= 4, "silent passes while FFmpeg couldn't be started: {passes:?}");
        assert_eq!(
            passes[1..],
            (again..again + passes.len() as u64 - 1).collect::<Vec<_>>(),
            "every pass's click once back"
        );
        assert!(passes.len() >= 4, "the sound came back for a few passes: {passes:?}");
    }

    /// A looping video's first sound pass whose FFmpeg dies part way (here it is killed while
    /// the pass is still being read) isn't played again cut short: the passes after it each get
    /// an FFmpeg of their own, and their sound goes on to the pass's end. Its passes are 5 s,
    /// short enough to be played again had the first come whole (see [`REPLAYED_PASS_MOST`]).
    #[test]
    fn a_looping_videos_first_sound_pass_cut_short_is_not_played_again() {
        let Some(ffmpeg) = tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: a first sound pass cut short wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-sound-pass-cut-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("passes.mkv");
        let made = quiet(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=c=gray:s=64x36:r=30000/1001:d=5.005"])
            .args(["-f", "lavfi", "-i", "aevalsrc=if(lt(t\\,0.002)\\,0.9\\,0.1*sin(2*PI*440*t)):s=48000:d=5.0"])
            .args(["-c:v", "ffv1", "-c:a", "flac"])
            .arg(&path)
            .status();
        if !made.is_ok_and(|status| status.success()) {
            let _ = std::fs::remove_dir_all(&dir);
            crate::skipped("This FFmpeg can't make the test video: a first sound pass cut short wasn't checked");
            return;
        }
        let info = probe(&path).expect("ffprobe reads it");
        let (length, sound_length) = (info.pictures.expect("its pictures' length"), info.sound_length);
        let rate = 48_000u32;
        assert!(
            (pass_begins(1, length, rate) as usize + 1) * 2 <= REPLAYED_PASS_MOST,
            "{length} s passes are played again"
        );
        let stop = Arc::new(AtomicBool::new(false));
        let sound = Arc::new(Sound::new(rate, Arc::default(), Instant::now(), stop.clone(), false, 1.0));
        let (child, first) = sound.decode(&ffmpeg, &path, 0.0, false, Some(length)).expect("FFmpeg starts");
        sound.passes.lock().unwrap().push(child);
        let reader = sound.clone();
        let (tool_path, file) = (ffmpeg.clone(), path.clone());
        let reading = std::thread::spawn(move || reader.read_passes(&tool_path, &file, length, sound_length, first));
        // Nothing is taken yet: the reader holds half a second and FFmpeg waits on a full pipe,
        // well short of the first pass's end, when it is killed.
        std::thread::sleep(Duration::from_millis(500));
        let killed = sound.passes.lock().unwrap().first_mut().map(|child| child.kill().is_ok());
        assert_eq!(killed, Some(true), "the first pass's FFmpeg was there to kill");
        // Three passes heard: the left side of each frame.
        let passes = 3u64;
        let wanted = usize::try_from(pass_begins(passes, length, rate)).unwrap();
        let mut left = Vec::with_capacity(wanted);
        let asked = Instant::now();
        while left.len() < wanted && asked.elapsed() < Duration::from_secs(30) {
            let mut waiting = sound.waiting.lock().unwrap();
            left.extend(waiting.drain(..).step_by(2));
            sound.room.notify_one();
            drop(waiting);
            std::thread::sleep(Duration::from_millis(1));
        }
        stop.store(true, Ordering::Relaxed);
        sound.end_passes();
        reading.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(left.len() >= wanted, "{} of {wanted} frames came", left.len());
        // Each pass's sound from 4 s to 4.5 s in: none in the first, cut short when its FFmpeg
        // was killed; the tone in each pass after it, from an FFmpeg of its own.
        let loudest = |pass: u64| {
            let from = usize::try_from(pass_begins(pass, length, rate)).unwrap() + 4 * rate as usize;
            left[from..from + rate as usize / 2].iter().fold(0.0f32, |most, sample| most.max(sample.abs()))
        };
        assert!(loudest(0) < 0.01, "the first pass was cut short: {}", loudest(0));
        for pass in 1..passes {
            assert!(
                loudest(pass) > 0.05,
                "pass {pass} has its whole sound, not the first's cut short: {}",
                loudest(pass)
            );
        }
    }

    #[test]
    fn a_sound_started_with_a_refresh_waits_less_than_one_refresh_of_silence() {
        let period = 1001.0 / 24000.0;
        // A sample handed over now is heard at 1.25000 s; the display refreshed at 1.00000 s, so
        // it will at 1.25025 s (6 refreshes on): 0.25 ms of silence, 12 frames at 48 kHz.
        assert_eq!(silence_to_refresh(1.25, 1.0, period, 48_000), 12);
        // Heard exactly at a refresh: none. A refresh long before or after counts the same.
        assert_eq!(silence_to_refresh(1.0 + period * 3.0, 1.0, period, 48_000), 0);
        assert_eq!(silence_to_refresh(1.25, 1.0 + period * 100.0, period, 48_000), 12);
        // Never a whole refresh or more; and none where no refresh's length is known.
        for step in 0..100 {
            let frames = silence_to_refresh(2.0 + f64::from(step) * 0.0007, 1.0, period, 48_000);
            assert!(frames <= 2002, "{step}: {frames}");
        }
        assert_eq!(silence_to_refresh(1.25, 1.0, 0.0, 48_000), 0);
    }

    #[test]
    fn a_runs_sound_waits_for_its_first_picture_but_not_for_ever() {
        let waits = SOUND_WAITS_FOR_PICTURE;
        assert!(!sound_may_start(false, Duration::ZERO, waits));
        assert!(!sound_may_start(false, waits - Duration::from_millis(1), waits));
        assert!(sound_may_start(true, Duration::ZERO, waits), "the picture is out");
        assert!(sound_may_start(false, waits, waits), "waited long enough without it");
    }

    /// Read from far back, the pictures take longer to come, and the sound waits longer; else 2 s.
    #[test]
    fn a_runs_sound_waits_longer_for_pictures_read_from_far_back() {
        for back in [0.0, 0.24, 1.5, 3.5, 4.0] {
            assert_eq!(sound_waits(back), Duration::from_secs(2), "{back} s back");
        }
        assert_eq!(sound_waits(12.0), Duration::from_secs(5));
        assert_eq!(sound_waits(40.0), Duration::from_secs(12));
        let mut sound = Sound::new(48_000, Arc::default(), Instant::now(), Arc::default(), false, 1.0);
        sound.began = Instant::now().checked_sub(Duration::from_secs(4)).expect("the clock goes back that far");
        assert!(sound.may_start(), "4 s without a picture are long enough");
        sound.waits = sound_waits(29.0);
        assert!(!sound.may_start(), "not where 29 s are decoded first");
        sound.clock.picture_is_out();
        assert!(sound.may_start());
    }

    #[test]
    fn a_picture_waits_for_the_sounds_way_to_the_speakers_less_its_own_way_to_the_display() {
        let ms = Duration::from_millis;
        assert_eq!(picture_wait(None, None, Some(ms(15))), 0.0, "no card delay known: nothing waits");
        assert!((picture_wait(Some(ms(35)), None, Some(ms(15))) - 0.020).abs() < 1e-9);
        assert!((picture_wait(Some(ms(35)), Some(-0.009), Some(ms(15))) - 0.011).abs() < 1e-9, "sound handed early");
        assert!((picture_wait(Some(ms(35)), None, None) - 0.035).abs() < 1e-9, "before the screens have measured");
        assert!(
            (picture_wait(Some(ms(10)), None, Some(ms(30))) + 0.020).abs() < 1e-9,
            "the picture goes early as far as the sound is heard sooner"
        );
        assert!(
            (picture_wait(Some(ms(35)), Some(-0.055), Some(ms(15))) + 0.035).abs() < 1e-9,
            "the card has played ahead of the clock"
        );
        assert_eq!(picture_wait(Some(ms(900)), None, None), 0.25, "never more than a quarter of a second");
        assert_eq!(picture_wait(Some(ms(35)), Some(-0.9), None), -0.25, "nor less");
    }

    /// The sound a run plays while its first picture is still to come is silence: nothing is
    /// taken from what FFmpeg has decoded, and the clock doesn't start. Once the picture is out,
    /// the first sample decoded is the first played, and it starts the clock. Without the
    /// picture, the same once the wait is over.
    #[test]
    fn held_sound_takes_nothing_and_starts_no_clock_until_the_first_picture_is_out() {
        let source = |began: Instant| {
            let sound = Arc::new(Sound::new(48_000, Arc::default(), began, Arc::default(), false, 1.0));
            sound.waiting.lock().unwrap().extend([0.25, -0.25, 0.5, -0.5]);
            (SoundSource::new(sound.clone()), sound)
        };
        let (mut held, sound) = source(Instant::now());
        for _ in 0..2000 {
            assert_eq!(held.next(), Some(0.0));
        }
        assert_eq!(sound.clock.elapsed(), None, "no clock yet");
        assert_eq!(sound.waiting.lock().unwrap().len(), 4, "nothing taken");
        sound.clock.picture_is_out();
        assert_eq!(held.next(), Some(0.25), "the first decoded is the first played");
        assert!(sound.clock.elapsed().is_some(), "and starts the clock");
        assert_eq!((held.next(), held.next(), held.next()), (Some(-0.25), Some(0.5), Some(-0.5)));
        let long_ago = Instant::now().checked_sub(SOUND_WAITS_FOR_PICTURE).expect("the clock goes back that far");
        let (mut waited, sound) = source(long_ago);
        assert_eq!(waited.next(), Some(0.25), "no picture, but the wait is over");
        assert!(sound.clock.elapsed().is_some());
    }

    /// A run's sound that hasn't begun doesn't begin while what a broken sound output missed
    /// is let go (`sound::catching_up`): that is let go unheard, and the run's first
    /// sample and its clock would go with it. It begins with the stream that plays on; a run
    /// already playing is taken on through the gap, as its pictures were.
    #[test]
    fn a_runs_sound_does_not_begin_while_a_broken_outputs_gap_is_let_go() {
        let sound = Arc::new(Sound::new(48_000, Arc::default(), Instant::now(), Arc::default(), false, 1.0));
        sound.waiting.lock().unwrap().extend([0.25, -0.25, 0.5, -0.5]);
        sound.clock.picture_is_out();
        let mut source = SoundSource::new(sound.clone());
        crate::sound::while_catching_up(|| {
            for _ in 0..100 {
                assert_eq!(source.next(), Some(0.0));
            }
        });
        assert_eq!(sound.clock.elapsed(), None, "no clock yet");
        assert_eq!(source.next(), Some(0.25), "the first decoded is the first played after it");
        assert!(sound.clock.elapsed().is_some());
        let taken = crate::sound::while_catching_up(|| [source.next(), source.next(), source.next()]);
        assert_eq!(taken, [Some(-0.25), Some(0.5), Some(-0.5)], "begun, it is taken on");
    }

    /// Nor does it begin in what is taken for an output that is about to take the sound over: the
    /// audience would miss its beginning. A muted one has none to miss, and doesn't wait.
    #[test]
    fn a_runs_sound_waits_for_an_output_about_to_play_it_unless_it_is_muted() {
        for (volume, waits) in [(1.0, true), (0.0, false)] {
            let sound = Sound::new(48_000, Arc::default(), Instant::now(), Arc::default(), false, volume);
            let sound = Arc::new(sound);
            sound.waiting.lock().unwrap().extend([0.25, -0.25, 0.5, -0.5]);
            sound.clock.picture_is_out();
            let mut source = SoundSource::new(sound.clone());
            crate::sound::while_soon_heard(|| assert_eq!(source.next(), Some(0.0)));
            assert_eq!(sound.clock.elapsed().is_none(), waits, "at volume {volume}");
            if waits {
                assert_eq!((source.next(), source.next()), (Some(0.0), Some(0.25)), "then from its first sample");
                assert!(sound.clock.elapsed().is_some());
            }
        }
    }

    /// Silence played after the start because FFmpeg's sound hadn't come is made up for: as
    /// much of the sound that comes after it is skipped, so it is where the clock is again.
    #[test]
    fn silence_played_while_a_videos_sound_had_not_come_is_made_up_for() {
        let sound = Arc::new(Sound::new(48_000, Clock::with_picture(), Instant::now(), Arc::default(), false, 1.0));
        sound.waiting.lock().unwrap().extend([0.1, -0.1, 0.2, -0.2]);
        let mut source = SoundSource::new(sound.clone());
        let mut frame = || (source.next(), source.next());
        assert_eq!(frame(), (Some(0.1), Some(-0.1)));
        assert_eq!(frame(), (Some(0.2), Some(-0.2)));
        // FFmpeg falls behind for three frames: silence.
        for _ in 0..3 {
            assert_eq!(frame(), (Some(0.0), Some(0.0)));
        }
        // What comes: three frames are skipped, the fourth is the next played.
        sound.waiting.lock().unwrap().extend([0.3, -0.3, 0.4, -0.4, 0.5, -0.5, 0.6, -0.6, 0.7, -0.7]);
        assert_eq!(frame(), (Some(0.6), Some(-0.6)));
        assert_eq!(frame(), (Some(0.7), Some(-0.7)));
        assert!((source.played_seconds() - 7.0 / 48_000.0).abs() < 1e-12, "{}", source.played_seconds());
        // Less comes than is owed: all of it is skipped, and the rest of what's owed after.
        for _ in 0..4 {
            source.next();
            source.next();
        }
        sound.waiting.lock().unwrap().extend([0.8, -0.8, 0.9, -0.9]);
        let mut frame = || (source.next(), source.next());
        assert_eq!(frame(), (Some(0.0), Some(0.0)), "two skipped, two still owed, and one more played");
        sound.waiting.lock().unwrap().extend([1.0, -1.0, 0.25, -0.25, 0.5, -0.5, 0.75, -0.75]);
        assert_eq!(frame(), (Some(0.75), Some(-0.75)));
    }

    /// A video's sound taken by an output a block of 10 ms at a time, in a time of its own: how
    /// far its clock is past its sound, and how loud each frame was.
    struct Taken {
        sound: Arc<Sound>,
        source: SoundSource,
        /// Milliseconds since it was made: a block is taken at each tenth.
        time: u64,
        heard: Vec<f32>,
        /// The clock at the last look.
        clock: f64,
    }

    impl Taken {
        const BLOCK: usize = 480;

        fn new(paused: bool) -> Taken {
            let own = &crate::sound::tests::OWN_TIME;
            own.set(own.get().or_else(|| Some(Instant::now())));
            let clock = Arc::new(Clock::default());
            clock.set_paused(paused);
            clock.picture_is_out();
            let sound = Arc::new(Sound::new(48_000, clock, Instant::now(), Arc::default(), paused, 1.0));
            // Ten seconds of it, a steady 1.
            sound.waiting.lock().unwrap().extend(std::iter::repeat_n(1.0, 2 * 480_000));
            Taken { source: SoundSource::new(sound.clone()), sound, time: 0, heard: Vec::new(), clock: 0.0 }
        }

        /// As [`Direct::set_paused`] does it.
        fn set_paused(&self, paused: bool) {
            self.sound.clock.set_paused(paused);
            self.sound.paused.store(paused, Ordering::Relaxed);
        }

        /// Lets `ms` pass, and then what is left until `part` ms into a block.
        fn pass(&mut self, ms: u64, part: u64) {
            let to = self.time + ms;
            while self.time < to || self.time % 10 != part {
                crate::sound::tests::pass(Duration::from_millis(1));
                self.time += 1;
                if self.time.is_multiple_of(10) {
                    for _ in 0..Self::BLOCK {
                        let frame = (self.source.next().unwrap(), self.source.next().unwrap());
                        assert_eq!(frame.0, frame.1);
                        self.heard.push(frame.0);
                    }
                }
                let clock = self.sound.clock.elapsed().unwrap_or(0.0);
                assert!(clock >= self.clock, "the clock went back from {} to {clock}", self.clock);
                self.clock = clock;
            }
        }

        /// The system opens another output for `ms`: nobody takes any sound. Then what was missed
        /// is let go of, and for 40 ms it is taken for the output about to play it.
        fn opening(&mut self, ms: u64) -> f64 {
            let stood = self.clock;
            let mut went_after = None;
            for at in 1..=ms {
                crate::sound::tests::pass(Duration::from_millis(1));
                self.time += 1;
                self.clock = self.sound.clock.elapsed().unwrap_or(0.0);
                if self.clock > stood {
                    went_after.get_or_insert(at);
                }
            }
            let frames = ms as usize * 48;
            let missed = |source: &mut SoundSource| source.by_ref().take(2 * frames).all(|sample| sample == 0.0);
            assert!(crate::sound::while_catching_up(|| missed(&mut self.source)), "none of it is lost unheard");
            for _ in 0..4 {
                crate::sound::tests::pass(Duration::from_millis(10));
                self.time += 10;
                let early = |source: &mut SoundSource| source.by_ref().take(960).all(|sample| sample == 0.0);
                assert!(crate::sound::while_soon_heard(|| early(&mut self.source)), "nor any of this");
            }
            went_after.map_or(f64::INFINITY, |at| at as f64 / 1000.0)
        }

        /// How far the clock is past the sound, in ms, as a block has just been taken.
        fn off(&self) -> f64 {
            assert!(self.time.is_multiple_of(10));
            let begins = self.source.played_seconds() - Self::BLOCK as f64 / 48_000.0;
            (self.sound.clock.elapsed().expect("it plays") - begins) * 1000.0
        }

        fn no_click(&self) {
            let begins = self.heard.iter().position(|loud| *loud > 0.0).expect("it is heard");
            let most = 1.5 / (crate::sound::FADE.as_secs_f32() * 48_000.0);
            let click = self.heard[begins..].windows(2).position(|two| (two[1] - two[0]).abs() > most);
            assert_eq!(click, None, "a click, frames after it begins");
        }
    }

    /// Paused and played on ten times, anywhere between two blocks of the output: the sound stays
    /// with the clock its pictures go by, and nothing clicks.
    #[test]
    fn a_videos_sound_stays_with_its_clock_however_often_it_is_paused() {
        // How far into a block it is paused, and played on.
        let early: [(u64, u64); 10] = [(1, 9), (2, 9), (1, 8), (1, 7), (3, 9), (1, 9), (2, 8), (1, 9), (2, 9), (1, 8)];
        let late = early.map(|(pause, play)| (play, pause));
        let mixed = [(3, 7), (9, 2), (5, 5), (1, 6), (8, 8), (4, 9), (7, 1), (2, 3), (6, 4), (9, 9)];
        for pauses in [early, late, mixed] {
            let mut taken = Taken::new(false);
            for (n, (pause, play)) in (0..).zip(pauses) {
                taken.pass(130 + 13 * n, pause);
                taken.set_paused(true);
                taken.pass(50 + 7 * n, play);
                taken.set_paused(false);
                taken.pass(10, 0);
                let off = taken.off();
                assert!(off.abs() <= 1.0, "after pause {}: the clock is {off:.1} ms past the sound", n + 1);
            }
            taken.no_click();
        }
    }

    /// Play is pressed, or a video starts, while the system takes 3 s to open another output: the
    /// pictures don't stand still for that long, and the sound joins them where they are, from
    /// silence. Also paused and played on again before it has.
    #[test]
    fn a_video_played_while_another_output_opens_does_not_wait_for_it() {
        for again in [false, true] {
            let mut taken = Taken::new(false);
            taken.pass(400, 4);
            taken.set_paused(true);
            taken.pass(100, 7);
            taken.set_paused(false);
            let waited = taken.opening(3000);
            assert!(waited <= 0.3, "played on, the pictures stand still for {waited} s");
            if again {
                taken.set_paused(true);
                taken.set_paused(false);
            }
            taken.pass(1, 0);
            taken.pass(100, 0);
            assert!(taken.off().abs() <= 1.0, "played on: the clock is {:.1} ms past the sound", taken.off());
            assert!(taken.sound.clock.elapsed().unwrap() > 3.0, "the pictures' time went on");
            taken.no_click();
        }
        // The output is gone for 2 s before the pause, and back soon after Play: what was missed
        // before the pause is made up for too.
        let mut taken = Taken::new(false);
        taken.pass(400, 0);
        crate::sound::tests::pass(Duration::from_secs(2));
        taken.time += 2000;
        taken.set_paused(true);
        taken.set_paused(false);
        taken.opening(100);
        taken.pass(100, 0);
        assert!(taken.off().abs() <= 1.0, "back soon: the clock is {:.1} ms past the sound", taken.off());
        let mut taken = Taken::new(false);
        let waited = taken.opening(3000);
        assert!(waited <= 1.05, "at its start the pictures stand still for {waited} s");
        taken.pass(1, 0);
        taken.pass(100, 0);
        assert!(taken.off().abs() <= 1.0, "started: the clock is {:.1} ms past the sound", taken.off());
        taken.no_click();
    }

    /// A start whose output takes sound, but that has a reason to wait (its first sound isn't
    /// decoded yet), isn't cut short: it begins with its first sample.
    #[test]
    fn a_video_waits_for_its_first_sound_while_the_output_takes_it() {
        let mut taken = Taken::new(false);
        let sound: VecDeque<f32> = std::mem::take(&mut *taken.sound.waiting.lock().unwrap());
        taken.pass(1500, 0);
        assert_eq!(taken.sound.clock.elapsed(), None);
        taken.sound.waiting.lock().unwrap().extend(sound);
        taken.pass(10, 0);
        assert!(taken.off().abs() < 0.1, "{:.1} ms", taken.off());
        assert_eq!(taken.source.skipped, 0, "heard from its first sample");
    }

    /// Paused and played on before the output has taken anything: it plays on as if nothing was.
    #[test]
    fn a_pause_over_before_the_output_takes_more_leaves_no_gap() {
        let mut taken = Taken::new(false);
        taken.pass(100, 2);
        taken.set_paused(true);
        taken.pass(3, 5);
        taken.set_paused(false);
        taken.set_paused(true);
        taken.set_paused(false);
        taken.pass(1, 0);
        assert!(taken.off().abs() < 0.1, "{:.1} ms", taken.off());
        assert!(taken.heard.iter().all(|loud| *loud == 1.0), "nothing of it is heard");
    }

    /// A looping video paused over the end of a pass, and one moved while it is paused: that one
    /// begins with its first sample as it is played.
    #[test]
    fn a_looping_video_and_one_moved_while_paused_play_on_with_their_sound() {
        let course = Course { goes_round: true, length: Some(0.25), waiting_at: 0.0 };
        let mut taken = Taken::new(false);
        for n in 0..10 {
            taken.pass(230 + n, 3);
            taken.set_paused(true);
            taken.pass(40, 8);
            taken.set_paused(false);
            taken.pass(20, 0);
            let sound = taken.source.played_seconds() - 0.01;
            let place = course.at(0.0, &taken.sound.clock);
            let off = (place - sound).rem_euclid(0.25);
            assert!(off.min(0.25 - off) < 0.0101, "the pictures are at {place:.3} s, the sound at {sound:.3} s");
        }
        taken.set_paused(true);
        let mut moved = Taken::new(true);
        moved.pass(80, 4);
        assert_eq!(moved.sound.clock.elapsed(), None, "nothing plays while it is paused");
        moved.set_paused(false);
        moved.pass(10, 0);
        assert!(moved.off().abs() < 0.1, "{:.1} ms", moved.off());
        let begins = moved.heard.iter().position(|loud| *loud > 0.0);
        assert_eq!(begins.map(|at| at % Taken::BLOCK), Some(0), "from its first sample");
        moved.pass(100, 0);
        assert!(moved.heard[begins.unwrap()..].iter().all(|loud| *loud == 1.0));
    }

    /// A video whose sound is shorter than its pictures, paused after the sound has ended or as it
    /// ends: the clock goes on without it.
    #[test]
    fn a_video_whose_sound_has_ended_plays_on_after_a_pause() {
        for ended_first in [true, false] {
            let Taken { sound, source, .. } = {
                let mut taken = Taken::new(false);
                taken.pass(100, 4);
                taken
            };
            let at = sound.clock.elapsed().unwrap();
            let ends = || drop(source);
            if ended_first {
                ends();
                sound.clock.set_paused(true);
                sound.clock.set_paused(false);
            } else {
                sound.clock.set_paused(true);
                sound.clock.set_paused(false);
                ends();
            }
            crate::sound::tests::pass(Duration::from_millis(50));
            assert!((sound.clock.elapsed().unwrap() - at - 0.05).abs() < 0.001);
        }
    }

    /// On a Room box the pictures are timed by how far the clock is past each block the card
    /// takes: after a pause that is measured afresh, and not still told of as it was before.
    #[test]
    fn after_a_pause_the_cards_blocks_are_measured_afresh() {
        let mut taken = Taken::new(false);
        taken.pass(20, 0);
        taken.source.heard_block = Some(Duration::from_millis(43));
        taken.pass(100, 6);
        taken.sound.clock.handed_behind.store(50_000, Ordering::Relaxed);
        taken.set_paused(true);
        taken.pass(60, 3);
        taken.set_paused(false);
        taken.pass(1, 0);
        let behind = taken.sound.clock.handed_behind().expect("measured");
        assert!(behind.abs() < 0.0001, "{behind:.4} s");
    }

    /// On a Room box a video's sound starts with one of its display's refreshes, the one its first
    /// picture is timed for, also where the display is busy the first times it is asked; one that
    /// never says keeps it waiting no longer than before.
    #[test]
    fn a_video_whose_display_is_busy_for_several_blocks_starts_in_step_with_its_picture() {
        const HEARD: Duration = Duration::from_millis(43);
        // (What `live.rs`'s own test sets too, for the same process.)
        const LEAD: Duration = Duration::from_micros(12_500);
        const PERIOD: f64 = 1001.0 / 24_000.0;
        struct Display {
            busy: u32,
            asked: AtomicU32,
            refreshed: Instant,
        }
        impl crate::PictureSink for Display {
            fn put_out(&self, _: u64, _: usize, _: (u32, u32), _: Instant) -> bool {
                false
            }
            fn shown(&self, _: u64) -> Option<Option<crate::Refreshes>> {
                let busy = self.asked.fetch_add(1, Ordering::Relaxed) < self.busy;
                let period = Duration::from_secs_f64(PERIOD);
                (!busy).then_some(Some(crate::Refreshes { last: self.refreshed, period, lead: LEAD }))
            }
        }
        for busy in [0, 1, 7, 30, u32::MAX] {
            let mut taken = Taken::new(false);
            taken.source.heard_block = Some(HEARD);
            taken.source.display =
                Some(Arc::new(Display { busy, asked: AtomicU32::new(0), refreshed: crate::sound::now() }));
            // (Looked at in the very block it begins in: what is measured later smooths over it.)
            let begins = (0..70).find_map(|_| {
                taken.pass(10, 0);
                taken.heard.iter().position(|loud| *loud > 0.0)
            });
            let begins = begins.expect("it is heard");
            if busy == u32::MAX {
                assert_eq!(begins, 40 * Taken::BLOCK, "400 ms after it was first asked");
                continue;
            }
            let answered = busy as usize * Taken::BLOCK;
            assert!((answered..=answered + 2002).contains(&begins), "busy {busy} times: after {begins} frames");
            // (The first block is taken 10 ms in.)
            let heard = 0.01 + begins as f64 / 48_000.0 + HEARD.as_secs_f64();
            let off = heard - (heard / PERIOD).round() * PERIOD;
            assert!(off.abs() < 0.0001, "busy {busy} times: heard {off:.4} s from a refresh");
            // The picture of the sound's first instant reaches the display as that is heard.
            let clock = &taken.sound.clock;
            let (wait, known) = clock.picture_timing(Some(HEARD), Some(LEAD));
            let started = taken.time as f64 / 1000.0 - clock.elapsed().unwrap();
            let seen = started + wait + LEAD.as_secs_f64();
            assert!(known && (seen - heard).abs() < 0.0001, "busy {busy} times: seen {seen:.4} s, heard {heard:.4} s");
        }
    }

    /// On a Room box's Pi, played on before FFmpeg has more sound, how far the clock is past the sound
    /// isn't known until there is some, and the pictures' wait is short by that: none is left out as
    /// late meanwhile, and from the first block of the sound on the rule goes on.
    #[test]
    fn no_picture_is_left_out_while_the_cards_delay_is_not_known() {
        const FPS: f64 = 60.0;
        let heard_after = Some(Duration::from_millis(43));
        // The next picture, and what the rule says of each whose time has come.
        let (mut behind, mut next) = (Behind::on(true, FPS, Light::Whole), 0u32);
        let mut put_out = |taken: &Taken| {
            let mut said = Vec::new();
            loop {
                let due = f64::from(next) / FPS;
                let (wait, known) = taken.sound.clock.picture_timing(heard_after, None);
                let now = taken.sound.clock.elapsed().unwrap();
                if now + 0.002 < due + wait {
                    return said;
                }
                said.push(if known { behind.picture(due, now - wait) } else { Verdict::Show });
                next += 1;
            }
        };
        let mut taken = Taken::new(false);
        taken.pass(20, 0);
        taken.source.heard_block = Some(Duration::from_millis(43));
        // The card has fallen 40 ms behind the clock, as it does over a long video.
        crate::sound::tests::pass(Duration::from_millis(40));
        for _ in 0..400 {
            taken.pass(1, (taken.time + 1) % 10);
            put_out(&taken);
        }
        assert!(taken.sound.clock.handed_behind().is_some_and(|behind| behind > 0.035));
        taken.set_paused(true);
        taken.pass(60, 9);
        put_out(&taken);
        // Played on with no sound there: the clock goes, and the card takes silence.
        taken.source.taken.clear();
        let sound = std::mem::take(&mut *taken.sound.waiting.lock().unwrap());
        taken.set_paused(false);
        taken.pass(1, 0);
        assert_eq!(taken.sound.clock.handed_behind(), None, "not known yet");
        let said = put_out(&taken);
        assert!(said.len() > 1 && said.iter().all(|verdict| *verdict == Verdict::Show), "{said:?}");
        // The first block of the sound says it, and the rule holds again: a picture 50 ms late is left out.
        *taken.sound.waiting.lock().unwrap() = sound;
        taken.pass(10, 0);
        let (wait, known) = taken.sound.clock.picture_timing(heard_after, None);
        assert!(known && put_out(&taken).iter().all(|verdict| *verdict == Verdict::Show));
        let now = taken.sound.clock.elapsed().unwrap() - wait;
        assert_eq!(behind.picture(now - 0.05, now), Verdict::Skip);
        // Nor does a sound that is over keep the rule from holding.
        taken.sound.clock.handed_known.store(false, Ordering::Relaxed);
        assert!(!taken.sound.clock.picture_timing(heard_after, None).1);
        taken.sound.clock.sound_ended();
        assert!(taken.sound.clock.picture_timing(heard_after, None).1);
    }

    #[test]
    fn video_sound_pause_volume_and_stop_work_in_the_device_rate_mixer() {
        let rate = 44_100;
        let sound = Arc::new(Sound::new(rate, Clock::with_picture(), Instant::now(), Arc::default(), true, 1.0));
        sound.waiting.lock().unwrap().extend([0.25, -0.25, 0.5, -0.5]);
        let (mixer, mut mixed) = rodio::mixer::mixer(CHANNELS, rate);
        mixer.add(SoundSource::new(sound.clone()));
        assert_eq!((mixed.next(), mixed.next()), (Some(0.0), Some(0.0)));
        assert_eq!(sound.clock.elapsed(), None);
        sound.paused.store(false, Ordering::Relaxed);
        assert_eq!(mixed.next(), Some(0.25));
        sound.volume.store(0.5f32.to_bits(), Ordering::Relaxed);
        assert_eq!(mixed.next(), Some(-0.25), "both channels of the frame have the same gain");
        assert_eq!((mixed.next(), mixed.next()), (Some(0.25), Some(-0.25)));
        sound.stop.store(true, Ordering::Relaxed);
        assert_eq!(mixed.next(), None);
    }

    /// Measures, and checks nothing: how long a 1080p MP4's first picture takes from the moment
    /// the video is asked for, over ten fresh copies each way: opened alone (FFmpeg must be asked
    /// what it is first), opened after its still was taken (as the media bin takes one of each
    /// video it lists), and opened a moment after its still was asked for (a video added and
    /// shown at once). `cargo test -p sp-video the_first_picture_of_a_fresh -- --ignored
    /// --nocapture`, on a computer with FFmpeg and libx264 or FFmpeg's own MPEG-4.
    #[test]
    #[ignore = "a measurement: it takes a minute and prints its numbers"]
    fn the_first_picture_of_a_fresh_video_is_timed_three_ways() {
        let Some(ffmpeg) = tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: the first picture wasn't timed");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-first-picture-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let made = dir.join("made.mp4");
        let make = |codec: &[&str]| {
            Command::new(&ffmpeg)
                .args(["-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=1920x1080:r=30:d=6"])
                .args(codec)
                .args(["-pix_fmt", "yuv420p", "-g", "60"])
                .arg(&made)
                .status()
                .is_ok_and(|status| status.success())
        };
        assert!(make(&["-c:v", "libx264", "-preset", "veryfast"]) || make(&["-c:v", "mpeg4", "-q:v", "4"]));
        // (first picture, FFmpeg asked what it is, how the log said it was asked), in ms.
        let open = |path: &Path| {
            let mut player = Player::open_with(path, true, Arc::default(), Begin::default(), HARDWARE, Duration::ZERO)
                .expect("opens");
            let asked = Instant::now();
            while !player.ready() && asked.elapsed() < Duration::from_secs(30) {
                std::thread::sleep(Duration::from_millis(1));
            }
            assert!(player.ready() && player.problem().is_none(), "{:?}", player.problem());
            let came = asked.elapsed().as_secs_f64() * 1000.0;
            std::thread::sleep(Duration::from_millis(120));
            let _ = player.tick();
            let notes: Vec<String> = std::iter::from_fn(|| player.take_note()).collect();
            let note = notes.into_iter().find(|note| note.starts_with("opened ")).expect("the open is logged");
            let (before, after) = note.split_once(" ms for FFmpeg to say what it is").expect("the probe's time");
            let probe: f64 = before.rsplit(' ').next().and_then(|ms| ms.parse().ok()).expect("a number");
            let how = match after {
                after if after.starts_with(", ") => "asked",
                after if after.starts_with(" (remembered)") => "remembered",
                _ => "shared",
            };
            (came, probe, how)
        };
        let fresh = |way: &str, n: usize| {
            let path = dir.join(format!("{way}-{n}.mp4"));
            std::fs::copy(&made, &path).unwrap();
            path
        };
        let said = |way: &str, mut runs: Vec<(f64, f64, &str)>| {
            runs.sort_by(|a, b| a.0.total_cmp(&b.0));
            let each: Vec<String> =
                runs.iter().map(|(came, probe, how)| format!("{came:.0}/{probe:.0} {how}")).collect();
            let mean = runs.iter().map(|run| run.0).sum::<f64>() / runs.len() as f64;
            let middle = (runs[runs.len() / 2 - 1].0 + runs[runs.len() / 2].0) / 2.0;
            println!(
                "first picture, {way}: middle {middle:.0} ms, mean {mean:.0} ms, {:.0} to {:.0} ms (first picture/probe, \
                 each: {})",
                runs[0].0,
                runs[runs.len() - 1].0,
                each.join(", ")
            );
        };
        const RUNS: usize = 10;
        said("opened alone", (0..RUNS).map(|n| open(&fresh("alone", n))).collect());
        said(
            "opened after its still was taken",
            (0..RUNS)
                .map(|n| {
                    let path = fresh("listed", n);
                    still(&path, 512, 0.5).expect("its still");
                    open(&path)
                })
                .collect(),
        );
        said(
            "opened 20 ms after its still was asked for",
            (0..RUNS)
                .map(|n| {
                    let path = fresh("together", n);
                    let listed = path.clone();
                    let listing = std::thread::spawn(move || still(&listed, 512, 0.5).map(|_| ()));
                    std::thread::sleep(Duration::from_millis(20));
                    let run = open(&path);
                    listing.join().expect("the still's thread").expect("its still");
                    run
                })
                .collect(),
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A line of the sync trace is said without waiting for stderr: the sound output's thread
    /// and the pictures' thread say them, and a slow write there made the slip it measured.
    #[test]
    fn a_line_of_the_sync_trace_never_waits_for_stderr() {
        let (holding, held) = std::sync::mpsc::channel();
        let holder = std::thread::spawn(move || {
            let _stderr = std::io::stderr().lock();
            holding.send(()).unwrap();
            std::thread::sleep(Duration::from_millis(400));
        });
        held.recv().unwrap();
        let said = Instant::now();
        trace("sync trace: a test's line, said while another thread held stderr".to_owned());
        let took = said.elapsed();
        holder.join().unwrap();
        assert!(took < Duration::from_millis(200), "saying the line waited {took:?} for stderr");
    }

    #[test]
    fn pictures_started_again_keep_the_videos_place_in_a_run_joined_part_way_in() {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        // A 20 s video begun 15 s in and followed by a second FFmpeg from its start: its passes
        // end when the clock reads 5 s, 25 s, 45 s.
        let joined = |at: f64| Again::at(at, 30.0, 15.0, Some(20.0), None, Some(20.0)).expect("it goes round");
        let first = joined(2.0);
        assert!(near(first.place.0, 17.0) && !first.place.1 && first.place.2.is_none(), "{:?}", first.place);
        assert!(near(first.due, 2.0) && first.next_pass.is_some_and(|next| near(next, 5.0)));
        // In a pass's last second: from the start, going round, at the next pass's time.
        let end = joined(4.5);
        assert_eq!(end.place, (0.0, true, None));
        assert!(near(end.due, 5.0) && end.next_pass.is_none());
        let later = joined(12.0);
        assert!(near(later.place.0, 7.0) && !later.place.1, "{:?}", later.place);
        assert!(near(later.due, 12.0) && later.next_pass.is_some_and(|next| near(next, 25.0)));
        // A time between two pictures is the next picture's.
        let between = joined(12.01);
        assert!(near(between.due, 12.0 + 1.0 / 30.0) && near(between.place.0, 7.0 + 1.0 / 30.0));
        // FFmpeg taking it round by itself from the start: passes end at 20 s, 40 s.
        let whole = Again::at(27.0, 30.0, 0.0, Some(20.0), None, Some(20.0)).expect("it goes round");
        assert!(near(whole.place.0, 7.0) && near(whole.due, 27.0) && whole.next_pass.is_some_and(|n| near(n, 40.0)));
        // A run that ends at the video's end: from where the clock will be, and not in its last
        // second.
        let once = Again::at(2.0, 30.0, 15.0, None, None, Some(20.0)).expect("three seconds are left");
        assert!(near(once.place.0, 17.0) && !once.place.1 && near(once.due, 2.0) && once.next_pass.is_none());
        assert!(Again::at(4.5, 30.0, 15.0, None, None, Some(20.0)).is_none());
        // One with an end point: FFmpeg is given what is left of it.
        let cut = Again::at(2.0, 30.0, 5.0, None, Some(6.0), Some(20.0)).expect("four seconds are left");
        assert!(near(cut.place.0, 7.0) && cut.place.2.is_some_and(|most| near(most, 4.0)));
    }

    /// What was learned of a kind is read back under each decoder FFmpeg is asked for: a line
    /// written for one that the reader did not know was lost the next time the app ran.
    #[test]
    fn every_decoder_a_kind_is_written_with_is_read_back() {
        for decoder in ["videotoolbox", "d3d11va", "cuda", "vaapi", "drm"] {
            let kind = LightKind::of(Some(decoder), &large_h264(), true);
            let line = format!("{}\t{}", kind.line(), Light::NoUnused.arguments()[1]);
            assert_eq!(LightKind::read(&line), Some((kind, Light::NoUnused)), "{decoder}");
        }
        let kind = LightKind::of(None, &large_h264(), true);
        let line = format!("{}\t{}", kind.line(), Light::NoUnused.arguments()[1]);
        assert_eq!(LightKind::read(&line), Some((kind, Light::NoUnused)));
        assert_eq!(line, "processor\th264\t1\tto-30\tnoref", "as the file had it before");
        // The same video with its pictures turned into colours by FFmpeg is a kind of its own.
        let painted = LightKind::of(None, &large_h264(), false);
        assert_ne!(painted, kind);
        let line = format!("{}\t{}", painted.line(), Light::NoUnused.arguments()[1]);
        assert_eq!(line, "processor\th264\t1\tto-30\trgba\tnoref");
        assert_eq!(LightKind::read(&line), Some((painted, Light::NoUnused)));
        assert_eq!(LightKind::read("processor\th264\t1\tto-30\trgba"), None);
        assert_eq!(LightKind::read(&line.replace(ON_PROCESSOR, "something-else")), None);
        #[cfg(target_os = "linux")]
        assert!(LIGHT_DECODERS.contains(&DRM));
    }

    /// Where a display's memory takes three planes, FFmpeg's own decoder's pictures are asked
    /// for as they are, written without the copy `rawvideo` makes; where it takes two only, or
    /// the pictures are the graphics chip's, as NV12.
    #[test]
    fn pictures_for_a_displays_memory_are_three_planes_where_it_takes_them() {
        let (yes, no) = (|| true, || false);
        assert_eq!(PlaneLayout::choose(true, None, yes), PlaneLayout::Yuv420p, "not lent: as before");
        assert_eq!(PlaneLayout::choose(true, Some(true), yes), PlaneLayout::Yuv420pFramed);
        assert_eq!(PlaneLayout::choose(true, Some(true), no), PlaneLayout::Yuv420p, "an FFmpeg with rawvideo alone");
        assert_eq!(PlaneLayout::choose(true, Some(false), yes), PlaneLayout::Nv12, "a display that takes two");
        for lent in [None, Some(false), Some(true)] {
            assert_eq!(PlaneLayout::choose(false, lent, yes), PlaneLayout::Nv12, "the chip's pictures, or 10-bit");
        }
        assert!(PlaneLayout::Yuv420pFramed.three() && PlaneLayout::Yuv420p.three());
        assert!(!PlaneLayout::Nv12.three() && !PlaneLayout::Nv12At(16).three());
        assert!(lists_framed(" File formats:\n  E rawvideo        raw video\n  E yuv4mpegpipe    YUV4MPEG pipe\n"));
        assert!(!lists_framed(" File formats:\n  E rawvideo        raw video\n D  yuv4mpegpipe    YUV4MPEG pipe\n"));

        let info = large_h264();
        let arguments = |layout: PlaneLayout, full_range: bool| -> Vec<String> {
            let planes = Some((layout, Colours { matrix: Matrix::Bt709, full_range }));
            Pictures { size: (1920, 1080), planes, on_chip: false, light: Light::Whole, after_a_stop: false }
                .command(Path::new("ffmpeg"), Path::new("movie.mp4"), &info, None, (0.0, true, None))
                .get_args()
                .map(|argument| argument.to_string_lossy().into_owned())
                .collect()
        };
        let tail = |arguments: &[String]| arguments[arguments.len() - 6..].join(" ");
        assert_eq!(
            tail(&arguments(PlaneLayout::Yuv420pFramed, false)),
            format!("fps={:.4},scale=1920:1080,setsar=1 -pix_fmt yuv420p -f yuv4mpegpipe pipe:1", info.fps)
        );
        // (A video in the full range is still told to stay in it.)
        assert_eq!(
            tail(&arguments(PlaneLayout::Yuv420pFramed, true)),
            format!(
                "fps={:.4},scale=1920:1080:out_range=pc,setsar=1 -pix_fmt yuv420p -f yuv4mpegpipe pipe:1",
                info.fps
            )
        );
        assert_eq!(
            tail(&arguments(PlaneLayout::Yuv420p, false)),
            format!("fps={:.4},scale=1920:1080:out_range=tv,setsar=1 -pix_fmt yuv420p -f rawvideo pipe:1", info.fps)
        );
        assert_eq!(
            tail(&arguments(PlaneLayout::Nv12, false)),
            format!("fps={:.4},scale=1920:1080:out_range=tv,setsar=1 -pix_fmt nv12 -f rawvideo pipe:1", info.fps)
        );
    }

    /// One byte at a time, or as many as asked: what a pipe may give.
    struct Trickle<'a>(&'a [u8], usize);

    impl Read for Trickle<'_> {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            let n = into.len().min(self.1).min(self.0.len());
            into[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }

    /// FFmpeg's `yuv4mpegpipe` is read as the pictures alone, however the pipe hands the bytes
    /// over; two FFmpeg one after the other (a run joined by a second from the start) each
    /// begin with their own first line; raw pictures are passed through untouched.
    #[test]
    fn framed_pictures_are_read_without_their_lines() {
        let head = b"YUV4MPEG2 W4 H2 F60:1 Ip A1:1 C420jpeg XYSCSS=420JPEG XCOLORRANGE=LIMITED\n";
        let mut written = head.to_vec();
        for picture in [*b"FRAMEa", *b"second", *b"YUV4MP"] {
            written.extend_from_slice(b"FRAME\n");
            written.extend_from_slice(&picture);
        }
        for most in [1, 2, 5, 7, 4096] {
            let mut pipe = PicturePipe::new(Trickle(&written, most), Some(6));
            let mut picture = [0u8; 6];
            for expected in [b"FRAMEa", b"second", b"YUV4MP"] {
                pipe.read_exact(&mut picture).unwrap();
                assert_eq!(&picture, expected, "{most} bytes at a time");
            }
            assert_eq!(pipe.read(&mut picture).unwrap(), 0, "the end, with nothing left over");
            // Joined: the second FFmpeg's own first line is taken out too.
            let mut both = PicturePipe::new(Trickle(&written, most), Some(6))
                .chain(PicturePipe::new(Trickle(&written, most), Some(6)));
            let mut all = Vec::new();
            both.read_to_end(&mut all).unwrap();
            assert_eq!(all, b"FRAMEasecondYUV4MPFRAMEasecondYUV4MP");
        }
        // Something said after FRAME is part of its line.
        let mut said = PicturePipe::new(Trickle(b"YUV4MPEG2 W4 H2\nFRAME Ip\nabcdef", 3), Some(6));
        let mut picture = [0u8; 6];
        said.read_exact(&mut picture).unwrap();
        assert_eq!(&picture, b"abcdef");
        // A picture cut short, and bytes that are no picture's line, are errors, not pictures.
        let mut short = PicturePipe::new(Trickle(b"YUV4MPEG2 W4 H2\nFRAME\nabc", 4096), Some(6));
        assert!(short.read_exact(&mut picture).is_err());
        let mut other = PicturePipe::new(Trickle(b"YUV4MPEG2 W4 H2\nabcdefFRAME\n", 4096), Some(6));
        assert!(other.read_exact(&mut picture).is_err());
        let mut cut = PicturePipe::new(Trickle(b"YUV4MPEG2 W4 H2\nFRA", 4096), Some(6));
        assert!(cut.read_exact(&mut picture).is_err());
        // Raw pictures: every byte is a picture's.
        let mut raw = PicturePipe::new(Trickle(b"FRAME\nabcdef", 5), None);
        let mut all = Vec::new();
        raw.read_to_end(&mut all).unwrap();
        assert_eq!(all, b"FRAME\nabcdef");
    }

    #[test]
    fn pictures_decoded_lighter_ask_ffmpeg_to_skip_before_its_input() {
        let info = large_h264();
        let arguments = |light: Light| -> Vec<String> {
            Pictures { size: (MAX_W, MAX_H), planes: None, on_chip: false, light, after_a_stop: false }
                .command(Path::new("ffmpeg"), Path::new("movie.mkv"), &info, Some("videotoolbox"), (12.5, false, None))
                .get_args()
                .map(|argument| argument.to_string_lossy().into_owned())
                .collect()
        };
        let whole = arguments(Light::Whole);
        assert!(!whole.iter().any(|argument| argument == "-skip_frame"));
        let light = Light::NoUnused;
        let lighter = arguments(light);
        let skip = lighter.iter().position(|argument| argument == "-skip_frame").unwrap();
        let input = lighter.iter().position(|argument| argument == "-i").unwrap();
        assert!(skip < input, "it is the decoder's to skip: {lighter:?}");
        assert_eq!(lighter[skip + 1], light.arguments()[1]);
        // Nothing else changes: the same place, pictures and count a second.
        let rest: Vec<&String> =
            lighter.iter().filter(|argument| !light.arguments().contains(&argument.as_str())).collect();
        assert_eq!(rest, whole.iter().collect::<Vec<_>>());
    }

    #[test]
    fn how_light_a_kind_of_video_had_to_be_decoded_is_remembered_for_the_next() {
        let memory = Mutex::new(Learned::default());
        let kind = LightKind::of(Some("videotoolbox"), &large_h264(), true);
        let other = LightKind::of(None, &large_h264(), true);
        let fast = LightKind { fast: true, ..kind };
        assert_eq!(remembered_light(&memory, kind), Light::Whole);
        remember_light(&memory, kind, Light::NoUnused);
        remember_light(&memory, kind, Light::NoUnused);
        assert_eq!(remembered_light(&memory, kind), Light::NoUnused);
        assert_eq!(memory.lock().unwrap().known.len(), 1);
        assert_eq!(remembered_light(&memory, other), Light::Whole);
        assert_eq!(remembered_light(&memory, fast), Light::Whole);
        // Decoded whole again, nothing is kept of the kind.
        remember_light(&memory, kind, Light::Whole);
        assert_eq!(remembered_light(&memory, kind), Light::Whole);
        assert!(memory.lock().unwrap().known.is_empty());
    }

    /// What was learned is in the file the next time the app runs, a line a kind, and a line
    /// that can't be read is passed over.
    #[test]
    fn how_light_a_kind_had_to_be_decoded_is_kept_in_a_file() {
        let folder = crate::test_folder::folder().join(format!("sp-learned-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("video-decoding.txt");
        let memory = Mutex::new(Learned::default());
        learn_from(&memory, file.clone());
        let hevc = Info { codec: Codec::Hevc, ..large_h264() };
        let (kind, other) =
            (LightKind::of(Some("videotoolbox"), &hevc, true), LightKind::of(None, &large_h264(), true));
        let fast = LightKind { fast: true, ..other };
        remember_light(&memory, kind, Light::NoUnused);
        remember_light(&memory, other, Light::NoUnused);
        remember_light(&memory, fast, Light::NoUnused);
        let text = std::fs::read_to_string(&file).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines[0].starts_with('#'), "{text}");
        assert_eq!(
            lines[1..],
            [
                "videotoolbox\thevc\t1\tto-30\tnoref",
                "processor\th264\t1\tto-30\tnoref",
                "processor\th264\t1\tover-30\tnoref"
            ]
        );
        // The next run of the app.
        std::fs::write(
            &file,
            format!("{text}nonsense\nprocessor\th264\t9\tto-30\tnoref\nwho\th264\t0\tto-30\tnoref\n"),
        )
        .unwrap();
        let next = Mutex::new(Learned::default());
        assert_eq!(remembered_light(&next, kind), Light::Whole);
        learn_from(&next, file.clone());
        assert_eq!(remembered_light(&next, kind), Light::NoUnused);
        assert_eq!(remembered_light(&next, other), Light::NoUnused);
        assert_eq!(remembered_light(&next, fast), Light::NoUnused);
        assert_eq!(next.lock().unwrap().known.len(), 3);
        // Forgotten there too.
        remember_light(&next, kind, Light::Whole);
        assert!(!std::fs::read_to_string(&file).unwrap().contains("hevc"));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_clock_waits_to_start_and_stops_while_paused() {
        let clock = Clock::default();
        assert_eq!(clock.elapsed(), None);
        clock.start();
        std::thread::sleep(Duration::from_millis(30));
        clock.set_paused(true);
        let at = clock.elapsed().unwrap();
        std::thread::sleep(Duration::from_millis(30));
        assert!((clock.elapsed().unwrap() - at).abs() < 0.001, "paused");
        clock.set_paused(false);
        std::thread::sleep(Duration::from_millis(20));
        assert!(clock.elapsed().unwrap() > at + 0.015);
    }
}
