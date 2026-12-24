//! Pictures that come from outside a player, as a video's do: a live source (NDI) received on a
//! thread of its own, its pictures handed in as a video's two planes. The screens take them from
//! a [`crate::Frames`] as they take a playing video's, so a screen that shows a video on a
//! display plane of its own shows the live source there too, by the same code.
//!
//! The rooms the pictures are written into are a video's ([`Room::for_planes`]): where a display
//! lends its own memory, the picture is written straight into a buffer it shows. The slot keeps
//! to the rule a video's does: a room that holds the picture last lent may still be on a display,
//! so it is written into again only once another picture has been lent after it and the lender
//! has it back (which lends it out only once no display shows it).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use crate::room::Room;
use crate::{Chroma, Colours, Lending, Planes};

/// Where a live source's newest picture waits for the screens. Cloned, it is the same source.
#[derive(Clone, Default)]
pub struct LiveFrames(Arc<Mutex<Slot>>);

/// A picture handed in: its size and colours, its two planes in `bytes`, when it came, and
/// when its sender stamped it, on this computer's clock ([`stamp_instant`]).
struct Picture {
    width: u32,
    height: u32,
    colours: Colours,
    bytes: Room,
    /// Where the colour plane starts: right after the brightness, but in a decoder's picture.
    chroma_at: usize,
    came: Instant,
    stamped: Option<Instant>,
}

impl Picture {
    /// The picture's two planes; `None` when its room is shorter than its size says.
    fn planes(&self) -> Option<Planes<'_>> {
        let (width, height) = (self.width, self.height);
        let bright = width as usize * height as usize;
        let luma = self.bytes.get(..bright)?;
        let chroma = self.bytes.get(self.chroma_at..)?.get(..Planes::bytes(width, height) - bright)?;
        // (The colour plane is NV12's, Cb and Cr side by side: the layout a display's plane takes.)
        let chroma = Chroma::Interleaved(chroma);
        Some(Planes { width, height, luma, chroma, colours: self.colours, room: self.bytes.lent() })
    }
}

/// A sender's stamp (`stamp`, in 100 ns steps since 1970 on the sender's clock, as NDI's are)
/// on this computer's [`Instant`] clock: `now` less how long ago the stamp was by this
/// computer's time of day (`wall`, read at `now`). Where the two computers' clocks differ,
/// every stamp is out by the same amount, so a picture's and a sound's from the same sender
/// keep their places against each other. `None` for a stamp more than ten seconds away.
pub fn stamp_instant(stamp: i64, now: Instant, wall: SystemTime) -> Option<Instant> {
    let wall = i64::try_from(wall.duration_since(SystemTime::UNIX_EPOCH).ok()?.as_nanos() / 100).ok()?;
    let ago = wall.checked_sub(stamp)?;
    if ago.unsigned_abs() > 100_000_000 {
        return None;
    }
    let step = Duration::from_nanos(ago.unsigned_abs() * 100);
    if ago >= 0 { now.checked_sub(step) } else { now.checked_add(step) }
}

/// How long after their time pictures reach the display, as the screens measured it last
/// (`set_shown_after`): a playing video's after it was put out for the screens, and a live
/// source's after its sender stamped it. In microseconds; `u64::MAX` before any.
static VIDEO_SHOWN_AFTER: AtomicU64 = AtomicU64::new(u64::MAX);
static LIVE_SHOWN_AFTER: AtomicU64 = AtomicU64::new(u64::MAX);

/// For the screens, where they know when each picture reached the display (a display's
/// planes): how long after their time a live source's pictures reached it lately (`live`),
/// or how long before its sound a video's picture is put out to be shown with it.
pub fn set_shown_after(live: bool, after: Duration) {
    let micros = u64::try_from(after.as_micros()).unwrap_or(u64::MAX - 1).min(u64::MAX - 1);
    if live { &LIVE_SHOWN_AFTER } else { &VIDEO_SHOWN_AFTER }.store(micros, Ordering::Relaxed);
}

/// What the screens last said with [`set_shown_after`]; `None` before they have (a window, or
/// nothing shown yet).
pub fn shown_after(live: bool) -> Option<Duration> {
    let micros = if live { &LIVE_SHOWN_AFTER } else { &VIDEO_SHOWN_AFTER }.load(Ordering::Relaxed);
    (micros != u64::MAX).then(|| Duration::from_micros(micros))
}

/// The videos (by their feeds) whose pictures the screens paint, the last few: see
/// [`shown_painted`].
static PAINTED: std::sync::Mutex<Vec<u64>> = std::sync::Mutex::new(Vec::new());

/// For the screens: a picture of the video `feed` was painted into a screen's picture, not
/// shown by a display by itself (see [`crate::PictureSink::shown`]). Its sound does not wait
/// for a display to say that it shows the video.
pub fn shown_painted(feed: u64) {
    let Ok(mut painted) = PAINTED.lock() else { return };
    if !painted.contains(&feed) {
        if painted.len() >= 8 {
            painted.remove(0);
        }
        painted.push(feed);
    }
}

pub(crate) fn is_shown_painted(feed: u64) -> bool {
    PAINTED.lock().is_ok_and(|painted| painted.contains(&feed))
}

/// What each video playing (by its feed) last said of its pictures' way out, for the screens,
/// which know when each picture reached a display: how long after its time the last picture
/// was put out, and (for the sync trace) how long after the instant a picture is due its sound
/// is heard, both in seconds.
static PUT_OUT: std::sync::Mutex<Vec<(u64, f64, Option<f64>)>> = std::sync::Mutex::new(Vec::new());

fn put_out_of(feed: u64, change: impl FnOnce(&mut (u64, f64, Option<f64>))) {
    let Ok(mut kept) = PUT_OUT.lock() else { return };
    let at = match kept.iter().position(|(of, ..)| *of == feed) {
        Some(at) => at,
        None => {
            if kept.len() >= 8 {
                kept.remove(0);
            }
            kept.push((feed, 0.0, None));
            kept.len() - 1
        }
    };
    change(&mut kept[at]);
}

/// A video's player says how long after its time it put its last picture out (0 for one put
/// out in time): the decoder gave it late.
pub(crate) fn note_put_out_late(feed: u64, seconds: f64) {
    put_out_of(feed, |kept| kept.1 = seconds);
}

/// How long after its time the video `feed` put its last picture out, in seconds. The screens
/// take it off how long after it was due a picture reached the display: what is left is the
/// picture's way from the player to the display, which is what [`set_shown_after`] is for.
/// (Counted in, the lateness of a video whose decoder could not keep up was taken for the
/// display's: every video's pictures were then put out earlier, up to a quarter of a second
/// before their sound, a 30 fps video's beside a late 60 fps one on a Raspberry Pi 4.)
pub fn put_out_late(feed: u64) -> f64 {
    PUT_OUT.lock().ok().and_then(|kept| kept.iter().find(|(of, ..)| *of == feed).map(|kept| kept.1)).unwrap_or(0.0)
}

/// A video's player says, with each picture, how long after the picture's due instant (the one
/// the screens are given with it: when the clock reaches its time and its wait) the sound of
/// that place in the video is heard.
pub(crate) fn note_heard_after_due(feed: u64, seconds: f64) {
    put_out_of(feed, |kept| kept.2 = Some(seconds));
}

/// For the screens, which know when each picture reached the display: how long after a
/// picture's due instant its sound is heard, for the video `feed`, if its player said. A
/// picture that reached the display that long after it was due is with its sound; by how far
/// the others are from theirs, the screens say how long before its sound a picture is put out
/// ([`set_shown_after`]).
pub fn heard_after_due(feed: u64) -> Option<f64> {
    PUT_OUT.lock().ok()?.iter().find(|(of, ..)| *of == feed).and_then(|kept| kept.2)
}

#[derive(Default)]
struct Slot {
    /// The newest picture, not taken yet.
    frame: Option<Picture>,
    /// The room of a picture never taken, to write the next one into (no display has shown it).
    spare: Option<Room>,
    /// The picture last lent: a display may show it still. Lent again when asked
    /// ([`LiveFrames::lend_again`]); let go (its room back to the lender) when another is lent.
    lent: Option<Picture>,
    /// `frame` is `lent` made the newest again: one the screens have had.
    lent_again: bool,
    /// Pictures handed in, and of them replaced before the screens took them.
    pictures: u64,
    missed: u64,
    /// When the sync trace last said how old a picture was as it was taken.
    traced: Option<Instant>,
    /// The source's name, where it was said ([`LiveFrames::set_source`]).
    source: Option<Arc<str>>,
}

impl LiveFrames {
    pub fn new() -> LiveFrames {
        LiveFrames::default()
    }

    fn slot(&self) -> std::sync::MutexGuard<'_, Slot> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Says which source the pictures are of: the screens fade its last picture out when it
    /// stops sending, as they do a source they paint (`sp_render::ndi_visibility`).
    pub fn set_source(&self, source: &str) {
        let mut slot = self.slot();
        if slot.source.as_deref() != Some(source) {
            slot.source = Some(Arc::from(source));
        }
    }

    /// The source's name, where it was said.
    pub fn source(&self) -> Option<Arc<str>> {
        self.slot().source.clone()
    }

    /// Hands in a picture of `width` x `height` as a video's two planes (see [`Planes`]):
    /// `fill` is given the brightness plane and the colour plane to write, and should only
    /// write them (where they are a display's memory, reading them is slow). For the thread
    /// that receives the source; it never waits on the screens.
    /// `stamped` is when its sender stamped it, on this computer's clock ([`stamp_instant`]).
    pub fn put_planes(
        &self,
        width: u32,
        height: u32,
        colours: Colours,
        stamped: Option<Instant>,
        fill: impl FnOnce(&mut [u8], &mut [u8]),
    ) {
        let len = Planes::bytes(width, height);
        let mut room = self.room(len);
        let (luma, chroma) = room.split_at_mut(width as usize * height as usize);
        fill(luma, chroma);
        let chroma_at = width as usize * height as usize;
        self.put(Picture { width, height, colours, bytes: room, chroma_at, came: Instant::now(), stamped });
    }

    /// Hands in a picture as the computer's own decoder gives it ([`crate::ChipPicture`], one
    /// that isn't packed): shown from the memory it was decoded into.
    pub fn put_decoded(&self, picture: crate::ChipPicture, colours: Colours, stamped: Option<Instant>) {
        let crate::ChipPicture { room, width, height, chroma_at, .. } = picture;
        let len = chroma_at + Planes::bytes(width, height) - width as usize * height as usize;
        let bytes = Room::decoded(room, len);
        self.put(Picture { width, height, colours, bytes, chroma_at, came: Instant::now(), stamped });
    }

    fn put(&self, picture: Picture) {
        let mut slot = self.slot();
        slot.pictures += 1;
        let lent_again = std::mem::take(&mut slot.lent_again);
        let missed = slot.frame.replace(picture);
        let mut let_go = None;
        if let Some(missed) = missed {
            slot.missed += u64::from(!lent_again);
            // (A picture lent again goes back to being the one last lent: a display may show it.
            // A decoder's goes back to its decoder: it is never written into.)
            if lent_again {
                slot.lent = Some(missed);
            } else if missed.bytes.is_decoded() {
                let_go = Some(missed);
            } else {
                slot.spare = Some(missed.bytes);
            }
        }
        drop(slot);
        drop(let_go);
    }

    /// Looks at the newest picture, taken by the screens or not. The screens wait meanwhile:
    /// only for a moment nothing moves.
    pub fn look<R>(&self, look: impl FnOnce(&Planes<'_>) -> R) -> Option<R> {
        let slot = self.slot();
        let newest = slot.frame.as_ref().or(slot.lent.as_ref())?;
        Some(look(&newest.planes()?))
    }

    /// Room for a picture of `len` bytes: a picture's never taken; else one a display lends (or
    /// ordinary memory, where none lends); else, with none free, the waiting picture's, which
    /// this one replaces anyway; else ordinary memory (painted, not shown from a plane).
    fn room(&self, len: usize) -> Room {
        if let Some(spare) = self.slot().spare.take().filter(|spare| spare.len() == len) {
            return spare;
        }
        match Room::lent_only(len) {
            Err(()) => Room::of(len),
            Ok(Some(room)) => room,
            Ok(None) => {
                let mut slot = self.slot();
                let lent_again = slot.lent_again;
                let waiting = slot
                    .frame
                    .take_if(|waiting| !lent_again && !waiting.bytes.is_decoded() && waiting.bytes.len() == len);
                if waiting.is_some() {
                    slot.missed += 1;
                }
                drop(slot);
                waiting.map_or_else(|| Room::of(len), |waiting| waiting.bytes)
            }
        }
    }

    /// When the sender stamped the picture last lent, on this computer's clock.
    pub(crate) fn lent_stamped(&self) -> Option<Instant> {
        self.slot().lent.as_ref()?.stamped
    }

    /// True once a picture has been handed in.
    pub fn has_picture(&self) -> bool {
        self.slot().pictures > 0
    }

    /// Pictures handed in, and of them replaced before the screens took them.
    pub fn counts(&self) -> (u64, u64) {
        let slot = self.slot();
        (slot.pictures, slot.missed)
    }

    /// True when both are the same source.
    pub fn same(&self, other: &LiveFrames) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// The newest picture, taken: pictures come as planes only, which are lent
    /// ([`LiveFrames::next_with`]), so this gives none.
    pub(crate) fn next(&self) -> Option<crate::Frame> {
        let mut slot = self.slot();
        let taken = slot.frame.take()?;
        slot.lent_again = false;
        slot.lent = Some(taken);
        None
    }

    /// Lends the newest picture, if one has come since the last was taken, as
    /// [`crate::Frames::next_with`] says. It is kept as the one last lent until another is.
    pub(crate) fn next_with<R>(&self, show: impl FnOnce(Lending<'_>) -> R) -> Option<R> {
        let picture = {
            let mut slot = self.slot();
            let picture = slot.frame.take()?;
            slot.lent_again = false;
            if crate::ffmpeg::tracing() && slot.traced.is_none_or(|at| at.elapsed() >= Duration::from_secs(1)) {
                slot.traced = Some(Instant::now());
                let age = picture.came.elapsed().as_secs_f64() * 1000.0;
                let (pictures, missed) = (slot.pictures, slot.missed);
                crate::ffmpeg::trace(format!(
                    "sync live picture taken {age:.1} ms after it came; {pictures} came, {missed} replaced untaken"
                ));
            }
            picture
        };
        let made = show(Lending::Planes(&picture.planes()?));
        // (The one lent before is let go here, outside the screens' look at this one.)
        let before = self.slot().lent.replace(picture);
        drop(before);
        Some(made)
    }

    /// The picture last lent is lent once more by the next [`LiveFrames::next_with`], unless a
    /// later one has come (see [`crate::Frames::lend_again`]).
    pub(crate) fn lend_again(&self) {
        let mut slot = self.slot();
        if slot.frame.is_none()
            && let Some(lent) = slot.lent.take()
        {
            slot.frame = Some(lent);
            slot.lent_again = true;
        }
    }
}

/// How many access units wait for the decoder: with these waiting, whoever hands one in waits.
const UNITS_WAITING: usize = 8;
/// How long the decoder may take nothing, or give nothing for its first units, before it is
/// taken to have failed.
const DECODER_WITHIN: Duration = Duration::from_secs(2);
/// With no picture for this long the source is standing still.
const SETTLED: Duration = Duration::from_millis(100);

/// An access unit on its way to the decoder: its bytes, its picture's size, its colours.
struct Unit {
    bytes: Vec<u8>,
    size: (u32, u32),
    colours: Colours,
    stamped: Option<Instant>,
}

/// When the pictures now in the decoder were stamped, by their numbers, and which of those that
/// come out are left out.
#[derive(Default)]
struct Stamps(std::collections::VecDeque<(i64, Option<Instant>)>, Lateness);

/// How late pictures come out of the decoder, against the soonest any did. After a stall it must
/// still have every one that waited, each being made from the one before; but the room is not
/// shown them all, seconds late, one after another. (The helper does the same with FFmpeg's.)
#[derive(Default)]
struct Lateness {
    /// The soonest after its stamp that one came, in seconds, and when.
    soonest: Option<(f64, Instant)>,
    /// When one was last shown.
    shown: Option<Instant>,
}

impl Lateness {
    /// This much later than the soonest, in seconds, is late.
    const LATE: f64 = 0.150;
    /// How fast two clocks may drift apart, for each second.
    const DRIFT: f64 = 0.0002;
    /// Late or not, one is shown this often: a decoder that never catches up still shows them.
    const AT_LEAST: Duration = Duration::from_millis(250);

    /// Whether this one is left out: it is late, and a newer one is on its way (`newer`).
    fn pass_over(&mut self, stamped: Option<Instant>, now: Instant, newer: bool) -> bool {
        let after = stamped.map(|stamped| match now.checked_duration_since(stamped) {
            Some(after) => after.as_secs_f64(),
            None => -stamped.duration_since(now).as_secs_f64(),
        });
        let late = after.is_some_and(|after| {
            let usual = self.soonest.map(|(soonest, at)| soonest + now.duration_since(at).as_secs_f64() * Self::DRIFT);
            let usual = usual.filter(|usual| *usual < after);
            if usual.is_none() {
                self.soonest = Some((after, now));
            }
            usual.is_some_and(|usual| after - usual >= Self::LATE)
        });
        if late && newer && self.shown.is_some_and(|at| now.duration_since(at) < Self::AT_LEAST) {
            return true;
        }
        self.shown = Some(now);
        false
    }
}

impl Stamps {
    /// The stamp of the picture that came out as `number`; those before it never will.
    fn of(&mut self, number: i64) -> Option<Instant> {
        while let Some((at, stamped)) = self.0.pop_front_if(|(at, _)| *at <= number) {
            if at == number {
                return stamped;
            }
        }
        None
    }
}

/// A live source that comes as coded H.264 pictures, decoded on a thread of its own by the
/// computer's own decoder (a Raspberry Pi 4's, [`crate::decode_on_chip_with`]) straight into
/// memory a display shows, into a [`LiveFrames`]. Dropped, the thread ends.
pub struct LiveDecoder {
    units: std::sync::mpsc::SyncSender<Unit>,
    failed: Arc<OnceLock<String>>,
}

impl LiveDecoder {
    /// Whether this computer has such a decoder, and it answers.
    pub fn available() -> bool {
        crate::chip::decoders(crate::chip::Own::H264).is_some()
            && crate::chip::stopped(crate::chip::Own::H264).is_none()
    }

    /// Starts one that puts its pictures into `frames`. `look` is shown each picture before it
    /// is put in, and says whether it took what it wants of it; a picture it didn't take is
    /// shown to it once more when the source stands still. The bytes may be a display's
    /// memory, which is slow to read.
    pub fn start(frames: LiveFrames, look: impl FnMut(&Planes<'_>) -> bool + Send + 'static) -> LiveDecoder {
        LiveDecoder::start_with(frames, look, || {
            crate::chip::decoders(crate::chip::Own::H264)
                .ok_or_else(|| std::io::Error::other("there is none"))
                .and_then(|decoders| decoders.open())
        })
    }

    fn start_with(
        frames: LiveFrames,
        look: impl FnMut(&Planes<'_>) -> bool + Send + 'static,
        open: impl FnMut() -> std::io::Result<Box<dyn crate::ChipDecoder>> + Send + 'static,
    ) -> LiveDecoder {
        let (units, waiting) = std::sync::mpsc::sync_channel(UNITS_WAITING);
        let failed = Arc::new(OnceLock::new());
        let why = Arc::clone(&failed);
        let started = std::thread::Builder::new().name("live decoder".to_owned()).spawn(move || {
            if let Err(e) = decode_live(&waiting, &frames, look, open) {
                let _ = why.set(e.to_string());
            }
        });
        if let Err(e) = started {
            let _ = failed.set(e.to_string());
        }
        LiveDecoder { units, failed }
    }

    /// Hands in one access unit (Annex B), waiting while the decoder is that far behind. A
    /// unit of another size than the last must start with its parameter sets and a key
    /// picture. `stamped` is when its sender stamped it, on this computer's clock. An error once
    /// the decoder has failed: it is over then.
    pub fn feed(
        &self,
        bytes: Vec<u8>,
        size: (u32, u32),
        colours: Colours,
        stamped: Option<Instant>,
    ) -> Result<(), String> {
        let sent = self.units.send(Unit { bytes, size, colours, stamped });
        match self.failed.get() {
            Some(why) => Err(why.clone()),
            None if sent.is_err() => Err("the decoder's thread ended".to_owned()),
            None => Ok(()),
        }
    }
}

/// The decoder open now, the size it was opened for, and the colours of what goes in.
type Open = (Box<dyn crate::ChipDecoder>, (u32, u32), Colours);

fn decode_live(
    waiting: &std::sync::mpsc::Receiver<Unit>,
    frames: &LiveFrames,
    mut look: impl FnMut(&Planes<'_>) -> bool,
    mut open: impl FnMut() -> std::io::Result<Box<dyn crate::ChipDecoder>>,
) -> std::io::Result<()> {
    use std::sync::mpsc::RecvTimeoutError;

    let late = |what: &str| std::io::Error::new(std::io::ErrorKind::TimedOut, what.to_owned());
    let mut decoder: Option<Open> = None;
    let mut fed = 0_i64;
    let mut stamps = Stamps::default();
    // When something last went in or came out, and whether the last picture was looked at.
    let mut last = Instant::now();
    let mut looked = true;
    // The decoder as it is now has given a picture.
    let mut gives = false;
    let mut still = true;
    loop {
        // It is asked for pictures often while they come; standing still, this sleeps until
        // the next unit.
        let unit = if still {
            waiting.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            waiting.recv_timeout(Duration::from_millis(2))
        };
        match unit {
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Ok(()),
            Ok(unit) => {
                // Its buffers are of one size for good: another size takes another decoder.
                if decoder.as_ref().is_none_or(|(_, size, _)| *size != unit.size) {
                    drop(decoder.take());
                    decoder = Some((open()?, unit.size, unit.colours));
                    gives = false;
                }
                let Some((chip, _, colours)) = decoder.as_mut() else { continue };
                *colours = unit.colours;
                stamps.0.push_back((fed, unit.stamped));
                let since = Instant::now();
                while !chip.feed(&unit.bytes, fed)? {
                    if since.elapsed() > DECODER_WITHIN {
                        return Err(late("it took no more pictures"));
                    }
                    chip.wait(Duration::from_millis(4))?;
                    gives |= take_pictures(
                        chip.as_mut(),
                        *colours,
                        frames,
                        &mut stamps,
                        &mut look,
                        (&mut last, &mut looked),
                    )?;
                }
                if gives || still {
                    last = Instant::now();
                }
                fed += 1;
                still = false;
            }
        }
        let Some((chip, _, colours)) = decoder.as_mut() else { continue };
        gives |= take_pictures(chip.as_mut(), *colours, frames, &mut stamps, &mut look, (&mut last, &mut looked))?;
        if !gives && last.elapsed() > DECODER_WITHIN {
            return Err(late("no picture came"));
        }
        if gives && last.elapsed() > SETTLED {
            if !looked {
                frames.look(&mut look);
                looked = true;
            }
            still = true;
        }
    }
}

/// Puts in every picture the decoder has ready but the late ones left out; true if there was one.
fn take_pictures(
    chip: &mut dyn crate::ChipDecoder,
    colours: Colours,
    frames: &LiveFrames,
    stamps: &mut Stamps,
    look: &mut impl FnMut(&Planes<'_>) -> bool,
    (last, looked): (&mut Instant, &mut bool),
) -> std::io::Result<bool> {
    let mut any = false;
    while let Some(picture) = chip.picture()? {
        if picture.packed {
            return Err(std::io::Error::other("its pictures are packed its own way"));
        }
        any = true;
        *last = Instant::now();
        let stamped = stamps.of(picture.micros);
        // (Dropped, it goes back to the decoder.)
        if stamps.1.pass_over(stamped, *last, !stamps.0.is_empty()) {
            continue;
        }
        let (width, height, at) = (picture.width, picture.height, picture.chroma_at);
        let bright = width as usize * height as usize;
        let bytes = picture.room.bytes();
        let planes =
            bytes.get(..bright).zip(bytes.get(at..).and_then(|rest| rest.get(..Planes::bytes(width, height) - bright)));
        *looked = planes.is_some_and(|(luma, chroma)| {
            let chroma = Chroma::Interleaved(chroma);
            look(&Planes { width, height, luma, chroma, colours, room: Some(picture.room.number()) })
        });
        frames.put_decoded(picture, colours, stamped);
    }
    Ok(any)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Matrix;

    /// A decoder's picture in ordinary memory: `size` pixels with padding before its colours.
    struct Mine(Vec<u8>, Arc<AtomicU64>);

    impl crate::LentRoom for Mine {
        fn bytes(&self) -> &[u8] {
            &self.0
        }
        fn bytes_mut(&mut self) -> &mut [u8] {
            panic!("a decoder's picture is never written into")
        }
        fn number(&self) -> usize {
            usize::from(self.0[0])
        }
    }

    impl Drop for Mine {
        fn drop(&mut self) {
            self.1.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn decoded(shade: u8, back: &Arc<AtomicU64>) -> crate::ChipPicture {
        let bytes = [vec![shade; 32 * 2], vec![0; 32], vec![shade + 1; 32]].concat();
        let room = Box::new(Mine(bytes, Arc::clone(back)));
        crate::ChipPicture { room, micros: 0, width: 32, height: 2, chroma_at: 96, packed: false }
    }

    /// Gives a picture for each unit, of the shade its first byte says, one unit late when told.
    struct Fake {
        out: std::collections::VecDeque<u8>,
        back: Arc<AtomicU64>,
        takes: bool,
    }

    impl crate::ChipDecoder for Fake {
        fn feed(&mut self, unit: &[u8], _: i64) -> std::io::Result<bool> {
            self.out.extend(self.takes.then(|| unit[0]));
            Ok(true)
        }
        fn finish(&mut self) -> std::io::Result<()> {
            Ok(())
        }
        fn wait(&mut self, _: Duration) -> std::io::Result<()> {
            Ok(())
        }
        fn picture(&mut self) -> std::io::Result<Option<crate::ChipPicture>> {
            Ok(self.out.pop_front().map(|shade| decoded(shade, &self.back)))
        }
        fn ended(&self) -> bool {
            false
        }
    }

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let since = Instant::now();
        while !done() {
            assert!(since.elapsed() < Duration::from_secs(20), "{what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// A picture keeps its own stamp, also after one the decoder gave nothing for.
    #[test]
    fn a_decoded_pictures_stamp_is_its_own() {
        let now = Instant::now();
        let at = |number: u64| Some(now + Duration::from_millis(number));
        let mut stamps = Stamps::default();
        stamps.0.extend((0..5).map(|number| (number, at(number as u64))));
        assert_eq!((stamps.of(0), stamps.of(3), stamps.of(3)), (at(0), at(3), None));
        assert_eq!((stamps.of(4), stamps.0.len()), (at(4), 0));
    }

    /// After three seconds of nothing, what waited comes out of the decoder fast: one is shown at
    /// once, and then only the newest. One that never catches up still shows four a second.
    #[test]
    fn late_pictures_with_a_newer_one_behind_them_are_left_out() {
        let ms = Duration::from_millis;
        let (mut late, start) = (Lateness::default(), Instant::now());
        for n in 0..90 {
            assert!(!late.pass_over(Some(start + ms(n * 33)), start + ms(n * 33 + 30), true), "{n}");
        }
        let after = start + ms(6000);
        let shown: Vec<u64> =
            (0..90).filter(|n| !late.pass_over(Some(start + ms(2970 + n * 33)), after + ms(n * 2), *n < 89)).collect();
        assert_eq!(shown, [0, 89]);

        let mut late = Lateness::default();
        let shown = (0..300).filter(|n| !late.pass_over(Some(start + ms(n * 33)), start + ms(n * 66), true)).count();
        assert!((60..110).contains(&shown), "{shown} in 20 seconds");
        // With no stamp nothing is known of it, and an hour of drift is not lateness.
        assert!(!late.pass_over(None, start + ms(300 * 66), true));
        let mut late = Lateness::default();
        for second in 0..3600 {
            let now = start + Duration::from_micros(second * 1_000_100);
            assert!(!late.pass_over(Some(start + ms(second * 1000)), now, true), "{second}");
        }
        assert!(late.soonest.is_some_and(|(_, at)| at > start + ms(3_500_000)), "the drift was followed");
    }

    /// The pictures of a decoder of the computer's own are shown from where they were decoded,
    /// each goes back to it, and none is written into.
    #[test]
    fn a_decoders_pictures_go_through_and_back_to_it() {
        let (frames, back) = (LiveFrames::new(), Arc::new(AtomicU64::new(0)));
        frames.put_decoded(decoded(1, &back), COLOURS, None);
        frames.put_decoded(decoded(2, &back), COLOURS, None);
        assert_eq!(back.load(Ordering::Relaxed), 1, "one never taken goes back at once");
        frames.next_with(|lending| {
            let Lending::Planes(planes) = lending else { panic!("planes") };
            assert_eq!((planes.luma, planes.room), (&[2_u8; 64][..], Some(2)));
            let Chroma::Interleaved(chroma) = planes.chroma else { panic!("two planes") };
            assert_eq!(chroma, [3_u8; 32], "its colours start after its padding");
        });
        // One that is written comes after: into a room of its own.
        frames.put_planes(32, 2, COLOURS, None, |luma, _| luma.fill(9));
        assert_eq!(lent_luma(&frames), Some(vec![9; 64]));
        assert_eq!(back.load(Ordering::Relaxed), 2);
        frames.put_decoded(decoded(4, &back), COLOURS, None);
        assert_eq!(frames.look(|planes| planes.luma[0]), Some(4), "looked at, and still there to take");
        assert_eq!(lent_luma(&frames), Some(vec![4; 64]));
        assert_eq!(frames.look(|planes| planes.luma[0]), Some(4), "the screens have it, and it can be looked at");
        drop(frames);
        assert_eq!(back.load(Ordering::Relaxed), 3);
    }

    /// Each coded picture comes out in order; one of another size takes another decoder; and
    /// when the source stands still, whoever looks has seen the last one.
    #[test]
    fn coded_pictures_are_decoded_and_the_last_is_looked_at_when_it_stands_still() {
        let (frames, back, opened) = (LiveFrames::new(), Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
        let seen = Arc::new(Mutex::new(Vec::new()));
        let (saw, opens, backs) = (Arc::clone(&seen), Arc::clone(&opened), Arc::clone(&back));
        let mut first = true;
        // It takes the first, and of the others only what is shown to it again.
        let mut last = 0;
        let look = move |planes: &Planes<'_>| {
            let shade = planes.luma[0];
            let takes = std::mem::take(&mut first) || last == shade;
            last = shade;
            if takes {
                saw.lock().unwrap().push(shade);
            }
            takes
        };
        let decoder = LiveDecoder::start_with(frames.clone(), look, move || {
            opens.fetch_add(1, Ordering::Relaxed);
            Ok(Box::new(Fake { out: Default::default(), back: Arc::clone(&backs), takes: true }))
        });
        for shade in 1..=5 {
            decoder.feed(vec![shade], (32, 2), COLOURS, None).unwrap();
        }
        until("the last picture was looked at", || seen.lock().unwrap().last() == Some(&5));
        assert_eq!(frames.counts().0, 5);
        assert_eq!(seen.lock().unwrap().as_slice(), [1, 5]);
        assert_eq!(opened.load(Ordering::Relaxed), 1);
        decoder.feed(vec![6], (64, 2), COLOURS, None).unwrap();
        until("another size came", || frames.counts().0 == 6);
        assert_eq!(opened.load(Ordering::Relaxed), 2);
    }

    /// A decoder that gives nothing is given up, and says so to whoever hands it more.
    #[test]
    fn a_decoder_that_gives_no_picture_is_said_to_have_failed() {
        let decoder = LiveDecoder::start_with(
            LiveFrames::new(),
            |_| true,
            || Ok(Box::new(Fake { out: Default::default(), back: Default::default(), takes: false })),
        );
        until("it was given up", || {
            std::thread::sleep(Duration::from_millis(50));
            decoder.feed(vec![1], (32, 2), COLOURS, None).is_err()
        });
    }

    const COLOURS: Colours = Colours { matrix: Matrix::Bt709, full_range: false };

    fn lent_luma(frames: &LiveFrames) -> Option<Vec<u8>> {
        frames.next_with(|lending| match lending {
            Lending::Planes(planes) => planes.luma.to_vec(),
            Lending::Rows(_) | Lending::Packed(_) => Vec::new(),
        })
    }

    #[test]
    fn the_newest_picture_is_lent_once_and_again_when_asked() {
        let frames = LiveFrames::new();
        assert!(!frames.has_picture() && lent_luma(&frames).is_none());
        let put = |value: u8| {
            frames.put_planes(4, 2, COLOURS, None, |luma, chroma| {
                luma.fill(value);
                chroma.fill(128);
            })
        };
        put(1);
        put(2);
        // The newest only; the one before it was replaced untaken.
        assert_eq!(lent_luma(&frames), Some(vec![2; 8]));
        assert_eq!(frames.counts(), (2, 1));
        assert!(lent_luma(&frames).is_none(), "nothing new");
        frames.lend_again();
        assert_eq!(lent_luma(&frames), Some(vec![2; 8]), "lent again");
        // Lent again and then replaced is not counted as missed: the screens had it.
        frames.lend_again();
        put(3);
        assert_eq!(frames.counts(), (3, 1));
        assert_eq!(lent_luma(&frames), Some(vec![3; 8]));
        let other = frames.clone();
        assert!(frames.same(&other) && !frames.same(&LiveFrames::new()));
    }

    #[test]
    fn the_planes_lent_are_the_brightness_then_the_colour_pairs() {
        let frames = LiveFrames::new();
        frames.put_planes(3, 3, COLOURS, None, |luma, chroma| {
            assert_eq!((luma.len(), chroma.len()), (9, 2 * 2 * 2));
            luma.copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8, 9]);
            chroma.copy_from_slice(&[10, 11, 12, 13, 14, 15, 16, 17]);
        });
        let seen = frames.next_with(|lending| match lending {
            Lending::Planes(planes) => {
                let Chroma::Interleaved(chroma) = planes.chroma else { panic!("NV12's colour pairs") };
                (planes.width, planes.height, planes.chroma_row(), chroma.to_vec(), planes.room)
            }
            Lending::Rows(_) | Lending::Packed(_) => panic!("planes"),
        });
        assert_eq!(seen, Some((3, 3, 4, vec![10, 11, 12, 13, 14, 15, 16, 17], None)));
    }

    #[test]
    fn a_senders_stamp_is_put_on_this_computers_clock() {
        let now = Instant::now();
        let wall = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
        let stamp = |ago_ms: i64| 1_800_000_000 * 10_000_000 - ago_ms * 10_000;
        assert_eq!(stamp_instant(stamp(29), now, wall), now.checked_sub(Duration::from_millis(29)));
        // A sender whose clock is ahead of this one's.
        assert_eq!(stamp_instant(stamp(-4), now, wall), now.checked_add(Duration::from_millis(4)));
        assert_eq!(stamp_instant(stamp(10_001), now, wall), None, "more than ten seconds away");
        let frames = LiveFrames::new();
        let stamped = now.checked_sub(Duration::from_millis(29));
        frames.put_planes(2, 2, COLOURS, stamped, |luma, _| luma.fill(1));
        assert_eq!(frames.lent_stamped(), None, "not lent yet");
        assert!(lent_luma(&frames).is_some());
        assert_eq!(frames.lent_stamped(), stamped);
    }

    #[test]
    fn what_the_screens_measured_is_kept_for_each_kind() {
        set_shown_after(true, Duration::from_millis(31));
        assert_eq!(shown_after(true), Some(Duration::from_millis(31)));
        set_shown_after(false, Duration::from_micros(12_500));
        assert_eq!(shown_after(false), Some(Duration::from_micros(12_500)));
        assert_eq!(shown_after(true), Some(Duration::from_millis(31)));
    }
}
