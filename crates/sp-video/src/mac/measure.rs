//! What the system's player does with a video, asked before anyone plays it (see
//! [`crate::check`]): whether it can play the sound, and how fast it decodes the pictures.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2_av_foundation::{
    AVAsset, AVAssetReader, AVAssetReaderTrackOutput, AVMediaTypeAudio, AVMediaTypeVideo, AVURLAsset,
};
use objc2_core_media::{CMTimeRange, kCMTimePositiveInfinity};
use objc2_core_video::{
    kCVPixelBufferHeightKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey, kCVPixelFormatType_32BGRA,
};
use objc2_foundation::{NSDictionary, NSNumber, NSString};

/// The file, to be read on this thread.
fn asset_of(path: &Path) -> Option<Retained<AVURLAsset>> {
    let url = super::file_url(path).ok()?;
    // SAFETY: a valid file URL and no options; an asset may be made and read on any thread.
    Some(unsafe { AVURLAsset::URLAssetWithURL_options(&url, None) })
}

/// Whether FFmpeg plays the file because the system would leave its sound out ([`super::loses_sound`]).
pub fn ffmpeg_plays_its_sound(path: &Path) -> bool {
    autoreleasepool(|_| asset_of(path).is_some_and(|asset| super::loses_sound(&asset, path)))
}

/// Whether the system can play the file's sound: its own answer for each sound track it lists, and
/// no when it lists none though the file names one (MP3 or Vorbis in an MP4). `None` without sound.
pub fn sound_plays(path: &Path) -> Option<bool> {
    autoreleasepool(|_| {
        let asset = asset_of(path)?;
        // SAFETY: reads a static the framework defines.
        let audio = unsafe { AVMediaTypeAudio }?;
        #[allow(deprecated)]
        // SAFETY: a plain getter on a live asset; it waits for the file's header, on this thread.
        let tracks = unsafe { asset.tracksWithMediaType(audio) };
        // The player plays the tracks that are enabled: one it could play and isn't stays silent.
        // SAFETY: plain getters on a live track.
        let plays = tracks.iter().any(|track| unsafe { track.isEnabled() && track.isPlayable() });
        (tracks.count() > 0 || super::names_sound(path)).then_some(plays)
    })
}

/// How many times faster than it plays the system decodes the file's pictures, to the size and
/// the kind of pixels its player is asked for. It uses the decoder the player would (the chip's
/// where there is one). Up to `seconds` of the video are decoded, from a third of the way in.
pub fn decode_speed(path: &Path, seconds: f64, stop: &AtomicBool) -> Option<f64> {
    autoreleasepool(|_| {
        let asset = asset_of(path)?;
        let length = super::length(path)?;
        let from = if length > 2.0 * seconds { length / 3.0 } else { 0.0 };
        let (reader, output) = reading(&asset, from)?;
        let speed = timed(&output, seconds, stop);
        // SAFETY: a plain call on a live reader.
        unsafe { reader.cancelReading() };
        speed
    })
}

/// A reader of the file's pictures from `from` seconds, started.
fn reading(asset: &AVAsset, from: f64) -> Option<(Retained<AVAssetReader>, Retained<AVAssetReaderTrackOutput>)> {
    // SAFETY: reads a static the framework defines.
    let video = unsafe { AVMediaTypeVideo }?;
    #[allow(deprecated)]
    // SAFETY: a plain getter on a live asset.
    let track = unsafe { asset.tracksWithMediaType(video) }.firstObject()?;
    let format = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
    // SAFETY: the keys are static strings the framework defines.
    let (kind, wide, high) =
        unsafe { (kCVPixelBufferPixelFormatTypeKey, kCVPixelBufferWidthKey, kCVPixelBufferHeightKey) };
    let smaller = super::smaller_size(asset).map(|(w, h)| (NSNumber::new_u32(w), NSNumber::new_u32(h)));
    let (mut keys, mut values) = (vec![super::ns_key(kind)], vec![format.as_ref() as &AnyObject]);
    if let Some((w, h)) = &smaller {
        keys.extend([super::ns_key(wide), super::ns_key(high)]);
        values.extend([w.as_ref() as &AnyObject, h.as_ref()]);
    }
    let settings: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::from_slices(&keys, &values);
    // SAFETY: a live asset; the reader is used on this thread only.
    let reader = unsafe { AVAssetReader::assetReaderWithAsset_error(asset) }.ok()?;
    // SAFETY: a track of that asset, and settings of the keys and value types an output takes.
    let output =
        unsafe { AVAssetReaderTrackOutput::assetReaderTrackOutputWithTrack_outputSettings(&track, Some(&settings)) };
    // SAFETY: plain calls on live objects, before reading starts, as they must be; the output is
    // added only when the reader says that it can be.
    let started = unsafe {
        output.setAlwaysCopiesSampleData(false);
        reader.setTimeRange(CMTimeRange { start: super::at_seconds(from), duration: kCMTimePositiveInfinity });
        reader.canAddOutput(&output) && {
            reader.addOutput(&output);
            reader.startReading()
        }
    };
    started.then_some((reader, output))
}

/// Takes pictures from a started reader and says how fast they came.
fn timed(output: &AVAssetReaderTrackOutput, seconds: f64, stop: &AtomicBool) -> Option<f64> {
    // Each picture is let go of before the next, so none is held longer than when playing.
    let next = || {
        autoreleasepool(|_| {
            // SAFETY: the reader has started, and only this thread takes from its output.
            let sample = unsafe { output.copyNextSampleBuffer() }?;
            // SAFETY: a plain getter on a live sample.
            super::seconds(unsafe { sample.presentation_time_stamp() })
        })
    };
    // The first counts for nothing: the time to it is the starting of the decoder.
    let start = next()?;
    let (began, mut last) = (Instant::now(), start);
    loop {
        if stop.load(Ordering::Relaxed) {
            return None;
        }
        let at = next();
        last = at.map_or(last, |at| last.max(at));
        let (shown, took) = (last - start, began.elapsed().as_secs_f64().max(0.001));
        if at.is_none() && shown < 0.5 {
            // Too short a video says nothing.
            return None;
        }
        if at.is_none() || shown >= seconds || took >= seconds * 1.5 {
            return Some(shown / took);
        }
    }
}
