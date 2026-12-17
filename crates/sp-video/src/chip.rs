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
    /// Makes it ready for the same stream from another place (a seek, or a video going round
    /// its end): what it has not decoded is dropped, and the next unit handed to it starts
    /// with the stream's parameter sets and a key picture. An error (the default: it can't)
    /// has it closed, and another opened.
    fn again(&mut self) -> io::Result<()> {
        Err(io::Error::other("this decoder is not used again"))
    }
    /// For the sync trace: how many access units it holds, and how many pictures it has room
    /// for, where it can say.
    fn queued(&self) -> Option<(usize, usize)> {
        None
    }
}

/// A video's decoder between two runs of the video (`ffmpeg::chip`): the run that stops
/// leaves it here, and the next takes it, so one video has one decoder through its seeks and
/// its goings round. Closed with the player.
pub(crate) type KeptDecoder = Arc<std::sync::Mutex<Option<Box<dyn ChipDecoder>>>>;

/// Opens decoders.
pub trait ChipDecoders: Send + Sync {
    /// A decoder for an H.264 stream (of a size the decoder takes: see `chip_decoder`). An
    /// error of the kind `ResourceBusy` when it decodes as many videos as it can already:
    /// nothing is wrong with it or with the video.
    fn open(&self) -> io::Result<Box<dyn ChipDecoder>>;
    /// Why the computer's decoder is taken to have stopped answering, once it is (one gave
    /// nothing back for a second, or its opening or closing has lasted that long): from then
    /// on no video is given to it, and those it had are decoded by FFmpeg from where they are.
    /// Never waits.
    fn stopped(&self) -> Option<String> {
        None
    }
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

/// Why the decoders have stopped answering, if they are set and have ([`ChipDecoders::stopped`]).
pub(crate) fn stopped() -> Option<String> {
    CHIP.get().and_then(|decoders| decoders.stopped())
}
