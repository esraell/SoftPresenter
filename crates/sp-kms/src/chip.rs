//! A Raspberry Pi 4's own H.264 decoder (`bcm2835-codec-decode`, through V4L2), decoding
//! straight into memory the display shows: each picture is a buffer of the decoder's, which
//! the card takes as a framebuffer once (`DRM PRIME`) and a screen then puts on its video
//! plane as it is. No picture is copied, converted or scaled by the processor.
//!
//! The access units come from whoever demuxes the file (FFmpeg, as a separate program, with
//! `-c:v copy`), each with its time; the pictures come back in the order they are shown, each
//! with the time of its own unit.
//!
//! A picture's buffer goes back to the decoder only once nobody holds it ([`ChipPicture`] let
//! go) and no display shows it (`plan::Shown`, counted from the commit that puts it on until
//! the flip that takes it off): a display never shows a picture being written. Its framebuffer
//! stays as long as a display shows it, after the decoder is gone too (a video that ends or is
//! replaced leaves its last picture on the glass until the next one is there).

use std::io;
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use drm::buffer::{DrmFourcc, DrmModifier, PlanarBuffer};
use drm::control::{Device as _, FbCmd2Flags, framebuffer};

use crate::linux::{Card, VideoBuffer};
use crate::v4l2::{self, Buffer, Device, Format, Queue};

/// How many access units can be queued to the decoder at once, and the most bytes each holds
/// (a 1080p H.264 picture is a few tens of kilobytes; the largest of the 1080p60 test video's
/// 1200, a key picture, is 195 kB).
/// How long after a stream's end the decoder is waited for to say how its pictures are laid
/// out, when it had not by then: after this the stream is taken to hold no picture.
const NO_LAYOUT: Duration = Duration::from_secs(2);

const INPUTS: u32 = 6;
const INPUT_BYTES: u32 = 1 << 20;

/// Buffers for pictures beyond the decoder's own least number: one being shown, one on its
/// way off the display, one waiting to be shown, the one the player keeps to show again (a
/// paused video), and some the decoder fills ahead.
const SPARE_PICTURES: u32 = 7;

/// The size the decoder is told its stream is, before it has read the stream: the smallest it
/// takes, so that it always says the stream's own size and layout (`EVENT_SOURCE_CHANGE`),
/// which is when the pictures' buffers are made. Told the stream's own size, devpi4's decoder
/// (bcm2835-codec) never said it, and gave no picture: 1080p60 told 1920 x 1080 and 720p60
/// told 1280 x 720 gave none in 5 s, both told 32 x 32 gave their first in under 0.45 s.
const ASKED_SIZE: (u32, u32) = (32, 32);

/// The decoder's device file, found by its name: `/dev/video10` on a Raspberry Pi 4.
pub fn chip_decoder_path() -> Option<PathBuf> {
    let entries = std::fs::read_dir("/sys/class/video4linux").ok()?;
    let mut found: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            std::fs::read_to_string(entry.path().join("name")).is_ok_and(|name| name.trim() == "bcm2835-codec-decode")
        })
        .map(|entry| PathBuf::from("/dev").join(entry.file_name()))
        .collect();
    found.sort();
    found.into_iter().next()
}

/// A decoder buffer's picture as a framebuffer: NV12 in one buffer, the colour pairs after
/// every line of brightness the decoder makes (`coded` lines, 1088 for a 1080-line video), of
/// which `size` are shown.
struct Decoded {
    handle: drm::buffer::Handle,
    size: (u32, u32),
    pitch: u32,
    chroma_at: u32,
}

impl PlanarBuffer for Decoded {
    fn size(&self) -> (u32, u32) {
        self.size
    }
    fn format(&self) -> DrmFourcc {
        DrmFourcc::Nv12
    }
    fn modifier(&self) -> Option<DrmModifier> {
        None
    }
    fn pitches(&self) -> [u32; 4] {
        [self.pitch, self.pitch, 0, 0]
    }
    fn handles(&self) -> [Option<drm::buffer::Handle>; 4] {
        [Some(self.handle), Some(self.handle), None, None]
    }
    fn offsets(&self) -> [u32; 4] {
        [0, self.chroma_at, 0, 0]
    }
}

/// How the decoder's pictures are laid out, once it has said (after the first access units).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The part shown.
    pub size: (u32, u32),
    /// Bytes from one line to the next, in both planes.
    pub pitch: u32,
    /// Where the colour pairs start.
    pub chroma_at: usize,
}

/// Whether the decoder's CAPTURE format is one a display plane and the app's readers take as
/// it is: NV12 in one buffer, lines as long as the picture is wide (the app's readers take the
/// planes' lines with no padding), the colour pairs after the coded lines. `visible` is the part
/// shown, where the decoder says.
pub(crate) fn layout_of(format: Format, visible: Option<(u32, u32)>) -> Result<Layout, String> {
    if format.fourcc != v4l2::NV12 || format.planes != 1 {
        return Err("the decoder would not give its pictures as NV12 in one buffer".to_owned());
    }
    let size = visible.unwrap_or((format.width, format.height));
    let size = (size.0.min(format.width), size.1.min(format.height));
    if size.0 == 0 || size.1 == 0 || !size.0.is_multiple_of(2) || !size.1.is_multiple_of(2) {
        return Err(format!("the decoder's pictures are {} x {}", size.0, size.1));
    }
    if format.bytesperline != size.0 {
        return Err(format!("the decoder's lines are {} bytes for pictures {} wide", format.bytesperline, size.0));
    }
    let chroma_at = format.bytesperline as usize * format.height as usize;
    let needed = chroma_at + format.bytesperline as usize * (format.height as usize).div_ceil(2);
    if (format.sizeimage as usize) < needed {
        return Err(format!("the decoder's buffers hold {} bytes, not {needed}", format.sizeimage));
    }
    Ok(Layout { size, pitch: format.bytesperline, chroma_at })
}

/// The decoder once it has said how its pictures are laid out, and made its buffers.
struct Pictures {
    layout: Layout,
    /// The card's slot for each CAPTURE buffer, by its index.
    slots: Vec<usize>,
}

/// One stream's decoder (`ChipDecoder::open`): access units in, pictures out.
pub struct ChipDecoder {
    card: Card,
    device: Device,
    /// OUTPUT buffers not queued.
    inputs: Vec<Buffer>,
    pictures: Option<Pictures>,
    /// CAPTURE buffers given back by pictures let go, not yet queued again.
    returned: Arc<Mutex<Vec<Buffer>>>,
    /// The decoder was told the stream has ended, and its last picture has come.
    finishing: bool,
    ended: bool,
    /// The stream ended before the decoder said how its pictures are laid out, at this time:
    /// it is still to be told (`finish`).
    drain_owed: Option<Instant>,
}

/// A decoded picture, in a buffer of the decoder's that a display can show
/// ([`ChipPicture::video_buffer`]). Let go, it goes back to the decoder once no display shows
/// it.
pub struct ChipPicture {
    buffer: Option<Buffer>,
    returned: Arc<Mutex<Vec<Buffer>>>,
    card: Card,
    slot: usize,
    /// The time of the access unit it was decoded from.
    pub micros: i64,
    pub layout: Layout,
}

impl ChipPicture {
    /// The picture's bytes: its lines of brightness, then from `layout.chroma_at` its lines of
    /// colour pairs. (Memory the processor reads slowly a byte at a time: copy whole lines.)
    pub fn bytes(&self) -> &[u8] {
        self.buffer.as_ref().map_or(&[], Buffer::bytes)
    }

    pub fn bytes_mut(&mut self) -> &mut [u8] {
        self.buffer.as_mut().map_or(&mut [], Buffer::bytes_mut)
    }

    /// Its number among the card's decoder buffers.
    pub fn slot(&self) -> usize {
        self.slot
    }
}

impl Drop for ChipPicture {
    fn drop(&mut self) {
        if let Some(buffer) = self.buffer.take() {
            self.returned.lock().unwrap_or_else(PoisonError::into_inner).push(buffer);
        }
        self.card.chip_let_go(self.slot);
    }
}

fn other(said: String) -> io::Error {
    io::Error::other(said)
}

impl ChipDecoder {
    /// Opens the decoder for a stream of H.264. An error where the computer has none, or it is
    /// in use.
    pub fn open(card: &Card) -> io::Result<ChipDecoder> {
        let path =
            chip_decoder_path().ok_or_else(|| other("this computer has no H.264 decoder of its own".to_owned()))?;
        let mut device = Device::open(&path)?;
        let format = device.set_format(Queue::Output, v4l2::H264, ASKED_SIZE, INPUT_BYTES)?;
        if format.fourcc != v4l2::H264 {
            return Err(other(format!("{} does not decode H.264", path.display())));
        }
        device.subscribe(v4l2::EVENT_SOURCE_CHANGE)?;
        // (Said with the last picture's buffer as well; asked for so that a decoder that says
        // only this is heard.)
        let _ = device.subscribe(v4l2::EVENT_END);
        let inputs = device.request(Queue::Output, INPUTS)?;
        device.stream(Queue::Output, true)?;
        Ok(ChipDecoder {
            card: card.clone(),
            device,
            inputs,
            pictures: None,
            returned: Arc::default(),
            finishing: false,
            ended: false,
            drain_owed: None,
        })
    }

    /// Hands the decoder one access unit (Annex B), with the time its picture is to come back
    /// with. False when it has no room for one now: [`ChipDecoder::wait`], then again.
    pub fn feed(&mut self, unit: &[u8], micros: i64) -> io::Result<bool> {
        self.take_back_inputs()?;
        let Some(mut input) = self.inputs.pop() else { return Ok(false) };
        let room = input.bytes_mut();
        if unit.len() > room.len() {
            self.inputs.push(input);
            return Err(other(format!("an access unit of {} bytes is larger than the decoder takes", unit.len())));
        }
        room[..unit.len()].copy_from_slice(unit);
        self.device.queue(input, unit.len() as u32, micros).map_err(|(e, input)| {
            self.inputs.push(input);
            e
        })?;
        Ok(true)
    }

    /// The stream has ended: the pictures the decoder still holds come out, then
    /// [`ChipDecoder::ended`].
    pub fn finish(&mut self) -> io::Result<()> {
        if !self.finishing {
            self.finishing = true;
            if self.pictures.is_none() {
                // The decoder has not yet said how its pictures are laid out (a video of a few
                // pictures is all fed before it does): it is told that the stream has ended
                // once it has, in `picture`. Said now, it gave no picture at all.
                self.drain_owed = Some(Instant::now());
                return Ok(());
            }
            self.device.stop()?;
        }
        Ok(())
    }

    /// Whether the last picture of a finished stream has come.
    pub fn ended(&self) -> bool {
        self.ended
    }

    /// Waits up to `most` for the decoder to have a picture or room for input.
    pub fn wait(&mut self, most: Duration) -> io::Result<()> {
        // An access unit the decoder is done with counts as room for input until its buffer is
        // taken back: left with the device (nothing more to feed, as a stream ends), the wait
        // would return at once every time, and whoever waits would spin.
        self.take_back_inputs()?;
        let ready = self.device.wait(most)?;
        // Before the first pictures (or with nothing queued) the device says it can't be
        // waited on, at once: not a reason to spin.
        if ready.error && !ready.picture && !ready.input && !ready.event {
            std::thread::sleep(most.min(Duration::from_millis(2)));
        }
        Ok(())
    }

    /// A picture, if one is ready. Also queues again the pictures let go that no display
    /// shows, and sets the decoder's pictures up when it first says how they are laid out.
    pub fn picture(&mut self) -> io::Result<Option<ChipPicture>> {
        while let Some(event) = self.device.event()? {
            if event == v4l2::EVENT_SOURCE_CHANGE {
                if self.pictures.is_some() {
                    return Err(other("the video changes its size part way".to_owned()));
                }
                self.set_up_pictures()?;
            }
        }
        if let Some(since) = self.drain_owed {
            if self.pictures.is_some() {
                self.drain_owed = None;
                self.device.stop()?;
            } else if since.elapsed() >= NO_LAYOUT {
                // Nothing in the stream made a picture: there is nothing to drain.
                self.drain_owed = None;
                self.ended = true;
            }
        }
        self.queue_returned()?;
        // After the stream's last buffer the kernel answers every further ask with an error
        // (EPIPE), which is not a failure of the decoder's: nothing more is asked of it.
        if self.ended {
            return Ok(None);
        }
        let Some(pictures) = &self.pictures else { return Ok(None) };
        loop {
            let Some((buffer, done)) = self.device.dequeue(Queue::Capture)? else { return Ok(None) };
            if done.flags & v4l2::FLAG_LAST != 0 {
                self.ended = true;
            }
            let slot = pictures.slots.get(buffer.index() as usize).copied();
            let usable = done.bytes > 0 && done.flags & v4l2::FLAG_ERROR == 0;
            match slot.filter(|_| usable) {
                Some(slot) => {
                    self.card.chip_hold(slot);
                    return Ok(Some(ChipPicture {
                        buffer: Some(buffer),
                        returned: self.returned.clone(),
                        card: self.card.clone(),
                        slot,
                        micros: done.micros,
                        layout: pictures.layout,
                    }));
                }
                // An empty last buffer, or a picture the decoder marked broken: straight back.
                None if !self.ended => {
                    self.device.queue(buffer, 0, 0).map_err(|(e, _)| e)?;
                }
                None => return Ok(None),
            }
        }
    }

    /// The pictures' layout, once the decoder has said.
    pub fn layout(&self) -> Option<Layout> {
        self.pictures.as_ref().map(|pictures| pictures.layout)
    }

    /// The card's decoder buffers' framebuffer for a picture of this decoder's.
    pub fn video_buffer(&self, picture: &ChipPicture) -> Option<VideoBuffer> {
        self.card.chip_buffer(picture.slot)
    }

    fn take_back_inputs(&mut self) -> io::Result<()> {
        while let Some((input, _)) = self.device.dequeue(Queue::Output)? {
            self.inputs.push(input);
        }
        Ok(())
    }

    /// Queues again the pictures' buffers let go, but not one a display still shows: that one
    /// waits for the flip that takes it off.
    fn queue_returned(&mut self) -> io::Result<()> {
        let Some(pictures) = &self.pictures else { return Ok(()) };
        let shown = self.card.chip_shown();
        let mut returned = self.returned.lock().unwrap_or_else(PoisonError::into_inner);
        let mut at = 0;
        while at < returned.len() {
            let slot = pictures.slots.get(returned[at].index() as usize).copied();
            if slot.is_some_and(|slot| shown.is(slot)) {
                at += 1;
                continue;
            }
            let buffer = returned.swap_remove(at);
            if let Err((e, buffer)) = self.device.queue(buffer, 0, 0) {
                returned.push(buffer);
                return Err(e);
            }
        }
        Ok(())
    }

    /// The decoder has said how its pictures are laid out: asks it for NV12, makes its
    /// buffers, gives each to the card as a framebuffer, and starts it filling them.
    fn set_up_pictures(&mut self) -> io::Result<()> {
        let now = self.device.format(Queue::Capture)?;
        let format = if now.fourcc == v4l2::NV12 {
            now
        } else {
            self.device.set_format(Queue::Capture, v4l2::NV12, (now.width, now.height), 0)?
        };
        let layout = layout_of(format, self.device.visible()).map_err(other)?;
        let least = self.device.control(v4l2::MIN_BUFFERS_FOR_CAPTURE).unwrap_or(1).clamp(1, 32) as u32;
        let buffers = self.device.request(Queue::Capture, least + SPARE_PICTURES)?;
        let mut slots = Vec::with_capacity(buffers.len());
        let made = (|| {
            for buffer in &buffers {
                let fd = self.device.export(buffer)?;
                slots.push(self.card.chip_import(fd.as_fd(), layout)?);
            }
            Ok::<(), io::Error>(())
        })();
        if let Err(e) = made {
            for slot in slots {
                self.card.chip_let_go_of(slot);
            }
            return Err(e);
        }
        self.pictures = Some(Pictures { layout, slots });
        for buffer in buffers {
            self.device.queue(buffer, 0, 0).map_err(|(e, _)| e)?;
        }
        self.device.stream(Queue::Capture, true)?;
        Ok(())
    }
}

impl Drop for ChipDecoder {
    /// The card's framebuffers of the decoder's pictures go when no display shows them and no
    /// picture is held; the decoder itself stops at once.
    fn drop(&mut self) {
        if let Some(pictures) = self.pictures.take() {
            for slot in pictures.slots {
                self.card.chip_let_go_of(slot);
            }
        }
    }
}

/// The card's framebuffers of decoders' pictures, numbered as slots (see [`Card::chip_import`]).
pub(crate) struct ChipSlots {
    slots: Vec<ChipSlot>,
}

/// How many of a decoder's pictures the card keeps framebuffers for at once: two decoders'
/// worth (a video lined up to follow another, or the one before still on the glass).
pub(crate) const CHIP_SLOTS: usize = 32;

#[derive(Default)]
struct ChipSlot {
    made: Option<(framebuffer::Handle, drm::buffer::Handle)>,
    /// A decoder that is open has it.
    owned: bool,
    /// A picture in it is held ([`ChipPicture`]).
    held: bool,
}

impl ChipSlots {
    pub(crate) fn new() -> ChipSlots {
        ChipSlots { slots: (0..CHIP_SLOTS).map(|_| ChipSlot::default()).collect() }
    }
}

impl Card {
    /// Takes a decoder's buffer (`fd`) as a framebuffer laid out as `layout` says, in a free
    /// slot: its number.
    fn chip_import(&self, fd: std::os::fd::BorrowedFd<'_>, layout: Layout) -> io::Result<usize> {
        let node = &self.0.node;
        let mut slots = self.0.chip.lock().unwrap_or_else(PoisonError::into_inner);
        let shown = &self.0.chip_shown;
        let free = (0..slots.slots.len())
            .find(|&at| slots.slots[at].made.is_none() && !slots.slots[at].owned && !shown.is(at))
            .ok_or_else(|| other("the display has no room for more decoded pictures".to_owned()))?;
        let handle = node.prime_fd_to_buffer(fd)?;
        let chroma_at = u32::try_from(layout.chroma_at).map_err(|e| other(e.to_string()))?;
        let fb = node.add_planar_framebuffer(
            &Decoded { handle, size: layout.size, pitch: layout.pitch, chroma_at },
            FbCmd2Flags::empty(),
        );
        let fb = match fb {
            Ok(fb) => fb,
            Err(e) => {
                let _ = node.close_buffer(handle);
                return Err(e);
            }
        };
        slots.slots[free] = ChipSlot { made: Some((fb, handle)), owned: true, held: false };
        Ok(free)
    }

    /// A picture in a slot is held.
    fn chip_hold(&self, slot: usize) {
        if let Some(slot) = self.0.chip.lock().unwrap_or_else(PoisonError::into_inner).slots.get_mut(slot) {
            slot.held = true;
        }
    }

    /// The picture in a slot was let go.
    fn chip_let_go(&self, slot: usize) {
        if let Some(slot) = self.0.chip.lock().unwrap_or_else(PoisonError::into_inner).slots.get_mut(slot) {
            slot.held = false;
        }
        self.chip_sweep();
    }

    /// The decoder that had a slot is gone.
    fn chip_let_go_of(&self, slot: usize) {
        if let Some(slot) = self.0.chip.lock().unwrap_or_else(PoisonError::into_inner).slots.get_mut(slot) {
            slot.owned = false;
        }
        self.chip_sweep();
    }

    /// Lets go of the framebuffers of slots no decoder has, no picture holds and no display
    /// shows. For whoever stops saying a slot is shown (`chip_shown`) other than a screen.
    pub fn chip_sweep(&self) {
        let node = &self.0.node;
        let shown = &self.0.chip_shown;
        let mut slots = self.0.chip.lock().unwrap_or_else(PoisonError::into_inner);
        for (at, slot) in slots.slots.iter_mut().enumerate() {
            if !slot.owned
                && !slot.held
                && !shown.is(at)
                && let Some((fb, handle)) = slot.made.take()
            {
                let _ = node.destroy_framebuffer(fb);
                let _ = node.close_buffer(handle);
            }
        }
    }

    /// The framebuffer of a slot's picture, for a screen to show ([`crate::Video`]).
    pub fn chip_buffer(&self, slot: usize) -> Option<VideoBuffer> {
        let slots = self.0.chip.lock().unwrap_or_else(PoisonError::into_inner);
        let (fb, _) = slots.slots.get(slot)?.made?;
        Some(VideoBuffer::made(fb, slot))
    }

    /// Where screens say which of the card's decoder buffers they show.
    pub fn chip_shown(&self) -> &Arc<crate::plan::Shown> {
        &self.0.chip_shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format(width: u32, height: u32, bytesperline: u32) -> Format {
        Format { fourcc: v4l2::NV12, width, height, bytesperline, sizeimage: bytesperline * height * 3 / 2, planes: 1 }
    }

    #[test]
    fn a_1080_line_picture_decoded_1088_tall_is_shown_1080_with_its_colours_after_1088() {
        let layout = layout_of(format(1920, 1088, 1920), Some((1920, 1080))).expect("taken");
        assert_eq!(layout, Layout { size: (1920, 1080), pitch: 1920, chroma_at: 1920 * 1088 });
        // With no word of the part shown, the whole is.
        assert_eq!(layout_of(format(1280, 720, 1280), None).map(|layout| layout.size), Ok((1280, 720)));
    }

    #[test]
    fn layouts_the_display_or_the_readers_cant_take_are_refused() {
        // Lines longer than the picture is wide (an 854-wide video in lines of 864).
        assert!(layout_of(format(864, 480, 864), Some((854, 480))).is_err());
        // Another pixel format, or planes in buffers of their own.
        assert!(layout_of(Format { fourcc: v4l2::fourcc(b"YU12"), ..format(1920, 1088, 1920) }, None).is_err());
        assert!(layout_of(Format { planes: 2, ..format(1920, 1088, 1920) }, None).is_err());
        // A buffer too small for the colours after the coded lines.
        assert!(layout_of(Format { sizeimage: 1920 * 1088, ..format(1920, 1088, 1920) }, None).is_err());
        // Odd sides.
        assert!(layout_of(format(1920, 1088, 1920), Some((1920, 1079))).is_err());
    }
}
