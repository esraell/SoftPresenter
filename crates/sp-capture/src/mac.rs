//! A Mac: capture devices through AVFoundation. A session of one device hands each picture to
//! a queue of its own, as IOSurface-backed BGRA for Metal, or NV12 if that path cannot be used.
//!
//! macOS asks the person once whether SoftPresenter may use the camera (the app's Info.plist
//! says why, `NSCameraUsageDescription`). Until they answer, and if they refuse, a device says
//! so, and is tried again by itself. Refused once, the question never comes again: only System
//! Settings changes the answer.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchRetained};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_av_foundation::{
    AVAuthorizationStatus, AVCaptureConnection, AVCaptureDevice, AVCaptureDeviceInput, AVCaptureOutput,
    AVCaptureSession, AVCaptureVideoDataOutput, AVCaptureVideoDataOutputSampleBufferDelegate, AVMediaTypeVideo,
};
use objc2_core_foundation::{CFRetained, CFString};
use objc2_core_media::{
    CMClock, CMSampleBuffer, kCMFormatDescriptionExtension_YCbCrMatrix, kCMFormatDescriptionYCbCrMatrix_ITU_R_601_4,
    kCMFormatDescriptionYCbCrMatrix_ITU_R_709_2,
};
use objc2_core_video::{
    CVImageBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight, CVPixelBufferGetHeightOfPlane,
    CVPixelBufferGetPixelFormatType, CVPixelBufferGetPlaneCount, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVPixelBufferIOSurfacePropertiesKey,
    kCVPixelBufferMetalCompatibilityKey, kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA,
    kCVPixelFormatType_420YpCbCr8BiPlanarFullRange, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
};
use objc2_foundation::{NSBundle, NSDictionary, NSNumber, NSString};

use crate::{Access, Device, How, Matrix, Picture, Pixels, Problem, Read, Source, Stopper, System};

unsafe extern "C-unwind" {
    // The result is borrowed from the pixel buffer. Only its presence matters here, so
    // there is no need to bind the IOSurface type or retain the surface separately.
    #[link_name = "CVPixelBufferGetIOSurface"]
    fn pixel_buffer_io_surface(buffer: *const std::ffi::c_void) -> *mut std::ffi::c_void;
}

#[derive(Default)]
pub(crate) struct Mac;

/// How long a read waits for a picture before it looks whether the device is still there.
const WAIT: Duration = Duration::from_millis(250);

/// How a device is connected, from the four letters the system gives its transport.
fn how(transport: i32) -> How {
    match &transport.to_be_bytes() {
        b"usb " => How::Usb,
        b"bltn" => How::BuiltIn,
        b"pci " | b"thun" | b"1394" => How::Card,
        _ => How::Other,
    }
}

/// The system's name for pictures, as a media type.
fn video() -> Option<&'static NSString> {
    // SAFETY: a constant string of AVFoundation's, there on every macOS this runs on.
    unsafe { AVMediaTypeVideo }
}

impl System for Mac {
    fn access(&self, _: bool) -> Access {
        access()
    }

    fn ask(&self) {
        ask();
    }

    fn devices(&self) -> Vec<Device> {
        let Some(video) = video() else { return Vec::new() };
        // SAFETY: lists the devices that give pictures; it opens none and asks the person
        // nothing. The older call, because the newer one names kinds of device that older
        // systems this runs on don't have.
        #[allow(deprecated)]
        let found = unsafe { AVCaptureDevice::devicesWithMediaType(video) };
        found
            .iter()
            .map(|device| {
                // SAFETY: plain getters on a live device.
                let (id, name, transport) =
                    unsafe { (device.uniqueID(), device.localizedName(), device.transportType()) };
                Device { id: id.to_string(), name: name.to_string(), how: how(transport), sound: false }
            })
            .collect()
    }

    fn open(&self, device: &Device) -> Result<Box<dyn Source>, Problem> {
        // Not asked yet, the person is asked now; the answer is found at a later try.
        ask();
        access().problem().map_or(Ok(()), Err)?;
        open(&device.id).map(|open| Box::new(open) as Box<dyn Source>)
    }
}

/// The system's question was brought up in this run.
static ASKED: AtomicBool = AtomicBool::new(false);

/// What the person has answered, asking nothing.
fn access() -> Access {
    let Some(video) = video() else { return Access::Refused };
    // SAFETY: reads what the person has answered, asking nothing.
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(video) };
    match status {
        AVAuthorizationStatus::Authorized => Access::Allowed,
        AVAuthorizationStatus::Restricted => Access::Restricted,
        // A bare program can't ask, so it is let in only if what started it is.
        AVAuthorizationStatus::NotDetermined if !says_why() => Access::Refused,
        AVAuthorizationStatus::NotDetermined if ASKED.load(Ordering::Relaxed) => Access::Asking,
        AVAuthorizationStatus::NotDetermined => Access::NotAsked,
        _ => Access::Refused,
    }
}

/// Has the system ask the person, if they have never been asked: its own window, once.
fn ask() {
    if access() != Access::NotAsked || ASKED.swap(true, Ordering::Relaxed) {
        return;
    }
    let Some(video) = video() else { return };
    let answered = RcBlock::new(|_granted: Bool| crate::answered());
    // SAFETY: asks the person, with a block that needs nothing kept alive; the app's Info.plist
    // says why (`says_why`, looked at by `access`), without which the system would end the app.
    unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(video, &answered) };
}

/// Whether the app may ask at all: a program must say in its Info.plist why it wants the camera
/// (`NSCameraUsageDescription`), or the system ends it at the question. The app's bundle says
/// it; a bare program (a development run) has no such file and never asks, and is let in only
/// if what started it already is.
fn says_why() -> bool {
    NSBundle::mainBundle().objectForInfoDictionaryKey(&NSString::from_str("NSCameraUsageDescription")).is_some()
}

/// An AVFoundation picture whose memory can be imported by the screens.
#[derive(Clone)]
pub struct Surface {
    buffer: CFRetained<CVImageBuffer>,
    fallback: Arc<AtomicBool>,
    reading: Arc<std::sync::Mutex<()>>,
}

// SAFETY: the buffer is retained across threads and AVFoundation cannot recycle it until
// all holds are released. The app only reads its pixels and locks the base address read-only,
// under a mutex shared by clones.
unsafe impl Send for Surface {}
// SAFETY: as above. Reading the base address is confined to this crate's synchronous call.
unsafe impl Sync for Surface {}

impl std::fmt::Debug for Surface {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Surface").finish_non_exhaustive()
    }
}

impl Surface {
    fn new(buffer: &CFRetained<CVImageBuffer>, fallback: &Arc<AtomicBool>) -> Option<Self> {
        if CVPixelBufferGetPixelFormatType(buffer) != kCVPixelFormatType_32BGRA {
            return None;
        }
        // SAFETY: the buffer is retained for this call and the returned pointer is only
        // checked for null.
        if unsafe { pixel_buffer_io_surface(CFRetained::as_ptr(buffer).as_ptr().cast()) }.is_null() {
            return None;
        }
        Some(Self { buffer: buffer.clone(), fallback: Arc::clone(fallback), reading: Arc::default() })
    }

    pub fn buffer(&self) -> CFRetained<CVImageBuffer> {
        self.buffer.clone()
    }

    /// The screens couldn't use this buffer. Returns true on the first request for this session.
    pub fn request_fallback(&self) -> bool {
        !self.fallback.swap(true, Ordering::Relaxed)
    }

    pub fn size(&self) -> (u32, u32) {
        (CVPixelBufferGetWidth(&self.buffer) as u32, CVPixelBufferGetHeight(&self.buffer) as u32)
    }

    pub fn with_rows<R>(&self, read: impl FnOnce(&[u8], usize) -> R) -> Option<R> {
        let _reading = self.reading.lock().ok()?;
        let locked = Locked::read(&self.buffer)?;
        let (rows, pitch) = locked.plane(None)?;
        let (width, height) = self.size();
        let row = (width as usize).checked_mul(4)?;
        if pitch < row || rows.len() < pitch.checked_mul(height as usize)? {
            return None;
        }
        Some(read(rows, pitch))
    }
}

fn matrix(sample: &CMSampleBuffer) -> Option<Matrix> {
    // SAFETY: the sample and its format description are live and the extension key is static.
    let value = unsafe { sample.format_description()?.extension(kCMFormatDescriptionExtension_YCbCrMatrix) }?;
    let name = value.downcast_ref::<CFString>()?;
    // SAFETY: both names are static Core Media strings.
    let (sd, hd) =
        unsafe { (kCMFormatDescriptionYCbCrMatrix_ITU_R_601_4, kCMFormatDescriptionYCbCrMatrix_ITU_R_709_2) };
    if name == sd {
        Some(Matrix::Bt601)
    } else if name == hd {
        Some(Matrix::Bt709)
    } else {
        None
    }
}

/// A picture on its way from the system's queue to the device's thread.
struct Taken {
    buffer: CFRetained<CVImageBuffer>,
    arrived: Instant,
    age: Option<Duration>,
    matrix: Option<Matrix>,
}

// SAFETY: a pixel buffer is reference-counted across threads by Core Video, and is only read
// (locked read-only) by the one thread that takes it from the channel.
unsafe impl Send for Taken {}

define_class!(
    // SAFETY:
    // - NSObject has no subclassing requirements.
    // - `Delegate` does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "SoftPresenterCaptureDelegate"]
    #[ivars = SyncSender<Taken>]
    struct Delegate;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for Delegate {}

    // SAFETY: the method's selector, arguments and return match the protocol's.
    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for Delegate {
        /// A picture came: it is handed on if the device's thread is ready for one, else let
        /// go (the next is newer).
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn came(&self, _output: &AVCaptureOutput, sample: &CMSampleBuffer, _connection: &AVCaptureConnection) {
            let arrived = Instant::now();
            // SAFETY: reads the live sample's picture (retained for us) and its time, and the
            // host clock that time is on.
            let (buffer, age) = unsafe {
                (sample.image_buffer(), CMClock::host_time_clock().time().seconds() - sample.presentation_time_stamp().seconds())
            };
            let Some(buffer) = buffer else { return };
            let age = (age.is_finite() && (0.0..60.0).contains(&age)).then(|| Duration::from_secs_f64(age));
            let matrix = if CVPixelBufferGetPixelFormatType(&buffer) == kCVPixelFormatType_32BGRA {
                None
            } else {
                matrix(sample)
            };
            let _ = self.ivars().try_send(Taken { buffer, arrived, age, matrix });
        }
    }
);

impl Delegate {
    fn new(pictures: SyncSender<Taken>) -> Retained<Delegate> {
        let this = Delegate::alloc().set_ivars(pictures);
        // SAFETY: NSObject's plain initialiser.
        unsafe { msg_send![super(this), init] }
    }
}

/// A device open: its session running, and the pictures its queue hands on.
struct Open {
    session: Retained<AVCaptureSession>,
    output: Retained<AVCaptureVideoDataOutput>,
    device: Retained<AVCaptureDevice>,
    _delegate: Retained<Delegate>,
    _queue: DispatchRetained<DispatchQueue>,
    pictures: Receiver<Taken>,
    nv12: Option<u32>,
    /// Set by the screens' renderer if it couldn't import BGRA.
    copy_needed: Arc<AtomicBool>,
    fallback: Option<&'static str>,
    stop: Arc<AtomicBool>,
    /// When it was last looked at whether the app may still use it.
    allowed_at: Instant,
}

/// How often an open device looks at whether the app may still use it.
const ALLOWED_EVERY: Duration = Duration::from_secs(1);

fn open(id: &str) -> Result<Open, Problem> {
    // SAFETY: the calls below are AVFoundation's own way to read one device: each takes live
    // objects made here, on this thread, which holds them until the device is closed.
    unsafe {
        let device = AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(id)).ok_or(Problem::MissingDevice)?;
        let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device).map_err(|error| {
            if device.isInUseByAnotherApplication() {
                Problem::InUse
            } else {
                Problem::Other(error.localizedDescription().to_string())
            }
        })?;
        let session = AVCaptureSession::new();
        let output = AVCaptureVideoDataOutput::new();
        // A picture the device's thread hasn't taken yet is let go for the newer one.
        output.setAlwaysDiscardsLateVideoFrames(true);
        let (hand_on, pictures) = sync_channel(1);
        let delegate = Delegate::new(hand_on);
        let queue = DispatchQueue::new("com.softpresenter.capture", None);
        output.setSampleBufferDelegate_queue(Some(ProtocolObject::from_ref(&*delegate)), Some(&queue));
        if !session.canAddInput(&input) || !session.canAddOutput(&output) {
            return Err(Problem::UnsupportedFormat);
        }
        session.addInput(&input);
        session.addOutput(&output);
        // The output knows which formats it can give only once it is in the session.
        let offered = output.availableVideoCVPixelFormatTypes();
        let supports = |format| offered.iter().any(|kind| kind.as_u32() == format);
        let nv12 = [kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, kCVPixelFormatType_420YpCbCr8BiPlanarFullRange]
            .into_iter()
            .find(|&format| supports(format));
        let (format, fallback) = if supports(kCVPixelFormatType_32BGRA) {
            (kCVPixelFormatType_32BGRA, None)
        } else {
            (nv12.ok_or(Problem::UnsupportedFormat)?, Some("AVFoundation doesn't offer BGRA"))
        };
        output.setVideoSettings(Some(&settings(format)));
        session.startRunning();
        Ok(Open {
            session,
            output,
            device,
            _delegate: delegate,
            _queue: queue,
            pictures,
            nv12,
            copy_needed: Arc::new(AtomicBool::new(false)),
            fallback,
            stop: Arc::new(AtomicBool::new(false)),
            allowed_at: Instant::now(),
        })
    }
}

/// Output attributes for one format. Metal and IOSurface attributes apply to BGRA.
fn settings(format: u32) -> Retained<NSDictionary<NSString, AnyObject>> {
    let string = |key: &'static CFString| {
        // SAFETY: CFString and NSString are toll-free bridged.
        unsafe { &*std::ptr::from_ref(key).cast::<NSString>() }
    };
    let value = NSNumber::new_u32(format);
    // SAFETY: the keys are static strings defined by Core Video.
    let key = string(unsafe { kCVPixelBufferPixelFormatTypeKey });
    if format != kCVPixelFormatType_32BGRA {
        return NSDictionary::from_slices(&[key], &[value.as_ref() as &AnyObject]);
    }
    let metal = NSNumber::new_bool(true);
    let properties: Retained<NSDictionary<NSString, AnyObject>> = NSDictionary::new();
    // SAFETY: the keys are static strings defined by Core Video.
    let (metal_key, surface_key) =
        unsafe { (string(kCVPixelBufferMetalCompatibilityKey), string(kCVPixelBufferIOSurfacePropertiesKey)) };
    NSDictionary::from_slices(
        &[key, metal_key, surface_key],
        &[value.as_ref() as &AnyObject, metal.as_ref(), properties.as_ref()],
    )
}

/// A pixel buffer locked for reading, and unlocked when this is let go.
struct Locked<'a>(&'a CVImageBuffer);

impl<'a> Locked<'a> {
    fn read(buffer: &'a CVImageBuffer) -> Option<Locked<'a>> {
        // SAFETY: the buffer is alive; it is locked for reading, and unlocked when the value
        // made here is dropped.
        let locked = unsafe { CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) } == 0;
        if locked { Some(Locked(buffer)) } else { None }
    }

    /// One plane's bytes: `rows` rows, each starting `pitch` after the last.
    fn plane(&self, plane: Option<usize>) -> Option<(&[u8], usize)> {
        let buffer = self.0;
        let (base, pitch, rows) = match plane {
            Some(plane) => (
                CVPixelBufferGetBaseAddressOfPlane(buffer, plane),
                CVPixelBufferGetBytesPerRowOfPlane(buffer, plane),
                CVPixelBufferGetHeightOfPlane(buffer, plane),
            ),
            None => (
                CVPixelBufferGetBaseAddress(buffer),
                CVPixelBufferGetBytesPerRow(buffer),
                CVPixelBufferGetHeight(buffer),
            ),
        };
        if base.is_null() || pitch == 0 || rows == 0 {
            return None;
        }
        // SAFETY: while locked, a plane's base address points at its rows of `pitch` bytes,
        // which stay valid and unchanged until the unlock, when `self` is dropped, after the
        // slice borrowed from it is let go.
        Some((unsafe { std::slice::from_raw_parts(base.cast::<u8>(), pitch.checked_mul(rows)?) }, pitch))
    }
}

impl Drop for Locked<'_> {
    fn drop(&mut self) {
        // SAFETY: unlocks the lock taken in `read`, with the same flags.
        unsafe { CVPixelBufferUnlockBaseAddress(self.0, CVPixelBufferLockFlags::ReadOnly) };
    }
}

impl Open {
    fn fall_back(&mut self, why: &'static str) {
        if let Some(format) = self.nv12 {
            // SAFETY: the output is live on its owning thread and offers this format.
            unsafe { self.output.setVideoSettings(Some(&settings(format))) };
        }
        self.fallback = Some(why);
    }

    /// Pictures a second, as the device is set now.
    fn rate(&self) -> Option<(u32, u32)> {
        // SAFETY: a plain getter on the live device.
        let each = unsafe { self.device.activeVideoMinFrameDuration() };
        let (value, scale) = (u32::try_from(each.value).ok()?, u32::try_from(each.timescale).ok()?);
        (value > 0 && scale > 0).then_some((scale, value))
    }
}

impl Source for Open {
    fn read(&mut self, on: &mut dyn FnMut(&Picture<'_>)) -> Read {
        if self.stop.load(Ordering::Relaxed) {
            return Read::Gone;
        }
        // The permission can be taken back while it is open, which AVFoundation doesn't tell: the
        // pictures stop, or go on black.
        if self.allowed_at.elapsed() >= ALLOWED_EVERY {
            self.allowed_at = Instant::now();
            if let Some(problem) = access().problem() {
                return Read::Failed(problem);
            }
        }
        let taken = match self.pictures.recv_timeout(WAIT) {
            Ok(taken) => taken,
            Err(RecvTimeoutError::Disconnected) => return Read::Gone,
            // SAFETY: a plain getter on the live device.
            Err(RecvTimeoutError::Timeout) if unsafe { self.device.isConnected() } => return Read::Nothing,
            Err(RecvTimeoutError::Timeout) => return Read::Gone,
        };
        let buffer = &taken.buffer;
        let (width, height) = (CVPixelBufferGetWidth(buffer) as u32, CVPixelBufferGetHeight(buffer) as u32);
        let kind = CVPixelBufferGetPixelFormatType(buffer);
        let full_range = kind == kCVPixelFormatType_420YpCbCr8BiPlanarFullRange;
        let nv12 = full_range || kind == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange;
        let surface = if kind == kCVPixelFormatType_32BGRA && self.fallback.is_none() {
            if self.copy_needed.load(Ordering::Relaxed) {
                self.fall_back("the screens couldn't import BGRA into Metal");
                None
            } else {
                let surface = Surface::new(buffer, &self.copy_needed);
                if surface.is_none() {
                    self.fall_back("AVFoundation delivered BGRA without an IOSurface");
                }
                surface
            }
        } else {
            None
        };
        let locked;
        let (pixels, format) = if let Some(surface) = surface.as_ref() {
            (Pixels::Surface(surface), "BGRA")
        } else if nv12 && CVPixelBufferGetPlaneCount(buffer) == 2 {
            let Some(hold) = Locked::read(buffer) else { return Read::Nothing };
            locked = hold;
            let (Some((luma, luma_pitch)), Some((chroma, chroma_pitch))) =
                (locked.plane(Some(0)), locked.plane(Some(1)))
            else {
                return Read::Nothing;
            };
            (Pixels::TwoPlanes { luma, luma_pitch, chroma, chroma_pitch }, "NV12")
        } else if kind == kCVPixelFormatType_32BGRA && self.nv12.is_none() {
            let Some(hold) = Locked::read(buffer) else { return Read::Nothing };
            locked = hold;
            let Some((rows, pitch)) = locked.plane(None) else { return Read::Nothing };
            (Pixels::Bgrx { rows, pitch, bottom_up: false }, "BGRA")
        } else {
            // A BGRA picture already queued while the output switched to NV12.
            return Read::Nothing;
        };
        on(&Picture {
            width,
            height,
            pixels,
            matrix: taken.matrix.unwrap_or_else(|| Matrix::for_height(height)),
            full_range,
            fallback: self.fallback,
            rate: self.rate(),
            arrived: taken.arrived,
            age: taken.age,
            format,
        });
        Read::Picture
    }

    fn stopper(&self) -> Stopper {
        let stop = Arc::clone(&self.stop);
        Box::new(move || stop.store(true, Ordering::Relaxed))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: stops the session made in `open` and takes its delegate away, on the thread
        // that made them; the device is then free for another program.
        unsafe {
            self.output.setSampleBufferDelegate_queue(None, None);
            self.session.stopRunning();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_foundation::CFDictionary;
    use objc2_core_video::CVPixelBufferCreate;

    #[test]
    fn iosurface_bgra_is_selected_for_metal() {
        let make = |backed: bool| {
            let settings = settings(kCVPixelFormatType_32BGRA);
            let mut result = std::ptr::null_mut();
            // SAFETY: NSDictionary and CFDictionary are toll-free bridged. The dictionary
            // contains the pixel buffer attributes, and the out pointer is to a local.
            let status = unsafe {
                let attributes = &*std::ptr::from_ref(&*settings).cast::<CFDictionary>();
                CVPixelBufferCreate(
                    None,
                    16,
                    16,
                    kCVPixelFormatType_32BGRA,
                    backed.then_some(attributes),
                    std::ptr::NonNull::from(&mut result),
                )
            };
            assert_eq!(status, 0);
            // SAFETY: on success Core Video returned a reference owned by the caller.
            unsafe { CFRetained::from_raw(std::ptr::NonNull::new(result).expect("pixel buffer")) }
        };
        let fallback = Arc::new(AtomicBool::new(false));
        assert!(Surface::new(&make(false), &fallback).is_none());
        let surface = Surface::new(&make(true), &fallback).expect("IOSurface-backed BGRA takes the Metal path");
        assert!(surface.request_fallback());
        assert!(fallback.load(Ordering::Relaxed));
        assert!(!surface.request_fallback());
    }
}
