//! The way a track's decoded sound crosses from the thread that decodes it to the sound card's
//! thread that plays it: a ring of fixed size, written by one thread and read by one other.
//! The sound card's side never waits, takes no lock and asks for no memory: taking frames is a
//! few atomic loads and stores. Nothing here is unsafe; a second writer or reader could only
//! garble the sound, never memory.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};

use super::resample::Frame;

#[derive(Debug)]
pub struct Ring {
    /// Each sample's bits, left and right side by side.
    words: Box<[AtomicU32]>,
    /// How many samples have ever been read and written; where each end is, is that count's
    /// place in the ring. Only the reader moves the first, only the writer the second.
    read: AtomicUsize,
    written: AtomicUsize,
    /// For a live stream: the most it keeps waiting, and the oldest sample still safe to read.
    live: Option<Live>,
}

/// A live ring's ends: the writer drops the oldest samples rather than wait for room.
#[derive(Debug)]
struct Live {
    /// The most samples kept waiting, never more than the ring has room for; only the writer
    /// changes it (`Ring::set_cap`).
    cap: AtomicUsize,
    /// The oldest sample still safe to read.
    floor: AtomicUsize,
    /// It was moved on by [`Ring::leave_out`]: the reader fades over what it passes.
    fade: AtomicBool,
}

/// How long the edge of a piece left out, or of a silence put in, is faded: two milliseconds at
/// 48 kHz, enough for no click.
pub const EDGE: usize = 96;

impl Ring {
    /// A ring with room for at least `frames` stereo frames (a power of two of samples).
    pub fn new(frames: usize) -> Ring {
        let words = (frames * 2).max(2).next_power_of_two();
        Ring {
            words: (0..words).map(|_| AtomicU32::new(0)).collect(),
            read: AtomicUsize::new(0),
            written: AtomicUsize::new(0),
            live: None,
        }
    }

    /// A ring for live sound with room for at least `frames` stereo frames. It keeps as many
    /// waiting as it has room for, or as `set_cap` says, discarding the oldest on overflow.
    pub fn live(frames: usize) -> Self {
        let ring = Self::new(frames.max(1));
        let cap = AtomicUsize::new(ring.words.len());
        Self { live: Some(Live { cap, floor: AtomicUsize::new(0), fade: AtomicBool::new(false) }), ..ring }
    }

    /// The frames the ring has room for.
    #[cfg(test)]
    pub fn room(&self) -> usize {
        self.words.len() / 2
    }

    /// The writer of a live ring keeps no more than `frames` waiting from its next frames on
    /// (never more than the ring has room for).
    pub fn set_cap(&self, frames: usize) {
        if let Some(live) = &self.live {
            live.cap.store((2 * frames).clamp(2, self.words.len()), Ordering::Relaxed);
        }
    }

    fn oldest(read: usize, floor: usize) -> usize {
        if floor.wrapping_sub(read) as isize > 0 { floor } else { read }
    }

    fn word(&self, at: usize) -> &AtomicU32 {
        &self.words[at & (self.words.len() - 1)]
    }

    /// Frames waiting to be read.
    pub fn len(&self) -> usize {
        let read = self.read.load(Ordering::Acquire);
        let written = self.written.load(Ordering::Acquire);
        let Some(live) = &self.live else { return written.wrapping_sub(read) / 2 };
        let waiting = written.wrapping_sub(Self::oldest(read, live.floor.load(Ordering::SeqCst)));
        waiting.min(live.cap.load(Ordering::Relaxed)) / 2
    }

    /// The writer of a live ring leaves out the next `frames` of those waiting (never the last
    /// [`EDGE`]): the reader goes from the one before them to the one after them with no click.
    pub fn leave_out(&self, frames: usize) {
        let Some(live) = &self.live else { return };
        let frames = frames.min(self.len().saturating_sub(EDGE));
        let from = Self::oldest(self.read.load(Ordering::SeqCst), live.floor.load(Ordering::SeqCst));
        live.fade.store(true, Ordering::SeqCst);
        live.floor.store(from.wrapping_add(2 * frames), Ordering::SeqCst);
    }

    /// The writer puts in as many of `frames` as there is room for, and says how many.
    pub fn put(&self, frames: &[Frame]) -> usize {
        let written = self.written.load(Ordering::Relaxed);
        let used = written.wrapping_sub(self.read.load(Ordering::Acquire));
        let count = frames.len().min((self.words.len() - used) / 2);
        for (at, frame) in frames[..count].iter().enumerate() {
            self.word(written.wrapping_add(2 * at)).store(frame[0].to_bits(), Ordering::Relaxed);
            self.word(written.wrapping_add(2 * at + 1)).store(frame[1].to_bits(), Ordering::Relaxed);
        }
        // Only now can the reader see them.
        self.written.store(written.wrapping_add(2 * count), Ordering::Release);
        count
    }

    /// Live writer. Publish the discard point before rewriting any slot. The reader
    /// checks it again after copying, so it can skip an overwritten block without waiting.
    pub fn put_latest(&self, frames: &[Frame]) {
        let Some(Live { cap, floor, .. }) = &self.live else { return };
        let cap = cap.load(Ordering::Relaxed);
        let written = self.written.load(Ordering::Relaxed);
        let frames = &frames[frames.len().saturating_sub(cap / 2)..];
        let end = written.wrapping_add(2 * frames.len());
        let read = Self::oldest(self.read.load(Ordering::SeqCst), floor.load(Ordering::SeqCst));
        let oldest = if end.wrapping_sub(read) > cap { end.wrapping_sub(cap) } else { read };
        floor.store(oldest, Ordering::SeqCst);
        for (at, frame) in frames.iter().enumerate() {
            self.word(written.wrapping_add(2 * at)).store(frame[0].to_bits(), Ordering::SeqCst);
            self.word(written.wrapping_add(2 * at + 1)).store(frame[1].to_bits(), Ordering::SeqCst);
        }
        self.written.store(end, Ordering::Release);
    }

    fn frame(&self, at: usize, order: Ordering) -> Frame {
        [0, 1].map(|side| f32::from_bits(self.word(at.wrapping_add(side)).load(order)))
    }

    /// The reader takes up to `out.len()` frames into `out`, and says how many. Never waits.
    pub fn take(&self, out: &mut [Frame]) -> usize {
        // Once more where the writer has moved on the oldest meanwhile.
        self.take_once(out).or_else(|| self.take_once(out)).unwrap_or(0)
    }

    /// `None` when the oldest was moved on while its frames were copied.
    fn take_once(&self, out: &mut [Frame]) -> Option<usize> {
        let was = self.read.load(Ordering::Relaxed);
        let written = self.written.load(Ordering::Acquire);
        let (read, order) = self.live.as_ref().map_or((was, Ordering::Relaxed), |live| {
            (Self::oldest(was, live.floor.load(Ordering::SeqCst)), Ordering::SeqCst)
        });
        // The writer may be filling a new batch beyond this snapshot.
        let waiting = (written.wrapping_sub(read) as isize).max(0) as usize / 2;
        let count = out.len().min(waiting);
        if count == 0 {
            return Some(0);
        }
        for (at, frame) in out[..count].iter_mut().enumerate() {
            *frame = self.frame(read.wrapping_add(2 * at), order);
        }
        if let Some(live) = &self.live {
            let faded = read != was && live.fade.load(Ordering::SeqCst);
            if faded {
                let edge = EDGE.min(count);
                for (at, frame) in out[..edge].iter_mut().enumerate() {
                    let (before, level) = (self.frame(was.wrapping_add(2 * at), order), at as f32 / edge as f32);
                    *frame = [0, 1].map(|side| before[side] * (1.0 - level) + frame[side] * level);
                }
            }
            if Self::oldest(read, live.floor.load(Ordering::SeqCst)) != read {
                return None;
            }
            if faded {
                live.fade.store(false, Ordering::SeqCst);
            }
        }
        self.read.store(read.wrapping_add(2 * count), Ordering::Release);
        Some(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_ring_drops_the_oldest_frames_on_overflow() {
        let ring = Ring::live(4);
        assert_eq!(ring.room(), 4);
        ring.set_cap(3);
        ring.put_latest(&[[1.0, -1.0], [2.0, -2.0]]);
        ring.put_latest(&[[3.0, -3.0], [4.0, -4.0]]);
        let mut out = [[0.0; 2]; 4];
        assert_eq!(ring.len(), 3);
        assert_eq!(ring.take(&mut out), 3);
        assert_eq!(out[..3], [[2.0, -2.0], [3.0, -3.0], [4.0, -4.0]]);
        ring.put_latest(&[[5.0, -5.0], [6.0, -6.0], [7.0, -7.0], [8.0, -8.0]]);
        assert_eq!(ring.take(&mut out), 3);
        assert_eq!(out[..3], [[6.0, -6.0], [7.0, -7.0], [8.0, -8.0]]);
        assert_eq!(ring.take(&mut out), 0);
    }

    #[test]
    fn frames_left_out_are_passed_with_no_step_and_the_rest_come_as_they_are() {
        let ring = Ring::live(4096);
        ring.put_latest(&(0..2000).map(|n| [n as f32; 2]).collect::<Vec<_>>());
        let mut out = [[0.0; 2]; 256];
        assert_eq!(ring.take(&mut out), 256);
        ring.leave_out(1000);
        assert_eq!(ring.len(), 744);
        // What comes next does not bring them back.
        ring.put_latest(&[[2000.0; 2]]);
        assert_eq!((ring.len(), ring.take(&mut out)), (745, 256));
        assert_eq!(out[0], [256.0; 2]);
        assert!(out[..=EDGE].windows(2).all(|two| (0.0..12.0).contains(&(two[1][0] - two[0][0]))));
        assert_eq!(out[EDGE], [(256 + 1000 + EDGE) as f32; 2]);
        assert_eq!(ring.take(&mut out), 256);
        assert_eq!(out[0], [1512.0; 2]);
        // Never all of it.
        ring.leave_out(1000);
        assert_eq!(ring.len(), EDGE);
    }

    #[test]
    fn frames_come_out_as_they_went_in_round_and_round_and_never_more_than_there_is_room_for() {
        let ring = Ring::new(8);
        assert_eq!(ring.len(), 0);
        let mut out = [[0.0; 2]; 8];
        assert_eq!(ring.take(&mut out), 0);
        let frames: Vec<Frame> = (0..20).map(|n| [n as f32, -(n as f32)]).collect();
        // Round the ring several times, in uneven pieces.
        let (mut sent, mut got) = (0, Vec::new());
        while got.len() < frames.len() {
            sent += ring.put(&frames[sent..(sent + 5).min(frames.len())]);
            assert!(ring.len() <= 8);
            let taken = ring.take(&mut out[..3]);
            got.extend_from_slice(&out[..taken]);
        }
        assert_eq!(got, frames);
        // Full: no more goes in.
        assert_eq!(ring.put(&[[1.0, 1.0]; 12]), 8);
        assert_eq!(ring.put(&[[1.0, 1.0]]), 0);
        assert_eq!(ring.len(), 8);
    }

    #[test]
    fn one_thread_writes_while_another_reads_and_nothing_is_lost_or_out_of_order() {
        let ring = std::sync::Arc::new(Ring::new(256));
        let writer = ring.clone();
        let total = 200_000usize;
        let handle = std::thread::spawn(move || {
            let mut n = 0usize;
            while n < total {
                let chunk: Vec<Frame> = (n..(n + 97).min(total)).map(|k| [k as f32, k as f32 + 0.5]).collect();
                let mut sent = 0;
                while sent < chunk.len() {
                    sent += writer.put(&chunk[sent..]);
                    std::thread::yield_now();
                }
                n += chunk.len();
            }
        });
        let mut next = 0usize;
        let mut out = [[0.0; 2]; 61];
        while next < total {
            let taken = ring.take(&mut out);
            for frame in &out[..taken] {
                assert_eq!(*frame, [next as f32, next as f32 + 0.5]);
                next += 1;
            }
            std::thread::yield_now();
        }
        handle.join().unwrap();
    }
}
