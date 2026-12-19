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
use std::sync::{Arc, Mutex, PoisonError};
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
    came: Instant,
    stamped: Option<Instant>,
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
        let picture = Picture { width, height, colours, bytes: room, came: Instant::now(), stamped };
        let mut slot = self.slot();
        slot.pictures += 1;
        let lent_again = std::mem::take(&mut slot.lent_again);
        if let Some(missed) = slot.frame.replace(picture) {
            slot.missed += u64::from(!lent_again);
            // (A picture lent again goes back to being the one last lent: a display may show it.)
            if lent_again {
                slot.lent = Some(missed);
            } else {
                slot.spare = Some(missed.bytes);
            }
        }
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
                let waiting = slot.frame.take_if(|waiting| !lent_again && waiting.bytes.len() == len);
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
        let (width, height) = (picture.width, picture.height);
        let (luma, chroma) = picture.bytes.split_at_checked(width as usize * height as usize)?;
        let colours = picture.colours;
        // (The colour plane is NV12's, Cb and Cr side by side: the layout a display's plane takes.)
        let chroma = Chroma::Interleaved(chroma);
        let made = show(Lending::Planes(&Planes { width, height, luma, chroma, colours, room: picture.bytes.lent() }));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Matrix;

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
