//! A video decoder of the computer's own that decodes straight into memory a display shows: a
//! Raspberry Pi 4's H.264 decoder, on a Room box's planes. Whoever drives the display provides
//! it ([`decode_on_chip_with`]); FFmpeg then only takes the video's access units out of its
//! file (`-c:v copy`), and each picture comes back in memory a display plane shows as it is,
//! with nothing copied. Played that way only where a display shows the video's pictures from
//! its own memory (`lend_planes_from`), for H.264 the decoder takes; anything else is decoded
//! by FFmpeg as before, and so is a video the decoder fails on before its first picture.

use std::io;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use crate::LentRoom;

/// A decoded picture, in a room the display shows ([`LentRoom::number`]). Its lines of
/// brightness start the room, `width` bytes each; its lines of colour pairs start at
/// `chroma_at`. Let go, it goes back to its decoder.
pub struct ChipPicture {
    pub room: Box<dyn LentRoom>,
    /// The time given with the access unit it was decoded from ([`ChipDecoder::feed`]).
    pub micros: i64,
    pub width: u32,
    pub height: u32,
    pub chroma_at: usize,
}

/// One stream's decoder: access units in, pictures out in the order they are shown.
pub trait ChipDecoder: Send {
    /// Hands it one access unit (H.264, Annex B) with a time its picture comes back with.
    /// False when it has no room for one now.
    fn feed(&mut self, unit: &[u8], micros: i64) -> io::Result<bool>;
    /// The stream has ended: the pictures it holds come out, then [`ChipDecoder::ended`].
    fn finish(&mut self) -> io::Result<()>;
    /// Waits up to `most` for a picture or room for input.
    fn wait(&mut self, most: Duration) -> io::Result<()>;
    /// A picture, if one is ready.
    fn picture(&mut self) -> io::Result<Option<ChipPicture>>;
    fn ended(&self) -> bool;
}

/// Opens decoders.
pub trait ChipDecoders: Send + Sync {
    /// A decoder for an H.264 stream (of a size the decoder takes: see `chip_decoder`).
    fn open(&self) -> io::Result<Box<dyn ChipDecoder>>;
}

static CHIP: OnceLock<Arc<dyn ChipDecoders>> = OnceLock::new();

/// From now on, H.264 videos whose pictures are read into lent rooms are decoded by `decoders`
/// where they can be. Set once for the process.
pub fn decode_on_chip_with(decoders: Arc<dyn ChipDecoders>) {
    let _ = CHIP.set(decoders);
}

/// The decoders, once set.
pub(crate) fn decoders() -> Option<&'static Arc<dyn ChipDecoders>> {
    CHIP.get()
}
