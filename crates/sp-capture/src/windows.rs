//! Windows: capture devices through Media Foundation's source reader, which every camera and
//! capture card with a Windows driver answers to. The reader delivers NV12 for the screens
//! to turn into colours, decoding or repacking the native format as needed.

use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::E_ACCESSDENIED;
use windows::Win32::Media::MediaFoundation::{
    IMFActivate, IMFAttributes, IMFMediaSource, IMFMediaType, IMFSample, IMFSourceReader,
    MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE,
    MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID, MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK,
    MF_E_HW_MFT_FAILED_START_STREAMING, MF_E_INVALIDMEDIATYPE, MF_E_SHUTDOWN, MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED,
    MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED, MF_LOW_LATENCY, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_MT_VIDEO_NOMINAL_RANGE, MF_MT_YUV_MATRIX, MF_SOURCE_READER_CURRENT_TYPE_INDEX,
    MF_SOURCE_READER_DISCONNECT_MEDIASOURCE_ON_SHUTDOWN, MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_SOURCE_READERF_ERROR, MF_SOURCE_READERF_NATIVEMEDIATYPECHANGED, MF_VERSION, MFMediaType_Video,
    MFNominalRange_0_255, MFSampleExtension_DeviceTimestamp, MFVideoFormat_NV12, MFVideoFormat_RGB32,
    MFVideoTransferMatrix_BT601, MFVideoTransferMatrix_BT709,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoTaskMemFree};
use windows::core::{GUID, HRESULT, PWSTR};

use crate::{Access, Device, Format, How, Matrix, Picture, Pixels, Problem, Read, Source, Stopper, System};

mod media_foundation;
use media_foundation::{
    MFCreateAttributes, MFCreateMediaType, MFCreateSourceReaderFromMediaSource, MFEnumDeviceSources, MFGetSystemTime,
    MFStartup,
};

/// The reader's name for a device's first stream of pictures.
const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
/// `ERROR_NOT_FOUND`, as a result.
const NOT_FOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);
/// Errors a reader can give when the device was taken out.
const GONE: [HRESULT; 3] = [HRESULT(0x8007_048F_u32 as i32), HRESULT(0x8007_0651_u32 as i32), NOT_FOUND];

static ERROR_LOGGER: OnceLock<fn(&str)> = OnceLock::new();

/// Sends Media Foundation's camera diagnostics to the application's log.
pub fn log_errors_with(logger: fn(&str)) {
    let _ = ERROR_LOGGER.set(logger);
}

#[derive(Default)]
pub(crate) struct Windows;

/// Media Foundation, started once for the program, and COM on the calling thread: both must be
/// before any call below. False when Media Foundation isn't there (a Windows "N" edition
/// without the Media Feature Pack), which the log says once with the library that is missing.
fn ready() -> bool {
    if let Some(library) = media_foundation::missing() {
        static SAID: OnceLock<()> = OnceLock::new();
        SAID.get_or_init(|| log_words(&missing_words(library)));
        return false;
    }
    static STARTED: OnceLock<bool> = OnceLock::new();
    thread_local! {
        static COM: () = {
            // SAFETY: COM is set up on this thread, one of this crate's own, which makes no
            // window and so takes the multithreaded kind. It stays until the thread ends; a
            // thread that had COM already keeps what it had.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        };
    }
    COM.with(|()| ());
    // SAFETY: starts Media Foundation with the version this was built against; it is never
    // shut down, as devices may be read until the program ends.
    *STARTED.get_or_init(|| unsafe { MFStartup(MF_VERSION, 0) }.is_ok())
}

/// A string attribute, as Media Foundation allocates it.
fn string(attributes: &IMFAttributes, key: &GUID) -> Option<String> {
    let mut text = PWSTR::null();
    let mut length = 0u32;
    // SAFETY: both out pointers are to locals; on success `text` is a string of `length`
    // characters allocated for the caller, read before it is freed with the allocator
    // Media Foundation used.
    unsafe {
        attributes.GetAllocatedString(key, &mut text, &mut length).ok()?;
        let said = String::from_utf16_lossy(std::slice::from_raw_parts(text.0, length as usize));
        CoTaskMemFree(Some(text.0.cast()));
        Some(said)
    }
}

/// Attributes that ask for video capture devices.
fn capture_attributes(count: u32) -> Option<IMFAttributes> {
    let mut attributes = None;
    // SAFETY: the out pointer is to a local; the key and value are constants of the right kind.
    unsafe {
        MFCreateAttributes(&mut attributes, count).ok()?;
        let attributes = attributes?;
        attributes
            .SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)
            .ok()?;
        Some(attributes)
    }
}

/// How a device is connected, from the bus its symbolic link names (`\\?\usb#vid_…`).
fn how(link: &str) -> How {
    let link = link.to_ascii_lowercase();
    if link.starts_with(r"\\?\usb#") {
        How::Usb
    } else if link.starts_with(r"\\?\pci#") {
        How::Card
    } else {
        How::Other
    }
}

/// The log's line where Media Foundation isn't there.
fn missing_words(library: &str) -> String {
    format!(
        "Windows has no {library}, so no camera or capture card can be used: Media Foundation is missing, as on an N \
         edition of Windows without the Media Feature Pack"
    )
}

impl System for Windows {
    fn lacks(&self) -> Option<Problem> {
        media_foundation::missing().map(|_| Problem::NoMediaFoundation)
    }

    /// Windows says it only when a camera is opened: each is, until one opens, without asking it
    /// for a picture.
    fn access(&self, try_one: bool) -> Access {
        if !try_one || !ready() {
            return Access::Unknown;
        }
        let mut heard = Access::Unknown;
        for device in self.devices() {
            match source(&device.id) {
                Ok(source) => {
                    // SAFETY: the source was made just above and is used by nothing else.
                    let _ = unsafe { source.Shutdown() };
                    return Access::Allowed;
                }
                Err(error) if error.code() == E_ACCESSDENIED => heard = Access::Refused,
                Err(_) => {}
            }
        }
        heard
    }

    fn devices(&self) -> Vec<Device> {
        if !ready() {
            return Vec::new();
        }
        let Some(attributes) = capture_attributes(1) else { return Vec::new() };
        let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count = 0u32;
        let mut found = Vec::new();
        // SAFETY: the out pointers are to locals. On success `list` is an array of `count`
        // activation objects allocated for the caller: each is taken out (and so released when
        // dropped) before the array is freed.
        unsafe {
            if MFEnumDeviceSources(&attributes, &mut list, &mut count).is_err() || list.is_null() {
                return found;
            }
            for at in 0..count as usize {
                let Some(activate) = (*list.add(at)).take() else { continue };
                let name = string(&activate, &MF_DEVSOURCE_ATTRIBUTE_FRIENDLY_NAME);
                let link = string(&activate, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK);
                if let (Some(name), Some(link)) = (name, link) {
                    found.push(Device { how: how(&link), id: link, name, sound: false });
                }
            }
            CoTaskMemFree(Some(list.cast()));
        }
        found
    }

    fn open(&self, device: &Device) -> Result<Box<dyn Source>, Problem> {
        if !ready() {
            return Err(self.lacks().unwrap_or(Problem::Unavailable));
        }
        open(&device.id).map(|open| Box::new(open) as Box<dyn Source>).map_err(|error| open_problem(&error))
    }
}

/// An error as the log says it: Windows' words and its number.
fn said(error: &windows::core::Error) -> String {
    format!("{} ({:#010x})", error.message(), error.code().0)
}

fn log_error(error: &windows::core::Error) {
    log_words(&said(error));
}

fn log_words(message: &str) {
    if let Some(log) = ERROR_LOGGER.get() {
        log(message);
    } else {
        eprintln!("[capture] {message}");
    }
}

/// What went wrong while opening the device.
fn open_problem(error: &windows::core::Error) -> Problem {
    if error.code() == NOT_FOUND {
        log_error(error);
        return Problem::DetailsNotFound;
    }
    match problem(error) {
        Read::Failed(problem) => problem,
        // Listed a moment ago and gone at the open, or a device with no format to read.
        _ => Problem::Windows(said(error)),
    }
}

/// What an error while reading the device means.
fn problem(error: &windows::core::Error) -> Read {
    let code = error.code();
    if code == MF_E_HW_MFT_FAILED_START_STREAMING || code == MF_E_VIDEO_RECORDING_DEVICE_PREEMPTED {
        Read::Failed(Problem::InUse)
    } else if code == E_ACCESSDENIED {
        Read::Failed(Problem::Refused)
    } else if code == MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED || code == MF_E_SHUTDOWN || GONE.contains(&code) {
        if code == NOT_FOUND {
            log_error(error);
        }
        Read::Gone
    } else {
        Read::Failed(Problem::Windows(said(error)))
    }
}

/// What the reader's current type says of the pictures it hands over.
#[derive(Clone, Copy)]
struct Shape {
    width: u32,
    height: u32,
    rate: Option<(u32, u32)>,
    kind: Kind,
    /// Bytes from one row to the next, as the type says; `None` when it doesn't.
    stride: Option<i32>,
    matrix: Matrix,
    full_range: bool,
    /// The device's own name for what it sends.
    format: &'static str,
}

#[derive(Clone, Copy)]
enum Kind {
    Nv12,
    Rgb32,
}

fn kind(subtype: GUID) -> Option<Kind> {
    // Compared, not matched: Media Foundation's names aren't upper case, which patterns lint.
    if subtype == MFVideoFormat_NV12 {
        Some(Kind::Nv12)
    } else if subtype == MFVideoFormat_RGB32 {
        Some(Kind::Rgb32)
    } else {
        None
    }
}

fn matrix(code: Option<u32>, height: u32) -> Matrix {
    match code.map(|code| code as i32) {
        Some(code) if code == MFVideoTransferMatrix_BT709.0 => Matrix::Bt709,
        Some(code) if code == MFVideoTransferMatrix_BT601.0 => Matrix::Bt601,
        _ => Matrix::for_height(height),
    }
}

fn full_range(code: Option<u32>) -> bool {
    code == Some(MFNominalRange_0_255.0 as u32)
}

/// A subtype's four letters, for the log: `YUY2`, `MJPG`; `RGB` for the numbered ones.
fn four_letters(subtype: GUID) -> &'static str {
    match &subtype.data1.to_le_bytes() {
        b"YUY2" => "YUY2",
        b"UYVY" => "UYVY",
        b"NV12" => "NV12",
        b"MJPG" => "MJPG",
        b"H264" => "H264",
        b"I420" => "I420",
        b"YV12" => "YV12",
        [_, 0, 0, 0] => "RGB",
        _ => "other",
    }
}

/// A 64-bit attribute that holds two numbers: a size, or a rate.
fn pair(kind: &IMFMediaType, key: &GUID) -> Option<(u32, u32)> {
    // SAFETY: reads one attribute into a local.
    let both = unsafe { kind.GetUINT64(key) }.ok()?;
    Some(((both >> 32) as u32, both as u32))
}

fn subtype(kind: &IMFMediaType) -> Option<GUID> {
    // SAFETY: reads one attribute into a local.
    unsafe { kind.GetGUID(&MF_MT_SUBTYPE) }.ok()
}

/// A device open: its reader, and the source under it, kept so it can be shut down.
struct Open {
    reader: IMFSourceReader,
    source: IMFMediaSource,
    shape: Shape,
    offered: IMFMediaType,
}

/// The source, for the thread that lets a waiting read go.
struct Shut(IMFMediaSource);

// SAFETY: Media Foundation's media sources are free-threaded: `Shutdown` is documented to be
// callable from any thread, and it is the only call made through this.
unsafe impl Send for Shut {}
// SAFETY: as above; the reference only ever calls `Shutdown`.
unsafe impl Sync for Shut {}

impl Shut {
    fn shut(&self) {
        // SAFETY: shutting a media source down is allowed from any thread, and makes the read
        // waiting on it return.
        let _ = unsafe { self.0.Shutdown() };
    }
}

/// Says which step an error came from, keeping its number.
fn at<T>(step: &str, result: windows::core::Result<T>) -> windows::core::Result<T> {
    result.map_err(|error| windows::core::Error::new(error.code(), format!("{step}: {}", error.message())))
}

/// The device's media source: from the system's list of devices, as it is found there now.
fn source(link: &str) -> windows::core::Result<IMFMediaSource> {
    let gone = || windows::core::Error::from(MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED);
    let attributes = capture_attributes(1).ok_or_else(gone)?;
    let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0u32;
    let mut found = None;
    // SAFETY: as in `devices`: the array's objects are each taken out, and so released, before
    // the array is freed.
    unsafe {
        at("listing the devices", MFEnumDeviceSources(&attributes, &mut list, &mut count))?;
        if list.is_null() {
            return Err(gone());
        }
        for index in 0..count as usize {
            let Some(activate) = (*list.add(index)).take() else { continue };
            let its = string(&activate, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_SYMBOLIC_LINK);
            if found.is_none() && its.as_deref() == Some(link) {
                found = Some(activate);
            }
        }
        CoTaskMemFree(Some(list.cast()));
        let activate = found.ok_or_else(gone)?;
        at("opening the device", activate.ActivateObject::<IMFMediaSource>())
    }
}

fn open(link: &str) -> windows::core::Result<Open> {
    let source = source(link)?;
    // SAFETY: Media Foundation is started and COM set up on this thread (`ready`, by the caller).
    let made = unsafe { reader(&source) };
    if made.is_err() {
        // Nothing else will: a source left open keeps the device.
        // SAFETY: the source was made just above and is used by nothing else.
        let _ = unsafe { source.Shutdown() };
    }
    made
}

/// A reader on `source`, set to the best of the device's formats.
///
/// # Safety
/// Called with Media Foundation started and COM set up on this thread.
unsafe fn reader(source: &IMFMediaSource) -> windows::core::Result<Open> {
    // SAFETY: every call takes interfaces made here and out pointers to locals.
    unsafe {
        let mut settings = None;
        MFCreateAttributes(&mut settings, 3)?;
        let settings = settings.ok_or_else(|| windows::core::Error::from(E_ACCESSDENIED))?;
        // Decoders and converters, where one is needed at all, hold no pictures back; the
        // converter repacks formats such as YUY2 as NV12.
        settings.SetUINT32(&MF_LOW_LATENCY, 1)?;
        settings.SetUINT32(&MF_SOURCE_READER_ENABLE_ADVANCED_VIDEO_PROCESSING, 1)?;
        // The source is shut down here, when the device is closed, not by the reader.
        settings.SetUINT32(&MF_SOURCE_READER_DISCONNECT_MEDIASOURCE_ON_SHUTDOWN, 1)?;
        let reader = at("making the reader", MFCreateSourceReaderFromMediaSource(source, &settings))?;

        let mut native = Vec::new();
        for at in 0..512 {
            let Ok(offered) = reader.GetNativeMediaType(VIDEO, at) else { break };
            let Some(subtype) = subtype(&offered) else { continue };
            let Some((width, height)) = pair(&offered, &MF_MT_FRAME_SIZE) else { continue };
            let rate = pair(&offered, &MF_MT_FRAME_RATE).filter(|rate| rate.1 > 0).unwrap_or((30, 1));
            let uncompressed = matches!(
                &subtype.data1.to_le_bytes(),
                b"NV12" | b"YUY2" | b"UYVY" | b"I420" | b"IYUV" | b"YV12" | b"YVYU" | b"NV21" | b"P010" | b"P016"
            ) || subtype == MFVideoFormat_RGB32;
            native.push((Format { width, height, rate, uncompressed }, offered, subtype));
        }
        // For otherwise equal modes, choose the one the reader can hand over as-is.
        native.sort_by_key(|(_, _, subtype)| *subtype == MFVideoFormat_NV12);
        let formats: Vec<Format> = native.iter().map(|(format, ..)| *format).collect();
        let chosen = crate::choose(&formats).ok_or_else(|| {
            windows::core::Error::new(
                MF_E_INVALIDMEDIATYPE,
                format!("the device offers no format ({} listed)", native.len()),
            )
        })?;
        let (format, offered, offered_as) = &native[chosen];
        at("choosing the format", reader.SetCurrentMediaType(VIDEO, None, offered))?;
        if *offered_as != MFVideoFormat_NV12 {
            let asked = MFCreateMediaType()?;
            asked.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            asked.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
            asked.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(format.width) << 32) | u64::from(format.height))?;
            if let Some(rate) = pair(offered, &MF_MT_FRAME_RATE) {
                asked.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(rate.0) << 32) | u64::from(rate.1))?;
            }
            // Preserve explicit matrix and range when repacking YUV samples.
            for key in [MF_MT_YUV_MATRIX, MF_MT_VIDEO_NOMINAL_RANGE] {
                if let Ok(value) = offered.GetUINT32(&key) {
                    asked.SetUINT32(&key, value)?;
                }
            }
            let set = reader.SetCurrentMediaType(VIDEO, None, &asked);
            // A native RGB32 stream still has a usable picture if the reader refuses NV12.
            if *offered_as != MFVideoFormat_RGB32 {
                at("asking Windows for NV12", set)?;
            }
        }
        let shape = at("reading the format", shape(&reader, offered))?;
        Ok(Open { reader, source: source.clone(), shape, offered: offered.clone() })
    }
}

/// What the reader hands over now.
///
/// # Safety
/// Called with Media Foundation started and COM set up on this thread.
unsafe fn shape(reader: &IMFSourceReader, offered: &IMFMediaType) -> windows::core::Result<Shape> {
    let invalid = || windows::core::Error::from(MF_E_VIDEO_RECORDING_DEVICE_INVALIDATED);
    // SAFETY: reads the reader's current type and attributes of it into locals.
    unsafe {
        let now = reader.GetCurrentMediaType(VIDEO)?;
        let kind = subtype(&now).and_then(kind).ok_or_else(invalid)?;
        let (width, height) = pair(&now, &MF_MT_FRAME_SIZE).ok_or_else(invalid)?;
        let rate = pair(&now, &MF_MT_FRAME_RATE).filter(|rate| rate.1 > 0);
        let stride = now.GetUINT32(&MF_MT_DEFAULT_STRIDE).ok().map(|stride| stride as i32);
        let native = reader.GetNativeMediaType(VIDEO, MF_SOURCE_READER_CURRENT_TYPE_INDEX.0 as u32).ok();
        let native = native.as_ref().unwrap_or(offered);
        let attribute =
            |key: &GUID| now.GetUINT32(key).ok().filter(|&value| value != 0).or_else(|| native.GetUINT32(key).ok());
        let matrix = matrix(attribute(&MF_MT_YUV_MATRIX), height);
        let full_range = full_range(attribute(&MF_MT_VIDEO_NOMINAL_RANGE));
        let format = subtype(native).or_else(|| subtype(&now)).map_or("other", four_letters);
        Ok(Shape { width, height, rate, kind, stride, matrix, full_range, format })
    }
}

/// How long before now the device's driver says it took the picture: its own stamp, on the
/// clock Media Foundation's time is read from.
fn age(sample: &IMFSample) -> Option<Duration> {
    // SAFETY: reads one attribute into a local, and the system's time.
    let (taken, now) = unsafe { (sample.GetUINT64(&MFSampleExtension_DeviceTimestamp).ok()?, MFGetSystemTime()) };
    let ago = now.checked_sub(i64::try_from(taken).ok()?)?;
    // A stamp from another clock is no measure: a picture is never minutes old, nor from ahead.
    (0..600_000_000).contains(&ago).then(|| Duration::from_nanos(ago as u64 * 100))
}

impl Source for Open {
    fn read(&mut self, on: &mut dyn FnMut(&Picture<'_>)) -> Read {
        let (mut flags, mut stamp, mut sample) = (0u32, 0i64, None);
        // SAFETY: the out pointers are to locals; the call waits for the device's next picture
        // (or until its source is shut down).
        let read =
            unsafe { self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut stamp), Some(&mut sample)) };
        let arrived = Instant::now();
        if let Err(error) = read {
            return problem(&error);
        }
        if flags & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32 != 0 {
            return Read::Gone;
        }
        if flags & (MF_SOURCE_READERF_NATIVEMEDIATYPECHANGED.0 | MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0) as u32
            != 0
        {
            // SAFETY: on this device's thread, as `shape` asks.
            match unsafe { shape(&self.reader, &self.offered) } {
                Ok(shape) => self.shape = shape,
                Err(error) => return problem(&error),
            }
        }
        let Some(sample) = sample else { return Read::Nothing };
        let shape = self.shape;
        let age = age(&sample);
        // SAFETY: the buffer is locked for as long as `bytes` is used, and unlocked after; the
        // lock gives a pointer to `length` bytes that stay put meanwhile.
        unsafe {
            let Ok(buffer) = sample.ConvertToContiguousBuffer() else { return Read::Nothing };
            let (mut start, mut length) = (std::ptr::null_mut(), 0u32);
            if buffer.Lock(&mut start, None, Some(&mut length)).is_err() {
                return Read::Nothing;
            }
            if start.is_null() {
                let _ = buffer.Unlock();
                return Read::Nothing;
            }
            let bytes = std::slice::from_raw_parts(start, length as usize);
            let (w, h) = (shape.width as usize, shape.height as usize);
            let pitch = |least: usize| shape.stride.map_or(least, |stride| stride.unsigned_abs() as usize).max(least);
            let pixels = match shape.kind {
                Kind::Nv12 => {
                    let row = w.div_ceil(2) * 2;
                    // A 2D buffer's linear lock may remove its native padding.
                    let tight = h.checked_add(h.div_ceil(2)).and_then(|rows| rows.checked_mul(row));
                    let pitch = if tight == Some(bytes.len()) { row } else { pitch(row) };
                    pitch.checked_mul(h).and_then(|at| bytes.split_at_checked(at)).map(|(luma, chroma)| {
                        Pixels::TwoPlanes { luma, luma_pitch: pitch, chroma, chroma_pitch: pitch }
                    })
                }
                // Windows' own four-byte pixels come last row first unless the type says its
                // rows go down.
                Kind::Rgb32 => Some(Pixels::Bgrx {
                    rows: bytes,
                    pitch: pitch(w * 4),
                    bottom_up: shape.stride.is_none_or(|s| s < 0),
                }),
            };
            if let Some(pixels) = pixels {
                on(&Picture {
                    width: shape.width,
                    height: shape.height,
                    pixels,
                    matrix: shape.matrix,
                    full_range: shape.full_range,
                    fallback: matches!(shape.kind, Kind::Rgb32).then_some("Media Foundation refused NV12"),
                    rate: shape.rate,
                    arrived,
                    age,
                    format: shape.format,
                });
            }
            let _ = buffer.Unlock();
        }
        Read::Picture
    }

    fn stopper(&self) -> Stopper {
        let source = Shut(self.source.clone());
        Box::new(move || source.shut())
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: the source was made by this object; shut down, it lets the device go, so
        // another program (or this one, again) can open it.
        let _ = unsafe { self.source.Shutdown() };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Media::MediaFoundation::{MFNominalRange_16_235, MFNominalRange_Unknown};

    #[test]
    fn camera_details_not_found_is_an_open_failure() {
        let error = windows::core::Error::from(NOT_FOUND);
        assert_eq!(open_problem(&error), Problem::DetailsNotFound);
        assert!(said(&error).ends_with("(0x80070490)"));
    }

    #[test]
    fn camera_details_not_found_while_reading_means_unplugged() {
        let error = windows::core::Error::from(NOT_FOUND);
        assert!(matches!(problem(&error), Read::Gone));
    }

    #[test]
    fn media_foundation_matrix_and_range_follow_the_type() {
        assert_eq!(matrix(Some(MFVideoTransferMatrix_BT601.0 as u32), 1080), Matrix::Bt601);
        assert_eq!(matrix(Some(MFVideoTransferMatrix_BT709.0 as u32), 480), Matrix::Bt709);
        assert_eq!(matrix(None, 719), Matrix::Bt601);
        assert_eq!(matrix(Some(0), 720), Matrix::Bt709);
        assert!(full_range(Some(MFNominalRange_0_255.0 as u32)));
        assert!(!full_range(Some(MFNominalRange_16_235.0 as u32)));
        assert!(!full_range(Some(MFNominalRange_Unknown.0 as u32)));
        assert!(!full_range(None));
    }
}
