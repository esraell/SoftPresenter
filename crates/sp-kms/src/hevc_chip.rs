//! A Raspberry Pi's own HEVC decoder (`rpi-hevc-dec`, a Pi 5's and a Pi 4's, through V4L2),
//! decoding straight into memory the display shows, as `chip.rs` does for a Pi 4's H.264: each
//! picture is a buffer of the decoder's, which the card takes as a framebuffer once and a
//! screen then puts on its video plane as it is. No picture is copied, converted or scaled by
//! the processor.
//!
//! This decoder keeps nothing of the stream itself (the kernel calls it stateless). It is
//! handed one picture's slices at a time, with everything they are decoded by: the parameter
//! sets, which earlier pictures the picture is predicted from, and in what order. That is
//! read from the stream here ([`crate::hevc`]), and so is the order the pictures are shown
//! in: they are decoded in the stream's order and given in the order shown.
//!
//! A picture's buffer goes back to the decoder to be written again only once no later picture
//! is predicted from it, its turn to be shown has passed, nobody holds it ([`ChipPicture`] let
//! go) and no display shows it (`plan::Shown`).
//!
//! Each picture is handed over as a request of the media device's, a file of its own, which
//! stays open until the decoder says it is done with it and is then used for another picture
//! (closed sooner, a Raspberry Pi's kernel faults: see `v4l2::Request`).
//!
//! Nothing here waits on the decoder: one that gives nothing back for [`ANSWERS_WITHIN`]
//! while it has a picture to decode is an error, and whoever plays the video decodes it
//! another way.

use std::collections::VecDeque;
use std::io;
use std::os::fd::AsFd;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use crate::chip::{ChipPicture, DECODERS, Layout};
use crate::columns::Columns;
use crate::hevc::pictures::{Facts, Picture, Stream};
use crate::linux::Card;
use crate::v4l2::{self, Buffer, Device, Format, Media, Queue, Request, Setting};

/// How many pictures can be with the decoder at once, each in a buffer of its own for its
/// slices.
const INPUTS: u32 = 4;

/// The bytes one picture's slices may take: half a byte for each of its pixels, between these
/// (a 1080p picture's buffer holds 1 MB, a 2160p one's 4 MB).
const INPUT_BYTES: (u32, u32) = (1 << 20, 8 << 20);

/// Buffers for pictures beyond those the stream keeps to predict from: one being shown, one on
/// its way off the display, one waiting to be shown, the one the player keeps to show again
/// (a paused video), and some decoded ahead.
const SPARE_PICTURES: u32 = 7;

/// How long the decoder may take over a picture it was handed. (A Raspberry Pi 5's takes
/// 4 ms for a 1080p picture and 12 ms for a 2160p one.)
const ANSWERS_WITHIN: Duration = Duration::from_secs(1);

/// After this many pictures in a row that the decoder says it could not decode, the stream is
/// one it does not take.
const MOST_BROKEN: u32 = 8;

/// The names the kernel has had for the decoder.
const NAMES: [&str; 2] = ["rpi-hevc-dec", "rpivid"];

/// The computer's HEVC decoder, where it has one: its device, and the media device its
/// requests are made on.
pub fn hevc_decoder_path() -> Option<(PathBuf, PathBuf)> {
    let entries = std::fs::read_dir("/sys/class/video4linux").ok()?;
    let mut found: Vec<(PathBuf, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            std::fs::read_to_string(entry.path().join("name")).is_ok_and(|name| NAMES.contains(&name.trim()))
        })
        .filter_map(|entry| {
            // (The device both belong to lists them side by side.)
            let media = std::fs::read_dir(entry.path().join("device")).ok()?.filter_map(Result::ok).find(|beside| {
                let name = beside.file_name();
                let name = name.to_string_lossy();
                name.strip_prefix("media").is_some_and(|number| number.parse::<u32>().is_ok())
            })?;
            Some((PathBuf::from("/dev").join(entry.file_name()), PathBuf::from("/dev").join(media.file_name())))
        })
        .collect();
    found.sort();
    found.into_iter().next()
}

/// Why the decoder is taken to have stopped answering, once it has: one that gives nothing
/// back for [`ANSWERS_WITHIN`] is left alone until the computer is restarted, as nothing
/// decodes on it after that (FFmpeg's own use of it waits for ever too).
static STOPPED: OnceLock<String> = OnceLock::new();

/// Why the computer's HEVC decoder is not used any more, if it stopped answering.
pub fn hevc_decoder_stopped() -> Option<String> {
    STOPPED.get().cloned()
}

fn other(said: String) -> io::Error {
    io::Error::other(said)
}

/// How the decoder's pictures are laid out, from its CAPTURE format: in columns, `shown` of
/// each picture to be seen. An error for a format the display or [`Columns`] can't take.
pub(crate) fn columns_layout(format: Format, shown: (u32, u32), ten_bit: bool) -> Result<Layout, String> {
    let wanted = if ten_bit { v4l2::NV12_10_COLUMNS } else { v4l2::NV12_COLUMNS };
    if format.fourcc != wanted || format.planes != 1 {
        return Err("the decoder would not give its pictures in columns in one buffer".to_owned());
    }
    let (width, height) = shown;
    if width == 0 || height == 0 || !width.is_multiple_of(2) || !height.is_multiple_of(2) {
        return Err(format!("the video's pictures are {width} x {height}"));
    }
    if width > format.width || height > format.height {
        return Err(format!("the decoder's pictures are {} x {}, not {width} x {height}", format.width, format.height));
    }
    let columns = Columns { height: format.bytesperline, chroma_line: format.height, ten_bit };
    let lines = u64::from(format.height) + u64::from(format.height.div_ceil(2));
    if u64::from(columns.height) < lines || columns.height >= 1 << 24 {
        return Err(format!("the decoder's columns are {} lines for pictures of {lines}", columns.height));
    }
    if (format.sizeimage as usize) < columns.bytes(width) {
        return Err(format!("the decoder's buffers hold {} bytes, not {}", format.sizeimage, columns.bytes(width)));
    }
    // (What the display is told: the width of all the columns as the lines' length, twice
    // that for ten bits, and the colour pairs after the lines of brightness of a column.)
    let pitch = if ten_bit { format.width * 2 } else { format.width };
    Ok(Layout { size: shown, pitch, chroma_at: format.height as usize * 128, columns: Some(columns) })
}

/// The decoder once the stream's first picture has said how its pictures are, and its buffers
/// are made.
struct Pictures {
    facts: Facts,
    layout: Layout,
    /// The card's slot for each CAPTURE buffer, by its index.
    slots: Vec<usize>,
    /// The stamp of the picture last decoded into each CAPTURE buffer, by its index.
    stamps: Vec<u64>,
}

/// One stream's decoder ([`HevcDecoder::open`]): access units in, pictures out in the order
/// they are shown.
pub struct HevcDecoder {
    card: Card,
    id: u64,
    device: Device,
    media: Media,
    stream: Stream,
    /// OUTPUT buffers not queued.
    inputs: Vec<Buffer>,
    pictures: Option<Pictures>,
    /// CAPTURE buffers given back by pictures let go.
    returned: Arc<Mutex<Vec<Buffer>>>,
    /// Decoded pictures' buffers that are here: not with the decoder to be written, and not
    /// with whoever took the picture. Each with its picture's stamp.
    held: Vec<(u64, Buffer)>,
    /// The pictures handed to the decoder and not yet back, by their stamps.
    decoding: VecDeque<u64>,
    /// The pictures whose turn to be shown has come, in that order.
    due: VecDeque<u64>,
    /// Each picture's time, as it was handed in, until the picture is given or dropped.
    times: Vec<(u64, i64)>,
    /// The pictures the decoder said it could not decode: never given.
    broken: Vec<u64>,
    broken_in_a_row: u32,
    finishing: bool,
    /// When the decoder last gave something back, or had nothing to decode.
    answered: Instant,
    /// The requests the decoder was handed and has not said it is done with, and those ready
    /// for another picture. (A request stays open until the decoder is done with it: see
    /// `v4l2::Request`.)
    asked: Vec<Request>,
    spare: Vec<Request>,
}

impl HevcDecoder {
    /// Opens the decoder for a stream of HEVC. An error where the computer has none.
    pub fn open(card: &Card) -> io::Result<HevcDecoder> {
        let (path, media) =
            hevc_decoder_path().ok_or_else(|| other("this computer has no HEVC decoder of its own".to_owned()))?;
        let mut device = Device::open(&path)?;
        let format = device.set_format(Queue::Output, v4l2::HEVC_SLICES, (1920, 1088), INPUT_BYTES.0)?;
        if format.fourcc != v4l2::HEVC_SLICES {
            return Err(other(format!("{} does not decode HEVC", path.display())));
        }
        // Whole pictures at a time, their slices with no start codes between them: the one
        // way a Raspberry Pi's decoder takes them. A decoder that takes them another way only
        // is not this one.
        device.set_controls(
            None,
            &[
                (v4l2::HEVC_DECODE_MODE, Setting::Number(v4l2::HEVC_BY_FRAME)),
                (v4l2::HEVC_START_CODE, Setting::Number(v4l2::HEVC_NO_START_CODE)),
            ],
        )?;
        let media = Media::open(&media)?;
        Ok(HevcDecoder {
            card: card.clone(),
            id: DECODERS.fetch_add(1, Ordering::Relaxed),
            device,
            media,
            stream: Stream::new(),
            inputs: Vec::new(),
            pictures: None,
            returned: Arc::default(),
            held: Vec::new(),
            decoding: VecDeque::new(),
            due: VecDeque::new(),
            times: Vec::new(),
            broken: Vec::new(),
            broken_in_a_row: 0,
            finishing: false,
            answered: Instant::now(),
            asked: Vec::new(),
            spare: Vec::new(),
        })
    }

    /// Hands the decoder one access unit (Annex B), with the time its picture is to come back
    /// with. False when it has no room for one now: [`HevcDecoder::wait`], then again. An
    /// error for a stream it does not take (of the kind `InvalidData` for one that can't be
    /// read), which leaves the decoder to be closed.
    pub fn feed(&mut self, unit: &[u8], micros: i64) -> io::Result<bool> {
        self.gather()?;
        if self.pictures.is_some()
            && (self.inputs.is_empty() || self.device.queued(Queue::Capture) <= self.decoding.len())
        {
            return Ok(false);
        }
        let mut out = Vec::new();
        let read = self.stream.unit(unit, &mut out);
        self.due.extend(out);
        let picture = read.map_err(|why| io::Error::new(io::ErrorKind::InvalidData, format!("the stream: {why}")))?;
        if let Some(picture) = picture {
            self.times.push((picture.stamp, micros));
            self.decode(&picture)?;
        }
        Ok(true)
    }

    /// The stream has ended: the pictures still to be shown come out, then
    /// [`HevcDecoder::ended`].
    pub fn finish(&mut self) -> io::Result<()> {
        if !self.finishing {
            self.finishing = true;
            self.due.extend(self.stream.end());
        }
        Ok(())
    }

    /// Whether the last picture of a finished stream has been given.
    pub fn ended(&self) -> bool {
        self.finishing && self.due.is_empty()
    }

    /// Makes the decoder ready for its stream from another place (a seek, or a video going
    /// round its end): the pictures it has not given are dropped, and the next unit handed to
    /// it must start with a picture a stream can start from. The pictures' buffers stay as
    /// they are, the one a display shows too. How long it took.
    pub fn again(&mut self) -> io::Result<Duration> {
        let began = Instant::now();
        if self.pictures.is_some() {
            // (Stopped, each queue gives back what it held: nothing is decoded on.)
            for queue in [Queue::Output, Queue::Capture] {
                let back = self.device.stream(queue, false)?;
                match queue {
                    Queue::Output => self.inputs.extend(back),
                    // (With no picture's stamp: nothing keeps them.)
                    Queue::Capture => self.held.extend(back.into_iter().map(|buffer| (0, buffer))),
                }
                self.device.stream(queue, true)?;
            }
        }
        // (Stopped, the decoder has finished with every request it had.)
        self.requests_done(Duration::from_millis(50));
        self.stream.again();
        self.decoding.clear();
        self.due.clear();
        self.times.clear();
        self.broken.clear();
        (self.finishing, self.broken_in_a_row, self.answered) = (false, 0, Instant::now());
        self.gather()?;
        Ok(began.elapsed())
    }

    /// For a trace: how many pictures the decoder has to decode, and how many of its
    /// pictures' buffers are with it to fill.
    pub fn queued(&self) -> (usize, usize) {
        (self.decoding.len(), self.pictures.as_ref().map_or(0, |_| self.device.queued(Queue::Capture)))
    }

    /// Waits up to `most` for the decoder to have decoded a picture.
    pub fn wait(&mut self, most: Duration) -> io::Result<()> {
        self.gather()?;
        if self.decoding.is_empty() {
            // Nothing to wait on (the device says so at once): for a buffer let go, or more
            // to feed.
            std::thread::sleep(most.min(Duration::from_millis(2)));
            return Ok(());
        }
        let ready = self.device.wait(most)?;
        if ready.error && !ready.picture && !ready.input {
            std::thread::sleep(most.min(Duration::from_millis(2)));
        }
        Ok(())
    }

    /// The next picture in the order shown, if it is decoded.
    pub fn picture(&mut self) -> io::Result<Option<ChipPicture>> {
        self.gather()?;
        let Some(pictures) = &self.pictures else { return Ok(None) };
        while let Some(&stamp) = self.due.front() {
            let Some(at) = self.held.iter().position(|(held, _)| *held == stamp) else {
                if self.decoding.contains(&stamp) {
                    return Ok(None);
                }
                // (Not one that was decoded: left out.)
                self.due.pop_front();
                continue;
            };
            self.due.pop_front();
            let time = self.times.iter().position(|(of, _)| *of == stamp).map(|at| self.times.swap_remove(at).1);
            let slot = pictures.slots.get(self.held[at].1.index() as usize).copied();
            let (Some(micros), Some(slot), false) = (time, slot, self.broken.contains(&stamp)) else {
                // A picture the decoder could not decode is not shown: the one before stays.
                continue;
            };
            let (_, buffer) = self.held.swap_remove(at);
            self.card.chip_hold(slot);
            return Ok(Some(ChipPicture {
                buffer: Some(buffer),
                returned: self.returned.clone(),
                card: self.card.clone(),
                slot,
                micros,
                layout: pictures.layout,
            }));
        }
        Ok(None)
    }

    /// The pictures' layout, once the stream's first picture has said.
    pub fn layout(&self) -> Option<Layout> {
        self.pictures.as_ref().map(|pictures| pictures.layout)
    }

    /// Hands the decoder one picture, with all it is decoded by.
    fn decode(&mut self, picture: &Picture) -> io::Result<()> {
        match &self.pictures {
            None => self.set_up(picture)?,
            // (Another sequence of the same pictures, holding no more of them, is decoded
            // into the same buffers.)
            Some(Pictures { facts, .. })
                if (facts.coded, facts.shown, facts.ten_bit)
                    != (picture.facts.coded, picture.facts.shown, picture.facts.ten_bit)
                    || picture.facts.holds > facts.holds =>
            {
                return Err(other("the video's pictures change their size part way".to_owned()));
            }
            Some(_) => {}
        }
        let Some(mut input) = self.inputs.pop() else {
            return Err(other("the decoder has no room for a picture it was to have".to_owned()));
        };
        let room = input.bytes_mut();
        if picture.data.len() > room.len() {
            self.inputs.push(input);
            let bytes = picture.data.len();
            return Err(other(format!("a picture of {bytes} bytes is larger than the decoder takes")));
        }
        room[..picture.data.len()].copy_from_slice(&picture.data);
        let made = match self.spare.pop() {
            Some(request) => Ok(request),
            None => self.media.request(&self.device),
        };
        let mut request = match made {
            Ok(request) => request,
            Err(e) => {
                self.inputs.push(input);
                return Err(e);
            }
        };
        let mut settings = vec![
            (v4l2::HEVC_SEQUENCE, Setting::Bytes(&picture.sequence)),
            (v4l2::HEVC_PICTURE_SET, Setting::Bytes(&picture.picture_set)),
            (v4l2::HEVC_DECODE, Setting::Bytes(&picture.decode)),
            (v4l2::HEVC_SLICE_ARRAY, Setting::Bytes(&picture.slices)),
        ];
        if let Some(scaling) = &picture.scaling {
            settings.push((v4l2::HEVC_SCALING, Setting::Bytes(scaling)));
        }
        if let Err(e) = self.device.set_controls(Some(&request), &settings) {
            self.inputs.push(input);
            return Err(io::Error::new(e.kind(), format!("telling the decoder of a picture: {e}")));
        }
        // (The picture's stamp as its buffer's time, in microseconds: the kernel finds a
        // picture another is predicted from by that time, in nanoseconds.)
        self.device.queue_with(input, picture.data.len() as u32, picture.stamp as i64, Some(&request)).map_err(
            |(e, input)| {
                self.inputs.push(input);
                e
            },
        )?;
        let queued = request.queue();
        // (Kept from here whatever the kernel said, until the decoder is done with it.)
        self.asked.push(request);
        queued.map_err(|e| io::Error::new(e.kind(), format!("handing the decoder a picture: {e}")))?;
        if self.decoding.is_empty() {
            self.answered = Instant::now();
        }
        self.decoding.push_back(picture.stamp);
        Ok(())
    }

    /// Takes back what the decoder is done with and what whoever took pictures let go, and
    /// gives the decoder the buffers nothing keeps to write again. An error once the decoder
    /// has given nothing back for [`ANSWERS_WITHIN`] with a picture to decode, or fails on
    /// picture after picture.
    fn gather(&mut self) -> io::Result<()> {
        self.requests_done(Duration::ZERO);
        let Some(pictures) = &mut self.pictures else { return Ok(()) };
        while let Some((input, _)) = self.device.dequeue(Queue::Output)? {
            self.inputs.push(input);
        }
        while let Some((buffer, done)) = self.device.dequeue(Queue::Capture)? {
            self.answered = Instant::now();
            let stamp = done.micros as u64;
            self.decoding.retain(|decoding| *decoding != stamp);
            if let Some(of) = pictures.stamps.get_mut(buffer.index() as usize) {
                *of = stamp;
            }
            if done.flags & v4l2::FLAG_ERROR != 0 {
                self.broken.push(stamp);
                self.broken_in_a_row += 1;
            } else {
                self.broken_in_a_row = 0;
            }
            self.held.push((stamp, buffer));
        }
        if self.broken_in_a_row > MOST_BROKEN {
            return Err(other(format!("the decoder could not decode {} pictures in a row", self.broken_in_a_row)));
        }
        for buffer in self.returned.lock().unwrap_or_else(PoisonError::into_inner).drain(..) {
            let stamp = pictures.stamps.get(buffer.index() as usize).copied().unwrap_or(0);
            self.held.push((stamp, buffer));
        }
        let shown = self.card.chip_shown();
        let mut at = 0;
        while at < self.held.len() {
            let (stamp, buffer) = &self.held[at];
            let on_display = pictures.slots.get(buffer.index() as usize).is_none_or(|slot| shown.is(*slot));
            if on_display || self.stream.holds(*stamp) || self.due.contains(stamp) {
                at += 1;
                continue;
            }
            let (stamp, buffer) = self.held.swap_remove(at);
            self.broken.retain(|broken| *broken != stamp);
            self.times.retain(|(of, _)| *of != stamp);
            if let Err((e, buffer)) = self.device.queue(buffer, 0, 0) {
                self.held.push((stamp, buffer));
                return Err(e);
            }
        }
        if self.decoding.is_empty() {
            self.answered = Instant::now();
        } else if self.answered.elapsed() >= ANSWERS_WITHIN {
            let _ = STOPPED.set(format!(
                "it gave nothing back for {:.1} s with {} pictures to decode",
                self.answered.elapsed().as_secs_f64(),
                self.decoding.len()
            ));
            return Err(other(format!(
                "the decoder gave nothing back for {:.1} s with {} pictures to decode",
                self.answered.elapsed().as_secs_f64(),
                self.decoding.len()
            )));
        }
        Ok(())
    }

    /// Makes the requests the decoder is done with ready for other pictures, waiting up to
    /// `most` for each that is not.
    fn requests_done(&mut self, most: Duration) {
        let mut at = 0;
        while at < self.asked.len() {
            if !self.asked[at].done(most) {
                at += 1;
                continue;
            }
            let mut request = self.asked.swap_remove(at);
            match request.again() {
                Ok(()) => self.spare.push(request),
                // (One that can't be used again is done, and closes; were it not, it would
                // stay open, as its type says.)
                Err(_) => drop(request.close_done()),
            }
        }
    }

    /// The stream's first picture says how its pictures are: the decoder is told, its buffers
    /// are made, each picture's is given to the card as a framebuffer, and it is started.
    fn set_up(&mut self, picture: &Picture) -> io::Result<()> {
        // (Each step's error says which step it was: the kernel's own word is one number.)
        let at = |step: &'static str| move |e: io::Error| io::Error::new(e.kind(), format!("{step}: {e}"));
        let facts = picture.facts;
        let bytes = (facts.coded.0.saturating_mul(facts.coded.1) / 2).clamp(INPUT_BYTES.0, INPUT_BYTES.1);
        let format = self
            .device
            .set_format(Queue::Output, v4l2::HEVC_SLICES, facts.coded, bytes)
            .map_err(at("setting the stream's format"))?;
        if format.fourcc != v4l2::HEVC_SLICES {
            return Err(other("the decoder does not take HEVC".to_owned()));
        }
        // The stream's sequence parameter set, for the device as it stands: it says which
        // formats the pictures can have.
        self.device
            .set_controls(None, &[(v4l2::HEVC_SEQUENCE, Setting::Bytes(&picture.sequence))])
            .map_err(at("telling the decoder of the stream"))?;
        let wanted = if facts.ten_bit { v4l2::NV12_10_COLUMNS } else { v4l2::NV12_COLUMNS };
        let format = self
            .device
            .set_format(Queue::Capture, wanted, facts.coded, 0)
            .map_err(at("setting the pictures' format"))?;
        let layout = columns_layout(format, facts.shown, facts.ten_bit).map_err(other)?;
        self.inputs = self.device.request(Queue::Output, INPUTS).map_err(at("asking for the stream's buffers"))?;
        let buffers = self
            .device
            .request(Queue::Capture, facts.holds as u32 + SPARE_PICTURES)
            .map_err(at("asking for the pictures' buffers"))?;
        let mut slots = Vec::with_capacity(buffers.len());
        let made = (|| {
            for buffer in &buffers {
                let fd = self.device.export(buffer).map_err(at("taking a picture's buffer out"))?;
                slots.push(self.card.chip_import(fd.as_fd(), layout, self.id).map_err(at("giving it to the display"))?);
            }
            Ok::<(), io::Error>(())
        })();
        if let Err(e) = made {
            for slot in slots {
                self.card.chip_let_go_of(slot);
            }
            return Err(e);
        }
        let stamps = vec![0; buffers.len()];
        self.pictures = Some(Pictures { facts, layout, slots, stamps });
        for buffer in buffers {
            self.device.queue(buffer, 0, 0).map_err(|(e, _)| at("queuing a picture's buffer")(e))?;
        }
        self.device.stream(Queue::Output, true).map_err(at("starting the stream"))?;
        self.device.stream(Queue::Capture, true).map_err(at("starting the pictures"))?;
        Ok(())
    }
}

impl Drop for HevcDecoder {
    /// The card's framebuffers of the decoder's pictures go when no display shows them and no
    /// picture is held; the decoder itself stops at once (as `device` goes).
    fn drop(&mut self) {
        if let Some(pictures) = self.pictures.take() {
            for slot in pictures.slots {
                self.card.chip_let_go_of(slot);
            }
            // The decoder is stopped before any request it had is closed: stopping waits for
            // the pictures it was decoding. A request it is still not done with stays open
            // (`v4l2::Request`).
            for queue in [Queue::Output, Queue::Capture] {
                let _ = self.device.stream(queue, false);
            }
        }
        self.requests_done(Duration::from_millis(200));
        for request in self.asked.drain(..).chain(self.spare.drain(..)) {
            drop(request.close_done());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn format(fourcc: u32, width: u32, height: u32, bytesperline: u32, sizeimage: u32) -> Format {
        Format { fourcc, width, height, bytesperline, sizeimage, planes: 1 }
    }

    #[test]
    fn a_1080_line_picture_in_columns_is_shown_with_its_colours_after_1088_lines_of_each_column() {
        // What a Raspberry Pi 5's decoder says for 1920 x 1080: columns 1632 lines tall.
        let said = format(v4l2::NV12_COLUMNS, 1920, 1088, 1632, 1632 * 1920);
        let layout = columns_layout(said, (1920, 1080), false).expect("a layout");
        let columns = Columns { height: 1632, chroma_line: 1088, ten_bit: false };
        assert_eq!(layout, Layout { size: (1920, 1080), pitch: 1920, chroma_at: 1088 * 128, columns: Some(columns) });
        // Ten bits: 1920 values in 20 columns of 96, as 2560 bytes across.
        let said = format(v4l2::NV12_10_COLUMNS, 1920, 1088, 1632, 1632 * 2560);
        let layout = columns_layout(said, (1920, 1080), true).expect("a layout of ten bits");
        assert_eq!((layout.pitch, layout.chroma_at), (3840, 1088 * 128));
        assert!(layout.columns.is_some_and(|columns| columns.ten_bit && columns.bytes(1920) == 1632 * 2560));
    }

    #[test]
    fn layouts_the_display_or_the_readers_cant_take_are_refused() {
        let good = format(v4l2::NV12_COLUMNS, 1920, 1088, 1632, 1632 * 1920);
        assert!(columns_layout(good, (1920, 1080), false).is_ok());
        assert!(columns_layout(good, (1920, 1080), true).is_err(), "not the format asked for");
        assert!(columns_layout(Format { planes: 2, ..good }, (1920, 1080), false).is_err(), "two buffers");
        assert!(columns_layout(good, (1921, 1080), false).is_err(), "an odd width");
        assert!(columns_layout(good, (2048, 1080), false).is_err(), "wider than the decoder's pictures");
        assert!(columns_layout(Format { bytesperline: 1600, ..good }, (1920, 1080), false).is_err(), "short columns");
        assert!(columns_layout(Format { sizeimage: 1632 * 1919, ..good }, (1920, 1080), false).is_err(), "cut short");
    }
}
