//! A file the system won't let the app open: what the operator is told, which is what happened
//! (and never that the file is of the wrong kind, when it was never read).
//!
//! One case has a sentence of its own. Since macOS 14 a program can't open files in another
//! program's own folder (`~/Library/Containers/<its id>/…`, or a folder programs share,
//! `~/Library/Group Containers/<id>/…`): the system answers "Operation not permitted", though
//! it still says how large the file is. A file dragged straight out of a chat program is
//! handed over by its place in that program's folder, so that is what a drop from one meets.
//! The sentence says so, and how to get the file in.

use std::path::Path;

use crate::i18n::tf;

/// The system's number for "Operation not permitted" (`EPERM`), on every Unix.
pub const NOT_PERMITTED: i32 = 1;

/// The id of the other program's folder `path` is in, under the home folder `home`: the name
/// of the folder in `Library/Containers` or `Library/Group Containers` ("org.example.Chat").
/// `None` for a file anywhere else, and for those folders themselves.
pub fn other_apps_folder(path: &Path, home: &Path) -> Option<String> {
    let mut parts = path.strip_prefix(home).ok()?.components().map(|part| part.as_os_str());
    if parts.next()? != "Library" {
        return None;
    }
    let kept = parts.next()?;
    if kept != "Containers" && kept != "Group Containers" {
        return None;
    }
    let id = parts.next()?.to_string_lossy().into_owned();
    // The file is somewhere inside it.
    parts.next().map(|_| id)
}

/// The id of the other program's folder a file is in, on this computer (a Mac's home folder).
pub fn other_apps_folder_here(path: &Path) -> Option<String> {
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty())?;
    other_apps_folder(path, Path::new(&home))
}

/// Whether the system refused to open `path` because it is in another program's folder: a
/// Mac's "Operation not permitted" for a file there.
pub fn kept_by_another_app(path: &Path, error: &std::io::Error) -> bool {
    cfg!(target_os = "macos") && error.raw_os_error() == Some(NOT_PERMITTED) && other_apps_folder_here(path).is_some()
}

/// The sentence for a file that couldn't be opened or read, with the system's `error`.
pub fn sentence(path: &Path, error: &std::io::Error) -> String {
    let name = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    if kept_by_another_app(path, error) {
        return in_another_apps_folder(&name);
    }
    tf("notices.open.failed", "{name} couldn't be opened: {error}", &[("name", &name), ("error", &error.to_string())])
}

/// The sentence for a file in another program's folder that macOS wouldn't let the app open.
pub fn in_another_apps_folder(name: &str) -> String {
    tf(
        "notices.open.other_app",
        "macOS didn't let SoftPresenter open {name} in another app's folder. Save it from that app to Downloads, then bring it in from there.",
        &[("name", name)],
    )
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    #[test]
    fn a_file_in_another_programs_folder_is_known_by_its_place() {
        let home = PathBuf::from("/Users/someone");
        let inside = |rest: &str| other_apps_folder(&home.join(rest), &home);
        assert_eq!(
            inside("Library/Containers/org.example.Chat/Data/tmp/Songs.proBundle").as_deref(),
            Some("org.example.Chat")
        );
        assert_eq!(inside("Library/Containers/org.example.Chat/Sky.png").as_deref(), Some("org.example.Chat"));
        assert_eq!(
            inside("Library/Group Containers/AB12CD34EF.org.example.Chat/stable/media/Sky.png").as_deref(),
            Some("AB12CD34EF.org.example.Chat")
        );
        // Not those folders themselves, nor anywhere else.
        assert_eq!(inside("Library/Containers/org.example.Chat"), None);
        assert_eq!(inside("Library/Containers"), None);
        assert_eq!(inside("Library/Application Support/Chat/Sky.png"), None);
        assert_eq!(inside("Downloads/Songs.proBundle"), None);
        assert_eq!(inside("Downloads/Library/Containers/org.example.Chat/Sky.png"), None);
        // Nor in another person's home folder, which the system keeps closed its own way.
        let elsewhere = Path::new("/Users/another/Library/Containers/org.example.Chat/Data/Sky.png");
        assert_eq!(other_apps_folder(elsewhere, &home), None);
    }

    #[test]
    fn a_file_that_cant_be_opened_is_said_with_the_systems_reason() {
        let gone = std::io::Error::from_raw_os_error(2);
        let said = sentence(Path::new("/somewhere/Songs.proBundle"), &gone);
        assert!(said.starts_with("Songs.proBundle couldn't be opened: "), "{said}");
        assert!(said.contains("os error 2"), "{said}");
        // "Not permitted" anywhere but another program's folder is said the plain way too.
        let refused = std::io::Error::from_raw_os_error(NOT_PERMITTED);
        let said = sentence(Path::new("/somewhere/Songs.proBundle"), &refused);
        assert!(said.starts_with("Songs.proBundle couldn't be opened: "), "{said}");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_file_macos_keeps_in_another_programs_folder_is_said_so_and_how_to_bring_it_in() {
        let home = std::env::var_os("HOME").unwrap();
        let kept = Path::new(&home).join("Library/Containers/org.example.Chat/Data/tmp/Songs.proBundle");
        let refused = std::io::Error::from_raw_os_error(NOT_PERMITTED);
        assert!(kept_by_another_app(&kept, &refused));
        let said = sentence(&kept, &refused);
        assert!(
            said.starts_with("macOS didn't let SoftPresenter open Songs.proBundle in another app's folder."),
            "{said}"
        );
        assert!(said.contains("Downloads"), "{said}");
        // Any other reason there is said the plain way.
        let gone = std::io::Error::from_raw_os_error(2);
        assert!(sentence(&kept, &gone).starts_with("Songs.proBundle couldn't be opened: "));
    }
}
