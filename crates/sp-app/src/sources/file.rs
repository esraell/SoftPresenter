//! `file`: a file on this computer another program writes (a scoreboard's, a streaming tool's),
//! looked at every [`Limits::poll`] and read again when its time or size changes. At most
//! [`Limits::document`] bytes. A file that can't be read (half-written, say) is tried again at
//! the next look, its values kept meanwhile.

use std::io::Read;
use std::path::Path;
use std::time::SystemTime;

use super::mapping;
use super::run::{Ctx, Limits, Tried};
use super::{SourceConfig, Trouble};

pub fn run(mut ctx: Ctx) {
    let path = std::path::PathBuf::from(&ctx.config.url);
    let mut seen: Option<(Option<SystemTime>, u64)> = None;
    ctx.connecting();
    while ctx.running() {
        let stamp =
            std::fs::metadata(&path).ok().filter(|meta| meta.is_file()).map(|meta| (meta.modified().ok(), meta.len()));
        match stamp {
            None => {
                seen = None;
                ctx.trouble(Trouble::NoFile, ctx.limits.poll);
            }
            Some(stamp) if seen != Some(stamp) => match once(&ctx.config, ctx.limits) {
                Ok(tried) => {
                    seen = Some(stamp);
                    ctx.values(tried.batch);
                    ctx.live(None);
                }
                Err(trouble) => ctx.trouble(trouble, ctx.limits.poll),
            },
            Some(_) => {}
        }
        if !ctx.wait(ctx.limits.poll) {
            break;
        }
    }
}

/// The file read and mapped once.
pub fn once(config: &SourceConfig, limits: Limits) -> Result<Tried, Trouble> {
    let bytes = read(Path::new(&config.url), limits.document)?;
    let document = mapping::read(config.format, &bytes)?;
    let picked = mapping::apply(config.target(), &config.map, &document, None);
    Ok(Tried { batch: picked.batch, missing: picked.missing, event: None })
}

/// At most `most` bytes of the file; more is [`Trouble::TooLarge`].
fn read(path: &Path, most: usize) -> Result<Vec<u8>, Trouble> {
    let file = std::fs::File::open(path).map_err(|_| Trouble::NoFile)?;
    let mut bytes = Vec::new();
    file.take(most as u64 + 1).read_to_end(&mut bytes).map_err(|_| Trouble::NoFile)?;
    if bytes.len() > most {
        return Err(Trouble::TooLarge);
    }
    Ok(bytes)
}
