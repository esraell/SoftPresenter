//! `file`: a file on this computer another program writes (a scoreboard's, a streaming tool's),
//! looked at every [`Limits::poll`] and read again when its time or size changes. At most
//! [`Limits::document`] bytes. A file that can't be read (half-written, say) is tried again at
//! the next look, its values kept meanwhile.
//!
//! The file is opened once for each look, and only what that handle says of it counts, so it
//! can't be swapped between being looked at and being read: a plain file, never a folder, a
//! device or a pipe (opened without waiting for a writer), no bigger than allowed. A link put in
//! the file's place is not followed, unless the path was a link when it was given
//! ([`SourceConfig::follow_link`]).

use std::fs::File;
use std::io::Read;
use std::time::SystemTime;

use super::mapping;
use super::run::{Ctx, Limits, Tried};
use super::{SourceConfig, Trouble};

/// What tells a file changed: its time and its size.
type Stamp = (Option<SystemTime>, u64);

pub fn run(mut ctx: Ctx) {
    let mut seen: Option<Stamp> = None;
    ctx.connecting();
    while ctx.running() {
        match open(&ctx.config, ctx.limits.document) {
            Err(trouble) => {
                seen = None;
                ctx.trouble(trouble, ctx.limits.poll);
            }
            Ok((file, stamp)) if seen != Some(stamp) => {
                match read(file, ctx.limits.document).and_then(|bytes| mapped(&ctx.config, &bytes)) {
                    Ok(tried) => {
                        seen = Some(stamp);
                        ctx.values(tried.batch);
                        ctx.live(None);
                    }
                    Err(trouble) => ctx.trouble(trouble, ctx.limits.poll),
                }
            }
            Ok(_) => ctx.heard(),
        }
        if !ctx.wait(ctx.limits.poll) {
            break;
        }
    }
}

/// The file read and mapped once.
pub fn once(config: &SourceConfig, limits: Limits) -> Result<Tried, Trouble> {
    let (file, _) = open(config, limits.document)?;
    mapped(config, &read(file, limits.document)?)
}

fn mapped(config: &SourceConfig, bytes: &[u8]) -> Result<Tried, Trouble> {
    let document = mapping::read(config.format, bytes)?;
    let picked = mapping::apply(config.target(), &config.map, &document, None);
    Ok(Tried { batch: picked.batch, missing: picked.missing, event: None })
}

/// The file opened, and what its handle says of it: a plain file no bigger than `most`, or
/// [`Trouble::NoFile`] (a folder, a device, a pipe, a link not chosen, nothing there) or
/// [`Trouble::TooLarge`].
fn open(config: &SourceConfig, most: usize) -> Result<(File, Stamp), Trouble> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A pipe opened to read waits for a writer unless asked not to; a plain file is read
        // the same either way.
        let flags = nix::libc::O_NONBLOCK | if config.follow_link { 0 } else { nix::libc::O_NOFOLLOW };
        options.custom_flags(flags);
    }
    #[cfg(windows)]
    if !config.follow_link {
        use std::os::windows::fs::OpenOptionsExt;
        /// `FILE_FLAG_OPEN_REPARSE_POINT`: a link is opened itself, and its handle says it is
        /// a link, not a plain file.
        const OPEN_THE_LINK: u32 = 0x0020_0000;
        options.custom_flags(OPEN_THE_LINK);
    }
    let file = options.open(&config.url).map_err(|_| Trouble::NoFile)?;
    let about = file.metadata().map_err(|_| Trouble::NoFile)?;
    if !about.is_file() {
        return Err(Trouble::NoFile);
    }
    if about.len() > most as u64 {
        return Err(Trouble::TooLarge);
    }
    Ok((file, (about.modified().ok(), about.len())))
}

/// At most `most` bytes of the file; more (it grew since it was opened) is
/// [`Trouble::TooLarge`].
fn read(file: File, most: usize) -> Result<Vec<u8>, Trouble> {
    let mut bytes = Vec::new();
    file.take(most as u64 + 1).read_to_end(&mut bytes).map_err(|_| Trouble::NoFile)?;
    if bytes.len() > most {
        return Err(Trouble::TooLarge);
    }
    Ok(bytes)
}
