//! Feature reports through a HID device file: the two `ioctl`s Linux gives for them
//! (`HIDIOCSFEATURE` and `HIDIOCGFEATURE`, `linux/hidraw.h`). The first byte of the buffer is the
//! report's number, both ways.

use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;

nix::ioctl_readwrite_buf!(hid_set_feature, b'H', 0x06, u8);
nix::ioctl_readwrite_buf!(hid_get_feature, b'H', 0x07, u8);

/// Sends a feature report (`report[0]` is its number).
pub fn set(file: &File, report: &mut [u8]) -> io::Result<()> {
    // SAFETY: the descriptor is open for as long as `file` is borrowed, and the kernel reads at
    // most `report.len()` bytes of the buffer, the length the request's number carries.
    unsafe { hid_set_feature(file.as_raw_fd(), report) }.map(|_| ()).map_err(io::Error::from)
}

/// Reads a feature report into `report`, whose first byte says which; says how many bytes came.
pub fn get(file: &File, report: &mut [u8]) -> io::Result<usize> {
    // SAFETY: the descriptor is open for as long as `file` is borrowed, and the kernel writes at
    // most `report.len()` bytes into the buffer, the length the request's number carries.
    let read = unsafe { hid_get_feature(file.as_raw_fd(), report) }.map_err(io::Error::from)?;
    Ok(usize::try_from(read).unwrap_or(0).min(report.len()))
}
