//! A screen shown through the display hardware's own planes, with no window system: Linux's
//! KMS, driven by atomic commits. For a box that runs its screens only (SoftPresenter Room on a
//! Raspberry Pi or an old PC, `softpresenter --screens-only` with no compositor running).
//!
//! The display controller lays a few pictures (planes) over each other itself, each with its
//! own alpha, at every refresh. So a slide is copied once into a buffer the display scans out,
//! and a dissolve between two slides is two numbers changed at each refresh: no pixel is
//! touched, on the processor or the GPU.
//!
//! - [`plan`] holds the decisions (the mode, the pixel format, a fade's step as alphas), apart
//!   from the hardware, and is built and tested on every system.
//! - The rest is Linux's: a [`Card`], the [`Display`]s connected to it, a [`Screen`] for each
//!   one shown on, and a [`Watch`] that says when a display was plugged in or out.
//!
//! Nothing here puts the console into graphics mode. While this program holds the card, the
//! kernel's console can't draw on it; when the program ends, however it ends, the kernel gives
//! the display back to the console itself.

pub mod plan;

#[cfg(target_os = "linux")]
mod linux;

/// H.265 as a decoder that is told everything about each picture needs it read (a Raspberry
/// Pi's HEVC decoder): plain functions, tested on every system, used on Linux.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod hevc;

/// A Raspberry Pi's own video decoders (a Pi 4's for H.264, a Pi 5's and 4's for HEVC), through
/// V4L2: the only `unsafe` code of the crate is their ioctls and the mapping of their buffers,
/// in `v4l2` (AGENTS.md lists it). Each block says why it is sound.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
mod v4l2;

#[cfg(target_os = "linux")]
mod chip;

#[cfg(target_os = "linux")]
mod hevc_chip;

/// Pictures laid out in columns, as a Raspberry Pi's HEVC decoder writes them, made plain.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod columns;

#[cfg(target_os = "linux")]
pub use chip::{ChipDecoder, ChipPicture, Layout, chip_decoder_answers, chip_decoder_path, chip_decoder_state};
pub use columns::Columns;
#[cfg(target_os = "linux")]
pub use hevc_chip::{HevcDecoder, hevc_decoder_path, hevc_decoder_stopped};
#[cfg(target_os = "linux")]
pub use linux::{
    Card, Display, Encoding, Moved, PairFacts, Pixels, Reached, Room, Screen, Video, VideoBuffer, VideoTap, Watch,
};
