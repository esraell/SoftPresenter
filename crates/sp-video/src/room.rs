//! The memory a video's pictures are read into from FFmpeg's pipe.
//!
//! A picture is megabytes (a 1080p one in RGBA is 8.3 MB), and a player needs three rooms of
//! that size: one being read into, one waiting to be shown, one just shown. Made anew for
//! every video, they left the process's memory in pieces that were never given back (a
//! Raspberry Pi 5 went from 168 MB to 332 MB over five videos). So the rooms a player lets go
//! of are kept here, for the whole process, and the next video of the same size is read into
//! them.
//!
//! What is kept is bounded: at most [`MOST`] rooms and [`MOST_BYTES`] bytes, of one size only
//! (a video of another size lets the old size's rooms go).
//!
//! Where a display shows a video's pictures as they are decoded (on its own hardware planes,
//! with no window system), the room is the display's own memory, lent by whoever drives it
//! ([`lend_planes_from`]): FFmpeg's bytes are read straight into what the display shows. Where
//! the display shows a picture in three planes too ([`Lender::takes_three_planes`]), FFmpeg's
//! own decoders' pictures are read as they are decoded, with nothing to turn them into two.

use std::ops::{Deref, DerefMut};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Memory lent for a picture's two planes by a [`Lender`].
pub trait LentRoom: Send {
    fn bytes(&self) -> &[u8];
    fn bytes_mut(&mut self) -> &mut [u8];
    /// Which of the lender's rooms this is, for whoever shows the picture in it.
    fn number(&self) -> usize;
    /// The picture about to be read into it is in three planes (brightness, then each colour
    /// value's own), not in two (brightness, then the colour pairs): said each time the room is
    /// lent, before it is written. Only a lender that [`Lender::takes_three_planes`] is told
    /// of three.
    fn holds_three_planes(&mut self, _three: bool) {}
    /// For a room whose bytes are not the picture's planes as they are read (a decoder's
    /// picture packed its own way, [`crate::ChipPicture::packed`]): the picture as plain
    /// NV12 in `into`, its lines of brightness and then its lines of colour pairs, each as
    /// long as the picture is wide. False where that can't be done.
    fn unpack(&self, _into: &mut Vec<u8>) -> bool {
        false
    }
    /// For such a room: line `y` of the picture, its brightness and the colour pairs that go with
    /// it, each as long as the picture is wide. False where that can't be done.
    fn line(&self, _y: u32, _luma: &mut [u8], _pairs: &mut [u8]) -> bool {
        false
    }
}

/// Lends memory for pictures that come as planes, and takes it back.
pub trait Lender: Send + Sync {
    /// A room of at least `len` bytes that may be written now, if there is one. It must not
    /// wait: with none, the picture is read into ordinary memory.
    fn lend(&self, len: usize) -> Option<Box<dyn LentRoom>>;
    /// A room whose picture nobody here holds any longer. (Whoever shows it may still: the
    /// lender knows.)
    fn take_back(&self, room: Box<dyn LentRoom>);
    /// Whether a picture may be read into its rooms in three planes too (see
    /// [`LentRoom::holds_three_planes`]): whoever shows the rooms shows those as well.
    fn takes_three_planes(&self) -> bool {
        false
    }
}

static LENDER: OnceLock<Arc<dyn Lender>> = OnceLock::new();

/// From now on, pictures that come as planes ([`Lend::Planes`](crate::Lend::Planes)) are read
/// into rooms lent by `lender`, and say which ([`Planes::room`](crate::Planes::room)). Set
/// once for the process; a second call changes nothing.
pub fn lend_planes_from(lender: Arc<dyn Lender>) {
    let _ = LENDER.set(lender);
}

/// Whether pictures that come as planes are read into lent rooms ([`lend_planes_from`]).
pub(crate) fn planes_lent() -> bool {
    LENDER.get().is_some()
}

/// Whether the lent rooms take a picture in three planes ([`Lender::takes_three_planes`]).
pub(crate) fn lent_take_three_planes() -> bool {
    LENDER.get().is_some_and(|lender| lender.takes_three_planes())
}

/// A room of `len` bytes lent now, told how the picture to be read into it is laid out.
fn lend(lender: &Arc<dyn Lender>, len: usize, three: bool) -> Option<Box<dyn LentRoom>> {
    let mut room = lender.lend(len).filter(|room| room.bytes().len() >= len)?;
    room.holds_three_planes(three);
    Some(room)
}

/// Shows pictures that are in lent rooms by itself, as each is put out.
pub trait PictureSink: Send + Sync {
    /// A picture of the video `feed` ([`crate::Frames::feed`]) is out, in the lent room of the
    /// number `room`, `size` pixels, to be seen at `due`. Called on the thread that timed the
    /// picture, while the picture is still kept: whoever shows it holds its room from here
    /// (the lender is asked not to lend it) before returning. It must not wait. True when a
    /// display shows this video's pictures by itself now, and so takes this one.
    fn put_out(&self, feed: u64, room: usize, size: (u32, u32), due: std::time::Instant) -> bool;

    /// Whether a display has a picture of the video `feed` on it that it shows by itself;
    /// and, with that, its refreshes, where they are known closely enough to say when the
    /// next ones come. For the video's sound, which starts with a refresh ([`crate::Frames`]'s
    /// player). It must not wait: the sound card's thread asks, so while a display is busy the
    /// answer is `None`, and it asks again a block later.
    fn shown(&self, _feed: u64) -> Option<Option<Refreshes>> {
        None
    }
}

/// A display's refreshes, for a video it shows by itself ([`PictureSink::shown`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Refreshes {
    /// When the last one was.
    pub last: std::time::Instant,
    /// How long one lasts.
    pub period: std::time::Duration,
    /// How long before the refresh that shows it each of the video's pictures is put out,
    /// until the display has said how long their way to it takes
    /// ([`crate::set_shown_after`]).
    pub lead: std::time::Duration,
}

static SINK: OnceLock<Arc<dyn PictureSink>> = OnceLock::new();

/// From now on, each picture a video's player reads or decodes into a lent room is also put
/// out through `sink`, at the moment it is due. Set once for the process.
pub fn put_pictures_out_through(sink: Arc<dyn PictureSink>) {
    let _ = SINK.set(sink);
}

pub(crate) fn sink() -> Option<&'static Arc<dyn PictureSink>> {
    SINK.get()
}

/// How many rooms are kept between videos: a player's three, and one for a second player
/// that starts as the first ends.
const MOST: usize = 4;
/// How many bytes are kept between videos.
const MOST_BYTES: usize = 64 << 20;

/// The rooms kept, all of `len` bytes.
struct Spare {
    len: usize,
    rooms: Vec<Vec<u8>>,
}

impl Spare {
    /// A kept room of `len` bytes, if there is one. Asking for another size than the one kept
    /// lets the kept rooms go: that size is the one kept from now on.
    fn take(&mut self, len: usize) -> Option<Vec<u8>> {
        if self.len != len {
            self.rooms = Vec::new();
            self.len = len;
        }
        self.rooms.pop()
    }

    /// Keeps a room that was let go, when it is of the size kept and there is place for it.
    fn keep(&mut self, room: Vec<u8>) {
        let fits = self.rooms.len() < MOST && (self.rooms.len() + 1).saturating_mul(self.len) <= MOST_BYTES;
        if !room.is_empty() && room.len() == self.len && fits {
            self.rooms.push(room);
        }
    }
}

static SPARE: Mutex<Spare> = Mutex::new(Spare { len: 0, rooms: Vec::new() });

/// Room for one picture. Let go, it is kept for the next video, or goes back to its lender
/// (see the module's notes).
pub(crate) struct Room {
    plain: Vec<u8>,
    /// Lent memory in place of `plain`, and how much of it the picture takes.
    lent: Option<(Box<dyn LentRoom>, usize)>,
    /// The lent memory is a decoder's picture ([`crate::ChipPicture`]): it goes back to its
    /// decoder, not to the lender, and is never read into.
    decoded: bool,
}

impl Room {
    /// A room of `len` bytes: one kept from a video before, or a new one. What it holds is
    /// whatever was read into it last.
    pub(crate) fn of(len: usize) -> Room {
        let kept = SPARE.lock().unwrap_or_else(PoisonError::into_inner).take(len);
        Room { plain: kept.unwrap_or_else(|| vec![0u8; len]), lent: None, decoded: false }
    }

    /// A room for a picture's planes (`three` of them, or two): lent, where planes are read
    /// into lent rooms and one is free, else as [`Room::of`].
    pub(crate) fn for_planes(len: usize, three: bool) -> Room {
        let lent = LENDER.get().and_then(|lender| lend(lender, len, three));
        match lent {
            Some(room) => Room { plain: Vec::new(), lent: Some((room, len)), decoded: false },
            None => Room::of(len),
        }
    }

    /// A room lent for a picture's two planes, if a lender lends one now; `Err(())` where
    /// planes are read into ordinary memory (no lender), `Ok(None)` where one lends but has
    /// none free.
    pub(crate) fn lent_only(len: usize) -> Result<Option<Room>, ()> {
        let lender = LENDER.get().ok_or(())?;
        let lent = lend(lender, len, false);
        Ok(lent.map(|room| Room { plain: Vec::new(), lent: Some((room, len)), decoded: false }))
    }

    /// A decoder's picture (`len` bytes of its room), as a room: let go, it goes back to the
    /// decoder.
    pub(crate) fn decoded(room: Box<dyn LentRoom>, len: usize) -> Room {
        let len = len.min(room.bytes().len());
        Room { plain: Vec::new(), lent: Some((room, len)), decoded: true }
    }

    /// Whether this is a decoder's picture, which is never read into.
    pub(crate) fn is_decoded(&self) -> bool {
        self.decoded
    }

    /// [`LentRoom::unpack`], for a decoder's packed picture.
    pub(crate) fn unpack(&self, into: &mut Vec<u8>) -> bool {
        self.lent.as_ref().is_some_and(|(room, _)| room.unpack(into))
    }

    /// [`LentRoom::line`], for a decoder's packed picture.
    pub(crate) fn line(&self, y: u32, luma: &mut [u8], pairs: &mut [u8]) -> bool {
        self.lent.as_ref().is_some_and(|(room, _)| room.line(y, luma, pairs))
    }

    /// Which of the lender's rooms this is, if it is lent.
    pub(crate) fn lent(&self) -> Option<usize> {
        self.lent.as_ref().map(|(room, _)| room.number())
    }

    /// The bytes themselves, for whoever keeps the picture: the room is not kept here then.
    pub(crate) fn into_bytes(mut self) -> Vec<u8> {
        match &self.lent {
            Some(_) => self.to_vec(),
            None => std::mem::take(&mut self.plain),
        }
    }
}

impl Deref for Room {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match &self.lent {
            Some((room, len)) => &room.bytes()[..*len],
            None => &self.plain,
        }
    }
}

impl DerefMut for Room {
    fn deref_mut(&mut self) -> &mut [u8] {
        match &mut self.lent {
            Some((room, len)) => &mut room.bytes_mut()[..*len],
            None => &mut self.plain,
        }
    }
}

impl Drop for Room {
    fn drop(&mut self) {
        if let (Some((room, _)), Some(lender)) = (self.lent.take().filter(|_| !self.decoded), LENDER.get()) {
            lender.take_back(room);
        }
        let room = std::mem::take(&mut self.plain);
        if !room.is_empty() {
            SPARE.lock().unwrap_or_else(PoisonError::into_inner).keep(room);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rooms_let_go_are_given_to_the_next_video_of_the_same_size_and_bounded() {
        let mut spare = Spare { len: 0, rooms: Vec::new() };
        assert!(spare.take(8).is_none(), "nothing is kept at first");
        // A room given back is the one handed out next: the same memory, not a new one.
        let room = vec![7u8; 8];
        let place = room.as_ptr();
        spare.keep(room);
        assert_eq!(spare.take(8).map(|room| room.as_ptr()), Some(place));
        // No more than `MOST` are kept.
        for _ in 0..MOST + 2 {
            spare.keep(vec![0u8; 8]);
        }
        assert_eq!(spare.rooms.len(), MOST);
        // A room of another size than the one kept is not kept; asking for another size lets
        // the old size's rooms go.
        spare.keep(vec![0u8; 16]);
        assert_eq!(spare.rooms.len(), MOST);
        assert!(spare.take(16).is_none());
        assert!(spare.rooms.is_empty() && spare.take(8).is_none());
        // No more bytes than `MOST_BYTES`: of rooms over half of it, one.
        let large = MOST_BYTES / 2 + 1;
        assert!(spare.take(large).is_none());
        spare.keep(vec![0u8; large]);
        spare.keep(vec![0u8; large]);
        assert_eq!(spare.rooms.len(), 1);
    }
}
