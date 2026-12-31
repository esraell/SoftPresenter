//! Videos, and pictures in formats beyond the common few. macOS's own player (AVFoundation)
//! plays what it can, decoding in hardware: MP4, MOV, HEVC, ProRes and the like. Everything
//! else (MKV, WebM, AVI, or a codec this Mac's player lacks) is played by FFmpeg, run as a
//! separate program, without converting it first. Pictures are read with ImageIO, which reads
//! what Preview reads (HEIC, TIFF, PSD and others). On Windows, PDF pages are drawn by Windows'
//! own PDF reader (`pdf_windows`).
//!
//! A [`Player`] is made and controlled on the main thread. The pictures it makes are taken from
//! a [`Frames`], which can go to another thread: the one drawing the screens.
//!
//! Web pages are drawn the same way: a [`WebPage`] made on the main thread, its pictures taken
//! from a [`Frames`] (see the `web` module).
//!
//! Videos hand their sound to the [`sound`] module's mix as well, for screens that send
//! sound beside their pictures (NDI). A web page plays its sound through the system's speakers.
//!
//! Calls into the system's media frameworks use `unsafe` in `mac`, `web_mac`,
//! `web_windows` and `web_linux`. Each such call says why it is sound.

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod mac;

#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
mod web_mac;

#[cfg(windows)]
#[allow(unsafe_code)]
mod web_windows;

#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
mod web_linux;

pub mod web;
pub use web::WebPage;
pub mod web_proxy;

pub mod check;

#[cfg(test)]
#[path = "../../sp-app/src/test_folder.rs"]
mod test_folder;

mod ffmpeg;
#[cfg(windows)]
pub use ffmpeg::set_ffmpeg_sha256_reader;
pub use ffmpeg::{
    DrawingGpu, NotRead, SoundInfo, SoundProblem, SoundReader, decode_sound, end_answers, set_drawing_gpu, sound_info,
    wait_for_players_let_go,
};

mod room;
pub use room::{Lender, LentRoom, PictureSink, Refreshes, lend_planes_from, put_pictures_out_through};

mod chip;
pub use chip::{ChipDecoder, ChipDecoders, ChipPicture, decode_hevc_on_chip_with, decode_on_chip_with};

mod flv;
mod ts;

mod h264_colours;
mod live;
pub use h264_colours::h264_colours;
pub use live::{
    LiveDecoder, LiveFrames, heard_after_due, put_out_late, set_shown_after, shown_after, shown_painted, stamp_instant,
};

/// Whether the sync trace is on (`SOFTPRESENTER_TRACE_SYNC`, in any copy): once a second, how
/// far the sound and the pictures have got, to check they keep in step.
pub fn sync_tracing() -> bool {
    ffmpeg::tracing()
}

/// Says a line of the sync trace on the standard error, without waiting for it to be written
/// (see [`sync_tracing`]): for live sources, whose sound and pictures the app plays itself.
pub fn trace_sync(line: String) {
    if ffmpeg::tracing() {
        ffmpeg::trace(line);
    }
}

/// The largest picture FFmpeg is asked for: a larger video's pictures are made to fit within it.
pub const LARGEST_PICTURE: (u32, u32) = (ffmpeg::MAX_W, ffmpeg::MAX_H);

pub use ffmpeg::NO_AV1;

mod behind;
mod pace;
pub use pace::{Behind, PaceMinute, Taken, fps_words, take_pace_totals};

#[cfg(any(target_os = "macos", test))]
mod gate;
#[cfg(any(target_os = "macos", test))]
mod stand;

/// A testing switch's value (`SOFTPRESENTER_…`), honoured only in a test copy: one started with a
/// data folder of its own (`SOFTPRESENTER_DATA`), so a switch left set on a church's computer
/// never slows its videos there (sp-app's `testing_aids` lists them all).
pub(crate) fn testing_aid(name: &str) -> Option<String> {
    let test_copy = std::env::var_os("SOFTPRESENTER_DATA").is_some_and(|data| !data.is_empty());
    if test_copy { std::env::var(name).ok() } else { None }
}

/// Writes a line to the standard error, for someone running the app from a terminal. One it can't
/// take (its window is gone, or it goes to a file on a full disk) is dropped: `eprintln!` would
/// panic, and end the thread or the app.
pub fn say_err(words: impl std::fmt::Display) {
    use std::io::Write as _;
    let _ = writeln!(std::io::stderr(), "{words}");
}

pub mod sound;

/// Does one pass's work of a thread, with what the system autoreleases meanwhile let go of at its
/// end. For a thread that lives long and has no loop of the system's: macOS empties its pool only as
/// the thread ends. What outlasts the pass is held by a count of its own. A pass ends before the
/// thread waits for its next work. Windows and Linux have no such pools.
#[cfg(target_os = "macos")]
pub fn pass<R>(work: impl FnOnce() -> R) -> R {
    objc2::rc::autoreleasepool(|_| work())
}

#[cfg(not(target_os = "macos"))]
pub fn pass<R>(work: impl FnOnce() -> R) -> R {
    work()
}

#[cfg(target_os = "macos")]
pub use mac::{
    DisplayWatch, DragOffer, GpuImport, GpuNext, cover_display, display_names, drag_offer, home_folder, memory_in_all,
    on_main_queue, output_level, pdf_draw, pdf_sizes, picture, picture_depth, picture_size, reduce_motion,
    terminate_app,
};

#[cfg(not(target_os = "macos"))]
mod other;

#[cfg(not(target_os = "macos"))]
pub use other::{display_names, home_folder, picture, picture_depth, picture_size, reduce_motion};

#[cfg(all(not(target_os = "macos"), not(windows)))]
pub use other::{pdf_draw, pdf_sizes};

// PDF pages on Windows, by Windows' own PDF reader (asked through PowerShell; no unsafe code).
#[cfg(any(windows, test))]
mod pdf_windows;

#[cfg(windows)]
pub use pdf_windows::{pdf_draw, pdf_sizes, powershell};

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How the output the system sends sound to stands, read without opening it. What the output
/// doesn't tell (a display over HDMI has no level of its own on a Mac) is `None`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OutputLevel {
    pub name: Option<String>,
    pub muted: Option<bool>,
    /// 0 to 1.
    pub volume: Option<f32>,
}

/// Whether a video's pictures are coming, for the pace: playing, ready, and not waiting for the
/// sound's output.
fn moving(playing: bool, ready: bool, waiting_for_output: bool) -> bool {
    playing && ready && !waiting_for_output
}

/// Videos the system's player is asked to play first; anything else goes to FFmpeg.
const SYSTEM_VIDEOS: [&str; 4] = ["mp4", "mov", "m4v", "3gp"];

fn system_first(path: &Path) -> bool {
    cfg!(target_os = "macos")
        && path.extension().is_some_and(|ext| SYSTEM_VIDEOS.contains(&ext.to_string_lossy().to_lowercase().as_str()))
}

/// Whether the system says its own player can play a video's pictures, on this computer; `None`
/// where it isn't asked to (FFmpeg plays the file: everything but an MP4 or MOV on a Mac), or for a
/// file with no pictures. It reads the file: never on a thread that draws.
pub fn system_plays(path: &Path) -> Option<bool> {
    #[cfg(target_os = "macos")]
    if system_first(path) {
        return mac::plays(path);
    }
    let _ = path;
    None
}

/// The files the system's player played with no picture, though it said it could, by their path,
/// length and time of change: FFmpeg plays them at once the next time.
#[cfg(target_os = "macos")]
static NO_PICTURES: Mutex<Vec<(PathBuf, u64, Option<std::time::SystemTime>)>> = Mutex::new(Vec::new());

/// What [`NO_PICTURES`] knows a file by.
#[cfg(target_os = "macos")]
fn known_by(path: &Path) -> Option<(PathBuf, u64, Option<std::time::SystemTime>)> {
    let about = std::fs::metadata(path).ok()?;
    Some((path.to_owned(), about.len(), about.modified().ok()))
}

/// Whether the system's player played that file with no picture before.
#[cfg(target_os = "macos")]
fn gave_none_before(path: &Path) -> bool {
    let none = NO_PICTURES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    !none.is_empty() && known_by(path).is_some_and(|file| none.contains(&file))
}

/// Keeps that it did.
#[cfg(target_os = "macos")]
fn keep_gave_none(path: &Path) {
    let mut none = NO_PICTURES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(file) = known_by(path).filter(|file| !none.contains(file)) {
        none.push(file);
    }
}

/// True when FFmpeg is on this computer, for the videos the system's player can't play.
pub fn ffmpeg_found() -> bool {
    ffmpeg::tool("ffmpeg").is_some()
}

/// Where the FFmpeg program is (the app's own, then one installed on the computer), for the
/// separate program that receives phone screens, which is handed it to decode with.
pub fn ffmpeg_program() -> Option<std::path::PathBuf> {
    ffmpeg::tool("ffmpeg")
}

/// Tells the video code the file in the app's own folder where it keeps which kinds of video
/// this computer had to decode lighter for their pictures to keep up with their sound, and
/// reads it: such a video then starts so from its first picture. The first one set stays.
pub fn set_learned_decoding_file(file: PathBuf) {
    ffmpeg::set_learned_file(file);
}

/// Where FFmpeg is looked for, in order (see `ffmpeg::places`), for the log to say when none is
/// found.
pub fn ffmpeg_places() -> Vec<std::path::PathBuf> {
    ffmpeg::places("ffmpeg")
}

/// Tells the lookup where the app keeps its own FFmpeg (copied from beside the program, or
/// fetched), in place of Windows' usual `%LOCALAPPDATA%\SoftPresenter\ffmpeg` (a test copy's
/// own data folder), before anything looks for FFmpeg. The first one set stays.
pub fn set_fetched_ffmpeg_folder(folder: PathBuf) {
    ffmpeg::set_fetched_folder(folder);
}

/// Tells the lookup the app has checked that its folder holds the app's own FFmpeg, which is
/// then looked for there first, before beside the program.
pub fn set_fetched_ffmpeg_checked(checked: bool) {
    ffmpeg::set_fetched_checked(checked);
}

/// The places FFmpeg would be looked for, in order, if the app kept its own in `fetched`,
/// checked or not (for the tests of that folder).
pub fn ffmpeg_places_with_fetched(fetched: &Path, checked: bool) -> Vec<PathBuf> {
    ffmpeg::places_with("ffmpeg", Some(fetched), checked)
}

/// Where FFmpeg would be found if the app kept its own, checked, in `fetched`: the lookup
/// [`ffmpeg_program`] makes, with that folder in place of the usual one (for the tests).
pub fn ffmpeg_program_with_fetched(fetched: &Path) -> Option<PathBuf> {
    ffmpeg_places_with_fetched(fetched, true).into_iter().find(|place| place.is_file())
}

/// When a video's key pictures come, in seconds into it: those from `from` on, `span` seconds
/// of them (FFmpeg gives a picture at once only from one of them). Runs a program and waits
/// for it: never on a thread that draws. Empty when it could not be asked.
pub fn key_pictures(path: &Path, from: f64, span: f64) -> Vec<f64> {
    ffmpeg::key_pictures(path, from, span)
}

/// What FFmpeg's probe says a video is: its width, its height and its pictures a second. Runs a
/// program and waits for it (unless the file was looked at before, unchanged): never on a
/// thread that draws.
pub fn video_summary(path: &Path) -> Option<(u32, u32, f64)> {
    ffmpeg::probe_remembered(path).ok().map(|(info, _)| (info.width, info.height, info.fps))
}

/// A still from a video, no larger than `max_side` on its longer side: from the system's player
/// if it can read the video, otherwise from FFmpeg. Many videos open on black or fade in, so a
/// dark picture half a second in is passed over for one a little later.
///
/// Where the system says that it can't play the pictures, it isn't asked for one: it can give a
/// broken one all the same (as it plays them: H.264 in 10 bits on an Intel Mac comes out green).
pub fn still(path: &Path, max_side: u32) -> Result<Frame, NotRead> {
    let _under_way = check::UnderWay::begins();
    #[cfg(target_os = "macos")]
    let system = |at| mac::still(path, max_side, at);
    #[cfg(not(target_os = "macos"))]
    let system = |_| Err(String::new());
    still_by(system_plays(path), system_first(path), system, |at| ffmpeg::still(path, max_side, at))
}

/// [`still`], from the picture each of the two gives at a time. `plays` is what the system says of the
/// video ([`system_plays`]), `first` whether its player is the one meant to play it.
fn still_by<E: Into<NotRead>>(
    plays: Option<bool>,
    first: bool,
    system: impl Fn(f64) -> Result<Frame, String>,
    ffmpeg: impl Fn(f64) -> Result<Frame, E>,
) -> Result<Frame, NotRead> {
    let one = |at| {
        let system = if plays == Some(false) { Err(String::new()) } else { system(at) };
        system.or_else(|system_error| {
            ffmpeg(at).map_err(|ffmpeg_error| {
                let ffmpeg_error = ffmpeg_error.into();
                // A video the system read fine but FFmpeg can't is still the system's problem to report.
                // (FFmpeg might have read it, where it gave no answer.)
                let said = if first && !system_error.is_empty() { system_error } else { ffmpeg_error.said };
                NotRead { said, ..ffmpeg_error }
            })
        })
    };
    let mut last = None;
    for at in [0.5, 2.0, 5.0] {
        match one(at) {
            Ok(frame) if !dark(&frame) => return Ok(frame),
            Ok(frame) => last = Some(frame),
            Err(problem) => return last.ok_or(problem),
        }
    }
    last.ok_or_else(|| "The video has no picture.".to_owned().into())
}

/// How long a video is, in seconds: as the system's player reads it if it can, otherwise as
/// FFmpeg says. `None` when neither can say. It reads the file, so it is for a thread that may
/// wait (the media bin's readers), not the screens'.
pub fn length(path: &Path) -> Option<f64> {
    #[cfg(target_os = "macos")]
    if let Some(seconds) = mac::length(path) {
        return Some(seconds);
    }
    ffmpeg::probe_remembered(path).ok()?.0.duration.filter(|seconds| seconds.is_finite() && *seconds > 0.0)
}

/// The size a video's pictures are stored in, before they are turned: as the system's player reads it if
/// it can, otherwise as FFmpeg says. It reads the file, so it is for a thread that may wait.
pub fn stored_size(path: &Path) -> Option<(u32, u32)> {
    #[cfg(target_os = "macos")]
    if let Some(size) = mac::stored_size(path) {
        return Some(size);
    }
    Some(ffmpeg::probe_remembered(path).ok()?.0.stored)
}

/// True for a picture that is nearly all black: a video's opening before its first scene.
fn dark(frame: &Frame) -> bool {
    let pixels = frame.rgba.as_chunks::<4>().0;
    let step = (pixels.len() / 2000).max(1);
    let (sum, count) = pixels.iter().step_by(step).fold((0u64, 0u64), |(sum, count), [r, g, b, _]| {
        (sum + u64::from(*r) * 3 + u64::from(*g) * 6 + u64::from(*b), count + 10)
    });
    count == 0 || sum / count < 20
}

/// Where a playing video's (or a web page's) pictures are taken from. It can be sent to
/// another thread.
#[derive(Clone)]
pub enum Frames {
    Video(VideoFrames),
    Web(web::WebFrames),
    /// A live source's pictures, handed in from outside (see the `live` module).
    Live(LiveFrames),
}

/// Where a playing video's pictures are taken from: whichever engine plays it now, the same
/// handle after a file lined up to follow has taken over.
#[derive(Clone)]
pub struct VideoFrames(Arc<Mutex<Source>>);

impl VideoFrames {
    /// The engine's pictures now. Only a hand-over holds the lock, for as long as it takes to
    /// put the new engine's in.
    fn now(&self) -> Source {
        self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }
}

impl Frames {
    /// True when both take pictures from the same video (the same player, whichever file it
    /// plays now).
    pub fn same(&self, other: &Frames) -> bool {
        match (self, other) {
            (Frames::Video(a), Frames::Video(b)) => Arc::ptr_eq(&a.0, &b.0),
            (Frames::Web(a), Frames::Web(b)) => a.same(b),
            (Frames::Live(a), Frames::Live(b)) => a.same(b),
            _ => false,
        }
    }

    /// True for a live source's pictures ([`LiveFrames`]).
    pub fn is_live(&self) -> bool {
        matches!(self, Frames::Live(_))
    }

    /// The picture to show now, if there is a new one since the last was taken.
    pub fn next(&self) -> Option<Frame> {
        match self {
            Frames::Video(video) => match video.now() {
                #[cfg(target_os = "macos")]
                Source::System(frames) => frames.next(),
                #[cfg(target_os = "macos")]
                Source::Opening => None,
                Source::Ffmpeg(frames) => frames.next(),
            },
            Frames::Web(frames) => frames.next(),
            Frames::Live(frames) => frames.next(),
        }
    }

    /// The picture to show now as a GPU texture made of the decoder's own memory, with nothing
    /// copied, for a video the system plays whose pictures can go that way (see
    /// [`GpuNext`]). The thread drawing the screens asks this first, and copies with
    /// [`Frames::next_with`] when it is answered [`GpuNext::Unavailable`].
    #[cfg(target_os = "macos")]
    pub fn next_texture(&self, import: &GpuImport, device: &wgpu::Device) -> GpuNext {
        match self {
            Frames::Video(video) => match video.now() {
                Source::System(frames) => frames.next_texture(import, device),
                // Nothing yet: the screens keep what they have, and take nothing by copying either.
                Source::Opening => GpuNext::Nothing,
                Source::Ffmpeg(_) => GpuNext::Unavailable,
            },
            Frames::Web(_) | Frames::Live(_) => GpuNext::Unavailable,
        }
    }

    /// The picture the video shows now is lent once more, by the next call that takes one, though
    /// it was taken before: for a taker that has lost what it made of it (the screens' thread
    /// starting over after a fault makes its textures anew). Without this a video that is
    /// paused, or stands on its last picture, has nothing new to give, and would not be shown
    /// until it moved. A video that is playing gives its next picture anyway.
    pub fn lend_again(&self) {
        match self {
            Frames::Video(video) => match video.now() {
                #[cfg(target_os = "macos")]
                Source::System(frames) => frames.lend_again(),
                #[cfg(target_os = "macos")]
                Source::Opening => {}
                Source::Ffmpeg(frames) => frames.lend_again(),
            },
            Frames::Web(frames) => frames.lend_again(),
            Frames::Live(frames) => frames.lend_again(),
        }
    }

    /// The live source these are the pictures of, where it said its name.
    pub fn live_source(&self) -> Option<std::sync::Arc<str>> {
        match self {
            Frames::Live(frames) => frames.source(),
            _ => None,
        }
    }

    /// Whether FFmpeg's video has given a picture yet (one waits to be taken, or one was lent):
    /// asked without taking it, by whoever shows something else until the first has come. True
    /// for every other source, which is not waited for so.
    pub fn has_picture(&self) -> bool {
        match self {
            Frames::Video(video) => match video.now() {
                Source::Ffmpeg(frames) => frames.has_picture(),
                #[cfg(target_os = "macos")]
                _ => true,
            },
            Frames::Web(_) | Frames::Live(_) => true,
        }
    }

    /// What the screens have done with a playing video's pictures so far. `None` for any other
    /// source, and while the system's player is still opening the video.
    pub fn taken_so_far(&self) -> Option<Taken> {
        self.pace().map(|pace| pace.so_far())
    }

    /// When a playing video's next picture is due on the screens, by the last one taken and its
    /// pictures a second. `None` while that isn't known, and for any other source.
    pub fn next_due(&self) -> Option<std::time::Instant> {
        self.pace()?.next_due()
    }

    /// How a playing video's pictures reach the screens; `None` as [`Frames::taken_so_far`] says.
    fn pace(&self) -> Option<Arc<pace::Pace>> {
        let Frames::Video(video) = self else { return None };
        match video.now() {
            #[cfg(target_os = "macos")]
            Source::System(frames) => Some(frames.pace()),
            #[cfg(target_os = "macos")]
            Source::Opening => None,
            Source::Ffmpeg(frames) => Some(frames.pace()),
        }
    }

    /// When the picture last lent was due on the screens: a video's when its clock said it
    /// was, a live source's when its sender stamped it (on this computer's clock). `None` where
    /// that isn't known.
    pub fn lent_due(&self) -> Option<Instant> {
        match self {
            Frames::Video(video) => match video.now() {
                Source::Ffmpeg(frames) => frames.lent_due(),
                #[cfg(target_os = "macos")]
                _ => None,
            },
            Frames::Web(_) => None,
            Frames::Live(frames) => frames.lent_stamped(),
        }
    }

    /// The video's number, for a video whose pictures in lent rooms are also put out by
    /// themselves ([`PictureSink::put_out`] names the same): FFmpeg's and the computer's own
    /// decoder's. `None` for any other source.
    pub fn feed(&self) -> Option<u64> {
        match self {
            Frames::Video(video) => match video.now() {
                Source::Ffmpeg(frames) => frames.feed(),
                #[cfg(target_os = "macos")]
                _ => None,
            },
            Frames::Web(_) | Frames::Live(_) => None,
        }
    }

    /// Whether the system's player plays it and its file says to turn its pictures (see [`Turn`]).
    #[cfg(target_os = "macos")]
    pub fn turned(&self) -> bool {
        matches!(self, Frames::Video(video) if matches!(video.now(), Source::System(frames) if frames.turned()))
    }

    /// From now on this video's pictures are copied, as [`Frames::next_with`] does, and none goes
    /// to the GPU as the decoder's own memory: for when one taken that way couldn't be shown.
    #[cfg(target_os = "macos")]
    pub fn copy_from_now(&self) {
        if let Frames::Video(video) = self
            && let Source::System(frames) = video.now()
        {
            frames.copy_from_now();
        }
    }

    /// Lends the picture to show now to `show`, if there is a new one since the last was taken,
    /// and hands back what `show` made of it. Nothing is copied for a video the system plays
    /// (one wider than 2048 pixels is lent at half size), and FFmpeg's picture goes back to be
    /// filled again: for the thread drawing the screens, which sends the pixels straight to the
    /// GPU. A player opened to lend [`Lend::Rows`] lends nothing but rows.
    pub fn next_with<R>(&self, show: impl FnOnce(Lending<'_>) -> R) -> Option<R> {
        match self {
            Frames::Video(video) => match video.now() {
                #[cfg(target_os = "macos")]
                Source::System(frames) => frames.next_with(|lent| show(Lending::Rows(lent))),
                #[cfg(target_os = "macos")]
                Source::Opening => None,
                Source::Ffmpeg(frames) => frames.next_with(show),
            },
            Frames::Web(frames) => frames.next_with(|lent| show(Lending::Rows(lent))),
            Frames::Live(frames) => frames.next_with(show),
        }
    }
}

/// How a player lends its pictures (see [`Frames::next_with`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lend {
    /// Always as rows of four-byte pixels, for callers that need the pixels on the processor.
    #[default]
    Rows,
    /// As the video's planes where FFmpeg plays it and the video allows (see
    /// [`Planes`]), otherwise as rows. The GPU turns the planes into colours.
    Planes,
}

/// A picture lent for the length of a call (see [`Frames::next_with`]).
pub enum Lending<'a> {
    /// Rows of four-byte pixels.
    Rows(&'a Lent<'a>),
    /// A video's planes, for the GPU to turn into colours.
    Planes(&'a Planes<'a>),
    /// A video's picture in memory a display shows as it is, packed in a way only the
    /// display reads (see [`Packed`]).
    Packed(&'a Packed<'a>),
}

impl<'a> Lending<'a> {
    /// The rows, for a caller that only takes pictures that way: a player opened to lend
    /// [`Lend::Rows`] never lends planes.
    pub fn rows(&self) -> Option<&'a Lent<'a>> {
        match self {
            Lending::Rows(lent) => Some(lent),
            Lending::Planes(_) | Lending::Packed(_) => None,
        }
    }

    /// The picture for whoever reads its pixels: as it is lent, or a packed one as plain
    /// planes, unpacked into `scratch` first ([`Packed::planes`]). `None` for a packed
    /// picture that can't be unpacked.
    pub fn read<R>(self, scratch: &mut Vec<u8>, with: impl FnOnce(Lending<'_>) -> R) -> Option<R> {
        match self {
            Lending::Packed(packed) => packed.planes(scratch, |planes| with(Lending::Planes(planes))),
            other => Some(with(other)),
        }
    }
}

/// A video's picture from a decoder of the computer's own, lent for the length of a call, in
/// memory a display shows as it is ([`LentRoom::number`]) and packed the decoder's way (a
/// Raspberry Pi's HEVC decoder writes columns 128 bytes wide). A display's plane shows it
/// with nothing copied; nothing else reads it where it lies.
pub struct Packed<'a> {
    pub width: u32,
    pub height: u32,
    pub colours: Colours,
    /// Which lent room the picture is in.
    pub room: usize,
    pub(crate) unpack: &'a dyn Fn(&mut Vec<u8>) -> bool,
    pub(crate) line: &'a ReadLine<'a>,
}

/// Reads a line of a [`Packed`] picture ([`Packed::line`]).
type ReadLine<'a> = dyn Fn(u32, &mut [u8], &mut [u8]) -> bool + 'a;

impl Packed<'_> {
    /// Line `y` of the picture, its brightness and the Cb and Cr pairs that go with it, each as
    /// long as the picture is wide: for whoever needs a few of them (a small still), without the
    /// whole picture unpacked. False outside the picture.
    pub fn line(&self, y: u32, luma: &mut [u8], pairs: &mut [u8]) -> bool {
        (self.line)(y, luma, pairs)
    }

    /// The picture as plain planes for whoever reads its pixels, unpacked into `scratch` (a
    /// copy of the whole picture: a 2160p one is 12 MB): lent to `with`, as in no room.
    /// `None` when it can't be unpacked.
    pub fn planes<R>(&self, scratch: &mut Vec<u8>, with: impl FnOnce(&Planes<'_>) -> R) -> Option<R> {
        let luma = self.width as usize * self.height as usize;
        if !(self.unpack)(scratch) || scratch.len() != Planes::bytes(self.width, self.height) {
            return None;
        }
        let (luma, chroma) = scratch.split_at(luma);
        let (width, height, colours) = (self.width, self.height, self.colours);
        Some(with(&Planes { width, height, luma, chroma: Chroma::Interleaved(chroma), colours, room: None }))
    }
}

/// A video's 4:2:0 picture from FFmpeg, lent for the length of a call: every pixel's
/// brightness, a byte each, and one Cb and one Cr byte for each square of four pixels.
/// The chroma planes are half the width and half the height, rounded up. Rows have no
/// padding. [`Colours`] says how the bytes stand for red, green and blue.
pub struct Planes<'a> {
    pub width: u32,
    pub height: u32,
    /// `width` bytes a row.
    pub luma: &'a [u8],
    /// [`Planes::chroma_row`] bytes a row, `ceil(height / 2)` rows.
    pub chroma: Chroma<'a>,
    pub colours: Colours,
    /// Which lent room the picture is in ([`LentRoom::number`]), when planes are read into
    /// lent rooms ([`lend_planes_from`]) and one was free for it.
    pub room: Option<usize>,
}

/// How the Cb and Cr bytes are laid out.
#[derive(Clone, Copy)]
pub enum Chroma<'a> {
    /// NV12, with a Cb byte followed by a Cr byte for each sample.
    Interleaved(&'a [u8]),
    /// YUV420P, with all Cb bytes followed by all Cr bytes.
    Separate { cb: &'a [u8], cr: &'a [u8] },
}

impl Planes<'_> {
    /// The bytes a picture of this size takes, with either chroma layout.
    pub fn bytes(width: u32, height: u32) -> usize {
        let (cw, ch) = (width.div_ceil(2) as usize, height.div_ceil(2) as usize);
        width as usize * height as usize + cw * ch * 2
    }

    /// How many bytes each row of a chroma plane takes.
    pub fn chroma_row(&self) -> usize {
        self.width.div_ceil(2) as usize
            * match self.chroma {
                Chroma::Interleaved(_) => 2,
                Chroma::Separate { .. } => 1,
            }
    }
}

/// How a video's planes stand for colours: the standard they were written in, and whether
/// their bytes use the whole range or broadcast video's limited one (brightness 16 to 235), as
/// nearly every video does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colours {
    pub matrix: Matrix,
    pub full_range: bool,
}

/// The standard a video's colours were written in: the ones FFmpeg's own converter has numbers
/// for. Where none is named, [`Matrix::unnamed`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matrix {
    Bt601,
    Bt709,
    Fcc,
    Smpte240,
    Bt2020,
}

impl Matrix {
    /// The standard of pictures of `lines` lines that name none: BT.709 from 720 lines up,
    /// BT.601 below. One rule for a video's file and a live source's pictures.
    pub fn unnamed(lines: u32) -> Matrix {
        if lines >= 720 { Matrix::Bt709 } else { Matrix::Bt601 }
    }
}

/// The order of the four bytes of a lent picture's pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PixelOrder {
    Rgba,
    Bgra,
}

/// A picture lent for the length of a call (see [`Frames::next_with`]): rows of four-byte
/// pixels, each row starting `bytes_per_row` after the last, which may be more than its pixels
/// fill.
pub struct Lent<'a> {
    pub width: u32,
    pub height: u32,
    pub bytes_per_row: usize,
    pub bytes: &'a [u8],
    pub order: PixelOrder,
    /// True when the picture is shown opaque whatever its pixels' fourth bytes say (a video the
    /// system plays); otherwise they are its straight alpha.
    pub opaque: bool,
}

impl<'a> Lent<'a> {
    /// True when every pixel's fourth byte is 255: the picture is opaque as its bytes stand,
    /// with nothing to put right before the GPU draws them. Every pixel is looked at, which
    /// takes far less time than copying them; the first row with a pixel that isn't ends it.
    pub fn fourth_bytes_full(&self) -> bool {
        let row = self.width as usize * 4;
        if row == 0 || self.bytes_per_row < row {
            return false;
        }
        let mut rows = self.bytes.chunks(self.bytes_per_row).take(self.height as usize);
        rows.len() == self.height as usize
            && rows.all(|line| {
                line.len() >= row && {
                    let all = line[..row]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .fold(u32::MAX, |all, pixel| all & u32::from_ne_bytes(*pixel));
                    all.to_ne_bytes()[3] == 255
                }
            })
    }

    fn rgba(width: u32, height: u32, bytes: &'a [u8]) -> Lent<'a> {
        Lent { width, height, bytes_per_row: width as usize * 4, bytes, order: PixelOrder::Rgba, opaque: false }
    }
}

/// A video engine: the system's player, or FFmpeg; or the system's player still opening.
enum Engine {
    #[cfg(target_os = "macos")]
    System(Box<mac::Player>),
    #[cfg(target_os = "macos")]
    SystemOpening(Box<SystemOpening>),
    Ffmpeg(Box<ffmpeg::Player>),
    /// Stands in for the system's player in tests (see [`tests::Waiting`]).
    #[cfg(test)]
    Waiting(Box<tests::Waiting>),
}

/// Runs the same call on whichever engine it is.
macro_rules! either {
    ($self:expr, $engine:ident => $call:expr) => {
        match $self {
            #[cfg(target_os = "macos")]
            Engine::System($engine) => $call,
            #[cfg(target_os = "macos")]
            Engine::SystemOpening($engine) => $call,
            Engine::Ffmpeg($engine) => $call,
            #[cfg(test)]
            Engine::Waiting($engine) => $call,
        }
    };
}

/// How long to wait before switching decoders, in milliseconds (see [`set_open_limit`]).
static OPEN_LIMIT_MS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(10_000);

/// How long to wait for the Mac's player to open a file or for FFmpeg on Linux to return its
/// first picture with DRM before trying another decoder. Defaults to ten seconds, the same
/// limit the screens wait for a video's first picture.
pub fn set_open_limit(limit: Duration) {
    let ms = u64::try_from(limit.as_millis()).unwrap_or(u64::MAX).max(1);
    OPEN_LIMIT_MS.store(ms, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn open_limit() -> Duration {
    Duration::from_millis(OPEN_LIMIT_MS.load(std::sync::atomic::Ordering::Relaxed))
}

/// A video the system's player is opening: its file is read on a thread of its own (see
/// [`mac::Opening`]), and the player is made on the main thread once it has been, by
/// [`Engine::finish_opening`]; a file with sound, once the sound's output has been seen running
/// too (see [`mac::OutputWait`]). What is asked of it meanwhile is kept, and done then.
#[cfg(target_os = "macos")]
struct SystemOpening {
    opening: mac::Opening,
    /// Its file, read, with sound, while the sound's output isn't seen running yet: however long
    /// that takes, it isn't given to FFmpeg (whose sound would wait for the output too). With how
    /// soon that wait says to look again.
    held: Option<(mac::Loaded, mac::OutputWait, Duration)>,
    path: PathBuf,
    since: Instant,
    looping: bool,
    volume: Option<f32>,
    playing: bool,
    seek: Option<f64>,
    range: PlaybackRange,
    /// Why it won't play: the system's player didn't open it in time, and FFmpeg can't either.
    problem: Option<String>,
}

#[cfg(target_os = "macos")]
impl SystemOpening {
    fn new(opening: mac::Opening, path: &Path) -> Box<SystemOpening> {
        Box::new(SystemOpening {
            opening,
            held: None,
            path: path.to_owned(),
            since: Instant::now(),
            looping: false,
            volume: None,
            playing: false,
            seek: None,
            range: PlaybackRange::default(),
            problem: None,
        })
    }

    fn fps(&self) -> f64 {
        0.0
    }

    fn coded(&self) -> Option<(u32, u32, bool)> {
        None
    }

    fn shown_size(&self) -> Option<(u32, u32)> {
        None
    }

    fn play(&mut self) {
        self.playing = true;
    }

    fn pause(&mut self) {
        self.playing = false;
    }

    fn playing(&self) -> bool {
        self.playing
    }

    fn seek(&mut self, to: f64) {
        self.seek = Some(to);
    }

    fn position(&self) -> f64 {
        self.seek.unwrap_or(0.0).max(0.0)
    }

    fn duration(&self) -> Option<f64> {
        None
    }

    fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    fn set_volume(&mut self, volume: f32) {
        self.volume = Some(volume);
    }

    fn set_playback_range(&mut self, range: PlaybackRange) {
        self.range = range;
    }

    fn ended(&self) -> bool {
        false
    }

    fn problem(&self) -> Option<String> {
        self.problem.clone()
    }

    /// Looked at often while its file is read, or while it waits for the sound's output (as
    /// often as that wait says); seldom once it is known it won't play.
    fn tick(&mut self) -> Duration {
        if let Some((_, _, again)) = &self.held {
            return *again;
        }
        Duration::from_millis(if self.problem.is_some() { 500 } else { 20 })
    }

    /// Does to the engine that took its place what was asked of it meanwhile.
    fn hand_asked_to(&self, engine: &mut Engine) {
        engine.set_looping(self.looping);
        if let Some(volume) = self.volume {
            engine.set_volume(volume);
        }
        engine.set_playback_range(self.range);
        if let Some(to) = self.seek {
            let length = engine.duration();
            let to = if self.range.starts_at == Some(to) {
                self.range.bounds(length).0
            } else {
                self.range.clamp(to, length)
            };
            engine.seek(to);
        }
        if self.playing {
            engine.play();
        }
    }
}

impl Engine {
    /// Opens a video, paused at its start: with the system's player for an MP4 or MOV (on the
    /// main thread), otherwise with FFmpeg, which is never waited for (see [`ffmpeg::Player`]).
    /// How its pictures reach the screens is counted in `pace`.
    ///
    /// The system's player is never waited for either: its file is read on a thread of its own,
    /// and the player made from what it read on a later tick ([`Engine::finish_opening`]).
    fn open(path: &Path, lend: Lend, pace: &Arc<pace::Pace>, begin: Begin) -> Result<Engine, String> {
        // Past a few files the system is still holding, another goes to FFmpeg.
        #[cfg(target_os = "macos")]
        if system_first(path) && !mac::Opening::too_many_waiting() && !gave_none_before(path) {
            let mut opening = SystemOpening::new(mac::Opening::start(path)?, path);
            opening.set_looping(begin.engine_looping());
            opening.set_playback_range(begin.range);
            // Record the seek that setting the range on a new player used to ask for.
            let start = begin.range.bounds(None).0;
            if start > 0.0 {
                opening.seek(start);
            }
            return Ok(Engine::SystemOpening(opening));
        }
        Engine::open_with_ffmpeg(path, lend, pace, begin, false)
    }

    /// The system's player, opening a video, takes its place once the file has been read: made
    /// here, on the main thread, with what was asked of it meanwhile. If the system says it can't play
    /// the file's pictures or sound ([`mac::Loaded::cant_play`]), or the file hasn't been read within the limit
    /// ([`set_open_limit`]), FFmpeg takes its place instead, and an answer that
    /// comes after is let go on the thread that read it. Says what to put in the log once the
    /// engine has changed (or the video is known not to play); `None` otherwise.
    #[cfg(target_os = "macos")]
    fn finish_opening(&mut self, lend: Lend, pace: &Arc<pace::Pace>) -> Option<String> {
        let Engine::SystemOpening(opening) = self else { return None };
        if opening.problem.is_some() {
            return None;
        }
        let name = opening.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        // A file with sound is held until the sound's output has been seen running.
        let (answer, waited) = match opening.held.take() {
            Some((loaded, mut wait, _)) => {
                let (again, note) = wait.look(&name);
                if let Some(again) = again {
                    opening.held = Some((loaded, wait, again));
                    return note;
                }
                (Ok(Some(loaded)), Some(note))
            }
            None => (opening.opening.answer(), None),
        };
        let (mut engine, note) = match answer {
            Ok(Some(loaded)) if loaded.cant_play().is_none() && loaded.has_sound() && waited.is_none() => {
                opening.held = Some((loaded, mac::OutputWait::begin(), Duration::from_millis(5)));
                return None;
            }
            Ok(Some(loaded)) if loaded.cant_play().is_none() => {
                let took = loaded.took;
                match mac::Player::finish(loaded, pace.clone()) {
                    Ok(mut player) => {
                        if waited.is_some() {
                            player.output_seen_running();
                        }
                        let fps = player.fps();
                        let said = format!(
                            "opened {name} with the system's player in {took:?} (its file read on a thread of its \
                             own), {}",
                            if fps > 0.0 {
                                format!("{} fps", fps_words(fps))
                            } else {
                                "its pictures a second not said".to_owned()
                            }
                        );
                        let said = match waited.flatten() {
                            Some(started) => format!("{started}; {said}"),
                            None => said,
                        };
                        (Engine::System(Box::new(player)), said)
                    }
                    Err(problem) => {
                        opening.problem = Some(problem.clone());
                        return Some(format!("the system's player could not open {name}: {problem}"));
                    }
                }
            }
            Ok(None) if opening.since.elapsed() < open_limit() => return None,
            waited => {
                let mut cant = false;
                let why = match waited {
                    Err(()) => "reading its file ended with no answer".to_owned(),
                    Ok(Some(loaded)) => {
                        cant = true;
                        loaded.cant_play().unwrap_or("can't play it").to_owned()
                    }
                    Ok(None) => format!("hadn't read its file after {:?}", opening.since.elapsed()),
                };
                let begin = Begin { looping: opening.looping, range: opening.range };
                match Engine::open_with_ffmpeg(&opening.path, lend, pace, begin, false) {
                    Ok(engine) => {
                        // FFmpeg already starts at the range's start point.
                        if opening.seek == Some(begin.range.bounds(None).0) {
                            opening.seek = None;
                        }
                        (engine, format!("the system's player {why}: FFmpeg plays {name} instead"))
                    }
                    Err(problem) => {
                        let said = if cant {
                            problem.clone()
                        } else {
                            format!(
                                "{name} didn't open within {} seconds, and FFmpeg can't play it: {problem}",
                                open_limit().as_secs_f64().round()
                            )
                        };
                        opening.problem = Some(said.clone());
                        return Some(format!("the system's player {why}, and FFmpeg can't play {name}: {problem}"));
                    }
                }
            }
        };
        opening.hand_asked_to(&mut engine);
        *self = engine;
        Some(note)
    }

    /// `played`: FFmpeg goes on with a video another player has given pictures of.
    fn open_with_ffmpeg(
        path: &Path,
        lend: Lend,
        pace: &Arc<pace::Pace>,
        begin: Begin,
        played: bool,
    ) -> Result<Engine, String> {
        ffmpeg::Player::open(path, lend == Lend::Planes, pace.clone(), begin, played)
            .map(|player| Engine::Ffmpeg(Box::new(player)))
    }

    /// Its pictures' width and height, and whether they are H.264; `None` until it is known.
    fn coded(&self) -> Option<(u32, u32, bool)> {
        either!(self, engine => engine.coded())
    }

    fn shown_size(&self) -> Option<(u32, u32)> {
        either!(self, engine => engine.shown_size())
    }

    /// Whether its file is to be asked how many pictures it has, when few are shown: only the system's
    /// player gives them as the file has them. FFmpeg is asked for them steadily.
    fn gives_pictures_as_filed(&self) -> bool {
        #[cfg(target_os = "macos")]
        let as_filed = matches!(self, Engine::System(_));
        #[cfg(not(target_os = "macos"))]
        let as_filed = false;
        as_filed
    }

    /// Its pictures a second, as the file says (0 when it doesn't, or FFmpeg hasn't said yet).
    fn fps(&self) -> f64 {
        either!(self, engine => engine.fps())
    }

    /// True once the video can take over the screens: the system's player at once (it gives its
    /// first picture when asked for it), FFmpeg once its first picture has come, or once it is
    /// known that none will.
    fn ready(&self) -> bool {
        match self {
            #[cfg(target_os = "macos")]
            Engine::System(_) => true,
            #[cfg(target_os = "macos")]
            Engine::SystemOpening(opening) => opening.problem.is_some(),
            Engine::Ffmpeg(player) => player.ready(),
            #[cfg(test)]
            Engine::Waiting(engine) => engine.inner.ready(),
        }
    }

    /// Whether its first picture has come. Unlike [`Engine::ready`], never for a video known not to
    /// play, nor for the system's player before it has decoded anything.
    fn gave_picture(&self) -> bool {
        match self {
            #[cfg(target_os = "macos")]
            Engine::System(player) => player.gave_picture(),
            #[cfg(target_os = "macos")]
            Engine::SystemOpening(_) => false,
            Engine::Ffmpeg(player) => player.gave_picture(),
            #[cfg(test)]
            Engine::Waiting(engine) => engine.inner.gave_picture(),
        }
    }

    fn source(&self) -> Source {
        match self {
            #[cfg(target_os = "macos")]
            Engine::System(player) => Source::System(player.frames()),
            #[cfg(target_os = "macos")]
            Engine::SystemOpening(_) => Source::Opening,
            Engine::Ffmpeg(player) => Source::Ffmpeg(player.frames()),
            #[cfg(test)]
            Engine::Waiting(engine) => Source::Ffmpeg(engine.inner.frames()),
        }
    }

    fn play(&mut self) {
        either!(self, engine => engine.play())
    }

    fn pause(&mut self) {
        either!(self, engine => engine.pause())
    }

    fn playing(&self) -> bool {
        either!(self, engine => engine.playing())
    }

    fn seek(&mut self, to: f64) {
        either!(self, engine => engine.seek(to))
    }

    fn position(&self) -> f64 {
        either!(self, engine => engine.position())
    }

    fn duration(&self) -> Option<f64> {
        either!(self, engine => engine.duration())
    }

    fn set_looping(&mut self, looping: bool) {
        either!(self, engine => engine.set_looping(looping))
    }

    fn set_playback_range(&mut self, range: PlaybackRange) {
        either!(self, engine => engine.set_playback_range(range))
    }

    fn set_volume(&mut self, volume: f32) {
        either!(self, engine => engine.set_volume(volume))
    }

    fn ended(&self) -> bool {
        either!(self, engine => engine.ended())
    }

    fn problem(&self) -> Option<String> {
        either!(self, engine => engine.problem())
    }

    fn tick(&mut self) -> Duration {
        either!(self, engine => engine.tick())
    }

    /// Whether it was asked to play and waits for the sound's output to run (the system's
    /// player, see [`mac::OutputWait`]).
    fn waiting_for_output(&self) -> bool {
        match self {
            #[cfg(target_os = "macos")]
            Engine::System(player) => player.waiting_for_output(),
            #[cfg(target_os = "macos")]
            Engine::SystemOpening(opening) => opening.held.is_some() && opening.playing,
            Engine::Ffmpeg(_) => false,
            #[cfg(test)]
            Engine::Waiting(engine) => engine.waiting,
        }
    }

    /// Whether the system's player played it for a while with no picture, and stopped it for that.
    fn gave_none(&self) -> bool {
        #[cfg(target_os = "macos")]
        if let Engine::System(player) = self {
            return player.gave_none();
        }
        false
    }

    /// See [`Player::start_past`]. Only FFmpeg finds one.
    fn start_past(&self) -> Option<f64> {
        match self {
            Engine::Ffmpeg(player) => player.start_past(),
            #[cfg(target_os = "macos")]
            Engine::System(_) | Engine::SystemOpening(_) => None,
            #[cfg(test)]
            Engine::Waiting(engine) => engine.inner.start_past(),
        }
    }

    /// See [`Player::has_sound`].
    fn has_sound(&self) -> bool {
        match self {
            Engine::Ffmpeg(player) => player.has_sound(),
            #[cfg(target_os = "macos")]
            Engine::System(player) => player.has_sound(),
            // (Only a file with sound is held.)
            #[cfg(target_os = "macos")]
            Engine::SystemOpening(opening) => opening.held.is_some(),
            #[cfg(test)]
            Engine::Waiting(engine) => engine.gate.has_sound(),
        }
    }

    /// Whether its sound plays now through the system's player, so the sound's output runs.
    fn plays_sound(&self) -> bool {
        #[cfg(target_os = "macos")]
        if let Engine::System(player) = self {
            return player.plays_sound();
        }
        #[cfg(test)]
        if let Engine::Waiting(engine) = self {
            return engine.gate.plays_sound(Instant::now());
        }
        false
    }

    /// The sound's output was just seen running: the system's player doesn't wait for it again
    /// when next asked to play.
    fn output_seen_running(&mut self) {
        #[cfg(target_os = "macos")]
        if let Engine::System(player) = self {
            player.output_seen_running();
        }
        #[cfg(test)]
        if let Engine::Waiting(engine) = self {
            engine.gate.output_seen_running(Instant::now());
        }
    }
}

/// Where one engine's pictures are taken from.
#[derive(Clone)]
enum Source {
    #[cfg(target_os = "macos")]
    System(mac::Frames),
    /// The system's player is still opening it: no pictures yet.
    #[cfg(target_os = "macos")]
    Opening,
    Ffmpeg(ffmpeg::Frames),
}

/// How close to the end of a pass a file lined up to follow takes over: the system's player
/// starts a looping video again this close to its end too.
const END_OF_PASS: f64 = 0.02;

/// How long a video still without its first picture is looked at as often as its engine asks
/// (fifty times a second): as long as the app's screens wait for that picture.
const LOOK_OFTEN_FOR: Duration = Duration::from_secs(10);

/// How often a video is looked at past [`LOOK_OFTEN_FOR`] while its first picture still hasn't
/// come: the screens have gone on without it and take its pictures straight from it when they
/// come, so looking only notices that later (the operator's notice taken back). On a Mac its
/// file can wait minutes for an answer macOS is asking the person for, and fifty looks a second
/// all that while kept the computer busy for nothing.
const LOOK_SELDOM_EVERY: Duration = Duration::from_millis(200);

/// When to look at a video again: as soon as its engine asks (`asked`), unless it has waited
/// [`LOOK_OFTEN_FOR`] or more for its first picture (`waited`) and still isn't `ready`; then
/// no sooner than [`LOOK_SELDOM_EVERY`].
fn look_again(asked: Duration, ready: bool, waited: Duration) -> Duration {
    if ready || waited < LOOK_OFTEN_FOR { asked } else { asked.max(LOOK_SELDOM_EVERY) }
}

/// The points inside a file between which it plays, in seconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaybackRange {
    pub starts_at: Option<f64>,
    pub ends_at: Option<f64>,
}

impl PlaybackRange {
    /// Brings saved points within the file, which may have been replaced with a shorter one.
    pub fn bounds(self, duration: Option<f64>) -> (f64, Option<f64>) {
        let end = self.ends_at.filter(|end| end.is_finite() && *end > 0.0);
        let duration = duration.filter(|length| length.is_finite() && *length > 0.0);
        let end = match (end, duration) {
            (Some(end), Some(length)) => Some(end.min(length)),
            (end, duration) => end.or(duration),
        };
        let start =
            self.starts_at.filter(|start| start.is_finite() && *start >= 0.0 && end.is_none_or(|end| *start < end));
        (start.unwrap_or(0.0), end)
    }

    /// The points as they are played, `past` being a start point found to be past the video's last
    /// picture ([`Player::start_past`]): it is as none, as one past the file's end is in
    /// [`PlaybackRange::bounds`].
    pub fn played(self, past: Option<f64>) -> PlaybackRange {
        PlaybackRange { starts_at: self.starts_at.filter(|start| past != Some(*start)), ..self }
    }

    pub fn clamp(self, position: f64, duration: Option<f64>) -> f64 {
        let (start, end) = self.bounds(duration);
        position.clamp(start, end.unwrap_or(f64::MAX))
    }
}

/// Looping and playback points to use from a video's first picture.
#[derive(Clone, Copy, Debug, Default)]
pub struct Begin {
    pub looping: bool,
    pub range: PlaybackRange,
}

impl Begin {
    /// The player handles loops between points itself.
    fn engine_looping(self) -> bool {
        self.looping && self.range == PlaybackRange::default()
    }
}

/// The copy of a video that a computer plays more easily.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Easier {
    /// It is larger than 1080p: one at 1080p.
    At1080p,
    /// It isn't larger, and isn't H.264, which every computer's chip decodes: one in H.264.
    AsH264,
    /// It is H.264 no larger than 1080p already: only a smaller one.
    Smaller,
}

impl Easier {
    fn than(width: u32, height: u32, h264: bool) -> Easier {
        if u64::from(width) * u64::from(height) > 1920 * 1088 {
            Easier::At1080p
        } else if h264 {
            Easier::Smaller
        } else {
            Easier::AsH264
        }
    }
}

/// A video playing, with its sound: through the system's player, or through FFmpeg.
///
/// Another file can be lined up to follow it ([`Player::play_next`]): it is opened at once, so
/// it is ready, and takes over exactly at the end of the pass under way, where this one would
/// start again or end. The screens take the pictures through the same [`Frames`] before and
/// after, so they hold the last picture of the one until the first of the other comes, never
/// starting afresh (and never black).
pub struct Player {
    engine: Engine,
    path: PathBuf,
    /// Where the screens take the pictures from: the engine playing now, swapped for the next
    /// file's when it takes over, so frames handed out before go on working.
    source: Arc<Mutex<Source>>,
    /// The file lined up to follow, opened and waiting at its start.
    next: Option<(Engine, PathBuf, PlaybackRange)>,
    /// When the file lined up was lined up.
    next_since: Option<Instant>,
    /// The wait for the file lined up's first picture is over: until it comes, this one goes
    /// round again at its end rather than staying on its last picture (see
    /// [`Player::go_round_until_next`]).
    round_meanwhile: bool,
    /// How many times it has gone round again while the file lined up still waits.
    rounds_meanwhile: u32,
    /// Something to say in the log once (see [`Player::take_note`]).
    note: Option<String>,
    /// How its pictures are lent, the next file's too.
    lend: Lend,
    looping: bool,
    volume: f32,
    range: PlaybackRange,
    ended_at_point: bool,
    /// The end it is at was said by [`Player::take_ended`].
    end_taken: bool,
    /// How far in it was when last looked at, to see a looping video go round between two looks.
    last_position: f64,
    /// The place it has reached, while its engine plays it without a problem: `None` until it has
    /// given a picture. FFmpeg goes on from there (see [`Player::go_on_with_ffmpeg`]).
    reached: Option<f64>,
    /// A file that took over since this was last asked, or why one lined up couldn't.
    handed_over: Option<Result<PathBuf, String>>,
    /// How its pictures reach the screens (the next file's too, once it takes over).
    pace: Arc<pace::Pace>,
    /// The pictures a second the pace was last told: FFmpeg says them a moment after a video
    /// is opened.
    fps_told: f64,
    /// Where the file's answer comes (see [`Player::tick_pace`]).
    asked: Option<Receiver<Option<bool>>>,
    /// When the file playing was opened, or took over: how long its first picture has been
    /// waited for ([`look_again`]).
    opened: Instant,
}

impl Player {
    /// Opens a video, paused at its start: with the system's player for an MP4 or MOV (on the
    /// main thread), otherwise with FFmpeg. Its pictures are lent as `lend` says, and so are
    /// those of files lined up to follow it. The error is a sentence for the operator.
    ///
    /// A video FFmpeg plays is never waited for: this returns at once, FFmpeg is asked what
    /// the video is and started on a thread of the player's own, and everything asked of the
    /// player meanwhile is carried out there once it has. Until then its pictures a second are
    /// 0 and its length isn't known; [`Player::ready`] says when its first picture has come,
    /// and a file FFmpeg can't play says so through [`Player::problem`], not here.
    ///
    /// Nor is the system's player waited for (on a Mac): its file is read on a thread of its own,
    /// which the system can keep waiting for minutes, and the player is made on a later
    /// [`Player::tick`]; until then it isn't [`Player::ready`]. One whose file hasn't been read
    /// within the limit ([`set_open_limit`]) is played by FFmpeg instead.
    pub fn open(path: &Path, lend: Lend, begin: Begin) -> Result<Player, String> {
        let pace = Arc::default();
        Engine::open(path, lend, &pace, begin).map(|engine| Player::with(engine, path, lend, pace, begin))
    }

    /// Opens a video with FFmpeg, whatever it is.
    pub fn open_with_ffmpeg(path: &Path, lend: Lend, begin: Begin) -> Result<Player, String> {
        let pace = Arc::default();
        Engine::open_with_ffmpeg(path, lend, &pace, begin, false)
            .map(|engine| Player::with(engine, path, lend, pace, begin))
    }

    fn with(engine: Engine, path: &Path, lend: Lend, pace: Arc<pace::Pace>, begin: Begin) -> Player {
        let fps_told = engine.fps();
        pace.set_fps(fps_told);
        Player {
            source: Arc::new(Mutex::new(engine.source())),
            engine,
            path: path.to_owned(),
            next: None,
            next_since: None,
            round_meanwhile: false,
            rounds_meanwhile: 0,
            note: None,
            lend,
            looping: begin.looping,
            volume: 1.0,
            range: begin.range,
            ended_at_point: false,
            end_taken: false,
            last_position: begin.range.bounds(None).0,
            reached: None,
            handed_over: None,
            pace,
            fps_told,
            asked: None,
            opened: Instant::now(),
        }
    }

    /// Its pictures a second, as the file says (0 when it doesn't, or isn't known yet).
    pub fn fps(&self) -> f64 {
        self.engine.fps()
    }

    /// True once the video can be put on the screens: its first picture has come, or it is
    /// known that none will ([`Player::problem`]). Until then whoever shows it keeps on screen
    /// what was there. The system's player is ready once its file has been read.
    pub fn ready(&self) -> bool {
        self.engine.ready()
    }

    /// The size its pictures are shown in: turned as the file says, their pixels square. Known by the
    /// time it is [`Player::ready`], unless it can't play; `None` until then. Nothing waits for it.
    pub fn shown_size(&self) -> Option<(u32, u32)> {
        self.engine.shown_size()
    }

    /// The size its pictures are stored in, before they are turned or their pixels made square, once
    /// that is known (see [`stored_size`]).
    pub fn stored_size(&self) -> Option<(u32, u32)> {
        self.engine.coded().map(|(width, height, _)| (width, height))
    }

    /// Whether the video has given its first picture, whether or not a screen has taken it. The
    /// system's player is [`Player::ready`] before it has, and may still say then that it can't
    /// play the video.
    pub fn gave_picture(&self) -> bool {
        self.engine.gave_picture()
    }

    /// Whether its pictures are coming now, for the pace: playing, and past the wait for FFmpeg
    /// to give its first picture and the system's player's for the sound's output (time spent
    /// opening or waiting isn't time played).
    fn moving(&self) -> bool {
        moving(self.engine.playing(), self.engine.ready(), self.engine.waiting_for_output())
    }

    /// Whether it was asked to play and waits for the sound's output to run first (a Mac's
    /// display asleep, with its speakers): its pictures and sound start together once it does.
    pub fn waiting_for_output(&self) -> bool {
        self.engine.waiting_for_output()
    }

    /// Tells the pace the video's pictures a second once FFmpeg has said them.
    fn tell_fps(&mut self) {
        let fps = self.engine.fps();
        if fps != self.fps_told {
            self.fps_told = fps;
            self.pace.set_fps(fps);
        }
    }

    /// Adds the time played. Where few pictures were shown the file is asked how many it has there, on a
    /// thread of its own, as the drive can keep it waiting: a later call takes the answer.
    fn tick_pace(&mut self, playing: bool) {
        let answer = self.asked.as_ref().and_then(|asked| match asked.try_recv() {
            Ok(too_few) => Some(too_few),
            Err(TryRecvError::Disconnected) => Some(None),
            Err(TryRecvError::Empty) => None,
        });
        if let Some(too_few) = answer {
            self.asked = None;
            self.pace.answered(too_few);
        }
        if let Some(runs) = self.pace.tick(playing, self.engine.gives_pictures_as_filed()) {
            self.asked = Some(ask_about(self.path.clone(), runs));
        }
    }

    /// How its pictures have reached the screens: once a minute of counting has passed, or at
    /// once with `now_anyway` (as it stops), what was counted since the last time (see
    /// [`PaceMinute`]); `None` before then, or when it hasn't played.
    pub fn take_pace(&mut self, now_anyway: bool) -> Option<PaceMinute> {
        self.tick_pace(self.moving());
        self.pace.take(now_anyway)
    }

    /// How it has steadily fallen behind on this computer (see [`Behind`]): said once each time it
    /// does.
    pub fn take_behind(&mut self) -> Option<Behind> {
        self.pace.take_behind()
    }

    /// Whether the screens have steadily kept up with the video, for as long as [`Player::take_behind`]
    /// waits before it says that they fell behind; said once each time.
    pub fn take_kept_up(&mut self) -> bool {
        self.pace.take_kept_up()
    }

    /// The copy of it this computer would play more easily. Asks the file nothing: what it is was
    /// read as it opened.
    pub fn easier_copy(&self) -> Easier {
        self.engine.coded().map_or(Easier::Smaller, |(width, height, h264)| Easier::than(width, height, h264))
    }

    pub fn uses_ffmpeg(&self) -> bool {
        matches!(self.engine, Engine::Ffmpeg(_))
    }

    /// What FFmpeg was asked for, for the log: how to decode, and the pictures it gives (what
    /// it was asked, not what it used: it says nothing more). `None` for the system's player.
    pub fn ffmpeg_asked(&self) -> Option<String> {
        match &self.engine {
            #[cfg(target_os = "macos")]
            Engine::System(_) | Engine::SystemOpening(_) => None,
            Engine::Ffmpeg(player) => Some(player.asked()),
            #[cfg(test)]
            Engine::Waiting(_) => None,
        }
    }

    /// Something to say in the log once, if there is something new: that FFmpeg couldn't decode
    /// on the graphics chip, say, or that the system's player waits for the sound's output.
    pub fn take_note(&mut self) -> Option<String> {
        if let Some(note) = self.note.take() {
            return Some(note);
        }
        match &mut self.engine {
            #[cfg(target_os = "macos")]
            Engine::System(player) => player.take_note(),
            #[cfg(target_os = "macos")]
            Engine::SystemOpening(_) => None,
            Engine::Ffmpeg(player) => player.take_note(),
            #[cfg(test)]
            Engine::Waiting(_) => None,
        }
    }

    /// The file playing now.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Where its pictures are taken from, on any thread: the same before and after a file lined
    /// up takes over.
    pub fn frames(&self) -> Frames {
        Frames::Video(VideoFrames(self.source.clone()))
    }

    /// Its start point, once that was found to be past its last picture (where only its sound goes on,
    /// or in a file that says no length): it plays from its start then. The point set stays.
    pub fn start_past(&self) -> Option<f64> {
        self.engine.start_past()
    }

    /// The points it plays between: those set, less a start point past its last picture.
    fn points(&self) -> PlaybackRange {
        self.range.played(self.start_past())
    }

    pub fn play(&mut self) {
        if self.ended_at_point || (self.engine.ended() && self.points().starts_at.is_some()) {
            self.seek(self.points().bounds(self.duration()).0);
        }
        self.engine.play();
        self.pace.break_run();
        self.tick_pace(self.moving());
    }

    pub fn pause(&mut self) {
        self.engine.pause();
        self.tick_pace(false);
    }

    pub fn playing(&self) -> bool {
        self.engine.playing()
    }

    /// Goes to a time, in seconds from the start.
    pub fn seek(&mut self, to: f64) {
        let to = self.points().clamp(to, self.duration());
        self.ended_at_point = false;
        self.engine.seek(to);
        self.last_position = to;
        self.reached = self.reached.map(|_| to);
        self.pace.break_run();
    }

    /// How far in it is, in seconds.
    pub fn position(&self) -> f64 {
        if self.ended_at_point {
            return self.points().bounds(self.duration()).1.unwrap_or_else(|| self.engine.position());
        }
        self.points().clamp(self.engine.position(), self.duration())
    }

    /// How long it is, once that is known.
    pub fn duration(&self) -> Option<f64> {
        self.engine.duration().filter(|length| length.is_finite() && *length > 0.0)
    }

    /// Whether its file has sound, however loud it plays; false until that is known, a moment
    /// after it is opened.
    pub fn has_sound(&self) -> bool {
        self.engine.has_sound()
    }

    /// Whether it starts again at its end.
    pub fn looping(&self) -> bool {
        self.looping
    }

    /// Whether, looping, it stands at its end for a moment each time before it starts again:
    /// FFmpeg's run of it from part way in, which FFmpeg is started anew after.
    pub fn restarts_at_end(&self) -> bool {
        self.looping && matches!(&self.engine, Engine::Ffmpeg(player) if player.restarts_at_end())
    }

    /// For a video opened to take over from another that plays (always part way in): where
    /// FFmpeg plays it, a looping run from part way in goes round at its end in place, with no
    /// new start there. Asked before the seek that places it.
    pub fn join_start(&mut self) {
        match &mut self.engine {
            Engine::Ffmpeg(engine) => engine.join_start(),
            // The system's player (and what stands in for it in tests) loops as it always does.
            #[cfg(any(target_os = "macos", test))]
            _ => {}
        }
    }

    pub fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
        self.engine.set_looping(looping && self.range == PlaybackRange::default());
        if let Some((next, _, range)) = self.next.as_mut() {
            next.set_looping(looping && *range == PlaybackRange::default());
        }
    }

    /// Sets the points for this file. A new player seeks to the start before it plays. One that
    /// has played to its end stays there: started again, it would end once more, and what is to
    /// happen at its end would be done again.
    pub fn set_playback_range(&mut self, range: PlaybackRange) {
        if self.range == range {
            return;
        }
        let position = self.engine.position();
        let stood = self.ended_at_point || self.engine.ended();
        self.range = range;
        let to = self.points().clamp(position, self.duration());
        self.ended_at_point = stood;
        self.engine.set_playback_range(range);
        self.set_looping(self.looping);
        if to != position && !stood {
            self.seek(to);
        }
    }

    /// How loud it plays, as last set.
    pub fn volume(&self) -> f32 {
        self.volume
    }

    /// From 0 (silent) to 1.
    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume;
        self.engine.set_volume(volume);
        if let Some((next, _, _)) = self.next.as_mut() {
            next.set_volume(volume);
        }
    }

    /// True once a video that doesn't loop has played to its end (and no file lined up is about
    /// to take over).
    pub fn ended(&self) -> bool {
        self.next.is_none() && (self.ended_at_point || self.engine.ended())
    }

    /// True the first time it is asked after the video has played to its end ([`Player::ended`]),
    /// and not again until it has played to an end once more: what happens at the end is done
    /// once, at the end. Chosen while the video already stands at its end, it waits for the
    /// next one.
    pub fn take_ended(&mut self) -> bool {
        let ended = self.ended();
        let fresh = ended && !self.end_taken;
        self.end_taken = ended;
        fresh
    }

    /// Why the video can't play, once the player has tried and failed.
    pub fn problem(&self) -> Option<String> {
        self.engine.problem()
    }

    /// Lines up another file to follow this one: it is opened now, waiting at its start, and
    /// takes over at the end of the pass under way (where this one would start again or end),
    /// looping as this one does, at its volume; one FFmpeg is still opening then takes over at
    /// the end of the first pass after its first picture has come. One lined up before is let
    /// go. The error is a sentence for the operator; this one plays on as it was.
    pub fn play_next(&mut self, path: &Path) -> Result<(), String> {
        self.play_next_in_range(path, self.range)
    }

    /// Lines up a different media item, which can have its own points.
    pub fn play_next_in_range(&mut self, path: &Path, range: PlaybackRange) -> Result<(), String> {
        let begin = Begin { looping: self.looping, range };
        let mut next = Engine::open(path, self.lend, &self.pace, begin)?;
        next.set_volume(self.volume);
        #[cfg(target_os = "macos")]
        if !matches!(next, Engine::Ffmpeg(_)) {
            next.seek(range.bounds(next.duration()).0);
        }
        self.next = Some((next, path.to_owned(), range));
        self.next_since = Some(Instant::now());
        self.round_meanwhile = false;
        self.rounds_meanwhile = 0;
        self.last_position = self.engine.position();
        Ok(())
    }

    /// The file lined up to follow, if one is.
    pub fn next_file(&self) -> Option<&Path> {
        self.next.as_ref().map(|(_, path, _)| path.as_path())
    }

    /// How long the file lined up has waited for its first picture, while it still hasn't
    /// given one (`None` with nothing lined up, or once it has, or once it is known it can't
    /// play).
    pub fn next_waiting(&self) -> Option<Duration> {
        let (next, _, _) = self.next.as_ref()?;
        if next.ready() {
            return None;
        }
        self.next_since.map(|since| since.elapsed())
    }

    /// The wait for the file lined up's first picture is over: until that picture comes, this
    /// one goes round again at its end (from its start, if it doesn't loop) instead of staying
    /// on its last picture, so the screens are never left on a still picture waiting for it.
    /// Once the file lined up has given its first picture it takes over at the end of the pass
    /// under way, as usual.
    pub fn go_round_until_next(&mut self) {
        self.round_meanwhile = true;
        self.round_again_if_ended();
    }

    /// While a file lined up is still to give its first picture and the wait for it is over: a
    /// video that has played to its end starts again from its start.
    fn round_again_if_ended(&mut self) {
        if self.round_meanwhile && (self.ended_at_point || self.engine.ended()) {
            self.seek(self.points().bounds(self.duration()).0);
            self.engine.play();
            self.pace.break_run();
            self.rounds_meanwhile += 1;
            let named =
                |path: &Path| path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
            let next = self.next.as_ref().map(|(_, path, _)| named(path)).unwrap_or_default();
            self.note = Some(format!(
                "{} started again from its start, as {next}, lined up to follow it, still hasn't given a picture \
                 ({} so far)",
                named(&self.path),
                match self.rounds_meanwhile {
                    1 => "once".to_owned(),
                    n => format!("{n} times"),
                }
            ));
        }
    }

    /// A file lined up that has taken over since this was last asked (its path), or why it
    /// couldn't (this one then plays on).
    pub fn take_handed_over(&mut self) -> Option<Result<PathBuf, String>> {
        self.handed_over.take()
    }

    /// Keeps it going (a looping video starts again at its end), and hands over to a file lined
    /// up at the end of the pass. Says how soon to call again.
    pub fn tick(&mut self) -> Duration {
        #[cfg(target_os = "macos")]
        self.finish_opening();
        if self.engine.gave_picture() && self.engine.problem().is_none() {
            self.reached = Some(self.position());
        }
        #[cfg(target_os = "macos")]
        if let Engine::System(player) = &mut self.engine {
            player.notice_standing(&self.path);
        }
        self.tell_fps();
        self.tick_pace(self.moving());
        if self.next.is_some()
            && let Some(wait) = self.hand_over_when_due()
        {
            return wait;
        }
        let wait = self.tick_pass();
        look_again(wait, self.engine.ready(), self.opened.elapsed())
    }

    fn tick_pass(&mut self) -> Duration {
        let wait = self.engine.tick();
        #[cfg(target_os = "macos")]
        if self.engine.gave_none() {
            keep_gave_none(&self.path);
        }
        if self.range == PlaybackRange::default() || self.ended_at_point {
            return wait;
        }
        let (start, end) = self.points().bounds(self.duration());
        let left = end.map(|end| end - self.engine.position());
        let at_point = self.engine.playing() && left.is_some_and(|left| left <= 0.0);
        if self.engine.ended() || at_point {
            if self.looping {
                self.seek(start);
                self.engine.play();
                return Duration::from_millis(10);
            }
            if at_point || self.range.ends_at.is_some() {
                if at_point {
                    self.engine.pause();
                }
                self.ended_at_point = true;
            }
        }
        if self.engine.playing()
            && let Some(left) = left
        {
            return wait.min(Duration::from_secs_f64(left.clamp(0.002, 0.2)));
        }
        wait
    }

    /// The system's player, opening this video or the file lined up, takes its place once the
    /// file has been read (or FFmpeg does, past the limit): see [`Engine::finish_opening`]. The
    /// screens take the new engine's pictures through the same [`Frames`].
    #[cfg(target_os = "macos")]
    fn finish_opening(&mut self) {
        if let Some(note) = self.engine.finish_opening(self.lend, &self.pace) {
            *self.source.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = self.engine.source();
            self.note = Some(note);
        }
        if let Some((next, _, _)) = self.next.as_mut()
            && let Some(note) = next.finish_opening(self.lend, &self.pace)
        {
            self.note = Some(note);
        }
    }

    /// With a file lined up: hands over to it at the end of the pass, or says how soon to look
    /// again, just before then. `None` while paused (nothing is due).
    fn hand_over_when_due(&mut self) -> Option<Duration> {
        let position = self.engine.position();
        // A looping video FFmpeg plays goes round by itself: one that went round since the last
        // look is handed over at once.
        let went_round = position + 0.25 < self.last_position;
        self.last_position = position;
        let left = self.points().bounds(self.duration()).1.map(|end| end - position);
        // One waiting for the sound's output isn't moving yet, and is told to play only from its
        // own tick (below), which a video playing would never reach.
        let playing = self.engine.playing() && !self.engine.waiting_for_output();
        // A file FFmpeg hasn't given a picture of yet isn't handed over to: this one goes round
        // again (or stays on its last picture, until the wait for the other is over) rather than
        // the screens waiting on it.
        if !self.next.as_ref().is_some_and(|(next, _, _)| next.ready()) {
            // The system's player knows it has reached its end (and goes round, looping) only
            // when ticked: ticked meanwhile, or it would stay on its last picture, never ended,
            // for as long as the file lined up takes. FFmpeg's goes on by itself.
            let wait = self.tick_pass();
            self.round_again_if_ended();
            return (playing || self.round_meanwhile).then_some(wait.min(Duration::from_millis(20)));
        }
        if self.ended_at_point
            || self.engine.ended()
            || (playing && (went_round || left.is_some_and(|left| left <= END_OF_PASS)))
        {
            self.hand_over();
            return Some(Duration::from_millis(10));
        }
        if !playing {
            return None;
        }
        left.map(|left| Duration::from_secs_f64((left - END_OF_PASS).clamp(0.002, 0.25)))
    }

    /// The file lined up takes over: it plays, the screens take its pictures, and this one is
    /// let go. One the system's player can't play is tried with FFmpeg; if that can't either,
    /// this one plays on.
    fn hand_over(&mut self) {
        let Some((mut next, path, range)) = self.next.take() else { return };
        self.next_since = None;
        self.round_meanwhile = false;
        if let Some(problem) = next.problem() {
            let begin = Begin { looping: self.looping, range };
            match Engine::open_with_ffmpeg(&path, self.lend, &self.pace, begin, false) {
                Ok(mut ffmpeg) if !matches!(next, Engine::Ffmpeg(_)) => {
                    ffmpeg.set_volume(self.volume);
                    next = ffmpeg;
                }
                _ => {
                    self.handed_over = Some(Err(problem));
                    return;
                }
            }
        }
        // The video playing plays sound, so the output runs: the next one doesn't wait to see it,
        // which would leave a gap between them.
        if self.engine.plays_sound() {
            next.output_seen_running();
        }
        next.play();
        let old = self.change_engine(next);
        self.path = path.clone();
        self.range = range;
        self.last_position = range.bounds(self.duration()).0;
        self.reached = None;
        self.handed_over = Some(Ok(path));
        drop(old);
    }

    /// Another engine plays from now on, and the screens take its pictures. Gives the one before.
    fn change_engine(&mut self, engine: Engine) -> Engine {
        self.fps_told = engine.fps();
        self.pace.takes_over(self.fps_told);
        let old = std::mem::replace(&mut self.engine, engine);
        *self.source.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = self.engine.source();
        self.opened = Instant::now();
        self.ended_at_point = false;
        old
    }

    /// FFmpeg plays it from now on, in place of the system's player, which has failed on it: from
    /// the place that one had reached (its start, if it never gave a picture), playing or paused as
    /// it was, looping between the same points, as loud, and with the same file lined up. Its
    /// [`Frames`] go on working. The error is a sentence for the operator, and changes nothing.
    pub fn go_on_with_ffmpeg(&mut self) -> Result<(), String> {
        // One stopped for giving no picture was playing.
        let plays = self.engine.playing() || self.engine.gave_none();
        let begin = Begin { looping: self.looping, range: self.range };
        let mut ffmpeg = Engine::open_with_ffmpeg(&self.path, self.lend, &self.pace, begin, self.reached.is_some())?;
        ffmpeg.set_volume(self.volume);
        drop(self.change_engine(ffmpeg));
        if let Some(reached) = self.reached {
            self.seek(reached);
        } else {
            // The time the other's clock came to with no picture is no place of this one's: taken
            // for it, the video seemed to have gone round, and the file lined up took over at once.
            self.last_position = self.engine.position();
        }
        if plays {
            self.engine.play();
        }
        Ok(())
    }
}

/// Asks a file, on a thread of its own, whether the screens took too few of the pictures it has in these
/// stretches: `None` when it can't say.
fn ask_about(path: PathBuf, runs: pace::Runs) -> Receiver<Option<bool>> {
    let (tell, told) = std::sync::mpsc::channel();
    // With no thread the sender is let go, which is no answer.
    let _ = std::thread::Builder::new().name("video-pictures".to_owned()).spawn(move || {
        #[cfg(target_os = "macos")]
        let there = mac::pictures_in(&path, &runs);
        #[cfg(not(target_os = "macos"))]
        let there = {
            let _ = &path;
            None
        };
        let _ = tell.send(there.map(|there| pace::took_too_few(&runs, there)));
    });
    told
}

/// A decoded picture: tightly packed RGBA rows, straight (not premultiplied) alpha.
#[derive(Clone, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl std::fmt::Debug for Frame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Frame({}x{})", self.width, self.height)
    }
}

/// Turns premultiplied RGBA into straight RGBA, in place.
#[cfg(any(target_os = "linux", target_os = "macos", windows, test))]
fn unpremultiply(rgba: &mut [u8]) {
    for pixel in rgba.as_chunks_mut::<4>().0 {
        let alpha = u32::from(pixel[3]);
        if alpha == 0 || alpha == 255 {
            continue;
        }
        for channel in &mut pixel[..3] {
            *channel = ((u32::from(*channel) * 255 + alpha / 2) / alpha).min(255) as u8;
        }
    }
}

/// Copies rows of BGRA pixels into RGBA, opaque. Every second pixel and row is taken when the
/// picture is wider than `max_width`, so a 4K video is copied at 1080p.
#[cfg(any(target_os = "macos", test))]
fn bgra_rows_to_rgba(bytes: &[u8], width: usize, height: usize, bytes_per_row: usize, max_width: usize) -> Frame {
    let step = if width > max_width { 2 } else { 1 };
    let (out_w, out_h) = (width / step, height / step);
    let mut rgba = Vec::with_capacity(out_w * out_h * 4);
    for row in (0..out_h).map(|row| row * step) {
        let start = row * bytes_per_row;
        let line = &bytes[start..start + width * 4];
        for pixel in line.chunks_exact(4 * step) {
            rgba.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
        }
    }
    // Rows of an odd width taken every second pixel can come out one short or long; trim or pad.
    rgba.resize(out_w * out_h * 4, 255);
    Frame { width: out_w as u32, height: out_h as u32, rgba }
}

/// Copies every second pixel of every second row of four-byte pixels into `out`, tightly
/// packed, in the order they came. Returns the size of the copy.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn halved_rows(bytes: &[u8], width: usize, height: usize, bytes_per_row: usize, out: &mut Vec<u8>) -> (usize, usize) {
    let (out_w, out_h) = (width / 2, height / 2);
    out.resize(out_w * out_h * 4, 0);
    if out_w == 0 {
        return (out_w, out_h);
    }
    for (row, line) in out.chunks_exact_mut(out_w * 4).enumerate() {
        let start = row * 2 * bytes_per_row;
        let pairs = bytes[start..start + out_w * 8].as_chunks::<8>().0;
        for (pixel, pair) in line.as_chunks_mut::<4>().0.iter_mut().zip(pairs) {
            *pixel = [pair[0], pair[1], pair[2], pair[3]];
        }
    }
    (out_w, out_h)
}

/// How a video's file says that its pictures are to be turned or mirrored to be shown (a phone's film
/// held upright is filed lying down): a quarter turn at a time, either side out. The system's player
/// hands its pictures over as they are filed; FFmpeg turns its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Turn {
    /// The shown picture's rows are the filed one's columns: its width and height change places.
    pub swapped: bool,
    /// The filed picture's columns are taken from its right.
    pub from_right: bool,
    /// The filed picture's rows are taken from its bottom.
    pub from_bottom: bool,
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
impl Turn {
    /// The turn a file's transform stands for: x goes to `a`x + `c`y, and y to `b`x + `d`y, downwards.
    /// Only its directions count: some files carry the shift that brings the picture back into view,
    /// some don't. `None` for a picture shown as it is filed, or a slant, which nothing here can draw.
    fn of(a: f64, b: f64, c: f64, d: f64) -> Option<Turn> {
        let (along, across) = (a.abs().min(d.abs()), b.abs().min(c.abs()));
        let (most_along, most_across) = (a.abs().max(d.abs()), b.abs().max(c.abs()));
        let turn = if along > 100.0 * most_across {
            Turn { swapped: false, from_right: a < 0.0, from_bottom: d < 0.0 }
        } else if across > 100.0 * most_along {
            Turn { swapped: true, from_right: b < 0.0, from_bottom: c < 0.0 }
        } else {
            return None;
        };
        (turn.swapped || turn.from_right || turn.from_bottom).then_some(turn)
    }

    /// A filed picture's size as it is shown.
    pub fn size<T>(self, (width, height): (T, T)) -> (T, T) {
        if self.swapped { (height, width) } else { (width, height) }
    }
}

/// Copies rows of four-byte pixels into `out` turned, tightly packed. Returns the size of the copy.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn turned_rows(
    bytes: &[u8],
    (width, height): (usize, usize),
    bytes_per_row: usize,
    turn: Turn,
    out: &mut Vec<u8>,
) -> (usize, usize) {
    // A block at a time: read down a column, every pixel would come from another part of the memory.
    const BLOCK: usize = 32;
    let (out_w, out_h) = turn.size((width, height));
    out.resize(out_w * out_h * 4, 0);
    if out.is_empty() {
        return (out_w, out_h);
    }
    let pixels = out.as_chunks_mut::<4>().0;
    for top in (0..out_h).step_by(BLOCK) {
        for left in (0..out_w).step_by(BLOCK) {
            for y in top..(top + BLOCK).min(out_h) {
                let right = (left + BLOCK).min(out_w);
                for (x, pixel) in (left..right).zip(&mut pixels[y * out_w + left..y * out_w + right]) {
                    let (column, row) = turn.size((x, y));
                    let column = if turn.from_right { width - 1 - column } else { column };
                    let row = if turn.from_bottom { height - 1 - row } else { row };
                    let from = row * bytes_per_row + column * 4;
                    pixel.copy_from_slice(&bytes[from..from + 4]);
                }
            }
        }
    }
    (out_w, out_h)
}

/// A size divided by the smallest whole number that makes it no wider than `most`; `None` when
/// it is no wider already, or isn't a size.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn smaller_than_wide(width: f64, height: f64, most: f64) -> Option<(u32, u32)> {
    if !(width.is_finite() && height.is_finite() && height >= 1.0 && width > most) {
        return None;
    }
    let by = (width / most).ceil();
    Some((((width / by).round() as u32).max(1), ((height / by).round() as u32).max(1)))
}

/// The size to ask a decoder for that gives pictures as they are `stored`, when the whole of them is
/// `square` with its pixels made square (the same height, wider or narrower, as FFmpeg gives them too):
/// that size, made to fit `most` wide. For pixels that are square, or as good as (less than a hundredth
/// off), see [`smaller_than_wide`]: `None` leaves such pictures as they come.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn asked_size(stored: (f64, f64), square: (f64, f64), most: f64) -> Option<(u32, u32)> {
    let shape = square.0 / stored.0;
    // (A shape no camera or disc has is taken for a mistake in the file, as for FFmpeg's pictures.)
    if !(0.1..=10.0).contains(&shape) || (shape - 1.0).abs() < 0.01 {
        return smaller_than_wide(stored.0, stored.1, most);
    }
    let by = (square.0 / most).max(1.0);
    Some((((square.0 / by).round() as u32).max(1), ((square.1 / by).round() as u32).max(1)))
}

/// A test that can't check something here (no FFmpeg, say) says so where it is seen, and on a
/// Linux GitHub run, which installs FFmpeg, it fails instead: a job that lost its FFmpeg must
/// not pass green having tested nothing. The line is written straight to the process's standard
/// error, which the harness doesn't hold back as it holds back `eprintln!` from a passing test;
/// on GitHub it is also a notice on the run.
#[cfg(test)]
pub(crate) fn skipped(what: &str) {
    let on_github = std::env::var_os("GITHUB_ACTIONS").is_some();
    assert!(
        !(on_github && cfg!(target_os = "linux")),
        "{what}: the Linux job installs FFmpeg, so a test is not skipped there"
    );
    skipped_in_part(what);
}

/// The same for a part of a test that the computer itself doesn't allow (its graphics chip, how busy
/// it is), which is no failure anywhere.
#[cfg(test)]
pub(crate) fn skipped_in_part(what: &str) {
    use std::io::Write;
    let _ = writeln!(std::io::stderr(), "sp-video: skipped: {what}");
    if std::env::var_os("GITHUB_ACTIONS").is_some() {
        let _ = writeln!(std::io::stdout(), "::notice title=Video test skipped::{what}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    /// The bin's still of a video the system says it can't play is FFmpeg's, though the system would
    /// give one: an Intel Mac's of H.264 in 10 bits is mostly green. Any other is the system's, and
    /// FFmpeg's only where the system has none.
    #[test]
    fn a_still_of_a_video_the_system_cannot_play_comes_from_ffmpeg() {
        let frame = |green: u8| Frame { width: 1, height: 1, rgba: vec![200, green, 200, 255] };
        let (by_system, by_ffmpeg) = (1, 2);
        let green = |frame: Result<Frame, NotRead>| frame.map(|frame| frame.rgba[1]).map_err(|why| why.said);
        let from =
            |plays| green(still_by(plays, true, |_| Ok(frame(by_system)), |_| Ok::<_, String>(frame(by_ffmpeg))));
        assert_eq!(from(Some(false)), Ok(by_ffmpeg));
        assert_eq!(from(Some(true)), Ok(by_system));
        assert_eq!(from(None), Ok(by_system), "the system doesn't say");
        let no = |why: &str| Err::<Frame, String>(why.to_owned());
        let failing = green(still_by(Some(true), true, |_| no("system"), |_| Ok::<_, String>(frame(by_ffmpeg))));
        assert_eq!(failing, Ok(by_ffmpeg));
        // Neither has one: the system's reason, where it was asked.
        let neither = |plays| green(still_by(plays, true, |_| no("system"), |_| no("ffmpeg")));
        assert_eq!(neither(Some(true)), Err("system".to_owned()));
        assert_eq!(neither(Some(false)), Err("ffmpeg".to_owned()));
        // FFmpeg gave no answer: that is kept, whoever's words are told.
        let none = || NotRead { said: "ffmpeg".to_owned(), unanswered: true, passing: true };
        for (plays, said) in [(Some(true), "system"), (Some(false), "ffmpeg")] {
            let why = still_by(plays, true, |_| no("system"), |_| Err(none())).expect_err("neither has one");
            assert_eq!(why, NotRead { said: said.to_owned(), ..none() });
        }
    }

    /// Stands in for the system's player on a Mac, without one: FFmpeg plays its pictures, and
    /// asked to play, it decides with the same [`gate::Gate`] whether to wait for the sound's
    /// output (here a switch, `output_runs`), and is told to play only from its own `tick`, as
    /// the system's player is (see `mac::Player::tick`). It stops at its end, as that one does.
    pub(super) struct Waiting {
        pub(super) inner: ffmpeg::Player,
        pub(super) gate: gate::Gate,
        /// Asked to play, waiting for the output.
        pub(super) waiting: bool,
        output_runs: Arc<AtomicBool>,
        /// Whether it has failed, as the system's player can in the middle.
        failed: bool,
        /// How many times it began to wait.
        waits: Arc<AtomicUsize>,
    }

    impl Waiting {
        /// A player for `path` (with sound, as far as the gate knows) whose stand-in output runs
        /// while `output_runs` is on, counting its waits in `waits`.
        fn player(path: &Path, begin: Begin, output_runs: &Arc<AtomicBool>, waits: &Arc<AtomicUsize>) -> Player {
            let pace: Arc<pace::Pace> = Arc::default();
            let inner = ffmpeg::Player::open(path, false, pace.clone(), begin, false).expect("FFmpeg opens the video");
            let waiting = Waiting {
                inner,
                gate: gate::Gate::new(true),
                waiting: false,
                output_runs: output_runs.clone(),
                failed: false,
                waits: waits.clone(),
            };
            Player::with(Engine::Waiting(Box::new(waiting)), path, Lend::Rows, pace, begin)
        }

        fn tell(&mut self) {
            self.inner.play();
            self.gate.told();
            self.waiting = false;
        }

        pub(super) fn fps(&self) -> f64 {
            self.inner.fps()
        }

        pub(super) fn coded(&self) -> Option<(u32, u32, bool)> {
            self.inner.coded()
        }

        pub(super) fn shown_size(&self) -> Option<(u32, u32)> {
            self.inner.shown_size()
        }

        pub(super) fn play(&mut self) {
            if self.gate.ended() {
                self.seek(0.0);
            }
            if self.gate.play(Instant::now()) {
                self.tell();
            } else if !self.waiting {
                self.waiting = true;
                self.waits.fetch_add(1, Ordering::Relaxed);
            }
        }

        pub(super) fn pause(&mut self) {
            self.gate.stop(Instant::now(), false);
            self.waiting = false;
            self.inner.pause();
        }

        pub(super) fn playing(&self) -> bool {
            self.gate.playing()
        }

        pub(super) fn seek(&mut self, to: f64) {
            self.gate.moved();
            self.inner.seek(to);
        }

        pub(super) fn position(&self) -> f64 {
            self.inner.position()
        }

        pub(super) fn duration(&self) -> Option<f64> {
            self.inner.duration()
        }

        pub(super) fn set_looping(&mut self, looping: bool) {
            self.inner.set_looping(looping);
        }

        pub(super) fn set_volume(&mut self, volume: f32) {
            self.inner.set_volume(volume);
        }

        pub(super) fn set_playback_range(&mut self, range: PlaybackRange) {
            self.inner.set_playback_range(range);
        }

        pub(super) fn ended(&self) -> bool {
            self.gate.ended()
        }

        pub(super) fn problem(&self) -> Option<String> {
            self.failed.then(|| "The video could not be played.".to_owned()).or_else(|| self.inner.problem())
        }

        pub(super) fn tick(&mut self) -> Duration {
            if self.waiting {
                if !self.output_runs.load(Ordering::Relaxed) {
                    return Duration::from_millis(5);
                }
                self.tell();
            }
            if self.inner.ended() && self.gate.playing() {
                self.gate.stop(Instant::now(), true);
            }
            self.inner.tick()
        }
    }

    /// Ticks the player for `time`, as the app does, noting where it is each time and what
    /// took over.
    fn run(player: &mut Player, time: Duration, seen: &mut Vec<f64>, handed: &mut Option<Result<PathBuf, String>>) {
        let until = Instant::now() + time;
        while Instant::now() < until {
            let wait = player.tick();
            seen.push(player.position());
            if let Some(took) = player.take_handed_over() {
                *handed = Some(took);
            }
            std::thread::sleep(wait.min(Duration::from_millis(5)));
        }
    }

    #[test]
    fn a_large_video_is_to_be_saved_at_1080p_and_another_as_h264_unless_it_is() {
        assert_eq!(Easier::than(3840, 2160, true), Easier::At1080p);
        assert_eq!(Easier::than(3840, 2160, false), Easier::At1080p);
        assert_eq!(Easier::than(1920, 1080, false), Easier::AsH264);
        assert_eq!(Easier::than(1080, 1920, true), Easier::Smaller, "1080p on its side");
        assert_eq!(Easier::than(1280, 720, true), Easier::Smaller);
    }

    /// A video with sound played again after a pause waits for the sound's output, and is told
    /// to play from its own tick. With a file lined up to follow (ready), that tick was never
    /// reached: the video said it played but stood still, silent, and never handed over. It now
    /// plays once the output runs, and the file lined up takes over at the end of its pass.
    #[test]
    fn a_video_waiting_for_its_sound_after_a_pause_plays_and_hands_over_with_a_file_lined_up() {
        let Some(ffmpeg) = ffmpeg::tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: the wait with a file lined up wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-resume-wait-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (red, blue) = (dir.join("red.mkv"), dir.join("blue.mkv"));
        marker_video_of(&ffmpeg, &red, true, 3);
        marker_video(&ffmpeg, &blue, false);
        let (output_runs, waits) = (Arc::new(AtomicBool::new(true)), Arc::default());
        let mut player = Waiting::player(&red, Begin::default(), &output_runs, &waits);
        player.set_volume(0.0);
        let (mut seen, mut handed) = (Vec::new(), None);
        player.play();
        run(&mut player, Duration::from_millis(300), &mut seen, &mut handed);
        // Paused while the blue video is lined up and gets ready, then long enough that the
        // output may have stopped meanwhile.
        player.pause();
        player.play_next(&blue).expect("the blue video is lined up");
        let lined_up = Instant::now();
        while player.next_waiting().is_some() && lined_up.elapsed() < Duration::from_secs(8) {
            run(&mut player, Duration::from_millis(20), &mut seen, &mut handed);
        }
        assert!(player.next_waiting().is_none(), "the blue video is ready to take over");
        assert!(handed.is_none(), "not while the red video is paused");
        run(&mut player, gate::OUTPUT_STILL_RUNS + Duration::from_millis(100), &mut seen, &mut handed);
        player.seek(0.2);
        player.play();
        assert!(player.waiting_for_output(), "played again, it waits for the output");
        let resumed = seen.len();
        run(&mut player, Duration::from_secs(5), &mut seen, &mut handed);
        let _ = std::fs::remove_dir_all(&dir);
        let after = &seen[resumed..];
        let furthest = after.iter().copied().fold(0.0, f64::max);
        assert_eq!(waits.load(Ordering::Relaxed), 2, "it waited when first played and when played again");
        assert!(furthest > 1.0, "it played on from 0.2 s once the output ran: furthest {furthest:.2} s");
        assert_eq!(handed, Some(Ok(blue.clone())), "the blue video took over at the end of the red one's pass");
        assert_eq!(player.path(), blue.as_path());
    }

    /// The system's player fails in the middle of a video, playing or paused, and FFmpeg goes on from
    /// where it was, as it was. It played the video from its start, and played a paused one.
    #[test]
    fn ffmpeg_goes_on_where_the_systems_player_failed_playing_or_paused() {
        let Some(ffmpeg) = ffmpeg::tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: going on after a failure wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-goes-on-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let red = dir.join("red.mkv");
        marker_video_of(&ffmpeg, &red, true, 20);
        let begin = Begin { looping: true, range: PlaybackRange { starts_at: Some(1.0), ends_at: Some(19.0) } };
        // In the middle and playing, in the middle and paused, and before it gave any picture.
        for (reached, paused) in [(Some(8.0), false), (Some(8.0), true), (None, false)] {
            let mut player = Waiting::player(&red, begin, &Arc::new(AtomicBool::new(true)), &Arc::default());
            player.set_volume(0.25);
            player.play();
            let (mut seen, mut handed) = (Vec::new(), None);
            if let Some(reached) = reached {
                let opened = Instant::now();
                while !player.gave_picture() && opened.elapsed() < Duration::from_secs(10) {
                    run(&mut player, Duration::from_millis(20), &mut seen, &mut handed);
                }
                player.tick();
                player.seek(reached);
                run(&mut player, Duration::from_millis(300), &mut seen, &mut handed);
            }
            if paused {
                player.pause();
            }
            let was = player.position();
            let Engine::Waiting(engine) = &mut player.engine else { panic!("the stand-in") };
            engine.failed = true;
            player.tick();
            assert!(player.problem().is_some());
            if reached.is_none() {
                player.last_position = 6.0;
            }
            player.go_on_with_ffmpeg().expect("FFmpeg opens it");
            assert!(reached.is_some() || player.last_position <= 1.0, "it hasn't gone round");
            assert!(player.uses_ffmpeg() && player.problem().is_none());
            let now = player.position();
            match reached {
                Some(_) => assert!(now >= 8.0 && (now - was).abs() < 0.2, "it goes on at {now:.2} s, from {was:.2} s"),
                None => assert_eq!(now, 1.0, "from its start point"),
            }
            assert_eq!((player.playing(), player.volume(), player.looping()), (!paused, 0.25, true));
            let changed = Instant::now();
            while !player.gave_picture() && changed.elapsed() < Duration::from_secs(10) {
                run(&mut player, Duration::from_millis(20), &mut seen, &mut handed);
            }
            assert!(player.gave_picture(), "FFmpeg gives its pictures");
            seen.clear();
            run(&mut player, Duration::from_millis(700), &mut seen, &mut handed);
            let (first, last) = (seen[0], *seen.last().unwrap());
            assert!(first >= now - 0.05 && first < now + 1.0, "from {first:.2} s, not {now:.2}");
            assert_eq!(last - first > 0.4, !paused, "from {first:.2} to {last:.2} s, paused: {paused}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The system's player fails where a film is damaged to its end: with nothing more to give, FFmpeg
    /// ends it, as it would have on its own. It was refused as one that can't be played, and taken off.
    #[test]
    fn a_film_that_failed_with_nothing_after_it_ends() {
        if ffmpeg::tool("ffmpeg").is_none() {
            crate::skipped("FFmpeg isn't on this computer: ending after a failure wasn't checked");
            return;
        }
        let dir = crate::test_folder::folder().join(format!("softpresenter-ends-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // On a slow disk its eight damaged seconds take longer to read than a film that never gave a
        // picture is given.
        for disk in ["on a fast disk", ffmpeg::tests::ON_A_SLOW_DISK] {
            let film = dir.join(format!("Film {disk}.mkv"));
            std::fs::write(&film, include_bytes!("../testdata/film-damaged-to-its-end.mkv")).unwrap();
            let mut player =
                Waiting::player(&film, Begin::default(), &Arc::new(AtomicBool::new(true)), &Arc::default());
            player.play();
            let (opened, mut seen, mut handed) = (Instant::now(), Vec::new(), None);
            while !player.gave_picture() && opened.elapsed() < Duration::from_secs(10) {
                run(&mut player, Duration::from_millis(20), &mut seen, &mut handed);
            }
            player.tick();
            player.seek(3.2);
            let Engine::Waiting(engine) = &mut player.engine else { panic!("the stand-in") };
            engine.failed = true;
            player.go_on_with_ffmpeg().expect("FFmpeg opens it");
            let changed = Instant::now();
            while !player.ended() && player.problem().is_none() && changed.elapsed() < Duration::from_secs(25) {
                std::thread::sleep(player.tick().min(Duration::from_millis(20)));
            }
            assert_eq!((player.problem(), player.ended()), (None, true), "{disk}, after {:?}", changed.elapsed());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A loop between points whose end is the file's end stops at each pass's end and is played
    /// again from its start point. Its sound stopped a moment before, so it doesn't wait for the
    /// sound's output again: each pass waited, holding its first picture while the output was
    /// looked at once more.
    #[test]
    fn a_loop_between_points_doesnt_wait_for_the_sound_output_at_each_pass() {
        let Some(ffmpeg) = ffmpeg::tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: the ranged loop wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-ranged-loop-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let red = dir.join("red.mkv");
        marker_video(&ffmpeg, &red, true);
        let (output_runs, waits) = (Arc::new(AtomicBool::new(true)), Arc::default());
        let range = PlaybackRange { starts_at: Some(0.3), ends_at: None };
        let mut player = Waiting::player(&red, Begin { looping: true, range }, &output_runs, &waits);
        player.set_volume(0.0);
        let (mut seen, mut handed) = (Vec::new(), None);
        player.play();
        run(&mut player, Duration::from_secs(4), &mut seen, &mut handed);
        let _ = std::fs::remove_dir_all(&dir);
        let passes = seen.windows(2).filter(|two| two[1] + 0.3 < two[0]).count();
        assert!(passes >= 2, "it went round between its points: {passes} times");
        assert_eq!(waits.load(Ordering::Relaxed), 1, "it waited once, when first played, and not at each pass");
        assert!(player.playing() && !player.waiting_for_output());
    }

    /// A video whose first picture didn't come (on a Mac, its folder waiting for an answer
    /// macOS asked the person for) was looked at fifty times a second for as long as it stayed
    /// on screen. Past ten seconds it is looked at five times a second.
    #[test]
    fn a_video_slow_to_give_its_first_picture_is_looked_at_less_often_after_ten_seconds() {
        let often = Duration::from_millis(20);
        assert_eq!(look_again(often, false, Duration::ZERO), often);
        assert_eq!(look_again(often, false, LOOK_OFTEN_FOR - Duration::from_millis(1)), often);
        assert_eq!(look_again(often, false, LOOK_OFTEN_FOR), Duration::from_millis(200));
        assert_eq!(look_again(often, false, Duration::from_secs(600)), Duration::from_millis(200));
        // Once its picture has come (or it is known none will), as its engine asks, however long
        // that took.
        assert_eq!(look_again(often, true, Duration::from_secs(600)), often);
        // An engine that asks for a longer wait anyway keeps it.
        let seldom = Duration::from_millis(500);
        assert_eq!(look_again(seldom, false, Duration::from_secs(600)), seldom);
    }

    /// A video for the hand-over check: a second long at 30 pictures a second, every picture
    /// one colour (red, or blue) as bright as its number, so a picture says which video it is
    /// from and how far in.
    fn marker_video(ffmpeg: &Path, path: &Path, red: bool) {
        marker_video_of(ffmpeg, path, red, 1);
    }

    /// A marker video as [`marker_video`] makes, `seconds` long.
    fn marker_video_of(ffmpeg: &Path, path: &Path, red: bool, seconds: u32) {
        let colour = if red { "r='40+N*6':g='0':b='0'" } else { "r='0':g='0':b='40+N*6'" };
        let made = std::process::Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("color=c=black:s=64x36:r=30:d={seconds},format=rgb24,geq={colour}"))
            .args(["-c:v", "ffv1"])
            .arg(path)
            .status()
            .expect("FFmpeg runs");
        assert!(made.success(), "the marker video is made");
    }

    /// The red, green and blue of a lent picture's middle pixel.
    fn middle(lent: &Lent<'_>) -> [u8; 3] {
        let at = (lent.height as usize / 2) * lent.bytes_per_row + (lent.width as usize / 2) * 4;
        let pixel = &lent.bytes[at..at + 4];
        match lent.order {
            PixelOrder::Rgba => [pixel[0], pixel[1], pixel[2]],
            PixelOrder::Bgra => [pixel[2], pixel[1], pixel[0]],
        }
    }

    /// A video the system's player is opening never holds up whoever opened it: while the
    /// system keeps its file's reading waiting (a stand-in here that answers only when told, as
    /// macOS did for minutes behind a question nobody answered), it isn't ready, gives no
    /// picture, and every tick returns at once; past the limit FFmpeg takes it, with what was
    /// asked of it meanwhile, its pictures coming through the same frames; and the system's
    /// answer when it comes after is taken by no one and let go.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_video_the_systems_player_cant_read_in_time_goes_to_ffmpeg_and_holds_up_nothing() {
        let Some(ffmpeg) = ffmpeg::tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: the system's player giving up wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-system-open-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let red = dir.join("red.mkv");
        marker_video(&ffmpeg, &red, true);
        // Only this test opens with the system's player, so the limit set here is its own.
        const LIMIT: Duration = Duration::from_millis(400);
        set_open_limit(LIMIT);
        let (opening, late) = mac::Opening::stand_in();
        let mut player = Player::with(
            Engine::SystemOpening(SystemOpening::new(opening, &red)),
            &red,
            Lend::Rows,
            Arc::default(),
            Begin::default(),
        );
        player.set_looping(true);
        player.set_volume(0.0);
        player.play();
        let frames = player.frames();
        let began = Instant::now();
        let mut longest = Duration::ZERO;
        while began.elapsed() + Duration::from_millis(100) < LIMIT {
            let ticked = Instant::now();
            player.tick();
            longest = longest.max(ticked.elapsed());
            assert!(!player.ready(), "ready before its file was read");
            assert!(!player.uses_ffmpeg() && player.problem().is_none());
            assert!(frames.next().is_none(), "a picture before its file was read");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(longest < Duration::from_millis(50), "a tick waited {longest:?} while the file was being read");
        // Past the limit FFmpeg takes it, and its pictures come through the frames handed out.
        let mut picture = None;
        while picture.is_none() && began.elapsed() < Duration::from_secs(10) {
            player.tick();
            picture = frames.next();
            std::thread::sleep(Duration::from_millis(10));
        }
        let note = player.take_note().unwrap_or_default();
        set_open_limit(Duration::from_secs(10));
        // The system's answer, after: no one takes it, and it is let go here.
        let refused = late.send(mac::Loaded::read_now(&red));
        drop(player);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(picture.is_some(), "FFmpeg gave no picture after the system's player was given up on");
        assert!(note.contains("FFmpeg plays red.mkv instead"), "the log is told: {note}");
        assert!(refused.is_err(), "the late answer was taken by someone");
    }

    /// The time a video waits for the sound's output isn't counted as time its pictures came
    /// (a Mac's display asleep showed 554 pictures expected, 83 shown, for a video that hadn't
    /// started): it counts only once it plays.
    #[test]
    fn the_wait_for_the_sound_output_isnt_counted_as_pictures_expected() {
        assert!(moving(true, true, false));
        assert!(!moving(true, true, true), "waiting for the output");
        assert!(!moving(true, false, false), "not ready");
        assert!(!moving(false, true, false), "paused");
    }

    /// A file lined up takes over where the video playing would go round: the screens' pictures
    /// go from the end of the one to the start of the other, through the same frames, with no
    /// black picture, no gap past a picture or two, and the first not started again. (FFmpeg
    /// plays both here; `examples/check.rs --handover` checks the system's player, which must be
    /// on the main thread.)
    #[test]
    fn a_file_lined_up_takes_over_at_the_end_of_the_pass_with_no_black_picture() {
        let Some(ffmpeg) = ffmpeg::tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: the hand-over wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-handover-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (red, blue) = (dir.join("red.mkv"), dir.join("blue.mkv"));
        marker_video(&ffmpeg, &red, true);
        marker_video(&ffmpeg, &blue, false);
        let begin = Begin { looping: true, ..Default::default() };
        let mut player = Player::open(&red, Lend::Rows, begin).expect("FFmpeg opens the red video");
        player.set_volume(0.0);
        let frames = player.frames();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        // The pictures' times and the hand-over's, on one clock.
        let base = std::time::Instant::now();
        let reader = {
            let (frames, stop) = (frames.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut seen = Vec::new();
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    if let Some(pixel) = frames.next_with(|lending| lending.rows().map(middle)).flatten() {
                        seen.push((base.elapsed(), pixel));
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                seen
            })
        };
        player.play();
        let started = std::time::Instant::now();
        let (mut lined_up, mut took_over) = (false, None);
        // FFmpeg is started on the player's own thread, so the red video's first pass begins with
        // its first picture, a while after it was asked for on a busy computer: the loop goes on
        // until the blue video has played a moment after taking over.
        let mut until = Duration::from_secs(8);
        while started.elapsed() < until {
            if !lined_up && started.elapsed() > Duration::from_millis(300) {
                player.play_next(&blue).expect("the blue video opens");
                assert_eq!(player.next_file(), Some(blue.as_path()));
                lined_up = true;
            }
            let wait = player.tick();
            if let Some(handed) = player.take_handed_over() {
                took_over = Some((base.elapsed(), handed));
                until = started.elapsed() + Duration::from_millis(1300);
            }
            std::thread::sleep(wait.min(Duration::from_millis(5)));
        }
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let seen = reader.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);

        let (handed_at, handed) = took_over.expect("the blue video took over");
        assert_eq!(handed, Ok(blue.clone()));
        assert_eq!(player.path(), blue.as_path());
        // Timed from the red video's first picture, where its first pass began.
        let when = handed_at.saturating_sub(seen.first().map_or(Duration::ZERO, |(at, _)| *at));
        assert!(
            when > Duration::from_millis(850) && when < Duration::from_millis(1300),
            "at the end of the red video's first pass, not when it was lined up: {when:?} after its first picture"
        );
        assert!(frames.same(&player.frames()), "the screens' frames are the same handle after the hand-over");
        assert!(seen.len() > 40, "pictures came all the way through: {}", seen.len());
        for (at, [r, g, b]) in &seen {
            assert!((*r).max(*g).max(*b) >= 30, "no black picture: {r},{g},{b} at {at:?}");
        }
        let is_red = |[r, _, b]: &[u8; 3]| r > b;
        let first_blue = seen.iter().position(|(_, pixel)| !is_red(pixel)).expect("blue pictures came");
        assert!(first_blue > 0, "red pictures came first");
        assert!(seen[first_blue..].iter().all(|(_, pixel)| !is_red(pixel)), "no red picture after the first blue");
        let reds: Vec<u8> = seen[..first_blue].iter().map(|(_, [r, _, _])| *r).collect();
        assert!(reds.windows(2).all(|two| two[1] + 8 >= two[0]), "the red video wasn't started again: {reds:?}");
        let (last_red_at, [last_red, _, _]) = seen[first_blue - 1];
        let (first_blue_at, [_, _, first_blue_value]) = seen[first_blue];
        assert!(last_red >= 180, "the red video played to the end of its pass: its last picture {last_red}");
        assert!(first_blue_value <= 76, "the blue video started at its start: {first_blue_value}");
        let gap = first_blue_at - last_red_at;
        eprintln!(
            "hand-over at {when:?}: last red picture {last_red}, first blue {first_blue_value}, {gap:?} between them, \
             {} pictures, none black",
            seen.len()
        );
        assert!(gap < Duration::from_millis(120), "the last red picture held only a moment: {gap:?}");
    }

    /// A file lined up that never gives a picture (FFmpeg held back ten minutes) never takes
    /// over, and never leaves the screens on a still picture once its wait is over: the video
    /// playing, which doesn't loop, stays on its last picture while the other might still come,
    /// then, once told the wait is over, goes round again from its start, again and again, with
    /// the other still lined up and said to be waiting.
    #[test]
    fn a_file_lined_up_that_never_gives_a_picture_leaves_the_video_playing_going_round() {
        let Some(ffmpeg) = ffmpeg::tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: a file lined up that never opens wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-stuck-next-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (red, blue) = (dir.join("red.mkv"), dir.join("blue.mkv"));
        marker_video(&ffmpeg, &red, true);
        marker_video(&ffmpeg, &blue, false);
        let mut player = Player::open(&red, Lend::Rows, Begin::default()).expect("FFmpeg opens the red video");
        player.set_volume(0.0);
        let frames = player.frames();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let base = Instant::now();
        let reader = {
            let (frames, stop) = (frames.clone(), stop.clone());
            std::thread::spawn(move || {
                let mut seen = Vec::new();
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    if let Some(pixel) = frames.next_with(|lending| lending.rows().map(middle)).flatten() {
                        seen.push((base.elapsed(), pixel));
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                seen
            })
        };
        player.play();
        // The blue video lined up, held back far longer than the test: it never gives a picture.
        let stuck = ffmpeg::Player::open_with(
            &blue,
            false,
            player.pace.clone(),
            Begin::default(),
            None,
            Duration::from_secs(600),
        )
        .expect("the blue video is lined up");
        player.next = Some((Engine::Ffmpeg(Box::new(stuck)), blue.clone(), PlaybackRange::default()));
        player.next_since = Some(Instant::now());
        let run = |player: &mut Player, until: Duration| {
            while base.elapsed() < until {
                let wait = player.tick();
                std::thread::sleep(wait.min(Duration::from_millis(5)));
            }
        };
        // The red video plays its pass (a second), then stays on its last picture.
        while !player.engine.ended() && base.elapsed() < Duration::from_secs(8) {
            let wait = player.tick();
            std::thread::sleep(wait.min(Duration::from_millis(5)));
        }
        assert!(player.engine.ended(), "the red video played to its end");
        let ended_at = base.elapsed();
        run(&mut player, ended_at + Duration::from_millis(700));
        assert!(!player.ended(), "with a file lined up, it isn't over");
        let waited = player.next_waiting().expect("the blue video is still waiting");
        assert!(waited >= Duration::from_millis(700), "{waited:?}");
        // The wait is over: the red video goes round again, and again.
        let over = base.elapsed();
        player.go_round_until_next();
        run(&mut player, over + Duration::from_millis(3500));
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let seen = reader.join().unwrap();
        let next_waiting = player.next_waiting();
        drop(player);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(next_waiting.is_some(), "the blue video is still lined up, still waiting");
        let is_red = |[r, _, b]: &[u8; 3]| r > b;
        assert!(seen.iter().all(|(_, pixel)| is_red(pixel)), "the blue video never took over");
        let starts = seen.windows(2).filter(|two| u16::from(two[1].1[0]) + 60 < u16::from(two[0].1[0])).count();
        let held = seen.iter().filter(|(at, _)| *at > ended_at + Duration::from_millis(100) && *at < over).count();
        let after: Vec<u8> = seen.iter().filter(|(at, _)| *at > over).map(|(_, [r, _, _])| *r).collect();
        assert!(held <= 2, "it stayed on its last picture while the other might come: {held} pictures then");
        assert!(starts >= 2, "it went round again at least twice once the wait was over: {starts} times");
        assert!(after.len() > 60, "pictures kept coming: {}", after.len());
    }

    /// The end point of a video that has played to its end, or to its end point, is moved, both
    /// ways, and taken away: it stays at its end, which isn't said again. Played, it begins at its
    /// start point and ends at its new end.
    #[test]
    fn a_video_at_its_end_stays_there_when_its_end_point_moves() {
        let Some(ffmpeg) = ffmpeg::tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: moving the end of a video that has ended wasn't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-end-moved-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("red.mkv");
        marker_video_of(&ffmpeg, &path, true, 3);
        let mut player = Player::open(&path, Lend::Rows, Begin::default()).expect("FFmpeg opens the video");
        player.set_volume(0.0);
        let to_its_end = |player: &mut Player| {
            let began = Instant::now();
            while !player.take_ended() && began.elapsed() < Duration::from_secs(20) {
                let wait = player.tick();
                std::thread::sleep(wait.min(Duration::from_millis(5)));
            }
            assert!(player.ended(), "it played to its end: {:?}", player.problem());
        };
        player.play();
        to_its_end(&mut player);
        // First at the file's end, then at an end point, where it is only paused.
        for _ in 0..2 {
            for ends_at in [Some(1.0), Some(2.0), None] {
                player.set_playback_range(PlaybackRange { starts_at: Some(0.5), ends_at });
                let moved = Instant::now();
                while moved.elapsed() < Duration::from_secs(1) {
                    assert!(!player.take_ended(), "with its end at {ends_at:?} it ended again");
                    assert!(player.ended() && !player.playing(), "with its end at {ends_at:?} it left its end");
                    let wait = player.tick();
                    std::thread::sleep(wait.min(Duration::from_millis(5)));
                }
            }
            player.set_playback_range(PlaybackRange { starts_at: Some(0.5), ends_at: Some(1.5) });
            player.play();
            assert!((0.5..1.0).contains(&player.position()), "it begins at its start point: {}", player.position());
            assert!(!player.take_ended(), "played again, it isn't at its end");
            to_its_end(&mut player);
            assert!((player.position() - 1.5).abs() < 0.1, "it ended at its new end: {}", player.position());
        }
        drop(player);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The first picture of a video, lent as `lend` asks, in red, green and blue: as FFmpeg
    /// converted it, or for planes, as the GPU sums them (`sp_render::YuvColours`, which
    /// sp-render's golden test checks the GPU against), with the colours they came with.
    fn first_picture(path: &Path, lend: Lend) -> (u32, u32, Vec<[u8; 3]>, Option<Colours>) {
        let player = Player::open(path, lend, Begin::default()).expect("FFmpeg opens the video");
        let frames = player.frames();
        let started = std::time::Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            let taken = frames.next_with(|lending| match lending {
                Lending::Rows(lent) => {
                    assert_eq!(lent.bytes_per_row, lent.width as usize * 4);
                    let rgb = lent.bytes.as_chunks::<4>().0.iter().map(|[r, g, b, _]| [*r, *g, *b]).collect();
                    (lent.width, lent.height, rgb, None)
                }
                Lending::Planes(planes) => {
                    let matrix = match planes.colours.matrix {
                        Matrix::Bt601 => sp_render::YuvMatrix::Bt601,
                        Matrix::Bt709 => sp_render::YuvMatrix::Bt709,
                        Matrix::Fcc => sp_render::YuvMatrix::Fcc,
                        Matrix::Smpte240 => sp_render::YuvMatrix::Smpte240,
                        Matrix::Bt2020 => sp_render::YuvMatrix::Bt2020,
                    };
                    let sums = sp_render::YuvColours { matrix, full_range: planes.colours.full_range };
                    let (w, h) = (planes.width as usize, planes.height as usize);
                    assert_eq!(planes.luma.len(), w * h);
                    let chroma_row = planes.chroma_row();
                    let plane_len = chroma_row * h.div_ceil(2);
                    match planes.chroma {
                        Chroma::Interleaved(bytes) => assert_eq!(bytes.len(), plane_len),
                        Chroma::Separate { cb, cr } => assert_eq!((cb.len(), cr.len()), (plane_len, plane_len)),
                    }
                    let rgb = (0..h)
                        .flat_map(|y| (0..w).map(move |x| (x, y)))
                        .map(|(x, y)| {
                            let row = y / 2 * chroma_row;
                            let (cb, cr) = match planes.chroma {
                                Chroma::Interleaved(bytes) => {
                                    let at = row + x / 2 * 2;
                                    (bytes[at], bytes[at + 1])
                                }
                                Chroma::Separate { cb, cr } => (cb[row + x / 2], cr[row + x / 2]),
                            };
                            sums.rgb(planes.luma[y * w + x], cb, cr)
                        })
                        .collect();
                    (planes.width, planes.height, rgb, Some(planes.colours))
                }
                Lending::Packed(_) => panic!("FFmpeg's pictures are never packed"),
            });
            if let Some(taken) = taken {
                return taken;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("no picture came from {}", path.display());
    }

    /// The video behind the slide comes from FFmpeg as planes, and the colours the GPU makes of
    /// them are the ones FFmpeg itself made of the same video as RGBA, as it was asked before
    /// (so nothing shifts colour): for video named BT.709 or BT.601, video naming nothing (taken
    /// as limited range, BT.709 from 720 lines up and BT.601 below, [`Matrix::unnamed`]), and
    /// full range; and for an H.264 video
    /// (where FFmpeg has an H.264 encoder to make one), whose planes the graphics chip decodes, held
    /// against the RGBA FFmpeg makes with its own decoder. Two videos FFmpeg must
    /// scale for RGBA (an odd size, which planes keep, and one larger than the screens, which
    /// both ways scale) are one flat colour, which the planes keep: FFmpeg's RGBA of a scaled
    /// picture comes out a step or three darker than its own unscaled conversion.
    #[test]
    fn ffmpegs_planes_make_the_colours_ffmpeg_made_as_rgba() {
        let Some(ffmpeg) = ffmpeg::tool("ffmpeg") else {
            crate::skipped("FFmpeg isn't on this computer: the colours weren't checked");
            return;
        };
        let dir = crate::test_folder::folder().join(format!("softpresenter-planes-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let limited = |matrix| Colours { matrix, full_range: false };
        let lossless: &[&str] = &["-c:v", "ffv1"];
        let h264: &[&str] = &["-c:v", "libx264", "-preset", "ultrafast", "-crf", "12"];
        let clips: [(&str, &str, &[&str], Colours); 8] = [
            ("bt709", "testsrc2=s=1280x720", &["-colorspace", "bt709", "-color_range", "tv"], limited(Matrix::Bt709)),
            (
                "bt601",
                "testsrc2=s=720x480",
                &["-colorspace", "smpte170m", "-color_range", "tv"],
                limited(Matrix::Bt601),
            ),
            ("named-nothing", "testsrc2=s=1280x720", &[], limited(Matrix::Bt709)),
            ("named-nothing-sd", "testsrc2=s=720x480", &[], limited(Matrix::Bt601)),
            (
                "full",
                "testsrc2=s=640x360",
                &["-colorspace", "bt709", "-color_range", "pc"],
                Colours { matrix: Matrix::Bt709, full_range: true },
            ),
            ("odd", "color=c=0x3080C0:s=321x181", &["-colorspace", "bt709"], limited(Matrix::Bt709)),
            ("larger", "color=c=0x3080C0:s=2560x1440", &["-colorspace", "bt709"], limited(Matrix::Bt709)),
            ("h264", "testsrc2=s=1280x720", &["-colorspace", "bt709", "-color_range", "tv"], limited(Matrix::Bt709)),
        ];
        for (name, source, tags, colours) in clips {
            let path = dir.join(format!("{name}.mkv"));
            let made = std::process::Command::new(&ffmpeg)
                .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
                .arg(format!("{source}:r=30:d=1"))
                .args(["-pix_fmt", "yuv420p"])
                .args(tags)
                .args(if name == "h264" { h264 } else { lossless })
                .arg(&path)
                .status()
                .expect("FFmpeg runs");
            if name == "h264" && !made.success() {
                crate::skipped("this FFmpeg has no H.264 encoder: the H.264 video wasn't checked");
                continue;
            }
            assert!(made.success(), "the {name} video is made");
            let (pw, ph, from_planes, came) = first_picture(&path, Lend::Planes);
            assert_eq!(came, Some(colours), "{name}: planes, in the colours the video names");
            let (rw, rh, mut from_rgba, _) = first_picture(&path, Lend::Rows);
            if name == "h264" {
                // From the processor's planes: converting the chip's, FFmpeg on an Intel PC blends the
                // colours of neighbouring pixels (87 apart at an edge), while the planes are the same.
                let rgba = ffmpeg::tests::first_rgba_on_the_processor(&path, (rw, rh));
                from_rgba = rgba.as_chunks::<4>().0.iter().map(|[r, g, b, _]| [*r, *g, *b]).collect();
            }
            if source.starts_with("color=") {
                let sizes = if name == "odd" { (321, 181, 320, 180) } else { (1920, 1080, 1920, 1080) };
                assert_eq!(
                    (pw, ph, rw, rh),
                    sizes,
                    "{name}: planes keep an odd size; RGBA is asked for with even sides"
                );
                let colour = [0x30, 0x80, 0xC0];
                let off = from_planes.iter().position(|rgb| rgb.iter().zip(colour).any(|(a, b)| a.abs_diff(b) > 2));
                assert!(off.is_none(), "{name}: pixel {off:?} is {:?}, not {colour:?}", off.map(|i| from_planes[i]));
                eprintln!("{name}: planes {:?}, FFmpeg's RGBA {:?}, of {colour:?}", from_planes[0], from_rgba[0]);
                continue;
            }
            assert_eq!((pw, ph), (rw, rh), "{name}: the same size either way");
            let apart = |(a, b): (&[u8; 3], &[u8; 3])| a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
            let worst = from_planes.iter().zip(&from_rgba).map(apart).max().unwrap_or(0);
            let shades: std::collections::HashSet<&[u8; 3]> = from_rgba.iter().collect();
            eprintln!("{name}: at most {worst} apart over {} colours", shades.len());
            assert!(shades.len() > 100, "{name}: a picture of many colours");
            // Within 3: FFmpeg's own conversion rounds a little differently from one version to
            // the next (Ubuntu's FFmpeg 6 comes 3 apart on bt709, the bundled 9 within 2), while
            // the wrong colour matrix would be 10 or more apart.
            assert!(worst <= 3, "{name}: the planes' colours are FFmpeg's, within 3: {worst} apart");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_wide_video_is_asked_for_smaller_in_the_same_shape() {
        assert_eq!(smaller_than_wide(3840.0, 2160.0, 2048.0), Some((1920, 1080)));
        assert_eq!(smaller_than_wide(7680.0, 4320.0, 2048.0), Some((1920, 1080)));
        assert_eq!(smaller_than_wide(4096.0, 1716.0, 2048.0), Some((2048, 858)));
        assert_eq!(smaller_than_wide(5120.0, 1.0, 2048.0), Some((1707, 1)));
        // No wider than the most, or not a size at all: as it is.
        assert_eq!(smaller_than_wide(2048.0, 1152.0, 2048.0), None);
        assert_eq!(smaller_than_wide(1280.0, 720.0, 2048.0), None);
        assert_eq!(smaller_than_wide(f64::NAN, 720.0, 2048.0), None);
        assert_eq!(smaller_than_wide(f64::INFINITY, 720.0, 2048.0), None);
        assert_eq!(smaller_than_wide(3840.0, 0.0, 2048.0), None);
    }

    /// A video whose pixels aren't square is asked for in the shape it is shown in, never wider than the
    /// screens need; one whose pixels are square is asked for as it always was.
    #[test]
    fn a_video_whose_pixels_arent_square_is_asked_for_in_the_shape_it_is_shown_in() {
        let asked = |stored, square| asked_size(stored, square, 2048.0);
        assert_eq!(asked((180.0, 240.0), (360.0, 240.0)), Some((360, 240)));
        assert_eq!(asked((720.0, 576.0), (1024.0, 576.0)), Some((1024, 576)), "a wide disc");
        assert_eq!(asked((720.0, 480.0), (654.545, 480.0)), Some((655, 480)), "narrow pixels");
        assert_eq!(asked((1440.0, 1080.0), (1920.0, 1080.0)), Some((1920, 1080)), "a camera's");
        assert_eq!(asked((1920.0, 1080.0), (3840.0, 1080.0)), Some((2048, 576)), "too wide once it is square");
        assert_eq!(asked((2880.0, 2160.0), (3840.0, 2160.0)), Some((2048, 1152)), "too wide before too");
        // Square pixels, or as good as, or a shape that can't be: as before.
        assert_eq!(asked((1920.0, 1080.0), (1920.0, 1080.0)), None);
        assert_eq!(asked((641.0, 480.0), (641.0, 480.0)), None);
        assert_eq!(asked((640.0, 480.0), (639.36, 480.0)), None);
        assert_eq!(asked((3840.0, 2160.0), (3840.0, 2160.0)), Some((1920, 1080)));
        for wrong in [0.0, -720.0, 720_000.0, f64::NAN, f64::INFINITY] {
            assert_eq!(asked((720.0, 480.0), (wrong, 480.0)), None, "{wrong}");
        }
        assert_eq!(asked((0.0, 0.0), (0.0, 0.0)), None);
    }

    #[test]
    fn halved_rows_keep_every_second_pixel_in_the_order_it_came() {
        // Four pixels a row, two rows, three bytes of padding after each row; the buffer starts
        // with other bytes, which a copy of the right size replaces.
        let row = |first: u8| -> Vec<u8> { (first..first + 16).chain([99, 99, 99]).collect() };
        let rows = [row(0), row(100)].concat();
        let mut out = vec![7; 3];
        assert_eq!(halved_rows(&rows, 4, 2, 19, &mut out), (2, 1));
        assert_eq!(out, [0, 1, 2, 3, 8, 9, 10, 11]);
        // An odd width leaves its last pixel out; nothing at all is an empty copy.
        assert_eq!(halved_rows(&rows, 3, 2, 19, &mut out), (1, 1));
        assert_eq!(out, [0, 1, 2, 3]);
        assert_eq!(halved_rows(&rows, 1, 1, 19, &mut out), (0, 0));
        assert!(out.is_empty());
    }

    /// Each turn and mirroring a file can ask for, by its transform as the system reads it, with the
    /// four corners the system's own still of such a file shows (looked at on a Mac).
    #[test]
    fn a_turned_files_corners_are_where_the_system_shows_them() {
        let corners = |turn: Option<Turn>| {
            // Red and green over blue and yellow, wider than high and wider than a block, with padding.
            let (width, height, row) = (80, 42, 80 * 4 + 12);
            let mut filed = vec![b'x'; row * height];
            for (y, line) in filed.chunks_exact_mut(row).enumerate() {
                for (x, pixel) in line.as_chunks_mut::<4>().0[..width].iter_mut().enumerate() {
                    let corner = usize::from(y >= height / 2) * 2 + usize::from(x >= width / 2);
                    *pixel = [b"RGBY"[corner], x as u8, y as u8, 0];
                }
            }
            let Some(turn) = turn else { return "RGBY".to_owned() };
            let mut out = vec![7; 5];
            let (w, h) = turned_rows(&filed, (width, height), row, turn, &mut out);
            assert_eq!((w, h), if turn.swapped { (42, 80) } else { (80, 42) });
            assert_eq!(out.len(), w * h * 4);
            // Every pixel of the file is there once.
            let mut all: Vec<[u8; 2]> = out.as_chunks::<4>().0.iter().map(|pixel| [pixel[2], pixel[1]]).collect();
            all.sort_unstable();
            all.dedup();
            assert_eq!(all.len(), w * h);
            [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].map(|(x, y)| out[(y * w + x) * 4] as char).iter().collect()
        };
        for (what, [a, b, c, d], shown) in [
            ("as filed", [1.0, 0.0, 0.0, 1.0], "RGBY"),
            ("90", [0.0, -1.0, 1.0, 0.0], "GYRB"),
            ("-90", [0.0, 1.0, -1.0, 0.0], "BRYG"),
            ("180", [-1.0, 0.0, 0.0, -1.0], "YBGR"),
            ("mirrored", [-1.0, 0.0, 0.0, 1.0], "GRYB"),
            ("upside down, mirrored", [1.0, 0.0, 0.0, -1.0], "BYRG"),
            ("90, mirrored", [0.0, -1.0, -1.0, 0.0], "YGBR"),
            ("-90, mirrored", [0.0, 1.0, 1.0, 0.0], "RBGY"),
        ] {
            assert_eq!(corners(Turn::of(a, b, c, d)), shown, "{what}");
            // The same to twice the size, and a hair off the angle, as a file rounds it.
            assert_eq!(Turn::of(a * 2.0, b * 2.0, c * 2.0, d * 2.0), Turn::of(a, b, c, d), "{what}");
            assert_eq!(Turn::of(a + 1e-5, b + 1e-5, c - 1e-5, d - 1e-5), Turn::of(a, b, c, d), "{what}");
        }
        // A slant, and a transform of nothing or of no numbers, are left as they are.
        let half = std::f64::consts::FRAC_1_SQRT_2;
        assert_eq!(Turn::of(half, half, -half, half), None);
        assert_eq!(Turn::of(0.0, 0.0, 0.0, 0.0), None);
        assert_eq!(Turn::of(f64::NAN, 0.0, 0.0, f64::NAN), None);
        let on_its_side = Turn::of(0.0, 1.0, -1.0, 0.0).expect("a turn");
        assert_eq!(turned_rows(&[], (0, 0), 0, on_its_side, &mut vec![1, 2]), (0, 0));
    }

    #[test]
    fn a_lent_picture_is_opaque_only_when_every_fourth_byte_is_full() {
        // Three pixels a row, two rows, two bytes of padding (which aren't pixels) after each.
        let rows = [1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 0, 0, 1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 0, 0];
        fn lend(bytes: &[u8]) -> Lent<'_> {
            Lent { width: 3, height: 2, bytes_per_row: 14, bytes, order: PixelOrder::Bgra, opaque: true }
        }
        assert!(lend(&rows).fourth_bytes_full());
        // The last row may stop where its pixels do.
        assert!(lend(&rows[..26]).fourth_bytes_full());
        for at in [3, 11, 17, 25] {
            let mut clear = rows;
            clear[at] = 254;
            assert!(!lend(&clear).fourth_bytes_full(), "a fourth byte of 254 at {at}");
        }
        // Colours of 255 don't stand in for a fourth byte, and too few rows are not opaque.
        let mut bright = [255u8; 28];
        bright[7] = 0;
        assert!(!lend(&bright).fourth_bytes_full());
        assert!(!lend(&rows[..20]).fourth_bytes_full());
    }

    #[test]
    fn a_web_page_lends_its_picture_once_with_its_own_alpha() {
        let page = web::WebFrames::default();
        page.put(Frame { width: 1, height: 2, rgba: vec![1, 2, 3, 4, 5, 6, 7, 8] });
        let frames = Frames::Web(page);
        let seen = frames.next_with(|lending| {
            let lent = lending.rows().expect("a web page lends rows");
            (lent.width, lent.height, lent.bytes_per_row, lent.bytes.to_vec(), lent.order, lent.opaque)
        });
        assert_eq!(seen, Some((1, 2, 4, vec![1, 2, 3, 4, 5, 6, 7, 8], PixelOrder::Rgba, false)));
        assert!(frames.next_with(|_| ()).is_none(), "the same picture is not lent twice");
    }

    #[test]
    fn a_black_opening_counts_as_dark_and_a_scene_does_not() {
        let black = Frame { width: 4, height: 4, rgba: [0, 0, 0, 255].repeat(16) };
        let scene = Frame { width: 4, height: 4, rgba: [90, 120, 60, 255].repeat(16) };
        assert!(dark(&black) && !dark(&scene));
    }

    #[test]
    fn premultiplied_colours_come_back_straight() {
        let mut pixels = [128, 64, 0, 128, 10, 20, 30, 255, 9, 9, 9, 0];
        unpremultiply(&mut pixels);
        assert_eq!(pixels, [255, 128, 0, 128, 10, 20, 30, 255, 9, 9, 9, 0]);
    }

    #[test]
    fn bgra_rows_become_rgba_and_wide_pictures_are_halved() {
        // Two pixels a row, two rows, with two bytes of padding at the end of each row.
        let rows = [1, 2, 3, 0, 4, 5, 6, 0, 99, 99, 7, 8, 9, 0, 10, 11, 12, 0, 99, 99];
        let frame = bgra_rows_to_rgba(&rows, 2, 2, 10, 1920);
        assert_eq!((frame.width, frame.height), (2, 2));
        assert_eq!(frame.rgba, [3, 2, 1, 255, 6, 5, 4, 255, 9, 8, 7, 255, 12, 11, 10, 255]);
        let halved = bgra_rows_to_rgba(&rows, 2, 2, 10, 1);
        assert_eq!((halved.width, halved.height, halved.rgba), (1, 1, vec![3, 2, 1, 255]));
    }
}
