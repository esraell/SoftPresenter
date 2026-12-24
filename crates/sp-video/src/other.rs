//! Other systems: pictures in formats beyond the common few aren't read there yet.

use std::path::Path;

use crate::Frame;

pub fn picture(_path: &Path, _max_side: u32) -> Result<Frame, String> {
    Err("This picture format can be opened on macOS only, for now.".to_owned())
}

/// The system's own reader of pictures: on macOS only, for now.
pub fn picture_size(_path: &Path) -> Result<(u32, u32), String> {
    Err("This picture format can be opened on macOS only, for now.".to_owned())
}

/// How deep a picture is, as the system's own reader says: on macOS only.
pub fn picture_depth(_path: &Path) -> Option<u32> {
    None
}

#[cfg(not(windows))]
const NO_PDF: &str =
    "PDF files can be turned into slides on macOS and Windows only, for now. Export the slides as pictures instead.";

#[cfg(not(windows))]
pub fn pdf_sizes(
    _path: &Path,
    _max_width: u32,
    _max_height: u32,
    _most_pages: usize,
) -> Result<(Vec<(u32, u32)>, usize), String> {
    Err(NO_PDF.to_owned())
}

#[cfg(not(windows))]
pub fn pdf_draw(
    _path: &Path,
    _max_width: u32,
    _max_height: u32,
    _most_pages: usize,
    _threads: usize,
    _each: impl Fn(usize, Frame) -> bool + Sync,
) -> Result<usize, String> {
    Err(NO_PDF.to_owned())
}

/// The account's home folder from the system's own records: on macOS only, for now.
pub fn home_folder() -> Option<std::path::PathBuf> {
    None
}

/// Whether the computer is set to reduce motion: asked on macOS only here (Windows is asked
/// through its own calls; the Linux desktops keep it where nothing here reads).
pub fn reduce_motion() -> Option<bool> {
    None
}

/// Display names come from the window system on other systems.
pub fn display_names() -> Vec<(u32, String)> {
    Vec::new()
}
