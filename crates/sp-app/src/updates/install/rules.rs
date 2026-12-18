//! What a new Windows version may hold, file by file: the rules the updater applies before it
//! puts a version in ([`super::check_windows_files`], [`super::unpack`]). Nothing here asks the
//! system or reads more than a file's first bytes, and nothing but the standard library is used,
//! so scripts/windows-package-check.rs compiles this same file in to check a package against these
//! very rules before it is zipped (scripts/windows-package.sh): a release an installed copy would
//! refuse never leaves.

use std::io::Read;
use std::path::Path;

/// The largest a version may be once unpacked (the Windows updater's own unpacking).
pub const MOST_UNPACKED: u64 = 1024 * 1024 * 1024;

/// What a file of a new Windows version must be, by its place and kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Must {
    /// Signed as SoftPresenter ([`super::OURS`]): its program, and any other program or library.
    Ours,
    /// Signed by Microsoft ([`super::MICROSOFT`]): WebView2's loader.
    Microsoft,
    /// FFmpeg's programs: the app's own FFmpeg (the SHA-256 the running app pins, ffmpeg's or
    /// ffprobe's), or signed as SoftPresenter (a new FFmpeg, which is signed for its release).
    PinnedOrOurs(Program),
    /// Never in a version: a kind of file Windows runs, or that changes how it loads a program,
    /// which no package has.
    Refused,
    /// Data, which the download's SHA-256 covers.
    Nothing,
}

/// The kinds of file, besides programs and libraries, that Windows runs or that change how it
/// loads a program: no package has any, and a version that does is refused.
pub const NEVER: &str = "application appx appxbundle bat cmd com cpl gadget hta inf jar js jse lnk local manifest msc msi \
                     msix msixbundle msp mst pif ps1 psd1 psm1 reg scf scr url vbe vbs wsf wsh";

/// One of FFmpeg's two programs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    Ffmpeg,
    Ffprobe,
}

/// Whether `file` (relative to the new version's folder) is at its top, beside the program.
pub fn at_top(file: &Path) -> bool {
    file.parent().is_some_and(|parent| parent.as_os_str().is_empty())
}

/// What the file at `file` (relative to the new version's folder) must be; `program`: whether it
/// starts as a Windows program or library does ("MZ"), whatever its name.
pub fn must_for(file: &Path, program: bool) -> Must {
    let lower =
        |part: Option<&std::ffi::OsStr>| part.map(|part| part.to_string_lossy().to_lowercase()).unwrap_or_default();
    let (name, kind) = (lower(file.file_name()), lower(file.extension()));
    match name.as_str() {
        "softpresenter.exe" if at_top(file) => Must::Ours,
        "webview2loader.dll" if at_top(file) => Must::Microsoft,
        "ffmpeg.exe" if at_top(file) => Must::PinnedOrOurs(Program::Ffmpeg),
        "ffprobe.exe" if at_top(file) => Must::PinnedOrOurs(Program::Ffprobe),
        _ if NEVER.split_whitespace().any(|never| never == kind) => Must::Refused,
        _ if program || kind == "exe" || kind == "dll" => Must::Ours,
        _ => Must::Nothing,
    }
}

/// Whether a file starts as a Windows program or library does.
pub fn starts_as_a_program(path: &Path) -> bool {
    let mut start = [0u8; 2];
    std::fs::File::open(path).and_then(|mut file| file.read_exact(&mut start)).is_ok() && &start == b"MZ"
}

/// Whether a name in the download is one Windows keeps as it is: no character Windows refuses
/// in a name, and no dot or space at its end, which Windows would drop (a name such as
/// `version.dll.` would land as `version.dll`).
pub fn kept_as_named(part: &str) -> bool {
    !part.is_empty()
        && !part.ends_with(['.', ' '])
        && !part.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*' | '\\'))
}

/// Whether `file` (relative to the new version's folder) is its program, SoftPresenter.exe at its
/// top.
pub fn is_the_program(file: &Path) -> bool {
    at_top(file) && file.as_os_str().eq_ignore_ascii_case("SoftPresenter.exe")
}
