//! What is done as the app ends, once nothing of it uses the library any more: a copy put back,
//! and the version before put in place of this one. Then SoftPresenter starts again.
//!
//! It is `main`'s last step, with the app gone but this copy's hold on the data folder still
//! kept, so no other start opens the library meanwhile. The version gone back to may not know
//! any of this, so all of it is done here, by the newer one.

use std::path::{Path, PathBuf};

use super::Copy;
use crate::updates::VERSION;
use crate::updates::previous::{self, Program};

/// What to do as the app ends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Leaving {
    /// The copy to put back, by its folder's name.
    pub put_back: Option<String>,
    /// The version to go back to, checked, and the copy made before (none: the person went on
    /// without one).
    pub program: Option<(Program, Option<Copy>)>,
}

/// Does it (see the module's notes). `true`: SoftPresenter is to be started again by
/// [`start_again`], once the hold on the data folder is let go; `false`: the helper that puts the
/// version before in starts it.
pub fn leave(leaving: &Leaving) -> bool {
    let Some(library) = crate::bible_store::data_dir() else { return true };
    let mut put_back = true;
    if let Some(name) = &leaving.put_back {
        let went = super::put_back(&library, name, VERSION, crate::when::unix_now(), &|_| Ok(()));
        let made = super::list(&library).into_iter().find(|copy| copy.name == *name).map_or(0, |copy| copy.record.made);
        match &went {
            Ok(back) => crate::applog::event(
                "safety copy",
                &format!(
                    "\u{201c}{name}\u{201d} was put back: {} files written, {} taken away, {} left as they are; the library as it was is in \u{201c}{}\u{201d}",
                    back.changed.written, back.changed.removed, back.changed.left, back.before.name
                ),
            ),
            Err(failed) => {
                crate::applog::problem(
                    "safety copy",
                    &format!("\u{201c}{name}\u{201d} was not put back: {}", failed.detail),
                );
            }
        }
        put_back = went.is_ok();
        super::note_put_back(&library, went.map(|back| (made, back.before.record.made)).map_err(|failed| failed.why));
    }
    // The program stays when the songs and settings to go with it couldn't be put back.
    let Some((program, copy)) = leaving.program.as_ref().filter(|_| put_back) else { return true };
    // Settings put back as they were before the update stay that way when it goes in again: only
    // with the work left as it was is what the older version drops brought back.
    let copy = copy.as_ref().filter(|_| leaving.put_back.is_none());
    let noted = copy.map_or(Ok(()), |copy| super::note_going_back(&library, copy));
    match noted.map_err(|failed| failed.detail).and_then(|()| previous::start(program)) {
        Ok(()) => false,
        Err(why) => {
            crate::applog::problem("update", &format!("couldn't go back to {}: {why}", program.version));
            previous::note_not_started(&program.version, &why);
            true
        }
    }
}

/// Starts SoftPresenter again as this program ends: a Mac app as the Finder opens it, once this
/// program has ended (`move_app`'s way); anything else, and a test copy, as it was started, with
/// the same settings. The hold on the data folder must be let go before.
pub fn start_again(quiet: bool) {
    let Ok(exe) = std::env::current_exe() else { return };
    let bundle: Option<PathBuf> = crate::updates::install::mac_bundle(&exe).map(Path::to_path_buf);
    if cfg!(target_os = "macos")
        && let Some(app) = bundle
    {
        crate::move_app::start_moved(&crate::move_app::Moved { app, eject: None, trash: None }, quiet);
        return;
    }
    let mut command = std::process::Command::new(&exe);
    command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    if let Err(e) = command.spawn() {
        eprintln!("SoftPresenter couldn't be started again: {e}");
    }
}
