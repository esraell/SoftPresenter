//! AVFoundation and ImageIO.

mod cover;
mod drag;
mod gpu;
mod measure;
mod output;
mod tap;

/// How the output macOS sends sound to stands ([`crate::OutputLevel`]).
pub fn output_level() -> Option<crate::OutputLevel> {
    output::level()
}

pub use cover::{DisplayWatch, cover_display, terminate_app};
pub use drag::{DragOffer, drag_offer};
pub use gpu::{GpuImport, GpuNext};
pub use measure::{decode_speed, ffmpeg_plays_its_sound, sound_plays};

use std::cell::RefCell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{AllocAnyThread, MainThreadMarker};
use objc2_av_foundation::{
    AVAsset, AVAssetImageGenerator, AVAssetImageGeneratorApertureModeProductionAperture,
    AVMediaCharacteristicContainsAlphaChannel, AVMediaTypeAudio, AVMediaTypeVideo, AVPlayer, AVPlayerActionAtItemEnd,
    AVPlayerItem, AVPlayerItemStatus, AVPlayerItemVideoOutput, AVURLAsset,
};
use objc2_core_foundation::{CFBoolean, CFDictionary, CFString, CFURL, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGBitmapContextCreate, CGColorSpace, CGContext, CGImage, CGImageAlphaInfo, CGImageByteOrderInfo, CGPDFBox,
    CGPDFDocument, CGPDFPage, kCGColorSpaceSRGB,
};
use objc2_core_media::{
    CMFormatDescription, CMTime, CMVideoFormatDescriptionGetDimensions,
    CMVideoFormatDescriptionGetPresentationDimensions, kCMFormatDescriptionExtension_ContainsAlphaChannel, kCMTimeZero,
};
use objc2_core_video::{
    CVGetCurrentHostTime, CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetHeight, CVPixelBufferGetPixelFormatType, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVPixelBufferHeightKey,
    kCVPixelBufferIOSurfacePropertiesKey, kCVPixelBufferMetalCompatibilityKey, kCVPixelBufferPixelFormatTypeKey,
    kCVPixelBufferWidthKey, kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString, NSURL};
use objc2_image_io::{
    CGImageSource, kCGImagePropertyDepth, kCGImagePropertyOrientation, kCGImagePropertyPixelHeight,
    kCGImagePropertyPixelWidth, kCGImageSourceCreateThumbnailFromImageAlways,
    kCGImageSourceCreateThumbnailWithTransform, kCGImageSourceThumbnailMaxPixelSize,
};

use crate::gate::Gate;
use crate::{Frame, Lent, PixelOrder, Turn};

/// Video pictures wider than this are copied at half size.
const MAX_VIDEO_WIDTH: usize = 2048;

fn shown_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

fn file_url(path: &Path) -> Result<Retained<NSURL>, String> {
    #[cfg(test)]
    tests::leave_one_in_the_pool();
    Ok(NSURL::fileURLWithPath(&NSString::from_str(file_text(path)?)))
}

/// The file's path as text, once it is known the file is there: the error is a sentence for
/// the operator.
fn file_text(path: &Path) -> Result<&str, String> {
    if !path.exists() {
        return Err(format!("{} could not be found.", shown_name(path)));
    }
    path.to_str().ok_or_else(|| format!("{}: the file's name can't be read.", shown_name(path)))
}

/// A Core Foundation string as the Foundation string it is the same object as.
fn ns_key(key: &CFString) -> &NSString {
    // SAFETY: CFString and NSString are toll-free bridged: the same object, usable as either.
    unsafe { &*std::ptr::from_ref(key).cast::<NSString>() }
}

fn seconds(time: CMTime) -> Option<f64> {
    // SAFETY: CMTimeGetSeconds only reads the value it is given.
    let seconds = unsafe { time.seconds() };
    seconds.is_finite().then_some(seconds)
}

fn at_seconds(seconds: f64) -> CMTime {
    // SAFETY: CMTimeMakeWithSeconds only builds a value.
    unsafe { CMTime::with_seconds(seconds, 600) }
}

/// The size to ask the system's decoder for, where its pictures as they are stored won't do: when its
/// pixels aren't square, as the decoder leaves them so, and when it is wider than [`MAX_VIDEO_WIDTH`]
/// (see [`crate::asked_size`]). `None` for any other video, or one whose size can't be read (pictures
/// too wide are then halved as they are taken).
fn smaller_size(asset: &AVAsset) -> Option<(u32, u32)> {
    let filed = Filed::read(asset)?;
    crate::asked_size(filed.stored, filed.square, MAX_VIDEO_WIDTH as f64)
}

/// How a file's pictures are to be turned, and the size they are shown in, so turned (its natural size
/// has their pixels square already). The one place the file's turn is read: what is shown, and what is
/// said of its size, come from here. Reads the file's header, as [`smaller_size`] does, and only on
/// that thread.
fn turn_and_size(asset: &AVAsset) -> Option<(Option<Turn>, (u32, u32))> {
    // SAFETY: reads a static the framework defines.
    let video = unsafe { AVMediaTypeVideo }?;
    #[allow(deprecated)]
    // SAFETY: plain getters on live objects.
    let track = unsafe { asset.tracksWithMediaType(video).firstObject() }?;
    // SAFETY: plain getters on a live object.
    let (size, turn) = unsafe { (track.naturalSize(), track.preferredTransform()) };
    let turn = Turn::of(turn.a, turn.b, turn.c, turn.d);
    let size = (size.width.abs().round() as u32, size.height.abs().round() as u32);
    Some((turn, turn.map_or(size, |turn| turn.size(size))))
}

/// The width and height of a file's pictures, and whether they are H.264. Reads the file's header,
/// as [`smaller_size`] does, and only on that thread.
fn coded(asset: &AVAsset) -> Option<(u32, u32, bool)> {
    let Filed { natural, h264, .. } = Filed::read(asset)?;
    Some((natural.width.abs() as u32, natural.height.abs() as u32, h264))
}

/// What a file says of its pictures.
struct Filed {
    /// The size the system gives the track.
    natural: CGSize,
    /// The size its pictures are stored in, and the size the whole of them has with its pixels made
    /// square: neither turned as the file says, nor cut to the clean part of the picture that some files
    /// name. (The system's scaler, unless told otherwise, stretches the whole picture to the size asked
    /// for, so asking for the clean part's size would squeeze the edges into it.)
    stored: (f64, f64),
    square: (f64, f64),
    h264: bool,
}

impl Filed {
    /// Reads the file's header, and can wait on the system for as long as it likes: only on the thread
    /// that opens the video (see [`Opening`]) or checks it, never the main one.
    fn read(asset: &AVAsset) -> Option<Filed> {
        // SAFETY: reads a static the framework defines.
        let video = unsafe { AVMediaTypeVideo }?;
        // (The newer call that replaces this one answers later, on another thread.)
        #[allow(deprecated)]
        // SAFETY: plain getters on live objects.
        let track = unsafe { asset.tracksWithMediaType(video).firstObject() }?;
        // SAFETY: plain getters on a live object.
        let (natural, descriptions) = unsafe { (track.naturalSize(), track.formatDescriptions()) };
        let description = descriptions.firstObject()?;
        // SAFETY: every element of a track's format descriptions is a CMFormatDescription, a Core
        // Foundation object that is also an Objective-C one, and a video track's is a video's; it is
        // only read, and kept alive here.
        let (codec, stored, square) = unsafe {
            let description = &*Retained::as_ptr(&description).cast::<CMFormatDescription>();
            (
                description.media_sub_type(),
                CMVideoFormatDescriptionGetDimensions(description),
                CMVideoFormatDescriptionGetPresentationDimensions(description, true, false),
            )
        };
        Some(Filed {
            natural,
            stored: (stored.width.into(), stored.height.into()),
            square: (square.width, square.height),
            h264: [*b"avc1", *b"avc3"].map(u32::from_be_bytes).contains(&codec),
        })
    }
}

/// The size a file's pictures are stored in, before they are turned (see [`coded`]). It reads the file, and
/// may wait on the system: never on the main thread.
pub fn stored_size(path: &Path) -> Option<(u32, u32)> {
    objc2::rc::autoreleasepool(|_| {
        let url = file_url(path).ok()?;
        // SAFETY: a valid file URL and no options; an asset may be made and read on any thread.
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        coded(&asset).map(|(width, height, _)| (width, height))
    })
}

/// How many pictures a file has in these stretches of the video, after the start of each and up to its
/// end, leaving out those nearer to the one before than the eye needs ([`crate::pace::SMOOTH_APART`]).
/// `None` when the system can't say. It reads the file, and may wait on the system: never on the main
/// thread.
pub fn pictures_in(path: &Path, runs: &[(f64, f64, u64)]) -> Option<u64> {
    objc2::rc::autoreleasepool(|_| {
        let url = file_url(path).ok()?;
        // SAFETY: a valid file URL and no options; an asset may be made and read on any thread.
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        runs.iter().map(|&(from, to, _)| pictures_between(&asset, from, to)).sum()
    })
}

fn pictures_between(asset: &AVAsset, from: f64, to: f64) -> Option<u64> {
    // Times this near are the same picture's, rounded.
    const SAME: f64 = 0.002;
    // SAFETY: reads a static the framework defines.
    let video = unsafe { AVMediaTypeVideo }?;
    #[allow(deprecated)]
    // SAFETY: plain getters on live objects, and a cursor of this call's own that is moved along them.
    unsafe {
        let track = asset.tracksWithMediaType(video).firstObject()?;
        if !track.canProvideSampleCursors() {
            return None;
        }
        // In a file cut without being saved anew, the pictures' own times aren't the video's.
        let own = |at: f64| seconds(track.samplePresentationTimeForTrackTime(at_seconds(at)));
        let (from, to) = (own(from)?, own(to)?);
        let cursor = track.makeSampleCursorWithPresentationTimeStamp(at_seconds(from))?;
        let (mut count, mut last) = (0, from);
        loop {
            let at = seconds(cursor.presentationTimeStamp())?;
            if at > to + SAME {
                break;
            }
            if at - last >= crate::pace::SMOOTH_APART {
                (count, last) = (count + 1, at);
            }
            if cursor.stepInPresentationOrderByCount(1) != 1 {
                break;
            }
        }
        Some(count)
    }
}

/// The four-character codes of the video formats that carry a picture's clear parts: ProRes
/// 4444 (with and without extra quality), Animation and PNG in a movie.
const ALPHA_CODECS: [u32; 4] = [
    u32::from_be_bytes(*b"ap4h"),
    u32::from_be_bytes(*b"ap4x"),
    u32::from_be_bytes(*b"rle "),
    u32::from_be_bytes(*b"png "),
];

/// Whether a video's pictures may have clear parts, from what its format says and not from its
/// pixels: the format says so itself (HEVC with alpha, ProRes 4444 and others set a flag), or is
/// one of the few that always can ([`ALPHA_CODECS`]). A video whose format can't be read is
/// taken to, so that it keeps the way such videos are drawn.
fn may_carry_alpha(formats: &[(u32, bool)]) -> bool {
    formats.is_empty() || formats.iter().any(|(codec, flagged)| *flagged || ALPHA_CODECS.contains(codec))
}

/// The first video track's pictures a second, as the file says (its nominal rate); 0 when it
/// doesn't say.
fn nominal_fps(asset: &AVAsset) -> f64 {
    // SAFETY: reads a static the framework defines.
    let Some(video) = (unsafe { AVMediaTypeVideo }) else { return 0.0 };
    // The same synchronous reading of the header as `smaller_size`.
    #[allow(deprecated)]
    // SAFETY: plain getters on live objects.
    unsafe {
        asset.tracksWithMediaType(video).firstObject().map_or(0.0, |track| f64::from(track.nominalFrameRate()))
    }
}

/// Whether the system can play the file's pictures: its own answer for the first video track (an
/// AV1 video on a Mac without a decoder for it, VP9 in an MP4, DNxHD in a MOV…), never a list of
/// formats, as it differs from one Mac to the next. `None` with no video track.
///
/// It has to be asked: of such a file the player says that it is ready and reports no failure, its
/// clock runs, and no picture ever comes (or, H.264 in 10 bits on an Intel Mac, broken ones do).
///
/// What is asked is whether the track is decodable. The system's other answer, playable, is no as
/// well for one it decodes and expects to be slow with (HEVC in 4K on a Mac whose graphics chip doesn't
/// decode it), and FFmpeg is slower still with that: on a Mac mini of 2014 its pictures fell twelve
/// seconds and more behind the sound in a minute, while the system's player showed 95 in 100 of them.
/// How fast it decodes is measured apart ([`decode_speed`]).
fn pictures_play(asset: &AVAsset) -> Option<bool> {
    // SAFETY: reads a static the framework defines.
    let video = unsafe { AVMediaTypeVideo }?;
    // The same synchronous reading of the header as `smaller_size`.
    #[allow(deprecated)]
    // SAFETY: plain getters on live objects.
    unsafe {
        asset.tracksWithMediaType(video).firstObject().map(|track| track.isDecodable())
    }
}

/// The system's own answer to whether it can play a video's pictures (see [`pictures_play`]). It
/// reads the file, and may wait on the system: never on the main thread.
pub fn plays(path: &Path) -> Option<bool> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(file_text(path).ok()?));
    objc2::rc::autoreleasepool(|_| {
        // SAFETY: a valid file URL and no options; an asset may be made and read on any thread.
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        pictures_play(&asset)
    })
}

/// Whether the file has a sound track: the same synchronous reading of the header as
/// `smaller_size`.
fn has_sound(asset: &AVAsset) -> bool {
    // SAFETY: reads a static the framework defines.
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else { return false };
    #[allow(deprecated)]
    // SAFETY: plain getters on live objects.
    unsafe {
        asset.tracksWithMediaType(audio).count() > 0
    }
}

/// Whether the system would play the video without its sound though FFmpeg can play it: its sound
/// tracks that are on are ones the system can't decode (Vorbis in a MOV), or it doesn't even list any
/// (MP3 or Vorbis in an MP4), which only the file itself says ([`names_sound`]). One it can play is
/// enough. FFmpeg is asked for the first of the sound, for such a file alone.
fn loses_sound(asset: &AVAsset, path: &Path) -> bool {
    // SAFETY: reads a static the framework defines.
    let Some(audio) = (unsafe { AVMediaTypeAudio }) else { return false };
    #[allow(deprecated)]
    // SAFETY: plain getters on live objects.
    let listed: Vec<(bool, bool)> = unsafe {
        asset.tracksWithMediaType(audio).iter().map(|track| (track.isEnabled(), track.isPlayable())).collect()
    };
    let lost = if listed.is_empty() {
        names_sound(path)
    } else {
        // With none on, the system's player is left be: the file asks for silence.
        listed.iter().any(|(on, _)| *on) && !listed.iter().any(|(on, plays)| *on && *plays)
    };
    lost && crate::ffmpeg::sound_decodes(path)
}

/// Whether an MP4 or MOV says that it has a sound track: the boxes of its contents are walked to each
/// track's handler (`moov`, `trak`, `mdia`, `hdlr`), whose kind is `soun` for sound. Only the boxes'
/// heads are read.
fn names_sound(path: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    fn walk(file: &mut std::fs::File, mut at: u64, end: u64, inside: &[&[u8; 4]]) -> std::io::Result<bool> {
        while at + 8 <= end {
            file.seek(SeekFrom::Start(at))?;
            let mut head = [0; 8];
            file.read_exact(&mut head)?;
            let (mut size, mut begins) = (u64::from(u32::from_be_bytes([head[0], head[1], head[2], head[3]])), 8);
            if size == 1 {
                let mut long = [0; 8];
                file.read_exact(&mut long)?;
                (size, begins) = (u64::from_be_bytes(long), 16);
            } else if size == 0 {
                size = end - at;
            }
            if size < begins || size > end - at {
                return Ok(false);
            }
            if head[4..] == inside[0][..] {
                if inside.len() > 1 {
                    if walk(file, at + begins, at + size, &inside[1..])? {
                        return Ok(true);
                    }
                } else if size >= begins + 12 {
                    // The version and flags, the component's type, then the kind.
                    let mut handler = [0; 12];
                    file.seek(SeekFrom::Start(at + begins))?;
                    file.read_exact(&mut handler)?;
                    if &handler[8..] == b"soun" {
                        return Ok(true);
                    }
                }
            }
            at += size;
        }
        Ok(false)
    }
    let read = || {
        let mut file = std::fs::File::open(path)?;
        let end = file.metadata()?.len();
        walk(&mut file, 0, end, &[b"moov", b"trak", b"mdia", b"hdlr"])
    };
    read().unwrap_or(false)
}

/// Whether the first video track's format says its pictures may have clear parts (see
/// [`may_carry_alpha`]).
fn track_may_carry_alpha(asset: &AVAsset) -> bool {
    // SAFETY: reads a static the framework defines.
    let Some(video) = (unsafe { AVMediaTypeVideo }) else { return true };
    // The same synchronous reading of the header as `smaller_size`.
    #[allow(deprecated)]
    // SAFETY: plain getters on live objects.
    let Some(track) = (unsafe { asset.tracksWithMediaType(video).firstObject() }) else { return true };
    // SAFETY: a plain getter on a live object, and a static the framework defines.
    if unsafe { AVMediaCharacteristicContainsAlphaChannel.is_some_and(|alpha| track.hasMediaCharacteristic(alpha)) } {
        return true;
    }
    // SAFETY: a plain getter on a live object.
    let descriptions = unsafe { track.formatDescriptions() };
    let formats: Vec<(u32, bool)> = descriptions
        .iter()
        .map(|description| {
            // SAFETY: every element of a track's format descriptions is a CMFormatDescription, a
            // Core Foundation object that is also an Objective-C one, so the pointer is to one;
            // it is only read, and `descriptions` keeps it alive.
            let description = unsafe { &*Retained::as_ptr(&description).cast::<CMFormatDescription>() };
            // SAFETY: plain getters on a live description; the flag's key is a static the
            // framework defines.
            let (codec, flag) = unsafe {
                (
                    description.media_sub_type(),
                    description
                        .extension(kCMFormatDescriptionExtension_ContainsAlphaChannel)
                        .is_some_and(|flag| flag.downcast_ref::<CFBoolean>().is_none_or(CFBoolean::as_bool)),
                )
            };
            (codec, flag)
        })
        .collect();
    may_carry_alpha(&formats)
}

/// A video's file, read on a thread of its own for the system's player (see [`Opening`]).
pub struct Loaded {
    /// The file, its tracks loaded: nothing made from it waits on the file any more.
    asset: Retained<AVURLAsset>,
    /// The size to ask the decoder for (see [`smaller_size`]).
    pub smaller: Option<(u32, u32)>,
    /// Whether its pictures may go to the GPU as they are (see [`track_may_carry_alpha`]).
    zero_copy: bool,
    fps: f64,
    /// Its pictures' size, and whether they are H.264 (see [`coded`]).
    coded: Option<(u32, u32, bool)>,
    /// How its pictures are turned as they are taken, and their size then (see [`turn_and_size`]).
    turn: Option<Turn>,
    pub shown_size: Option<(u32, u32)>,
    /// Its length, once read from the file here, so the main thread never asks the player.
    length: Option<f64>,
    /// Whether it has a sound track (see [`output`]).
    has_sound: bool,
    /// Whether the system can play its pictures (see [`pictures_play`]).
    pictures: Option<bool>,
    /// Whether it would play without its sound, which FFmpeg can play (see [`loses_sound`]).
    loses_sound: bool,
    /// Its file's name, for the log.
    name: String,
    /// How long reading it took.
    pub took: Duration,
}

impl Loaded {
    /// Reads a video's file (its path as text), on whatever thread this is: it may wait as long
    /// as the system makes it.
    fn read(text: &str, began: Instant) -> Loaded {
        let url = NSURL::fileURLWithPath(&NSString::from_str(text));
        // SAFETY: a valid file URL and no options; an asset may be made and read on any thread.
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        // Reading the size loads the file's tracks, every one (the sound's too).
        let smaller = smaller_size(&asset);
        let zero_copy = !track_may_carry_alpha(&asset);
        let fps = nominal_fps(&asset);
        let has_sound = has_sound(&asset);
        // Testing aid: SOFTPRESENTER_SYSTEM_SAYS_PLAYS=1 takes the system's player to say of every
        // video that it can play it.
        let says_so = crate::testing_aid("SOFTPRESENTER_SYSTEM_SAYS_PLAYS").is_some();
        let pictures = pictures_play(&asset).map(|plays| (plays || says_so) && !crate::ffmpeg::no_av1_aid());
        let loses_sound = pictures == Some(true) && loses_sound(&asset, Path::new(text));
        // SAFETY: a plain getter on a live asset, whose header has been read just above.
        let length = seconds(unsafe { asset.duration() }).filter(|seconds| *seconds > 0.0);
        let name = shown_name(Path::new(text));
        let coded = coded(&asset);
        let (turn, shown_size) = turn_and_size(&asset).map_or((None, None), |(turn, size)| (turn, Some(size)));
        let took = began.elapsed();
        Loaded {
            asset,
            smaller,
            zero_copy,
            fps,
            coded,
            turn,
            shown_size,
            length,
            has_sound,
            pictures,
            loses_sound,
            name,
            took,
        }
    }

    /// What the system can't play of it, for FFmpeg to play the file: its pictures, or its sound.
    pub fn cant_play(&self) -> Option<&'static str> {
        if self.pictures == Some(false) {
            Some("can't play its pictures on this computer")
        } else {
            self.loses_sound.then_some("can't play its sound on this computer")
        }
    }

    /// Whether the file has sound: then its player is made only once the sound's output is seen
    /// running (see [`OutputWait`]).
    pub fn has_sound(&self) -> bool {
        self.has_sound
    }

    /// A file's reading, done here, for a test to hand to an [`Opening::stand_in`] (late).
    #[cfg(test)]
    pub fn read_now(path: &Path) -> Loaded {
        Loaded::read(path.to_str().expect("a test file's path is text"), Instant::now())
    }
}

/// The files being read for the system's player now, each on a thread of its own: a number for
/// each, and when it began.
static READING: Mutex<Vec<(u64, Instant)>> = Mutex::new(Vec::new());

/// The number the next file read is known by in [`READING`].
static READ_NUMBER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// With this many files still being read after [`HELD`], the system is holding them (a question
/// nobody has answered, say): another video goes to FFmpeg rather than leave yet another thread
/// waiting (a media playlist would open one each time round). Files that began less than that
/// ago don't count: a slide with several videos opens them all at once.
const MOST_READING: usize = 4;

/// How long a file's reading takes before it counts as held by the system: reading one takes a
/// few milliseconds.
const HELD: Duration = Duration::from_secs(1);

fn reading() -> std::sync::MutexGuard<'static, Vec<(u64, Instant)>> {
    READING.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A video the system's player is opening. Reading the file's tracks is the one part of opening
/// that waits on the system, and the system has been seen to make it wait for minutes (a Mac at
/// start-up, its window held 3 minutes and more): so it is done on a thread of its own, and the
/// player is made on the main thread from what it read ([`Player::finish`]), which waits for
/// nothing. A thread whose answer is no longer wanted hands it to no one, and the asset is let
/// go there.
pub struct Opening {
    answer: std::sync::mpsc::Receiver<Loaded>,
}

impl Opening {
    /// Starts reading a video's file. A file that isn't there is refused at once (the error is a
    /// sentence for the operator); anything else is known from [`Opening::answer`].
    pub fn start(path: &Path) -> Result<Opening, String> {
        let text = file_text(path)?.to_owned();
        // Testing aid: SOFTPRESENTER_VIDEO_OPEN_SLOW holds this video back, as for FFmpeg.
        let slow = crate::ffmpeg::slow_open(path);
        let (tell, answer) = std::sync::mpsc::channel();
        let number = READ_NUMBER.fetch_add(1, Ordering::Relaxed);
        reading().push((number, Instant::now()));
        let done = move || reading().retain(|(read, _)| *read != number);
        std::thread::Builder::new()
            .name("video open".to_owned())
            .spawn(move || {
                let began = Instant::now();
                std::thread::sleep(slow);
                // Whatever the system hands back to be let go later is let go here.
                let loaded = objc2::rc::autoreleasepool(|_| Loaded::read(&text, began));
                done();
                // No one waits any more (the player gave up on it, or was let go): it goes.
                let _ = tell.send(loaded);
            })
            .map_err(|e| {
                done();
                format!("The video could not be opened: {e}")
            })?;
        Ok(Opening { answer })
    }

    /// Whether so many files have been read for longer than [`HELD`] (see [`MOST_READING`])
    /// that another video should go to FFmpeg instead.
    pub fn too_many_waiting() -> bool {
        reading().iter().filter(|(_, began)| began.elapsed() >= HELD).count() >= MOST_READING
    }

    /// A stand-in for a test: the opening answers only what is sent to it, as a system that
    /// keeps a file's reading waiting answers only when it lets go.
    #[cfg(test)]
    pub fn stand_in() -> (Opening, std::sync::mpsc::Sender<Loaded>) {
        let (tell, answer) = std::sync::mpsc::channel();
        (Opening { answer }, tell)
    }

    /// What reading the file found, once it is done: `Ok(None)` until then, and `Err` if the
    /// thread reading it ended with no answer.
    pub fn answer(&self) -> Result<Option<Loaded>, ()> {
        match self.answer.try_recv() {
            Ok(loaded) => Ok(Some(loaded)),
            Err(std::sync::mpsc::TryRecvError::Empty) => Ok(None),
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err(()),
        }
    }
}

/// A video playing, with its sound. It lives on the main thread, and nothing it does there
/// waits on the sound's output: where the video is comes from its video output (as its
/// pictures' times do), its length from the file, read on the thread that opened it, and
/// whether it plays from what it was asked. A video with sound is made only once the output is
/// seen running, and told to play again after a pause only then too (see [`OutputWait`]).
pub struct Player {
    player: Retained<AVPlayer>,
    item: Retained<AVPlayerItem>,
    output: Retained<AVPlayerItemVideoOutput>,
    halved: Arc<Mutex<Vec<u8>>>,
    /// See [`turn_and_size`]; and room for a turned copy, used again for each.
    turn: Option<Turn>,
    turned: Arc<Mutex<Vec<u8>>>,
    /// Whether pictures may go to the GPU as they are (see [`Frames::next_texture`]): not for a
    /// video whose format may carry clear parts.
    zero_copy: Arc<AtomicBool>,
    /// A picture taken for the GPU that couldn't be made a texture, kept for the next copy.
    parked: Arc<Mutex<Option<Parked>>>,
    /// Set as the first picture is taken from the output, by whichever thread takes it.
    given: Arc<AtomicBool>,
    /// While none has been: how long it has played so. `None` with no pictures in the file, and once
    /// one has come.
    no_picture: Option<crate::gate::NoPicture>,
    /// Whether it stands still though it should play (see [`Player::notice_standing`]).
    notice: crate::stand::Notice,
    /// The clock its sound is heard by, taken once the video has run: it is asked, while the video
    /// stands, on a thread that may be kept waiting.
    heard_by: Option<Arc<tap::Clock>>,
    /// It played for the limit with no picture (see [`Player::gave_none`]).
    gave_none: Option<Duration>,
    /// Its pictures a second, and how they reach the screens (see [`crate::pace`]).
    fps: f64,
    pace: Arc<crate::pace::Pace>,
    /// Its pictures' size, and whether they are H.264.
    coded: Option<(u32, u32, bool)>,
    /// See [`turn_and_size`].
    shown_size: Option<(u32, u32)>,
    looping: bool,
    range: Arc<Mutex<crate::PlaybackRange>>,
    /// Its sound, tapped for the screens that send sound, when there are any (see `tap`).
    sound: Option<tap::Tapped>,
    /// A seek the video output may not show yet (see [`place`]).
    seeking: Option<Seeking>,
    /// Its length, read with the file.
    length: Option<f64>,
    /// What it was asked to do, what the player was told, and when its sound last ran: whether
    /// it waits for the sound's output when asked to play.
    gate: Gate,
    /// Waiting for the sound's output to be seen running before the player is told to play.
    waiting: Option<OutputWait>,
    /// Its file's name, for the log.
    name: String,
    /// Lines for the log (see [`Player::take_note`]).
    notes: Vec<String>,
}

/// A seek asked for: to where, and when.
#[derive(Clone, Copy, Debug)]
struct Seeking {
    to: f64,
    at: Instant,
}

/// How near a seek's time the video output must read for the seek to have reached it.
const SEEK_NEAR: f64 = 0.05;

/// A seek the video output still doesn't show after this long is taken to have gone where it
/// says (a time past the end, say, which the player cuts to the end).
const SEEK_LANDS_WITHIN: Duration = Duration::from_secs(2);

/// Why the system can't play an item, once it has tried and failed.
fn failure(item: &AVPlayerItem) -> Option<String> {
    // SAFETY: plain getters on a live object.
    unsafe {
        (item.status() == AVPlayerItemStatus::Failed).then(|| {
            item.error().map_or_else(
                || "The video could not be played.".to_owned(),
                |error| format!("The video could not be played: {}", error.localizedDescription()),
            )
        })
    }
}

/// Where a video is, from what its video output reads (`clock`), with a seek asked for that may
/// not have reached it yet: the seek's time until it reads near it (or as far past it
/// as the video can have played since), for at most [`SEEK_LANDS_WITHIN`]. So the time is never
/// the old one just after a seek, which at the end of a looping video would send it round
/// again and again.
fn place(clock: f64, seeking: Option<Seeking>, now: Instant) -> f64 {
    let Some(Seeking { to, at }) = seeking else { return clock };
    let since = now.saturating_duration_since(at);
    let reached = clock >= to - SEEK_NEAR && clock <= to + since.as_secs_f64() + SEEK_NEAR;
    if reached || since >= SEEK_LANDS_WITHIN { clock } else { to }
}

/// The output macOS sends sound to now, by the system's number for it; `None` when there is none.
pub(crate) fn default_sound_output() -> Option<u32> {
    output::default_output().ok()
}

/// A video with sound (or an audio track) that has waited this long for its output says so in
/// the log.
const SAY_WAITING_AFTER: Duration = Duration::from_secs(2);

/// A video with sound waiting for the sound's output to be seen running before its player is
/// made, or told to play (see [`output`]): the system's player, asked to play sound that the
/// output can't take (a display asleep, a TV switched off), holds its locks for 25 s while it
/// waits for the output, and the window's thread with them. An audio track waits the same way
/// before the output is opened for it (`crate::sound::OutputWait`).
pub struct OutputWait {
    wait: output::Wait,
    said: bool,
    /// What waits has pictures (a video), or is sound alone (an audio track): for the log.
    pictures: bool,
}

impl OutputWait {
    pub fn begin() -> OutputWait {
        OutputWait { wait: output::Wait::begin(), said: false, pictures: true }
    }

    /// Begins to wait for an audio track: sound with no pictures.
    pub fn begin_sound() -> OutputWait {
        OutputWait { pictures: false, ..OutputWait::begin() }
    }

    /// Whether the video (or track) named `name` may be made or played now: `None` once the
    /// output has been seen running (or that can't be found out), otherwise how soon to look
    /// again. And what to put in the log, once each: that it waits, after a moment, and when it
    /// stops.
    pub fn look(&mut self, name: &str) -> (Option<Duration>, Option<String>) {
        match self.wait.answer() {
            output::Answer::Waiting(waited) => {
                let note = (waited >= SAY_WAITING_AFTER && !self.said).then(|| {
                    self.said = true;
                    let output = output::Wait::output_name()
                        .map_or_else(|| "the sound's output".to_owned(), |name| format!("the sound's output ({name})"));
                    let then = if self.pictures {
                        "its pictures and its sound start together once it does"
                    } else {
                        "it plays once it does"
                    };
                    format!(
                        "{name} waits for {output}, which hasn't started after {:.0} s (a display asleep, or a TV \
                         switched off?): {then}",
                        waited.as_secs_f64()
                    )
                });
                // Looked at often at first, as the output starts in a few milliseconds; then
                // seldom, while it doesn't.
                (Some(Duration::from_millis(if waited < Duration::from_secs(1) { 5 } else { 100 })), note)
            }
            output::Answer::Running => (
                None,
                self.said.then(|| {
                    let with = if self.pictures { ", its pictures with its sound" } else { "" };
                    format!("the sound's output has started: {name} plays now{with}")
                }),
            ),
            output::Answer::CantTell(why) => {
                static SAID: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
                let first = !SAID[usize::from(self.pictures)].swap(true, Ordering::Relaxed);
                let what = if self.pictures { "videos with sound" } else { "audio tracks" };
                (
                    None,
                    first.then(|| {
                        format!(
                            "whether the sound's output runs couldn't be found out ({why}): {what} play at once, as \
                             before"
                        )
                    }),
                )
            }
        }
    }
}

/// Testing aid: SOFTPRESENTER_COUNT_PLAYERS=1 says in the log, as each of the system's players is
/// made, how many have been and how many of those are still in memory, this one with them. The
/// app lets go of a player as its video goes, but the player stays for as long as anything else
/// holds it, the system included.
fn count_players(made: &Retained<AVPlayer>) -> Option<String> {
    thread_local! {
        /// How many have been made, and those not yet seen gone. (Players live on the main thread.)
        static PLAYERS: RefCell<(usize, Vec<Weak<AVPlayer>>)> = const { RefCell::new((0, Vec::new())) };
    }
    crate::testing_aid("SOFTPRESENTER_COUNT_PLAYERS")?;
    let (count, living) = PLAYERS.with_borrow_mut(|(count, living)| {
        *count += 1;
        living.push(Weak::from_retained(made));
        living.retain(|player| player.load().is_some());
        (*count, living.len())
    });
    Some(format!("Testing aid: {count} of the system's players made, {living} in memory"))
}

/// A picture's time in the video, and when it was due on screen (see [`crate::pace`]).
type Due = Option<(f64, Instant)>;

/// A picture's pixel buffer set aside to be taken next (see [`Frames::next_texture`]), with its
/// time in the video and when it was due on screen.
struct Parked(Retained<CVPixelBuffer>, Due);

// SAFETY: a pixel buffer is a Core Foundation object, whose reference count may be changed from
// any thread, and this one is only put in and taken out of its place, under a lock.
unsafe impl Send for Parked {}

impl Player {
    /// Makes the player of a video whose file has been read ([`Opening`]), paused at its start.
    /// Must be called on the main thread; nothing in it waits on the file, which has been read.
    /// The error is a sentence for the operator.
    pub fn finish(loaded: Loaded, pace: Arc<crate::pace::Pace>) -> Result<Player, String> {
        let mtm = MainThreadMarker::new().ok_or("Videos can only be opened on the main thread.")?;
        let Loaded {
            asset, smaller, zero_copy, fps, coded, turn, shown_size, length, has_sound, pictures, name, ..
        } = loaded;
        // SAFETY: a live asset, its tracks loaded; the item is made on the main thread, as it
        // must be. Made from this asset (not the file's address, which would make another), so
        // what is read of its tracks below and by the sound's tap is there already.
        let item = unsafe { AVPlayerItem::playerItemWithAsset(&asset, mtm) };
        // Pictures come out as rows of BGRA pixels, the order the frames are copied in.
        let format = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
        // SAFETY: the key is a static string the framework defines.
        let key = ns_key(unsafe { kCVPixelBufferPixelFormatTypeKey });
        // A video wider than the screens need is asked for smaller, which the system's decoder
        // makes on the GPU as it decodes: far less work than taking pixels out of each full
        // picture afterwards, and a smoother picture. One whose pixels aren't square is asked for
        // with square ones: everything that shows a picture takes its shape from the size it has.
        let smaller = smaller.map(|(w, h)| (NSNumber::new_u32(w), NSNumber::new_u32(h)));
        let (mut keys, mut values) = (vec![key], vec![format.as_ref() as &AnyObject]);
        // Pictures in memory the GPU can read where it is (an IOSurface, which Metal can
        // use as a texture), so the screens needn't copy them; they can still be read by
        // the CPU, as before.
        let (metal, no_properties): (_, Retained<NSDictionary<NSString, AnyObject>>) =
            (NSNumber::new_bool(true), NSDictionary::new());
        // SAFETY: the keys are static strings the framework defines.
        keys.extend(unsafe {
            [ns_key(kCVPixelBufferMetalCompatibilityKey), ns_key(kCVPixelBufferIOSurfacePropertiesKey)]
        });
        values.extend([metal.as_ref() as &AnyObject, no_properties.as_ref()]);
        if let Some((width, height)) = &smaller {
            // SAFETY: the keys are static strings the framework defines.
            keys.extend(unsafe { [ns_key(kCVPixelBufferWidthKey), ns_key(kCVPixelBufferHeightKey)] });
            values.extend([width.as_ref() as &AnyObject, height.as_ref()]);
        }
        let attributes: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(&keys, &values);
        // SAFETY: the attributes are a dictionary of the keys and value types the output expects.
        let output = unsafe {
            AVPlayerItemVideoOutput::initWithPixelBufferAttributes(AVPlayerItemVideoOutput::alloc(), Some(&attributes))
        };
        // SAFETY: both objects are alive; an item takes any number of outputs.
        unsafe { item.addOutput(&output) };
        // Its sound is listened in on only while a screen sends sound: otherwise the item is
        // left exactly as it was before screens could.
        let sound = crate::sound::listened().then(|| tap::Tapped::attach(&item)).flatten();
        // SAFETY: made on the main thread with a live item.
        let player = unsafe { AVPlayer::playerWithPlayerItem(Some(&item), mtm) };
        let notes = count_players(&player).into_iter().collect();
        // At the end the player stays where it is, so it can be looped or left on its last picture.
        // SAFETY: a plain setter on a live object.
        unsafe { player.setActionAtItemEnd(AVPlayerActionAtItemEnd::None) };
        let zero_copy = Arc::new(AtomicBool::new(zero_copy));
        Ok(Player {
            player,
            item,
            output,
            halved: Arc::default(),
            turn,
            turned: Arc::default(),
            zero_copy,
            parked: Arc::default(),
            given: Arc::default(),
            no_picture: pictures.map(|_| crate::gate::NoPicture::default()),
            notice: crate::stand::Notice::default(),
            heard_by: None,
            gave_none: None,
            fps,
            pace,
            coded,
            shown_size,
            looping: false,
            range: Arc::default(),
            sound,
            seeking: None,
            length,
            gate: Gate::new(has_sound),
            waiting: None,
            name,
            notes,
        })
    }

    /// Where its pictures are taken from, on any thread.
    pub fn frames(&self) -> Frames {
        Frames {
            output: self.output.clone(),
            halved: self.halved.clone(),
            turn: self.turn,
            turned: self.turned.clone(),
            zero_copy: self.zero_copy.clone(),
            parked: self.parked.clone(),
            pace: self.pace.clone(),
            again: Arc::default(),
            given: self.given.clone(),
            range: self.range.clone(),
        }
    }

    /// Whether the system has decoded a picture of it: one was taken, or one waits to be (with no
    /// screen on, none is taken). Asking takes none.
    pub fn gave_picture(&self) -> bool {
        if self.given.load(Ordering::Relaxed) {
            return true;
        }
        let host = i64::try_from(CVGetCurrentHostTime()).unwrap_or(i64::MAX);
        // SAFETY: a video output may be asked from any thread; these are plain values.
        unsafe { self.output.hasNewPixelBufferForItemTime(self.output.itemTimeForMachAbsoluteTime(host)) }
    }

    /// Its pictures a second, as the file says (0 when it doesn't).
    pub fn fps(&self) -> f64 {
        self.fps
    }

    /// Its pictures' width and height, and whether they are H.264.
    pub fn coded(&self) -> Option<(u32, u32, bool)> {
        self.coded
    }

    pub fn shown_size(&self) -> Option<(u32, u32)> {
        self.shown_size
    }

    /// Plays it: at once without sound, or once its sound's output is seen running (see
    /// [`output`]); meanwhile it waits on its picture, and [`Player::tick`] tells the player.
    pub fn play(&mut self) {
        if self.gate.ended() {
            self.seek(0.0);
        }
        if self.gate.play(Instant::now()) {
            self.tell_to_play();
        } else if self.waiting.is_none() {
            self.waiting = Some(OutputWait::begin());
        }
    }

    /// The sound's output has just been seen running (as it was made, or by the video playing
    /// before it, which hands over to it): the next [`Player::play`] doesn't wait for it again.
    pub fn output_seen_running(&mut self) {
        self.gate.output_seen_running(Instant::now());
    }

    /// Whether its file has sound, heard or not.
    pub fn has_sound(&self) -> bool {
        self.gate.has_sound()
    }

    /// Whether its sound plays now, or stopped a moment ago (at its end, just before the video
    /// lined up takes over): so the sound's output runs.
    pub fn plays_sound(&self) -> bool {
        self.gate.plays_sound(Instant::now())
    }

    /// Whether it was asked to play and waits for the sound's output to run.
    pub fn waiting_for_output(&self) -> bool {
        self.waiting.is_some()
    }

    fn tell_to_play(&mut self) {
        // SAFETY: a plain call on a live object, on its thread.
        unsafe { self.player.play() };
        self.gate.told();
    }

    pub fn pause(&mut self) {
        self.gate.stop(Instant::now(), false);
        self.waiting = None;
        // SAFETY: a plain call on a live object, on its thread.
        unsafe { self.player.pause() };
        if let Some(sound) = &self.sound {
            sound.flush();
        }
    }

    /// Whether it plays, as it was asked: also while it waits for its sound's output.
    pub fn playing(&self) -> bool {
        self.gate.playing()
    }

    /// Something to say in the log once: that it waits for its sound's output, and when it
    /// stops waiting.
    pub fn take_note(&mut self) -> Option<String> {
        (!self.notes.is_empty()).then(|| self.notes.remove(0))
    }

    /// While it waits for its sound's output: the player is told to play once the output has
    /// been seen running. Says how soon to look again while it still waits.
    fn wait_for_output(&mut self) -> Option<Duration> {
        let (again, note) = self.waiting.as_mut()?.look(&self.name);
        self.notes.extend(note);
        if again.is_none() {
            self.waiting = None;
            self.tell_to_play();
        }
        again
    }

    /// Goes to a time, in seconds from the start, exactly.
    pub fn seek(&mut self, to: f64) {
        self.go_to(to);
        if let Some(sound) = &self.sound {
            sound.flush();
        }
    }

    /// Goes to a time as [`Player::seek`] does, keeping the sound already handed to the screens
    /// that send sound: for going round at the end, where all of it has been played.
    fn go_to(&mut self, to: f64) {
        self.gate.moved();
        let to = to.max(0.0);
        self.seeking = Some(Seeking { to, at: Instant::now() });
        self.notice.sent_to(to);
        // SAFETY: plain values; zero tolerance asks for the exact time.
        unsafe {
            self.player.seekToTime_toleranceBefore_toleranceAfter(at_seconds(to), kCMTimeZero, kCMTimeZero);
        }
    }

    /// How far in it is, in seconds: the time its video output says for now, the one the screens
    /// take its pictures at, never the player's own answer (which waits on the player's queue, held
    /// 25 s by a sound output that won't start); with a seek that hasn't reached it yet taken into
    /// account. The output follows the item's clock wherever the item puts it.
    pub fn position(&self) -> f64 {
        place(self.clock(), self.seeking, Instant::now())
    }

    /// What its video output says the time is (0 until it has one).
    fn clock(&self) -> f64 {
        let host = i64::try_from(CVGetCurrentHostTime()).unwrap_or(i64::MAX);
        // SAFETY: a video output may be asked from any thread (the screens ask it on theirs);
        // these are plain values.
        let time = seconds(unsafe { self.output.itemTimeForMachAbsoluteTime(host) });
        time.unwrap_or(0.0).max(0.0)
    }

    /// Notices that it stands still though it should play, with no failure reported, and has that said
    /// in the log (see [`crate::stand`]): not while it waits for its sound's output, nor for a video so
    /// short that it is all but a picture. At each tick; nothing is looked at more often for it.
    pub fn notice_standing(&mut self, path: &Path) {
        let (start, end) = self.range.lock().unwrap_or_else(std::sync::PoisonError::into_inner).bounds(self.length);
        let long = end.is_none_or(|end| end - start >= 1.0);
        let plays = self.gate.playing() && self.waiting.is_none() && long;
        let has_sound = self.gate.has_sound();
        if has_sound && self.heard_by.is_none() && plays && self.notice.ran() {
            self.heard_by = tap::Clock::of(&self.item).map(Arc::new);
        }
        let clock = self.clock();
        let Player { notice, notes, item, heard_by, coded, length, .. } = self;
        let about = || {
            let sound = heard_by.clone().map(|clock| Box::new(move || clock.now().0) as crate::stand::SoundClock);
            failure(item).is_none().then(|| crate::stand::About {
                kind: crate::stand::kind(path, *coded, has_sound),
                path: path.to_owned(),
                length: *length,
                sound,
            })
        };
        notes.extend(notice.look(plays, clock, Instant::now(), about));
    }

    /// How long it is, once that is known: read with its file.
    pub fn duration(&self) -> Option<f64> {
        self.length
    }

    pub fn set_looping(&mut self, looping: bool) {
        self.looping = looping;
    }

    pub fn set_playback_range(&self, range: crate::PlaybackRange) {
        let (start, end) = range.bounds(self.duration());
        let range = crate::PlaybackRange { starts_at: range.starts_at.map(|_| start), ends_at: range.ends_at.and(end) };
        *self.range.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = range;
    }

    /// From 0 (silent) to 1.
    pub fn set_volume(&self, volume: f32) {
        // SAFETY: a plain setter on a live object.
        unsafe { self.player.setVolume(volume.clamp(0.0, 1.0)) };
        if let Some(sound) = &self.sound {
            sound.set_gain(volume.clamp(0.0, 1.0));
        }
    }

    /// True once a video that doesn't loop has played to its end.
    pub fn ended(&self) -> bool {
        self.gate.ended()
    }

    /// Whether it played for as long as a first picture is waited for without giving one, though the
    /// system said it could play it and reported no failure.
    pub fn gave_none(&self) -> bool {
        self.gave_none.is_some()
    }

    /// Looks whether a first picture has come, while none has.
    fn look_for_a_picture(&mut self) {
        if self.no_picture.is_none() || self.gave_none.is_some() {
            return;
        }
        if self.gave_picture() {
            self.given.store(true, Ordering::Relaxed);
            self.no_picture = None;
            return;
        }
        let (plays, position) = (self.gate.playing(), self.position());
        // One shorter than the wait is over before it: nearly all of it is enough.
        let (start, end) = self.range.lock().unwrap_or_else(std::sync::PoisonError::into_inner).bounds(self.duration());
        let most = end.map_or(f64::MAX, |end| (end - start) * 0.9).clamp(1.0, 3600.0);
        let limit = crate::open_limit().min(Duration::from_secs_f64(most));
        if self.no_picture.as_mut().is_some_and(|none| none.look(plays, position, Instant::now(), limit)) {
            self.gave_none = Some(limit);
            // Its sound isn't heard beside that of the player that takes its place.
            self.pause();
        }
    }

    /// Why the video can't play, once the system has tried and failed, or has played on without
    /// giving a picture.
    pub fn problem(&self) -> Option<String> {
        if let Some(limit) = self.gave_none {
            return Some(format!(
                "The video could not be played: it gave no picture in {} seconds.",
                limit.as_secs_f64().round().max(1.0)
            ));
        }
        failure(&self.item)
    }

    /// Keeps it going: a looping video starts again at its end, and one that doesn't stops
    /// there. Says how soon to call again.
    pub fn tick(&mut self) -> Duration {
        if let Some(wait) = self.wait_for_output() {
            return wait;
        }
        self.look_for_a_picture();
        let Some(duration) = self.duration() else {
            return Duration::from_millis(100);
        };
        let left = duration - self.position();
        if left <= 0.02 && self.playing() {
            // Its last sound has been played, so what was handed to the screens that send
            // sound is kept (a pause or a seek the operator asks for takes it back).
            if self.looping {
                self.go_to(0.0);
                // Its last picture's stand until the first of the next pass is counted.
                self.pace.went_round();
            } else {
                // SAFETY: a plain call on a live object, on its thread.
                unsafe { self.player.pause() };
                self.gate.stop(Instant::now(), true);
            }
            return Duration::from_millis(50);
        }
        // Paused, or ended and left on screen, nothing is due.
        if !self.playing() {
            return Duration::from_millis(500);
        }
        Duration::from_secs_f64(left.clamp(0.01, 0.5))
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        // SAFETY: plain calls on live objects, on their thread.
        unsafe {
            self.player.pause();
            // The player lets go of its item, and the item of its output: left joined, the
            // system keeps some of each video's timing objects for as long as the app runs.
            self.item.removeOutput(&self.output);
            if self.sound.is_some() {
                self.item.setAudioMix(None);
            }
            self.player.replaceCurrentItemWithPlayerItem(None);
        }
    }
}

/// Where a playing video's pictures are taken from. It can be sent to another thread.
#[derive(Clone)]
pub struct Frames {
    output: Retained<AVPlayerItemVideoOutput>,
    /// Room for the half-size copy of a picture too wide, used again for each.
    halved: Arc<Mutex<Vec<u8>>>,
    /// How its pictures are turned as they are taken: the player hands them over as they are filed.
    turn: Option<Turn>,
    /// Room for a turned copy, used again for each.
    turned: Arc<Mutex<Vec<u8>>>,
    /// True while pictures may go to the GPU without a copy: from the video's format (see
    /// [`track_may_carry_alpha`]), and until one fails to.
    zero_copy: Arc<AtomicBool>,
    /// A picture taken for the GPU that couldn't be made a texture, kept for the next copy.
    parked: Arc<Mutex<Option<Parked>>>,
    /// How the pictures reach the screens (see [`crate::pace`]).
    pace: Arc<crate::pace::Pace>,
    /// The picture for now is to be given once more though it isn't new (see `lend_again`).
    again: Arc<AtomicBool>,
    /// Shared with the player, for [`Player::gave_picture`].
    given: Arc<AtomicBool>,
    range: Arc<Mutex<crate::PlaybackRange>>,
}

impl Frames {
    /// Whether its pictures are turned as they are taken.
    pub fn turned(&self) -> bool {
        self.turn.is_some()
    }

    /// The picture the video shows now is given once more by the next call that takes one,
    /// though it was taken before (see [`crate::Frames::lend_again`]).
    pub fn lend_again(&self) {
        self.again.store(true, Ordering::Relaxed);
    }

    /// The newest picture as a GPU texture made of the decoder's own memory, with nothing copied
    /// ([`GpuNext::Picture`]); [`GpuNext::Nothing`] when there is no new picture since the last
    /// was taken; and [`GpuNext::Unavailable`], with no picture taken, when this video's
    /// pictures must be copied as [`Frames::next_with`] does (its format may have clear parts,
    /// or a picture could not be made a texture: that one is kept, and the copy that follows
    /// takes it). The texture holds the picture's pixels
    /// in BGRA order, and keeps the decoder's memory from being used again until the GPU is
    /// done with it. They lie as they are filed: whoever shows them turns them as it says.
    pub fn next_texture(&self, import: &GpuImport, device: &wgpu::Device) -> GpuNext {
        if !self.zero_copy.load(Ordering::Relaxed) {
            return GpuNext::Unavailable;
        }
        let Some((buffer, when)) = self.newest() else { return GpuNext::Nothing };
        if let Some(texture) = import.texture(device, &buffer) {
            self.taken(when);
            return GpuNext::Picture(texture, self.turn);
        }
        // From now on this video's pictures are copied, this one first: kept for the next
        // `next_with`, so that a video that is paused shows its picture all the same.
        self.zero_copy.store(false, Ordering::Relaxed);
        *self.parked.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Parked(buffer, when));
        GpuNext::Unavailable
    }

    /// From now on this video's pictures are copied: for when a texture made of the decoder's
    /// memory was taken but the GPU side couldn't show it, so later pictures don't fail the same
    /// way.
    pub fn copy_from_now(&self) {
        self.zero_copy.store(false, Ordering::Relaxed);
    }

    pub(crate) fn pace(&self) -> Arc<crate::pace::Pace> {
        self.pace.clone()
    }

    /// The picture to show now, if there is a new one since the last was taken.
    pub fn next(&self) -> Option<Frame> {
        let (buffer, when) = self.newest()?;
        self.taken(when);
        let locked = Locked::read(&buffer)?;
        let (bytes, width, height, bytes_per_row) = locked.rows()?;
        let filed = crate::bgra_rows_to_rgba(bytes, width, height, bytes_per_row, MAX_VIDEO_WIDTH);
        let Some(turn) = self.turn else { return Some(filed) };
        let mut rgba = Vec::new();
        let size = (filed.width as usize, filed.height as usize);
        let (width, height) = crate::turned_rows(&filed.rgba, size, size.0 * 4, turn, &mut rgba);
        Some(Frame { width: width as u32, height: height as u32, rgba })
    }

    /// Lends the picture to show now, as [`crate::Frames::next_with`] says: the decoder's own
    /// rows of BGRA pixels while they are held, or a half-size copy of a picture too wide, or a
    /// copy turned as the file says.
    pub fn next_with<R>(&self, show: impl FnOnce(&Lent<'_>) -> R) -> Option<R> {
        let (buffer, when) = self.newest()?;
        self.taken(when);
        let locked = Locked::read(&buffer)?;
        let (bytes, width, height, bytes_per_row) = locked.rows()?;
        let show = |bytes: &[u8], width: usize, height: usize, bytes_per_row: usize| {
            let lend = |bytes, width: usize, height: usize, bytes_per_row| Lent {
                width: width as u32,
                height: height as u32,
                bytes_per_row,
                bytes,
                order: PixelOrder::Bgra,
                opaque: true,
            };
            let Some(turn) = self.turn else { return show(&lend(bytes, width, height, bytes_per_row)) };
            let mut turned = self.turned.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let (width, height) = crate::turned_rows(bytes, (width, height), bytes_per_row, turn, &mut turned);
            show(&lend(&turned, width, height, width * 4))
        };
        if width <= MAX_VIDEO_WIDTH {
            return Some(show(bytes, width, height, bytes_per_row));
        }
        // The copy is made into the same room each time; a thread that died holding it left
        // nothing a new copy doesn't replace.
        let mut halved = self.halved.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (width, height) = crate::halved_rows(bytes, width, height, bytes_per_row, &mut halved);
        (width > 0 && height > 0).then(|| show(&halved, width, height, width * 4))
    }

    /// The screens have taken a picture that was due on screen at that time in the video, at
    /// that moment (when the system said).
    fn taken(&self, when: Due) {
        if let Some((at, due)) = when {
            self.pace.taken(at, due);
        }
    }

    /// The newest picture's pixel buffer, if there is a new one since the last was taken (or one
    /// was kept because it couldn't go to the GPU), with its time in the video and when it was
    /// due on screen, when the system says.
    fn newest(&self) -> Option<(Retained<CVPixelBuffer>, Due)> {
        self.pace.looked();
        if let Some(Parked(buffer, when)) = self.parked.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
        {
            return self.in_range(when).then_some((buffer, when));
        }
        let host = i64::try_from(CVGetCurrentHostTime()).unwrap_or(i64::MAX);
        let now = Instant::now();
        // SAFETY: a video output may be asked for pictures from any thread; these are plain values.
        let time = unsafe { self.output.itemTimeForMachAbsoluteTime(host) };
        // SAFETY: as above.
        let new = unsafe { self.output.hasNewPixelBufferForItemTime(time) };
        // One asked for again is copied though it isn't new: the output gives the picture for a
        // time whenever it is asked, or nothing, and then there is none to show as before.
        if !new && !self.again.load(Ordering::Relaxed) {
            return None;
        }
        self.again.store(false, Ordering::Relaxed);
        // SAFETY: reads a constant the framework defines.
        let mut shown_at = unsafe { kCMTimeZero };
        // SAFETY: as above; the pointer is to a CMTime of this frame's, which the call fills with
        // the time in the video the picture is to be shown at, and is not kept.
        let buffer = unsafe { self.output.copyPixelBufferForItemTime_itemTimeForDisplay(time, &raw mut shown_at) }?;
        self.given.store(true, Ordering::Relaxed);
        // As late as the time asked for is past the picture's own.
        let when = seconds(shown_at).zip(seconds(time)).map(|(at, asked)| {
            let late = Duration::from_secs_f64((asked - at).max(0.0));
            (at, now.checked_sub(late).unwrap_or(now))
        });
        self.in_range(when).then_some((buffer, when))
    }

    fn in_range(&self, when: Due) -> bool {
        let Some((at, _)) = when else { return true };
        let range = self.range.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        range.ends_at.is_none_or(|end| at <= end)
    }
}

/// A pixel buffer locked for reading, and unlocked when this is let go, however the code
/// reading it ends.
struct Locked<'a>(&'a CVPixelBuffer);

impl<'a> Locked<'a> {
    fn read(buffer: &'a CVPixelBuffer) -> Option<Locked<'a>> {
        // SAFETY: the buffer is alive; it is locked for reading, and unlocked when the value
        // made here is dropped.
        let locked = unsafe { CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) } == 0;
        locked.then_some(Locked(buffer))
    }

    /// The picture's rows of BGRA pixels, with its width, height and bytes from one row to the
    /// next. `None` for a buffer that isn't one plane of 32-bit BGRA pixels, or is empty.
    fn rows(&self) -> Option<(&[u8], usize, usize, usize)> {
        let buffer = self.0;
        if CVPixelBufferGetPixelFormatType(buffer) != kCVPixelFormatType_32BGRA {
            return None;
        }
        let (width, height) = (CVPixelBufferGetWidth(buffer), CVPixelBufferGetHeight(buffer));
        let bytes_per_row = CVPixelBufferGetBytesPerRow(buffer);
        let base = CVPixelBufferGetBaseAddress(buffer);
        if base.is_null() || width == 0 || height == 0 || bytes_per_row < width.checked_mul(4)? {
            return None;
        }
        let length = bytes_per_row.checked_mul(height)?;
        // SAFETY: while locked, the base address of a one-plane buffer points at `height` rows
        // of `bytes_per_row` bytes. They stay valid and unchanged until the unlock, which
        // comes when `self` is dropped, after the slice borrowed from it is let go.
        Some((unsafe { std::slice::from_raw_parts(base.cast::<u8>(), length) }, width, height, bytes_per_row))
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        // SAFETY: unlocks the lock taken in `read`, with the same flags.
        unsafe { CVPixelBufferUnlockBaseAddress(self.0, CVPixelBufferLockFlags::ReadOnly) };
    }
}

/// Draws a picture the system decoded into RGBA rows.
fn draw(image: &CGImage) -> Option<Frame> {
    draw_at(image, CGImage::width(Some(image)), CGImage::height(Some(image)))
}

/// Draws a picture into RGBA rows of a size, scaling it to fill them.
pub(crate) fn draw_at(image: &CGImage, width: usize, height: usize) -> Option<Frame> {
    if width == 0 || height == 0 {
        return None;
    }
    let mut rgba = vec![0u8; width.checked_mul(height)?.checked_mul(4)?];
    // SAFETY: the name is a static string the framework defines.
    let space = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB }))?;
    let info = CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0;
    // SAFETY: the buffer holds `height` rows of `width * 4` bytes and outlives the context,
    // which is dropped before the buffer is read.
    let context =
        unsafe { CGBitmapContextCreate(rgba.as_mut_ptr().cast(), width, height, 8, width * 4, Some(&space), info) }?;
    let all = CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(width as f64, height as f64));
    CGContext::draw_image(Some(&context), all, Some(image));
    drop(context);
    crate::unpremultiply(&mut rgba);
    Some(Frame { width: width as u32, height: height as u32, rgba })
}

// Reading a still, a length or a picture has an autorelease pool of its own, and so has each page of a
// PDF: the threads that ask for them live as long as the app, and macOS empties such a thread's pool
// only as it ends. What they give back is the app's own memory, never an object of the system's.

/// A still from a video, `at` seconds in, no larger than `max_side` on its longer side.
pub fn still(path: &Path, max_side: u32, at: f64) -> Result<Frame, String> {
    objc2::rc::autoreleasepool(|_| {
        let url = file_url(path)?;
        // SAFETY: a valid file URL and no options.
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        // SAFETY: a live asset; the generator may be used on any thread.
        let generator = unsafe { AVAssetImageGenerator::assetImageGeneratorWithAsset(&asset) };
        let side = f64::from(max_side);
        // SAFETY: plain setters on a live object; the aperture's name is a constant string the
        // framework defines.
        unsafe {
            generator.setAppliesPreferredTrackTransform(true);
            // The whole picture in its own shape, edges too, as `smaller_size` asks of the player:
            // a still cut to the file's clean part would shrink as the video takes over from it.
            generator.setApertureMode(Some(AVAssetImageGeneratorApertureModeProductionAperture));
            generator.setMaximumSize(CGSize::new(side, side));
        }
        // The newer call that replaces this one hands the picture back later, on another thread;
        // this one waits for it, which a still for the media bin can do.
        #[allow(deprecated)]
        // SAFETY: plain values; a null pointer says the actual time isn't wanted.
        let image = unsafe { generator.copyCGImageAtTime_actualTime_error(at_seconds(at), std::ptr::null_mut()) }
            .map_err(|error| {
                format!("{}: not a video SoftPresenter can open ({}).", shown_name(path), error.localizedDescription())
            })?;
        draw(&image).ok_or_else(|| format!("{}: the video's picture is empty.", shown_name(path)))
    })
}

/// How long a video is, in seconds, as the system reads it; `None` for one it can't read.
pub fn length(path: &Path) -> Option<f64> {
    objc2::rc::autoreleasepool(|_| {
        let url = file_url(path).ok()?;
        // SAFETY: a valid file URL and no options.
        let asset = unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) };
        // SAFETY: a live asset. Asked at once, it waits for the file's header to be read, which a
        // reader of the media bin's pictures may do.
        seconds(unsafe { asset.duration() }).filter(|seconds| *seconds > 0.0)
    })
}

/// How big a picture file in any format the system reads says it is, the way up the camera held
/// it. Nothing of the picture is unpacked.
pub fn picture_size(path: &Path) -> Result<(u32, u32), String> {
    objc2::rc::autoreleasepool(|_| {
        let source = picture_source(path)?;
        // SAFETY: a live source and no options.
        let about = unsafe { source.properties_at_index(0, None) }
            .ok_or_else(|| format!("{}: the picture could not be read.", shown_name(path)))?;
        // SAFETY: CFDictionary and NSDictionary are toll-free bridged; an image's properties are
        // named by strings.
        let about: &NSDictionary<NSString, AnyObject> =
            unsafe { &*std::ptr::from_ref::<CFDictionary>(&about).cast::<NSDictionary<NSString, AnyObject>>() };
        let number = |key: &NSString| about.objectForKey(key)?.downcast::<NSNumber>().ok().map(|n| n.as_u32());
        // SAFETY: the keys are static strings the framework defines.
        let (width, height, turned) = unsafe {
            (
                number(ns_key(kCGImagePropertyPixelWidth)),
                number(ns_key(kCGImagePropertyPixelHeight)),
                number(ns_key(kCGImagePropertyOrientation)),
            )
        };
        let (Some(width), Some(height)) = (width, height) else {
            return Err(format!("{}: the picture could not be read.", shown_name(path)));
        };
        // The four turns by a quarter, of the eight ways up a camera notes.
        Ok(if turned.is_some_and(|turned| (5..=8).contains(&turned)) { (height, width) } else { (width, height) })
    })
}

/// How many bits each value of a picture's pixels has (8 for most, 16, 32 for floats), as the system reads
/// its header. Nothing of the picture is unpacked.
pub fn picture_depth(path: &Path) -> Option<u32> {
    objc2::rc::autoreleasepool(|_| {
        let source = picture_source(path).ok()?;
        // SAFETY: a live source and no options.
        let about = unsafe { source.properties_at_index(0, None) }?;
        // SAFETY: CFDictionary and NSDictionary are toll-free bridged; an image's properties are
        // named by strings.
        let about: &NSDictionary<NSString, AnyObject> =
            unsafe { &*std::ptr::from_ref::<CFDictionary>(&about).cast::<NSDictionary<NSString, AnyObject>>() };
        // SAFETY: the key is a static string the framework defines.
        let depth = about.objectForKey(unsafe { ns_key(kCGImagePropertyDepth) })?;
        depth.downcast::<NSNumber>().ok().map(|depth| depth.as_u32())
    })
}

fn picture_source(path: &Path) -> Result<objc2_core_foundation::CFRetained<CGImageSource>, String> {
    let url = file_url(path)?;
    // SAFETY: NSURL and CFURL are toll-free bridged: the same object, usable as either.
    let url: &CFURL = unsafe { &*Retained::as_ptr(&url).cast::<CFURL>() };
    // SAFETY: a valid file URL and no options.
    unsafe { CGImageSource::with_url(url, None) }
        .ok_or_else(|| format!("{}: not a picture SoftPresenter can open.", shown_name(path)))
}

/// A picture file in any format the system reads, no larger than `max_side` on its longer
/// side, turned the way the camera held it. The system unpacks it whole for some formats:
/// [`picture_size`] is asked first.
pub fn picture(path: &Path, max_side: u32) -> Result<Frame, String> {
    objc2::rc::autoreleasepool(|_| {
        let source = picture_source(path)?;
        let yes = NSNumber::new_bool(true);
        let size = NSNumber::new_u32(max_side);
        // SAFETY: the keys are static strings the framework defines.
        let keys = unsafe {
            [
                ns_key(kCGImageSourceCreateThumbnailFromImageAlways),
                ns_key(kCGImageSourceCreateThumbnailWithTransform),
                ns_key(kCGImageSourceThumbnailMaxPixelSize),
            ]
        };
        let options: Retained<NSDictionary<NSString, AnyObject>> =
            NSDictionary::from_slices(&keys, &[yes.as_ref() as &AnyObject, yes.as_ref(), size.as_ref()]);
        // SAFETY: NSDictionary and CFDictionary are toll-free bridged; the keys and values are the
        // types these options take.
        let options: &CFDictionary = unsafe { &*Retained::as_ptr(&options).cast::<CFDictionary>() };
        // SAFETY: a live source and a dictionary of options it understands.
        let image = unsafe { source.thumbnail_at_index(0, Some(options)) }
            .ok_or_else(|| format!("{}: the picture could not be read.", shown_name(path)))?;
        draw(&image).ok_or_else(|| format!("{}: the picture is empty.", shown_name(path)))
    })
}

/// Opens a PDF and says how many pages (at most `most_pages`) it has, or why it can't be read.
fn open_pdf(
    path: &Path,
    most_pages: usize,
) -> Result<(objc2_core_foundation::CFRetained<CGPDFDocument>, usize), String> {
    let name = shown_name(path);
    let url = file_url(path)?;
    // SAFETY: NSURL and CFURL are toll-free bridged: the same object, usable as either.
    let url: &CFURL = unsafe { &*Retained::as_ptr(&url).cast::<CFURL>() };
    let document =
        CGPDFDocument::with_url(Some(url)).ok_or_else(|| format!("{name} is not a PDF SoftPresenter can read."))?;
    if !CGPDFDocument::is_unlocked(Some(&document)) {
        return Err(format!("{name} is locked with a password. Save a copy without one, then try again."));
    }
    let pages = CGPDFDocument::number_of_pages(Some(&document)).min(most_pages);
    if pages == 0 {
        return Err(format!("{name} has no pages."));
    }
    Ok((document, pages))
}

/// The size each page of a PDF is drawn at by [`pdf_draw`] (as large as fits in `max_width` x
/// `max_height`, turned as the page says and cut to its crop box), without drawing any: one for
/// each of the first `most_pages` pages, so a deck can be laid out at once. With them, how many
/// pages the PDF has in all.
pub fn pdf_sizes(
    path: &Path,
    max_width: u32,
    max_height: u32,
    most_pages: usize,
) -> Result<(Vec<(u32, u32)>, usize), String> {
    let (document, pages) = open_pdf(path, most_pages)?;
    let sizes = (1..=pages)
        .map(|number| {
            CGPDFDocument::page(Some(&document), number)
                .and_then(|page| fitted(&page, max_width, max_height))
                .map_or((max_width, max_height), |(_, _, width, height, _)| (width as u32, height as u32))
        })
        .collect();
    Ok((sizes, CGPDFDocument::number_of_pages(Some(&document))))
}

/// Draws the pages of a PDF on `threads` threads at once, each page as [`pdf_sizes`] says, on
/// white, and hands each to `each` with its number (from 1), from the thread that drew it, in
/// whatever order they finish; `each` returns `false` to stop everything. Every thread opens
/// the document for itself. Returns how many pages were drawn.
pub fn pdf_draw(
    path: &Path,
    max_width: u32,
    max_height: u32,
    most_pages: usize,
    threads: usize,
    each: impl Fn(usize, Frame) -> bool + Sync,
) -> Result<usize, String> {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
    let (_, pages) = open_pdf(path, most_pages)?;
    let next = AtomicUsize::new(1);
    let stopped = AtomicBool::new(false);
    let drawn = AtomicUsize::new(0);
    let work = || {
        let Ok((document, _)) = open_pdf(path, most_pages) else { return };
        // SAFETY: the name is a static string the framework defines.
        let Some(space) = CGColorSpace::with_name(Some(unsafe { kCGColorSpaceSRGB })) else { return };
        loop {
            let number = next.fetch_add(1, Relaxed);
            if number > pages || stopped.load(Relaxed) {
                return;
            }
            let frame = objc2::rc::autoreleasepool(|_| {
                let page = CGPDFDocument::page(Some(&document), number)?;
                draw_page(&page, max_width, max_height, &space)
            });
            let Some(frame) = frame else { continue };
            drawn.fetch_add(1, Relaxed);
            if !each(number, frame) {
                stopped.store(true, Relaxed);
                return;
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 1..threads.clamp(1, pages) {
            scope.spawn(work);
        }
        work();
    });
    Ok(drawn.load(Relaxed))
}

/// What fits a page in the size given: its crop box's width and height, then the size drawn
/// and the scale.
fn fitted(page: &CGPDFPage, max_width: u32, max_height: u32) -> Option<(f64, f64, usize, usize, f64)> {
    let crop = CGPDFPage::box_rect(Some(page), CGPDFBox::CropBox);
    let (w, h) = (crop.size.width, crop.size.height);
    if !(w > 0.0 && h > 0.0) {
        return None;
    }
    let turn = CGPDFPage::rotation_angle(Some(page)).rem_euclid(360);
    let (shown_w, shown_h) = if turn % 180 == 0 { (w, h) } else { (h, w) };
    let scale = (f64::from(max_width) / shown_w).min(f64::from(max_height) / shown_h);
    let width = ((shown_w * scale).round() as usize).max(1);
    let height = ((shown_h * scale).round() as usize).max(1);
    Some((w, h, width, height, scale))
}

/// One PDF page drawn as large as fits in the size given.
fn draw_page(page: &CGPDFPage, max_width: u32, max_height: u32, space: &CGColorSpace) -> Option<Frame> {
    let (w, h, width, height, scale) = fitted(page, max_width, max_height)?;
    let crop = CGPDFPage::box_rect(Some(page), CGPDFBox::CropBox);
    let turn = CGPDFPage::rotation_angle(Some(page)).rem_euclid(360);
    let mut rgba = vec![0u8; width.checked_mul(height)?.checked_mul(4)?];
    let info = CGImageAlphaInfo::PremultipliedLast.0 | CGImageByteOrderInfo::Order32Big.0;
    // SAFETY: the buffer holds `height` rows of `width * 4` bytes and outlives the context,
    // which is dropped before the buffer is read.
    let context =
        unsafe { CGBitmapContextCreate(rgba.as_mut_ptr().cast(), width, height, 8, width * 4, Some(space), info) }?;
    let context = Some(&*context);
    // White first: a page draws only what is on it.
    CGContext::set_rgb_fill_color(context, 1.0, 1.0, 1.0, 1.0);
    CGContext::fill_rect(context, CGRect::new(CGPoint::new(0.0, 0.0), CGSize::new(width as f64, height as f64)));
    // The page's crop box to the whole picture, turned clockwise as the page says. The last
    // change named applies first to what is drawn.
    CGContext::scale_ctm(context, scale, scale);
    match turn {
        90 => {
            CGContext::translate_ctm(context, 0.0, w);
            CGContext::rotate_ctm(context, -std::f64::consts::FRAC_PI_2);
        }
        180 => {
            CGContext::translate_ctm(context, w, h);
            CGContext::rotate_ctm(context, std::f64::consts::PI);
        }
        270 => {
            CGContext::translate_ctm(context, h, 0.0);
            CGContext::rotate_ctm(context, std::f64::consts::FRAC_PI_2);
        }
        _ => {}
    }
    CGContext::translate_ctm(context, -crop.origin.x, -crop.origin.y);
    CGContext::clip_to_rect(context, crop);
    CGContext::draw_pdf_page(context, Some(page));
    Some(Frame { width: width as u32, height: height as u32, rgba })
}

/// Runs `work` on the main thread once that thread is free: put on the main queue, which the
/// main thread runs between the other work it is given (the app's own, and the system's). For
/// the app's watch on that thread.
pub fn on_main_queue(work: fn()) {
    unsafe extern "C" {
        /// The main queue (what `dispatch_get_main_queue()` returns).
        static _dispatch_main_q: std::ffi::c_void;
        fn dispatch_async_f(
            queue: *const std::ffi::c_void,
            context: *mut std::ffi::c_void,
            work: extern "C" fn(*mut std::ffi::c_void),
        );
    }
    extern "C" fn run(context: *mut std::ffi::c_void) {
        // SAFETY: the context is the `fn()` handed to `on_main_queue`, cast to a pointer there.
        let work = unsafe { std::mem::transmute::<*mut std::ffi::c_void, fn()>(context) };
        work();
    }
    // SAFETY: the main queue lives as long as the process; the context is a function pointer,
    // which `run` turns back into the function it was.
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, work as *mut std::ffi::c_void, run) };
}

/// The home folder of the account the app runs as, from the system's own records of the
/// account (not the `HOME` variable, which whatever started the app may have set).
pub fn home_folder() -> Option<std::path::PathBuf> {
    let user = objc2_foundation::NSUserName();
    let home = objc2_foundation::NSHomeDirectoryForUser(Some(&user))?.to_string();
    let home = std::path::PathBuf::from(home);
    (home.is_absolute() && home.is_dir()).then_some(home)
}

/// Whether System Settings › Accessibility › Display › Reduce motion is on: then the app's
/// lamps, keys and folds change at once.
pub fn reduce_motion() -> Option<bool> {
    Some(objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion())
}

/// The memory this Mac has, in bytes.
pub fn memory_in_all() -> u64 {
    objc2_foundation::NSProcessInfo::processInfo().physicalMemory()
}

/// The names macOS gives the connected displays ("HP 27f", "3DTV"), as System Settings shows
/// them, each with its display id. Only the main thread may ask; elsewhere there are none.
pub fn display_names() -> Vec<(u32, String)> {
    let Some(main_thread) = MainThreadMarker::new() else { return Vec::new() };
    let key = NSString::from_str("NSScreenNumber");
    objc2_app_kit::NSScreen::screens(main_thread)
        .iter()
        .filter_map(|screen| {
            let description = screen.deviceDescription();
            let number = description.objectForKey(&key)?.downcast::<NSNumber>().ok()?;
            Some((number.unsignedIntValue(), screen.localizedName().to_string()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// The object [`file_url`] last left in this thread's pool.
        static LEFT: RefCell<Option<Weak<objc2::runtime::NSObject>>> = const { RefCell::new(None) };
    }

    /// Leaves an object that nothing else holds in the thread's autorelease pool, as the system does
    /// with what it makes to read a file.
    pub(super) fn leave_one_in_the_pool() {
        let made = objc2::runtime::NSObject::new();
        LEFT.set(Some(Weak::from_retained(&made)));
        let _ = Retained::autorelease_ptr(made);
    }

    /// HEVC in 4K stays with the system's player on a Mac that says it isn't playable there, as its
    /// graphics chip doesn't decode it, and yet decodes it: FFmpeg is slower with it. The same file marked
    /// "hev1", which the system's player gives no picture of, goes to FFmpeg. (Only on such a Mac, a Mac
    /// mini of 2014 for one, is the first more than a formality: on newer ones it is playable too.)
    #[test]
    fn a_video_the_system_decodes_slowly_is_its_own_to_play_and_one_it_cannot_decode_is_not() {
        let hevc = include_bytes!("../samples/hevc-2160p.mp4");
        let marked = |kind: &[u8; 4]| {
            let mut bytes = hevc.to_vec();
            let at = bytes.windows(4).position(|four| four == b"hvc1").expect("the sample names its codec");
            bytes[at..at + 4].copy_from_slice(kind);
            let name = String::from_utf8_lossy(kind);
            let path =
                crate::test_folder::folder().join(format!("softpresenter-decodes-{name}-{}.mp4", std::process::id()));
            std::fs::write(&path, bytes).expect("the sample written");
            let plays = plays(&path);
            let _ = std::fs::remove_file(&path);
            plays
        };
        assert_eq!(marked(b"hvc1"), Some(true), "HEVC in 4K");
        assert_eq!(marked(b"hev1"), Some(false), "the same marked hev1");
    }

    /// The threads that read stills and pictures live as long as the app, and macOS empties such a
    /// thread's own pool only as it ends. (No file is needed: each asks for its address first, where
    /// the object is left. What the system itself leaves can't be seen from here.)
    #[test]
    fn reading_a_still_or_a_picture_leaves_nothing_in_the_threads_pool() {
        let missing = Path::new("/nowhere/no such file.mov");
        type Read = fn(&Path);
        let reads: [(&str, Read); 7] = [
            ("still", |path| assert!(still(path, 64, 0.0).is_err())),
            ("length", |path| assert!(length(path).is_none())),
            ("picture_size", |path| assert!(picture_size(path).is_err())),
            ("picture_depth", |path| assert!(picture_depth(path).is_none())),
            ("picture", |path| assert!(picture(path, 64).is_err())),
            ("stored_size", |path| assert!(stored_size(path).is_none())),
            ("pictures_in", |path| assert!(pictures_in(path, &[]).is_none())),
        ];
        for (name, read) in reads {
            read(missing);
            let left = LEFT.take().unwrap_or_else(|| panic!("{name} asked for no address"));
            assert!(left.load().is_none(), "what {name} was handed is still in memory");
        }
    }

    fn code(four: &[u8; 4]) -> u32 {
        u32::from_be_bytes(*four)
    }

    /// Whether pictures go to the GPU as they are is decided from the video's format, never from
    /// its pixels: the ordinary codecs do, whatever the extra formats say; the ones that carry
    /// clear parts, or say they do, don't; and a video whose format can't be read doesn't.
    #[test]
    fn a_videos_format_says_whether_its_pictures_may_have_clear_parts() {
        // H.264, HEVC, ProRes 422, JPEG and MPEG-4: none.
        for plain in [b"avc1", b"hvc1", b"hev1", b"apcn", b"mp4v", b"jpeg"] {
            assert!(!may_carry_alpha(&[(code(plain), false)]), "{}", String::from_utf8_lossy(plain));
        }
        // ProRes 4444 (both), Animation and PNG always can.
        for alpha in [b"ap4h", b"ap4x", b"rle ", b"png "] {
            assert!(may_carry_alpha(&[(code(alpha), false)]), "{}", String::from_utf8_lossy(alpha));
        }
        // HEVC with alpha says so itself.
        assert!(may_carry_alpha(&[(code(b"hvc1"), true)]));
        // One format of several that can is enough; a video with no format to read is taken to.
        assert!(may_carry_alpha(&[(code(b"avc1"), false), (code(b"ap4h"), false)]));
        assert!(may_carry_alpha(&[]));
    }

    /// The file says how many pictures it has: sixty a second at first, of which thirty count, then
    /// thirty, then two while it hardly moves.
    #[test]
    fn a_file_says_how_many_pictures_it_has_between_two_times() {
        let Some(ffmpeg) = crate::ffmpeg_program() else {
            crate::skipped("FFmpeg isn't on this computer: a file's pictures weren't counted");
            return;
        };
        let path = crate::test_folder::folder().join(format!("softpresenter-uneven-{}.mp4", std::process::id()));
        let made = std::process::Command::new(ffmpeg)
            .args(["-nostdin", "-v", "error", "-y", "-f", "lavfi", "-i", "testsrc2=s=320x180:r=60:d=6"])
            .args(["-vf", "select='lt(t,1)+lt(t,3)*not(mod(n,2))+not(mod(n,30))'", "-fps_mode", "vfr", "-c:v", "mpeg4"])
            .arg(&path)
            .status();
        assert!(made.is_ok_and(|status| status.success()));
        let there = |runs: &[(f64, f64, u64)]| pictures_in(&path, runs);
        assert_eq!(there(&[(0.0, 1.0, 0)]), Some(30), "sixty a second");
        assert_eq!(there(&[(1.0, 2.0, 0)]), Some(30), "thirty a second");
        assert_eq!(there(&[(3.0, 5.0, 0)]), Some(4), "two a second");
        assert_eq!(there(&[(1.0, 2.0, 0), (3.0, 5.0, 0)]), Some(34));
        assert_eq!(pictures_in(Path::new("/no/such.mp4"), &[(0.0, 1.0, 0)]), None);
        let _ = std::fs::remove_file(&path);
    }

    /// Where a video is comes from its clock, but just after a seek it is where the seek goes
    /// until the clock gets there: at the end of a looping video the clock still reads the end
    /// a moment after the seek back to its start, and taken as it read, the video would be sent
    /// round again at each look.
    #[test]
    fn just_after_a_seek_the_video_is_where_the_seek_goes_until_its_clock_gets_there() {
        let at = Instant::now();
        let ms = |ms| at + Duration::from_millis(ms);
        assert_eq!(place(12.5, None, at), 12.5);
        let round = Some(Seeking { to: 0.0, at });
        assert_eq!(place(60.0, round, ms(50)), 0.0, "the clock still at the end");
        assert_eq!(place(0.0, round, ms(80)), 0.0);
        assert_eq!(place(0.3, round, ms(400)), 0.3, "there, and played on since");
        assert_eq!(place(60.0, round, ms(2_000)), 60.0, "a seek the clock never shows is given up on");
        // Forward, paused: the seek's time until the clock moves there, then the clock's.
        let forward = Some(Seeking { to: 30.0, at });
        assert_eq!(place(10.0, forward, ms(100)), 30.0);
        assert_eq!(place(30.0, forward, ms(150)), 30.0);
        assert_eq!(place(30.4, forward, ms(500)), 30.4);
    }
}
