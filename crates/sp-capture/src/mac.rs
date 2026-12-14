//! A Mac: capture devices through AVFoundation. A session of one device hands each picture to
//! a queue of its own, as two planes (the form cameras and capture devices give, which the
//! system doesn't then convert); the device's thread here takes the newest and turns it into
//! colours only if it is wanted.
//!
//! macOS asks the person once whether SoftPresenter may use the camera (the app's Info.plist
//! says why, `NSCameraUsageDescription`). Until they answer, and if they refuse, a device says
//! it isn't allowed, and is tried again by itself.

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
use objc2_core_media::{CMClock, CMSampleBuffer};
use objc2_core_video::{
    CVImageBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBaseAddressOfPlane, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetBytesPerRowOfPlane, CVPixelBufferGetHeight, CVPixelBufferGetHeightOfPlane,
    CVPixelBufferGetPixelFormatType, CVPixelBufferGetPlaneCount, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVPixelBufferPixelFormatTypeKey,
    kCVPixelFormatType_32BGRA, kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
};
use objc2_foundation::{NSBundle, NSDictionary, NSNumber, NSString};

use crate::{Device, How, Matrix, Picture, Pixels, Problem, Read, Source, Stopper, System};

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
        allowed()?;
        open(&device.id).map(|open| Box::new(open) as Box<dyn Source>)
    }
}

/// Whether the person lets this app use cameras. Not asked yet, they are asked now (once: the
/// system's own window), and the answer is found at a later try.
fn allowed() -> Result<(), Problem> {
    static ASKED: AtomicBool = AtomicBool::new(false);
    let video = video().ok_or(Problem::Refused)?;
    // SAFETY: reads what the person has answered, asking nothing.
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(video) };
    if status == AVAuthorizationStatus::Authorized {
        return Ok(());
    }
    if status == AVAuthorizationStatus::NotDetermined && says_why() && !ASKED.swap(true, Ordering::Relaxed) {
        let answered = RcBlock::new(|_granted: Bool| {});
        // SAFETY: asks the person, with a block that needs nothing kept alive; the app's
        // Info.plist says why (`says_why`), without which the system would end the app.
        unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(video, &answered) };
    }
    Err(Problem::Refused)
}

/// Whether the app may ask at all: a program must say in its Info.plist why it wants the camera
/// (`NSCameraUsageDescription`), or the system ends it at the question. The app's bundle says
/// it; a bare program (a development run) has no such file and never asks, and is let in only
/// if what started it already is.
fn says_why() -> bool {
    NSBundle::mainBundle().objectForInfoDictionaryKey(&NSString::from_str("NSCameraUsageDescription")).is_some()
}

/// A picture on its way from the system's queue to the device's thread.
struct Taken {
    buffer: CFRetained<CVImageBuffer>,
    arrived: Instant,
    age: Option<Duration>,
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
            let _ = self.ivars().try_send(Taken { buffer, arrived, age });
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
    stop: Arc<AtomicBool>,
}

fn open(id: &str) -> Result<Open, Problem> {
    let gone = || Problem::Other("the device has gone".to_owned());
    // SAFETY: the calls below are AVFoundation's own way to read one device: each takes live
    // objects made here, on this thread, which holds them until the device is closed.
    unsafe {
        let device = AVCaptureDevice::deviceWithUniqueID(&NSString::from_str(id)).ok_or_else(gone)?;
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
            return Err(Problem::Other("the device can't be read as pictures".to_owned()));
        }
        session.addInput(&input);
        session.addOutput(&output);
        // Chosen once the output is in the session: only then does it know what the device gives.
        // Two planes if the device's pictures can come so (they nearly always can), else four
        // bytes a pixel.
        let two_planes = NSNumber::new_u32(kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange);
        let offered = output.availableVideoCVPixelFormatTypes();
        let format = if offered.iter().any(|kind| kind.as_u32() == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange) {
            two_planes
        } else {
            NSNumber::new_u32(kCVPixelFormatType_32BGRA)
        };
        let key: &CFString = kCVPixelBufferPixelFormatTypeKey;
        // CFString and NSString are toll-free bridged: the same object, usable as either.
        let key = &*std::ptr::from_ref(key).cast::<NSString>();
        let settings: Retained<NSDictionary<NSString, AnyObject>> =
            NSDictionary::from_slices(&[key], &[format.as_ref() as &AnyObject]);
        output.setVideoSettings(Some(&settings));
        session.startRunning();
        Ok(Open {
            session,
            output,
            device,
            _delegate: delegate,
            _queue: queue,
            pictures,
            stop: Arc::new(AtomicBool::new(false)),
        })
    }
}

/// A pixel buffer locked for reading, and unlocked when this is let go.
struct Locked<'a>(&'a CVImageBuffer);

impl<'a> Locked<'a> {
    fn read(buffer: &'a CVImageBuffer) -> Option<Locked<'a>> {
        // SAFETY: the buffer is alive; it is locked for reading, and unlocked when the value
        // made here is dropped.
        let locked = unsafe { CVPixelBufferLockBaseAddress(buffer, CVPixelBufferLockFlags::ReadOnly) } == 0;
        locked.then_some(Locked(buffer))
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
        let taken = match self.pictures.recv_timeout(WAIT) {
            Ok(taken) => taken,
            Err(RecvTimeoutError::Disconnected) => return Read::Gone,
            // SAFETY: a plain getter on the live device.
            Err(RecvTimeoutError::Timeout) if unsafe { self.device.isConnected() } => return Read::Nothing,
            Err(RecvTimeoutError::Timeout) => return Read::Gone,
        };
        let buffer: &CVImageBuffer = &taken.buffer;
        let (width, height) = (CVPixelBufferGetWidth(buffer) as u32, CVPixelBufferGetHeight(buffer) as u32);
        let kind = CVPixelBufferGetPixelFormatType(buffer);
        let Some(locked) = Locked::read(buffer) else { return Read::Nothing };
        let (pixels, format) =
            if kind == kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange && CVPixelBufferGetPlaneCount(buffer) == 2 {
                let (Some((luma, luma_pitch)), Some((chroma, chroma_pitch))) =
                    (locked.plane(Some(0)), locked.plane(Some(1)))
                else {
                    return Read::Nothing;
                };
                (Pixels::TwoPlanes { luma, luma_pitch, chroma, chroma_pitch }, "NV12")
            } else if kind == kCVPixelFormatType_32BGRA {
                let Some((rows, pitch)) = locked.plane(None) else { return Read::Nothing };
                (Pixels::Bgrx { rows, pitch, bottom_up: false }, "BGRA")
            } else {
                return Read::Nothing;
            };
        on(&Picture {
            width,
            height,
            pixels,
            matrix: Matrix::for_height(height),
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
