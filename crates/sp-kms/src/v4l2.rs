//! A memory-to-memory video decoder of Linux's (V4L2), as far as two kinds need one: a
//! stateful H.264 decoder (a Raspberry Pi 4's `bcm2835-codec-decode`, `/dev/video10`), and a
//! stateless HEVC decoder that is told everything about each picture with a request of the
//! media device's (a Raspberry Pi 5's and 4's `rpi-hevc-dec`, `/dev/video19`). The decoder's
//! buffers are the kernel's, mapped into this process; the rest of the crate drives it through
//! [`Device`] (`chip.rs`, `hevc_chip.rs`), with no `unsafe` code of its own.
//!
//! This is the only module of the crate with `unsafe` code: the ioctls (each passes a structure
//! of the kernel's layout, checked below for its size, which is also in each ioctl's number) and
//! the mapping of the buffers. What keeps a mapping sound is who may touch the memory when:
//!
//! - A buffer queued to the decoder is the decoder's: it reads it (an access unit to decode) or
//!   writes it (a picture). [`Device::queue`] takes the [`Buffer`] itself, and keeps it out of
//!   reach until [`Device::dequeue`] (or [`Device::stream`] off) gives it back. So no slice of
//!   a buffer's memory can be held while the decoder may write it.
//! - A buffer given back is the caller's. The display may read it at the same time (a picture
//!   on a plane), which only reads; so may a stateless decoder, for the pictures predicted
//!   from the one in it.
//! - What a control is set to is read by the kernel during the call that sets it, from bytes
//!   that are borrowed for that call ([`Device::set_controls`]).
//! - A request that was queued is never closed before the decoder is done with it
//!   ([`Request`]): not a matter of this process's memory, but of the kernel's, which faults
//!   on a Raspberry Pi otherwise.
//! - A mapping lasts as long as its [`Buffer`]: the kernel keeps the memory while it is mapped,
//!   whatever else lets it go (the device closed, or the buffer freed).
//!
//! Layouts are the 64-bit kernel's (arm64, x86-64), little-endian.

use std::fs::File;
use std::io;
use std::num::NonZeroUsize;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use nix::errno::Errno;
use nix::libc;

/// A four-character code, as V4L2 and DRM name formats.
pub(crate) const fn fourcc(code: &[u8; 4]) -> u32 {
    (code[0] as u32) | ((code[1] as u32) << 8) | ((code[2] as u32) << 16) | ((code[3] as u32) << 24)
}

pub(crate) const H264: u32 = fourcc(b"H264");
pub(crate) const NV12: u32 = fourcc(b"NV12");
/// HEVC as a stateless decoder takes it: each picture's slices, parsed by whoever hands them.
pub(crate) const HEVC_SLICES: u32 = fourcc(b"S265");
/// NV12, and the same with ten bits a value (three values in four bytes), in columns 128 bytes
/// wide, each column's lines of brightness followed by its lines of colour pairs: what a
/// Raspberry Pi's HEVC decoder writes, and its display shows (`V4L2_PIX_FMT_NV12_COL128`,
/// `…_NV12_10_COL128`).
pub(crate) const NV12_COLUMNS: u32 = fourcc(b"NC12");
pub(crate) const NV12_10_COLUMNS: u32 = fourcc(b"NC30");

/// `V4L2_CID_STATELESS_HEVC_SPS` and those after it.
pub(crate) const HEVC_SEQUENCE: u32 = 0x00a4_0a90;
pub(crate) const HEVC_PICTURE_SET: u32 = HEVC_SEQUENCE + 1;
pub(crate) const HEVC_SLICE_ARRAY: u32 = HEVC_SEQUENCE + 2;
pub(crate) const HEVC_SCALING: u32 = HEVC_SEQUENCE + 3;
pub(crate) const HEVC_DECODE: u32 = HEVC_SEQUENCE + 4;
pub(crate) const HEVC_DECODE_MODE: u32 = HEVC_SEQUENCE + 5;
pub(crate) const HEVC_START_CODE: u32 = HEVC_SEQUENCE + 6;
/// `V4L2_STATELESS_HEVC_DECODE_MODE_FRAME_BASED`, `V4L2_STATELESS_HEVC_START_CODE_NONE`.
pub(crate) const HEVC_BY_FRAME: i32 = 1;
pub(crate) const HEVC_NO_START_CODE: i32 = 0;

/// `V4L2_EVENT_EOS`, `V4L2_EVENT_SOURCE_CHANGE`.
pub(crate) const EVENT_END: u32 = 2;
pub(crate) const EVENT_SOURCE_CHANGE: u32 = 5;

/// `V4L2_CID_MIN_BUFFERS_FOR_CAPTURE`.
pub(crate) const MIN_BUFFERS_FOR_CAPTURE: u32 = 0x0098_0927;

/// `V4L2_BUF_FLAG_ERROR`, `V4L2_BUF_FLAG_LAST`.
pub(crate) const FLAG_ERROR: u32 = 0x40;
pub(crate) const FLAG_LAST: u32 = 0x0010_0000;

/// `V4L2_BUF_TYPE_VIDEO_CAPTURE`, `…_CAPTURE_MPLANE`, `…_OUTPUT_MPLANE`.
const TYPE_CAPTURE: u32 = 1;
const TYPE_CAPTURE_MPLANE: u32 = 9;
const TYPE_OUTPUT_MPLANE: u32 = 10;
/// `V4L2_MEMORY_MMAP`.
const MEMORY_MMAP: u32 = 1;
/// `V4L2_FIELD_NONE`.
const FIELD_NONE: u32 = 1;
/// `V4L2_SEL_TGT_COMPOSE`.
const SELECTION_COMPOSE: u32 = 0x0100;
/// `V4L2_DEC_CMD_START`, `V4L2_DEC_CMD_STOP`.
const DECODER_START: u32 = 0;
const DECODER_STOP: u32 = 1;
/// `V4L2_BUF_FLAG_REQUEST_FD`.
const FLAG_REQUEST: u32 = 0x0080_0000;
/// `V4L2_CTRL_WHICH_REQUEST_VAL`.
const WHICH_REQUEST: u32 = 0x0f01_0000;
/// `V4L2_CAP_VIDEO_M2M_MPLANE`, `V4L2_CAP_STREAMING`, `V4L2_CAP_DEVICE_CAPS`.
const CAP_M2M_MPLANE: u32 = 0x0000_4000;
const CAP_STREAMING: u32 = 0x0400_0000;
const CAP_DEVICE_CAPS: u32 = 0x8000_0000;

/// One of a memory-to-memory device's two queues: OUTPUT takes what is to be decoded, CAPTURE
/// gives the pictures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Queue {
    Output,
    Capture,
}

impl Queue {
    fn kind(self) -> u32 {
        match self {
            Queue::Output => TYPE_OUTPUT_MPLANE,
            Queue::Capture => TYPE_CAPTURE_MPLANE,
        }
    }
}

// The kernel's structures (include/uapi/linux/videodev2.h), with what this module sets or reads.

#[repr(C)]
struct Capability {
    driver: [u8; 16],
    card: [u8; 32],
    bus_info: [u8; 32],
    version: u32,
    capabilities: u32,
    device_caps: u32,
    reserved: [u32; 3],
}

/// `struct v4l2_format`: its type, then a union of 200 bytes that starts at 8 (it holds
/// pointers). Of the union only `v4l2_pix_format_mplane` is used, read and written at its
/// fields' places (it is a packed structure).
#[repr(C)]
struct RawFormat {
    kind: u32,
    _align: u32,
    raw: [u8; 200],
}

/// Places in `v4l2_pix_format_mplane`.
mod mplane {
    pub(super) const WIDTH: usize = 0;
    pub(super) const HEIGHT: usize = 4;
    pub(super) const PIXELFORMAT: usize = 8;
    pub(super) const FIELD: usize = 12;
    /// `plane_fmt[0]`: its `sizeimage`, then its `bytesperline`.
    pub(super) const SIZEIMAGE: usize = 20;
    pub(super) const BYTESPERLINE: usize = 24;
    pub(super) const NUM_PLANES: usize = 180;
}

impl RawFormat {
    fn zeroed(kind: u32) -> RawFormat {
        RawFormat { kind, _align: 0, raw: [0; 200] }
    }
    fn get(&self, at: usize) -> u32 {
        u32::from_ne_bytes([self.raw[at], self.raw[at + 1], self.raw[at + 2], self.raw[at + 3]])
    }
    fn set(&mut self, at: usize, value: u32) {
        self.raw[at..at + 4].copy_from_slice(&value.to_ne_bytes());
    }
    fn read(&self) -> Format {
        Format {
            fourcc: self.get(mplane::PIXELFORMAT),
            width: self.get(mplane::WIDTH),
            height: self.get(mplane::HEIGHT),
            bytesperline: self.get(mplane::BYTESPERLINE),
            sizeimage: self.get(mplane::SIZEIMAGE),
            planes: self.raw[mplane::NUM_PLANES],
        }
    }
}

#[repr(C)]
struct RequestBuffers {
    count: u32,
    kind: u32,
    memory: u32,
    capabilities: u32,
    flags: u8,
    reserved: [u8; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Plane {
    bytesused: u32,
    length: u32,
    /// A union: for MMAP buffers its first four bytes are the offset to map.
    m: u64,
    data_offset: u32,
    reserved: [u32; 11],
}

#[repr(C)]
struct RawBuffer {
    index: u32,
    kind: u32,
    bytesused: u32,
    flags: u32,
    field: u32,
    _align: u32,
    /// `struct timeval`: seconds, microseconds.
    timestamp: [i64; 2],
    timecode: [u32; 4],
    sequence: u32,
    memory: u32,
    /// For a multi-planar queue, the planes (`length` of them).
    planes: *mut Plane,
    length: u32,
    reserved2: u32,
    request_fd: i32,
    _end: u32,
}

#[repr(C)]
struct ExportBuffer {
    kind: u32,
    index: u32,
    plane: u32,
    flags: u32,
    fd: i32,
    reserved: [u32; 11],
}

#[repr(C)]
struct Control {
    id: u32,
    value: i32,
}

/// `struct v4l2_ext_control` (packed in the kernel): a control's id, the size of what it
/// points at (0 for a plain number), then a union of eight bytes, a number or a pointer.
#[repr(C, packed)]
struct ExtControl {
    id: u32,
    size: u32,
    reserved2: u32,
    value: u64,
}

/// `struct v4l2_ext_controls`.
#[repr(C)]
struct ExtControls {
    which: u32,
    count: u32,
    error_idx: u32,
    request_fd: i32,
    reserved: u32,
    controls: *mut ExtControl,
}

#[repr(C)]
struct EventSubscription {
    kind: u32,
    id: u32,
    flags: u32,
    reserved: [u32; 5],
}

#[repr(C)]
struct RawEvent {
    kind: u32,
    _align: u32,
    data: [u64; 8],
    pending: u32,
    sequence: u32,
    timestamp: [i64; 2],
    id: u32,
    reserved: [u32; 8],
}

#[repr(C)]
struct Selection {
    kind: u32,
    target: u32,
    flags: u32,
    /// left, top, width, height.
    rect: [u32; 4],
    reserved: [u32; 9],
}

#[repr(C)]
struct DecoderCommand {
    cmd: u32,
    flags: u32,
    raw: [u32; 16],
}

// The sizes the kernel's 64-bit structures have. A wrong size would also give a wrong ioctl
// number, which the kernel refuses (ENOTTY), so a mistake can't pass a short structure.
const _: () = {
    assert!(cfg!(target_pointer_width = "64") && cfg!(target_endian = "little"));
    assert!(size_of::<Capability>() == 104);
    assert!(size_of::<RawFormat>() == 208);
    assert!(size_of::<RequestBuffers>() == 20);
    assert!(size_of::<Plane>() == 64);
    assert!(size_of::<RawBuffer>() == 88);
    assert!(size_of::<ExportBuffer>() == 64);
    assert!(size_of::<Control>() == 8);
    assert!(size_of::<ExtControl>() == 20);
    assert!(size_of::<ExtControls>() == 32 && std::mem::offset_of!(ExtControls, controls) == 24);
    assert!(std::mem::offset_of!(RawBuffer, request_fd) == 80 && std::mem::offset_of!(RawBuffer, flags) == 12);
    assert!(size_of::<EventSubscription>() == 32);
    assert!(size_of::<RawEvent>() == 136);
    assert!(size_of::<Selection>() == 64);
    assert!(size_of::<DecoderCommand>() == 72);
};

nix::ioctl_read!(vidioc_querycap, b'V', 0, Capability);
nix::ioctl_readwrite!(vidioc_g_fmt, b'V', 4, RawFormat);
nix::ioctl_readwrite!(vidioc_s_fmt, b'V', 5, RawFormat);
nix::ioctl_readwrite!(vidioc_reqbufs, b'V', 8, RequestBuffers);
nix::ioctl_readwrite!(vidioc_querybuf, b'V', 9, RawBuffer);
nix::ioctl_readwrite!(vidioc_qbuf, b'V', 15, RawBuffer);
nix::ioctl_readwrite!(vidioc_expbuf, b'V', 16, ExportBuffer);
nix::ioctl_readwrite!(vidioc_dqbuf, b'V', 17, RawBuffer);
nix::ioctl_write_ptr!(vidioc_streamon, b'V', 18, libc::c_int);
nix::ioctl_write_ptr!(vidioc_streamoff, b'V', 19, libc::c_int);
nix::ioctl_readwrite!(vidioc_g_ctrl, b'V', 27, Control);
nix::ioctl_readwrite!(vidioc_s_ext_ctrls, b'V', 72, ExtControls);
nix::ioctl_read!(vidioc_dqevent, b'V', 89, RawEvent);
nix::ioctl_write_ptr!(vidioc_subscribe_event, b'V', 90, EventSubscription);
nix::ioctl_readwrite!(vidioc_g_selection, b'V', 94, Selection);
nix::ioctl_readwrite!(vidioc_decoder_cmd, b'V', 96, DecoderCommand);
// The media device's (include/uapi/linux/media.h): a request is made, as a file of its own,
// and then queued.
nix::ioctl_read!(media_ioc_request_alloc, b'|', 0x05, libc::c_int);
nix::ioctl_none!(media_request_ioc_queue, b'|', 0x80);
nix::ioctl_none!(media_request_ioc_reinit, b'|', 0x81);

/// What a control is set to ([`Device::set_controls`]).
#[derive(Clone, Copy)]
pub(crate) enum Setting<'a> {
    Number(i32),
    /// One of the kernel's structures, or an array of them, as its bytes.
    Bytes(&'a [u8]),
}

/// The media device a stateless decoder's requests are made on (`/dev/mediaN`).
pub(crate) struct Media(File);

/// What a decoder is told about one picture, gathered before it is queued: the controls set
/// with it, and the buffer queued with it, are the picture's alone. A file of the kernel's.
///
/// **It must stay open until the decoder is done with it** ([`Request::done`]): a Raspberry
/// Pi's driver lets a request go inside its interrupt handler when the request's file is
/// closed by then, and the kernel faults there (seen on a Pi 5, kernel 6.12.109, on
/// 19 Dec 2026: only a restart brought its decoder back). So a request that was queued is
/// never closed by being dropped: it is used again once done ([`Request::again`]), or closed
/// with [`Request::close_done`], which refuses one that is not done; one dropped before that
/// stays open for the rest of the program's life. Its number is also above its decoder's
/// ([`Media::request`]), so that when the program ends, however it ends, the kernel closes
/// the decoder first, which waits for every picture it was handed.
pub(crate) struct Request {
    fd: Option<OwnedFd>,
    queued: bool,
}

impl Media {
    pub(crate) fn open(path: &Path) -> io::Result<Media> {
        Ok(Media(File::options().read(true).write(true).custom_flags(libc::O_CLOEXEC).open(path)?))
    }

    /// A new request, for a picture handed to `device`.
    pub(crate) fn request(&self, device: &Device) -> io::Result<Request> {
        let mut fd: libc::c_int = -1;
        // SAFETY: the file is open, and `fd` is the `int` the kernel writes the new file to.
        unsafe { media_ioc_request_alloc(self.0.as_raw_fd(), &mut fd) }.map_err(said)?;
        if fd < 0 {
            return Err(io::Error::other("the media device gave no request"));
        }
        // SAFETY: the kernel made this descriptor for this call, and nothing else owns it.
        let mut made = unsafe { OwnedFd::from_raw_fd(fd) };
        if made.as_raw_fd() <= device.fd() {
            // (A lower number came free meanwhile: the request is given one above the device's.)
            // SAFETY: duplicates an open descriptor into a new one this call owns alone.
            let above = unsafe { libc::fcntl(made.as_raw_fd(), libc::F_DUPFD_CLOEXEC, device.fd() + 1) };
            if above < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: as above; the first one, of a request never queued, closes here.
            made = unsafe { OwnedFd::from_raw_fd(above) };
        }
        Ok(Request { fd: Some(made), queued: false })
    }
}

impl Request {
    fn raw(&self) -> libc::c_int {
        self.fd.as_ref().map_or(-1, AsRawFd::as_raw_fd)
    }

    /// Hands the request to the decoder: the picture is decoded with what was set in it.
    pub(crate) fn queue(&mut self) -> io::Result<()> {
        // (Counted as queued whatever the kernel answers: one it took in part is the
        // decoder's too.)
        self.queued = true;
        // SAFETY: the request's file is open; the call takes no argument.
        unsafe { media_request_ioc_queue(self.raw()) }.map_err(said)?;
        Ok(())
    }

    /// Whether the decoder is done with the request (true for one never queued). Waits up to
    /// `most` for it.
    pub(crate) fn done(&self, most: Duration) -> bool {
        use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
        let Some(fd) = self.fd.as_ref().filter(|_| self.queued) else { return true };
        let mut waiting = [PollFd::new(fd.as_fd(), PollFlags::POLLPRI)];
        let timeout = PollTimeout::try_from(most).unwrap_or(PollTimeout::MAX);
        let _ = poll(&mut waiting, timeout);
        // (An error is the kernel's word for a request that is not queued: one it refused.)
        waiting[0].revents().is_some_and(|events| events.intersects(PollFlags::POLLPRI | PollFlags::POLLERR))
    }

    /// Makes a request that is done ready for another picture. An error leaves it as it was.
    pub(crate) fn again(&mut self) -> io::Result<()> {
        if !self.done(Duration::ZERO) {
            return Err(io::Error::other("a request used again before the decoder was done with it"));
        }
        // SAFETY: the request's file is open; the call takes no argument.
        unsafe { media_request_ioc_reinit(self.raw()) }.map_err(said)?;
        self.queued = false;
        Ok(())
    }

    /// Closes a request the decoder is done with. One it is not done with comes back.
    pub(crate) fn close_done(mut self) -> Result<(), Request> {
        if !self.done(Duration::ZERO) {
            return Err(self);
        }
        self.queued = false;
        drop(self.fd.take());
        Ok(())
    }
}

impl Drop for Request {
    /// One never queued, or closed already, goes as any file does. One that was queued is
    /// left open (see the type's notes): whoever holds requests closes them once done.
    fn drop(&mut self) {
        if self.queued
            && let Some(fd) = self.fd.take()
        {
            std::mem::forget(fd);
        }
    }
}

/// A queue's format, as the device says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Format {
    pub(crate) fourcc: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// Of the first plane, the only one a decoder's single-buffer NV12 has.
    pub(crate) bytesperline: u32,
    pub(crate) sizeimage: u32,
    pub(crate) planes: u8,
}

/// What came with a buffer given back by the device.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Done {
    /// The bytes the device wrote (a picture's).
    pub(crate) bytes: u32,
    /// The time given with the access unit the picture was decoded from (`Device::queue`).
    pub(crate) micros: i64,
    pub(crate) flags: u32,
}

/// What the device is ready for ([`Device::wait`]).
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Ready {
    /// A picture can be taken (a CAPTURE buffer is done).
    pub(crate) picture: bool,
    /// An OUTPUT buffer is done with, so more can be fed.
    pub(crate) input: bool,
    pub(crate) event: bool,
    /// The device said a queue is not ready to be waited on (not streaming, or nothing queued).
    pub(crate) error: bool,
}

/// Which device made a buffer: a buffer is only queued back to its own.
static DEVICES: AtomicU64 = AtomicU64::new(1);

/// The memory of one of the device's buffers, mapped into this process; the buffer's while
/// the caller holds it (see the module's notes).
pub(crate) struct Buffer {
    device: u64,
    queue: Queue,
    index: u32,
    at: NonNull<u8>,
    len: usize,
}

// SAFETY: a `Buffer` is the only way to its mapped memory, and that memory is ordinary memory
// any thread may read and write; what keeps the device off it while it is held is that
// queuing it takes the `Buffer` itself (the module's notes).
unsafe impl Send for Buffer {}
// SAFETY: as for `Send`: `&Buffer` only reads, which any number of threads may do at once.
unsafe impl Sync for Buffer {}

impl Buffer {
    pub(crate) fn index(&self) -> u32 {
        self.index
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        // SAFETY: `at` is a mapping of `len` bytes made by `Device::request` and unmapped only
        // when this is dropped; while it is held here the device does not write it (it is
        // queued only by being moved into `Device::queue`).
        unsafe { std::slice::from_raw_parts(self.at.as_ptr(), self.len) }
    }

    pub(crate) fn bytes_mut(&mut self) -> &mut [u8] {
        // SAFETY: as for `bytes`, and `&mut self` makes this the only slice of the mapping.
        unsafe { std::slice::from_raw_parts_mut(self.at.as_ptr(), self.len) }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: the mapping was made by `mmap` with this place and length, and no slice of it
        // outlives `self`. (The kernel keeps the memory while anything else still holds it.)
        let _ = unsafe { nix::sys::mman::munmap(self.at.cast(), self.len) };
    }
}

/// An open memory-to-memory decoder, and the buffers it holds now.
pub(crate) struct Device {
    file: File,
    id: u64,
    /// The buffers queued to each queue, by index: the device's until it gives them back.
    output: Vec<Option<Buffer>>,
    capture: Vec<Option<Buffer>>,
    /// Left open for good ([`Device::park`]): its queues are not stopped as it goes.
    parked: bool,
}

/// An ioctl's error as an `io::Error`.
fn said(errno: Errno) -> io::Error {
    io::Error::from_raw_os_error(errno as i32)
}

impl Device {
    /// Opens a device file, for waiting on without blocking.
    pub(crate) fn open(path: &Path) -> io::Result<Device> {
        let file =
            File::options().read(true).write(true).custom_flags(libc::O_NONBLOCK | libc::O_CLOEXEC).open(path)?;
        let mut capability = Capability {
            driver: [0; 16],
            card: [0; 32],
            bus_info: [0; 32],
            version: 0,
            capabilities: 0,
            device_caps: 0,
            reserved: [0; 3],
        };
        // SAFETY: the file is open, and `capability` is a `v4l2_capability` the kernel fills.
        unsafe { vidioc_querycap(file.as_raw_fd(), &mut capability) }.map_err(said)?;
        let caps = if capability.capabilities & CAP_DEVICE_CAPS != 0 {
            capability.device_caps
        } else {
            capability.capabilities
        };
        if caps & CAP_M2M_MPLANE == 0 || caps & CAP_STREAMING == 0 {
            return Err(io::Error::other(format!("{} is not a memory-to-memory decoder", path.display())));
        }
        let id = DEVICES.fetch_add(1, Ordering::Relaxed);
        Ok(Device { file, id, output: Vec::new(), capture: Vec::new(), parked: false })
    }

    fn fd(&self) -> libc::c_int {
        self.file.as_raw_fd()
    }

    /// Sets a queue's format: a pixel format (or the coded one, for OUTPUT), a size, and for
    /// OUTPUT the bytes each buffer holds. Gives what the device made of it.
    pub(crate) fn set_format(
        &mut self,
        queue: Queue,
        fourcc: u32,
        size: (u32, u32),
        sizeimage: u32,
    ) -> io::Result<Format> {
        let mut format = RawFormat::zeroed(queue.kind());
        format.set(mplane::WIDTH, size.0);
        format.set(mplane::HEIGHT, size.1);
        format.set(mplane::PIXELFORMAT, fourcc);
        format.set(mplane::FIELD, FIELD_NONE);
        format.set(mplane::SIZEIMAGE, sizeimage);
        format.raw[mplane::NUM_PLANES] = 1;
        // SAFETY: `format` is a `v4l2_format` of a multi-planar type, which the kernel reads
        // and writes back.
        unsafe { vidioc_s_fmt(self.fd(), &mut format) }.map_err(said)?;
        Ok(format.read())
    }

    /// A queue's format now.
    pub(crate) fn format(&self, queue: Queue) -> io::Result<Format> {
        let mut format = RawFormat::zeroed(queue.kind());
        // SAFETY: as in `set_format`; the kernel fills it.
        unsafe { vidioc_g_fmt(self.fd(), &mut format) }.map_err(said)?;
        Ok(format.read())
    }

    /// The part of each picture that is shown (a 1080-line video is decoded 1088 lines tall),
    /// where the device says.
    pub(crate) fn visible(&self) -> Option<(u32, u32)> {
        // Drivers take the single-planar type for selections; some the multi-planar too.
        [TYPE_CAPTURE, TYPE_CAPTURE_MPLANE].into_iter().find_map(|kind| {
            let mut selection = Selection { kind, target: SELECTION_COMPOSE, flags: 0, rect: [0; 4], reserved: [0; 9] };
            // SAFETY: `selection` is a `v4l2_selection` the kernel fills.
            let asked = unsafe { vidioc_g_selection(self.fd(), &mut selection) };
            let [_, _, w, h] = selection.rect;
            (asked.is_ok() && w > 0 && h > 0).then_some((w, h))
        })
    }

    /// A control's value.
    pub(crate) fn control(&self, id: u32) -> io::Result<i32> {
        let mut control = Control { id, value: 0 };
        // SAFETY: `control` is a `v4l2_control` the kernel fills.
        unsafe { vidioc_g_ctrl(self.fd(), &mut control) }.map_err(said)?;
        Ok(control.value)
    }

    /// Sets controls, all or none: for the picture of `request`, or with none for the device
    /// as it stands (what holds for a whole stream).
    pub(crate) fn set_controls(&self, request: Option<&Request>, settings: &[(u32, Setting<'_>)]) -> io::Result<()> {
        // (Copies of the bytes, the kernel's to write: it puts each structure back as it took
        // it, with what it does not allow cleared.)
        let mut copies: Vec<Vec<u8>> = settings
            .iter()
            .map(|(_, setting)| match setting {
                Setting::Number(_) => Vec::new(),
                Setting::Bytes(bytes) => bytes.to_vec(),
            })
            .collect();
        let mut controls: Vec<ExtControl> = settings
            .iter()
            .zip(&mut copies)
            .map(|((id, setting), copy)| match setting {
                Setting::Number(value) => {
                    ExtControl { id: *id, size: 0, reserved2: 0, value: u64::from(*value as u32) }
                }
                Setting::Bytes(_) => {
                    ExtControl { id: *id, size: copy.len() as u32, reserved2: 0, value: copy.as_mut_ptr() as u64 }
                }
            })
            .collect();
        if settings
            .iter()
            .any(|(_, setting)| matches!(setting, Setting::Bytes(bytes) if bytes.len() > u32::MAX as usize))
        {
            return Err(io::Error::other("a control of too many bytes"));
        }
        let mut set = ExtControls {
            which: if request.is_some() { WHICH_REQUEST } else { 0 },
            count: controls.len() as u32,
            error_idx: 0,
            request_fd: request.map_or(0, Request::raw),
            reserved: 0,
            controls: controls.as_mut_ptr(),
        };
        // SAFETY: `set` is a `v4l2_ext_controls` whose `controls` points at `count` of the
        // kernel's `v4l2_ext_control`, alive for the call. Each of those is a number, or
        // points at `size` bytes of `copies`, which are this call's own, alive past it and
        // not otherwise touched during it; the kernel reads them (a 64-bit pointer fills the
        // union) and may write them back, within `size`.
        let set_so = unsafe { vidioc_s_ext_ctrls(self.fd(), &mut set) };
        drop(copies);
        set_so.map_err(said)?;
        Ok(())
    }

    /// Asks the device for `count` buffers on a queue (it may give more), and maps each.
    pub(crate) fn request(&mut self, queue: Queue, count: u32) -> io::Result<Vec<Buffer>> {
        let mut request = RequestBuffers {
            count,
            kind: queue.kind(),
            memory: MEMORY_MMAP,
            capabilities: 0,
            flags: 0,
            reserved: [0; 3],
        };
        // SAFETY: `request` is a `v4l2_requestbuffers`, which the kernel reads and writes back.
        unsafe { vidioc_reqbufs(self.fd(), &mut request) }.map_err(said)?;
        let mut buffers = Vec::with_capacity(request.count as usize);
        for index in 0..request.count {
            let mut planes = [Plane { bytesused: 0, length: 0, m: 0, data_offset: 0, reserved: [0; 11] }; 1];
            let mut buffer = raw_buffer(queue, index, &mut planes);
            // SAFETY: `buffer` is a `v4l2_buffer` of a multi-planar type whose `planes` points
            // at one `v4l2_plane` that outlives the call (`length` 1).
            unsafe { vidioc_querybuf(self.fd(), &mut buffer) }.map_err(said)?;
            let len = NonZeroUsize::new(planes[0].length as usize)
                .ok_or_else(|| io::Error::other("the decoder gave a buffer of no bytes"))?;
            // (Little-endian: the union's first four bytes are the low ones.)
            let offset = libc::off_t::from(planes[0].m as u32);
            // SAFETY: maps the buffer the kernel just described, at the offset it gave for it, as
            // new memory of its own (no address is asked for), shared with the device.
            let at = unsafe {
                nix::sys::mman::mmap(
                    None,
                    len,
                    nix::sys::mman::ProtFlags::PROT_READ | nix::sys::mman::ProtFlags::PROT_WRITE,
                    nix::sys::mman::MapFlags::MAP_SHARED,
                    self.file.as_fd(),
                    offset,
                )
            }
            .map_err(said)?;
            buffers.push(Buffer { device: self.id, queue, index, at: at.cast(), len: len.get() });
        }
        let held = match queue {
            Queue::Output => &mut self.output,
            Queue::Capture => &mut self.capture,
        };
        held.clear();
        held.resize_with(buffers.len(), || None);
        Ok(buffers)
    }

    /// A buffer's memory as a file descriptor another device can take (the display's).
    pub(crate) fn export(&self, buffer: &Buffer) -> io::Result<OwnedFd> {
        let mut export = ExportBuffer {
            kind: buffer.queue.kind(),
            index: buffer.index,
            plane: 0,
            flags: (libc::O_RDONLY | libc::O_CLOEXEC) as u32,
            fd: -1,
            reserved: [0; 11],
        };
        // SAFETY: `export` is a `v4l2_exportbuffer` the kernel reads and fills.
        unsafe { vidioc_expbuf(self.fd(), &mut export) }.map_err(said)?;
        if export.fd < 0 {
            return Err(io::Error::other("the decoder gave no file for a buffer"));
        }
        // SAFETY: the kernel made this descriptor for this call, and nothing else owns it.
        Ok(unsafe { OwnedFd::from_raw_fd(export.fd) })
    }

    /// Queues a buffer to the device: for OUTPUT, `used` bytes of it to decode, with a time
    /// the picture decoded from it comes back with. The device holds it until it is given
    /// back; refused, it comes back with the error.
    pub(crate) fn queue(&mut self, buffer: Buffer, used: u32, micros: i64) -> Result<(), (io::Error, Buffer)> {
        self.queue_with(buffer, used, micros, None)
    }

    /// [`Device::queue`], for an OUTPUT buffer that is one picture's, as part of `request`.
    pub(crate) fn queue_with(
        &mut self,
        buffer: Buffer,
        used: u32,
        micros: i64,
        request: Option<&Request>,
    ) -> Result<(), (io::Error, Buffer)> {
        let fd = self.fd();
        let held = match buffer.queue {
            Queue::Output => &mut self.output,
            Queue::Capture => &mut self.capture,
        };
        let index = buffer.index as usize;
        if buffer.device != self.id || held.get(index).is_none_or(Option::is_some) {
            return Err((io::Error::other("a buffer queued to a device that isn't its own"), buffer));
        }
        let used = used.min(buffer.len as u32);
        let mut planes =
            [Plane { bytesused: used, length: buffer.len as u32, m: 0, data_offset: 0, reserved: [0; 11] }; 1];
        let mut raw = raw_buffer(buffer.queue, buffer.index, &mut planes);
        raw.timestamp = [micros.div_euclid(1_000_000), micros.rem_euclid(1_000_000)];
        raw.field = FIELD_NONE;
        if let Some(request) = request {
            raw.flags |= FLAG_REQUEST;
            raw.request_fd = request.raw();
        }
        // SAFETY: `raw` is a `v4l2_buffer` for this device's buffer, with one plane that
        // outlives the call. From here the device may read or write the buffer's memory, so
        // the `Buffer` is kept where nothing can reach it until the device gives it back.
        match unsafe { vidioc_qbuf(fd, &mut raw) } {
            Ok(_) => {
                held[index] = Some(buffer);
                Ok(())
            }
            Err(errno) => Err((said(errno), buffer)),
        }
    }

    /// A buffer the device has finished with, if one is ready (it never waits).
    pub(crate) fn dequeue(&mut self, queue: Queue) -> io::Result<Option<(Buffer, Done)>> {
        let mut planes = [Plane { bytesused: 0, length: 0, m: 0, data_offset: 0, reserved: [0; 11] }; 1];
        let mut raw = raw_buffer(queue, 0, &mut planes);
        // SAFETY: as in `queue`; the kernel fills `raw` and the one plane.
        match unsafe { vidioc_dqbuf(self.fd(), &mut raw) } {
            Ok(_) => {}
            Err(Errno::EAGAIN) => return Ok(None),
            Err(errno) => return Err(said(errno)),
        }
        let held = match queue {
            Queue::Output => &mut self.output,
            Queue::Capture => &mut self.capture,
        };
        let buffer = held
            .get_mut(raw.index as usize)
            .and_then(Option::take)
            .ok_or_else(|| io::Error::other("the decoder gave back a buffer it was not given"))?;
        let [seconds, micros] = raw.timestamp;
        let done = Done { bytes: planes[0].bytesused, micros: seconds * 1_000_000 + micros, flags: raw.flags };
        Ok(Some((buffer, done)))
    }

    /// Starts or stops a queue. Stopped, every buffer queued to it is given back.
    pub(crate) fn stream(&mut self, queue: Queue, on: bool) -> io::Result<Vec<Buffer>> {
        let kind = queue.kind() as libc::c_int;
        // SAFETY: the argument is the queue's type, which the kernel reads.
        let done = unsafe { if on { vidioc_streamon(self.fd(), &kind) } else { vidioc_streamoff(self.fd(), &kind) } };
        done.map_err(said)?;
        if on {
            return Ok(Vec::new());
        }
        let held = match queue {
            Queue::Output => &mut self.output,
            Queue::Capture => &mut self.capture,
        };
        Ok(held.iter_mut().filter_map(Option::take).collect())
    }

    /// How many buffers of a queue the device holds now: queued to it, and not taken back
    /// (those it has finished with and not yet given back count too).
    pub(crate) fn queued(&self, queue: Queue) -> usize {
        let held = match queue {
            Queue::Output => &self.output,
            Queue::Capture => &self.capture,
        };
        held.iter().flatten().count()
    }

    /// Leaves the device open for as long as the process lives, and its queues as they are:
    /// for a decoder that has stopped answering, whose stopping and closing wait on it for
    /// many seconds and took the computer's other decoders with them (chip.rs). A second
    /// handle on the open file is made and never closed, so the kernel doesn't close the
    /// device when this one goes. False when no second handle could be made: the device is
    /// then stopped and closed as any other.
    pub(crate) fn park(&mut self) -> bool {
        match self.file.try_clone() {
            Ok(second) => {
                std::mem::forget(second);
                self.parked = true;
            }
            Err(_) => self.parked = false,
        }
        self.parked
    }

    /// Asks to be told of an event (`EVENT_…`).
    pub(crate) fn subscribe(&self, event: u32) -> io::Result<()> {
        let subscription = EventSubscription { kind: event, id: 0, flags: 0, reserved: [0; 5] };
        // SAFETY: `subscription` is a `v4l2_event_subscription` the kernel reads.
        unsafe { vidioc_subscribe_event(self.fd(), &subscription) }.map_err(said)?;
        Ok(())
    }

    /// The next event the device has said, if any.
    pub(crate) fn event(&self) -> io::Result<Option<u32>> {
        let mut event = RawEvent {
            kind: 0,
            _align: 0,
            data: [0; 8],
            pending: 0,
            sequence: 0,
            timestamp: [0; 2],
            id: 0,
            reserved: [0; 8],
        };
        // SAFETY: `event` is a `v4l2_event` the kernel fills.
        match unsafe { vidioc_dqevent(self.fd(), &mut event) } {
            Ok(_) => Ok(Some(event.kind)),
            Err(Errno::ENOENT | Errno::EAGAIN) => Ok(None),
            Err(errno) => Err(said(errno)),
        }
    }

    /// Tells the decoder the stream has ended: it gives every picture it still holds, the last
    /// marked `FLAG_LAST`.
    pub(crate) fn stop(&self) -> io::Result<()> {
        self.decoder_command(DECODER_STOP)
    }

    /// Tells the decoder another stream begins after one that ended ([`Device::stop`]): its
    /// pictures can be taken again (after the one marked `FLAG_LAST` the kernel gives none
    /// until told this).
    pub(crate) fn start(&self) -> io::Result<()> {
        self.decoder_command(DECODER_START)
    }

    fn decoder_command(&self, cmd: u32) -> io::Result<()> {
        let mut command = DecoderCommand { cmd, flags: 0, raw: [0; 16] };
        // SAFETY: `command` is a `v4l2_decoder_cmd` the kernel reads and writes back.
        unsafe { vidioc_decoder_cmd(self.fd(), &mut command) }.map_err(said)?;
        Ok(())
    }

    /// Waits up to `most` for the device to have something ready.
    pub(crate) fn wait(&self, most: Duration) -> io::Result<Ready> {
        use nix::poll::{PollFd, PollFlags, PollTimeout, poll};
        let flags = PollFlags::POLLIN | PollFlags::POLLOUT | PollFlags::POLLPRI;
        let mut waiting = [PollFd::new(self.file.as_fd(), flags)];
        let timeout = PollTimeout::try_from(most).unwrap_or(PollTimeout::MAX);
        match poll(&mut waiting, timeout) {
            Ok(_) | Err(Errno::EINTR) => {}
            Err(errno) => return Err(said(errno)),
        }
        let events = waiting[0].revents().unwrap_or(PollFlags::empty());
        Ok(Ready {
            picture: events.contains(PollFlags::POLLIN),
            input: events.contains(PollFlags::POLLOUT),
            event: events.contains(PollFlags::POLLPRI),
            error: events.contains(PollFlags::POLLERR),
        })
    }
}

impl Drop for Device {
    /// Stops both queues, so the device touches no buffer of this process's any longer, before
    /// the buffers it held are unmapped.
    fn drop(&mut self) {
        if self.parked {
            return;
        }
        for queue in [Queue::Capture, Queue::Output] {
            let kind = queue.kind() as libc::c_int;
            // SAFETY: as in `stream`.
            let _ = unsafe { vidioc_streamoff(self.fd(), &kind) };
        }
    }
}

/// A `v4l2_buffer` for one buffer of an MMAP queue with one plane, `planes`.
fn raw_buffer(queue: Queue, index: u32, planes: &mut [Plane; 1]) -> RawBuffer {
    RawBuffer {
        index,
        kind: queue.kind(),
        bytesused: 0,
        flags: 0,
        field: 0,
        _align: 0,
        timestamp: [0; 2],
        timecode: [0; 4],
        sequence: 0,
        memory: MEMORY_MMAP,
        planes: planes.as_mut_ptr(),
        length: 1,
        reserved2: 0,
        request_fd: 0,
        _end: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_are_written_at_the_kernels_places() {
        let mut format = RawFormat::zeroed(TYPE_CAPTURE_MPLANE);
        format.set(mplane::WIDTH, 1920);
        format.set(mplane::HEIGHT, 1088);
        format.set(mplane::PIXELFORMAT, NV12);
        format.set(mplane::BYTESPERLINE, 1920);
        format.set(mplane::SIZEIMAGE, 1920 * 1088 * 3 / 2);
        format.raw[mplane::NUM_PLANES] = 1;
        let read = format.read();
        assert_eq!(
            read,
            Format { fourcc: NV12, width: 1920, height: 1088, bytesperline: 1920, sizeimage: 3_133_440, planes: 1 }
        );
        assert_eq!(&format.raw[8..12], b"NV12");
        assert_eq!(fourcc(b"H264"), 0x3436_3248);
        assert_eq!(HEVC_SLICES, 0x3536_3253);
        // The numbers the kernel's headers give these calls on a 64-bit system.
        assert_eq!(nix::request_code_readwrite!(b'V', 72, size_of::<ExtControls>()), 0xc020_5648);
        assert_eq!(nix::request_code_read!(b'|', 0x05, size_of::<libc::c_int>()), 0x8004_7c05);
        assert_eq!(nix::request_code_none!(b'|', 0x80), 0x7c80);
    }
}
