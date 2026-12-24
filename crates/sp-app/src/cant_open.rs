//! A file the system won't let the app open: what the operator is told, which is what happened
//! (and never that the file is of the wrong kind, when it was never read).
//!
//! One case has a sentence of its own. Since macOS 14 a program can't open files in another
//! program's own folder (`~/Library/Containers/<its id>/…`, or a folder programs share,
//! `~/Library/Group Containers/<id>/…`): the system answers "Operation not permitted", though
//! it still says how large the file is. A file dragged straight out of a chat program is
//! handed over by its place in that program's folder, so that is what a drop from one meets.
//! The sentence says so, and how to get the file in.
//!
//! A drop on a Mac does more first ([`sort_dropped`]), for every kind of file, before anything
//! reads it. The window library takes a drop by the old list of file names and hands over each
//! path, nothing more. A file in another program's folder is tried there and then (no other
//! file is: a file kept in the cloud would be fetched, and a network folder can be slow to
//! answer, on the window's own thread). One the system refuses with "Operation not permitted"
//! is tried again after the drag is read the way AppKit has it read today, as file URLs (`sp-video`'s
//! `drag_offer`), in case the system lets the app in once the file is asked for that way. One
//! still refused is asked for with the system's own Open window, where choosing it is the
//! operator's word that the app may read it ([`chosen`]). That window chooses files only, never a
//! folder, opens in the refused file's folder and names the file in its title; only a file of a
//! refused file's name is taken from it (a folder chosen once brought in a chat program's every
//! cached file). Whatever is let in goes where the drop was going; what isn't is said with the
//! sentence above, and a choice that wasn't a dropped file is said too. Each such drop leaves one line in the
//! log saying what the system did at each step, with the other program's id and never a file's
//! name. A drop whose files all open reads nothing more; it logs one line only if some came from
//! another program's folder, saying from which and that none was refused. Nothing here
//! runs on Windows or Linux.

use std::path::Path;
#[cfg(any(target_os = "macos", test))]
use std::path::PathBuf;

use crate::i18n::tf;
#[cfg(any(target_os = "macos", test))]
use crate::i18n::tn;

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

/// The sentence for a file the app may not open, when the system's own words for it aren't at hand.
pub fn not_permitted(name: &str) -> String {
    let error = std::io::Error::from(std::io::ErrorKind::PermissionDenied).to_string();
    tf("notices.open.failed", "{name} couldn't be opened: {error}", &[("name", name), ("error", &error)])
}

/// The sentence for a file in another program's folder that macOS wouldn't let the app open.
pub fn in_another_apps_folder(name: &str) -> String {
    tf(
        "notices.open.other_app",
        "macOS didn't let SoftPresenter open {name} in another app's folder. Save it from that app to Downloads, then bring it in from there.",
        &[("name", name)],
    )
}

/// The sentence for files the system wouldn't let the app open: each one's own for one file,
/// one for all of several in other programs' folders (a drop of twenty says it once).
#[cfg(any(target_os = "macos", test))]
pub fn sentences(refused: &[(PathBuf, i32)]) -> Vec<String> {
    let kept = |(path, number): &(PathBuf, i32)| kept_by_another_app(path, &std::io::Error::from_raw_os_error(*number));
    if refused.len() > 1 && refused.iter().all(kept) {
        return vec![tn(
            "notices.open.other_app_files",
            refused.len() as u64,
            "macOS didn't let SoftPresenter open {n} file in another app's folder. Save it from that app to Downloads, then bring it in from there.",
            "macOS didn't let SoftPresenter open {n} files in another app's folder. Save them from that app to Downloads, then bring them in from there.",
            &[],
        )];
    }
    refused.iter().map(|(path, number)| sentence(path, &std::io::Error::from_raw_os_error(*number))).collect()
}

/// What a drag from another program offers (`sp_video::DragOffer`, or a test's own).
#[cfg(any(target_os = "macos", test))]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Drag {
    /// The kinds of thing it offers, by the system's identifiers.
    pub types: Vec<String>,
    /// The files it names, read as file URLs, in its order: `None` when nothing was answered.
    pub files: Option<Vec<PathBuf>>,
}

/// What sorting a drop out asks of the system: the system itself in the app ([`Mac`]), a
/// stand-in in the tests.
#[cfg(any(target_os = "macos", test))]
pub trait System {
    /// The system's number for its refusal to open `path` (a file, or a folder to list);
    /// `None` when it opens, and for what is neither.
    fn refusal(&self, path: &Path) -> Option<i32>;
    /// Whether `path` is a folder.
    fn is_folder(&self, path: &Path) -> bool;
    /// Reads the drag in hand as file URLs, and the kinds it offers.
    fn drag(&self) -> Drag;
}

/// The system itself.
#[cfg(target_os = "macos")]
pub struct Mac;

#[cfg(target_os = "macos")]
impl System for Mac {
    fn refusal(&self, path: &Path) -> Option<i32> {
        let meta = match std::fs::metadata(path) {
            Ok(meta) => meta,
            Err(problem) => return problem.raw_os_error(),
        };
        // A pipe or a device is never opened: opening one can wait for ever.
        let tried = if meta.is_file() {
            std::fs::File::open(path).map(drop)
        } else if meta.is_dir() {
            std::fs::read_dir(path).map(drop)
        } else {
            return None;
        };
        tried.err().and_then(|problem| problem.raw_os_error())
    }

    fn is_folder(&self, path: &Path) -> bool {
        std::fs::metadata(path).is_ok_and(|meta| meta.is_dir())
    }

    fn drag(&self) -> Drag {
        let offer = sp_video::drag_offer();
        Drag { types: offer.types, files: offer.files }
    }
}

/// A drop's files, sorted by whether the system lets the app open them.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Default, PartialEq)]
pub struct Sorted {
    /// Those to take in now, in the drop's order. One the drag named by another path that
    /// opens is here under that path.
    pub open: Vec<PathBuf>,
    /// Those of `open` the system refused at first and let in once the drag had been read:
    /// what each is has to be looked at again (it couldn't be read while it was held over
    /// the window).
    pub let_in: Vec<PathBuf>,
    /// Those still refused, with the system's number, to ask for with the Open window.
    pub refused: Vec<(PathBuf, i32)>,
    /// The log's line, when any was refused at first or came from another program's folder.
    pub log: Option<String>,
}

/// Sorts a drop's files (see the module's notes). `home` is the home folder, to tell another
/// program's folder by: only a file in one is tried, and the drag is read only when the system
/// refused one of those with "Operation not permitted". Every other file, and any other
/// trouble opening one, is left to whatever takes the file in, as before.
#[cfg(any(target_os = "macos", test))]
pub fn sort_dropped(paths: Vec<PathBuf>, home: Option<&Path>, system: &dyn System) -> Sorted {
    let kept_in = |path: &Path| home.and_then(|home| other_apps_folder(path, home));
    let before: Vec<bool> =
        paths.iter().map(|path| kept_in(path).is_some() && system.refusal(path) == Some(NOT_PERMITTED)).collect();
    let refused_first = before.iter().filter(|refused| **refused).count();
    if refused_first == 0 {
        // Files from another program's folder that the system let the app open leave a line
        // too, so the log shows whether such a drop met a refusal at all.
        let mut ids: Vec<String> = Vec::new();
        for id in paths.iter().filter_map(|path| kept_in(path)) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        let in_other = paths.iter().filter(|path| kept_in(path).is_some()).count();
        let log = (in_other > 0).then(|| {
            format!(
                "{in_other} of {} dropped files are in another app's folder ({}); macOS refused none with errno {NOT_PERMITTED}",
                paths.len(),
                ids.join(", "),
            )
        });
        return Sorted { open: paths, log, ..Sorted::default() };
    }
    let total = paths.len();
    let drag = system.drag();
    // The drag's files answer the drop's one for one when there are as many: a file it names
    // by another path (under the same file name, so it is the same file) is tried by that
    // path too.
    let named = drag.files.as_deref().filter(|files| files.len() == total);
    let mut sorted = Sorted::default();
    let (mut ids, mut after, mut among) = (Vec::new(), Vec::new(), 0);
    for (at, (path, refused)) in paths.into_iter().zip(before).enumerate() {
        if !refused {
            sorted.open.push(path);
            continue;
        }
        if let Some(id) = kept_in(&path).filter(|id| !ids.contains(id)) {
            ids.push(id);
        }
        if drag.files.as_ref().is_some_and(|files| files.contains(&path)) {
            among += 1;
        }
        let other =
            named.map(|files| &files[at]).filter(|other| **other != path && other.file_name() == path.file_name());
        match system.refusal(&path) {
            None => {
                after.push("opens".to_owned());
                sorted.let_in.push(path.clone());
                sorted.open.push(path);
            }
            Some(_) if let Some(other) = other.filter(|other| system.refusal(other).is_none()) => {
                after.push("opens by the URL's own path".to_owned());
                sorted.let_in.push(other.clone());
                sorted.open.push(other.clone());
            }
            Some(number) => {
                after.push(format!("errno {number}"));
                sorted.refused.push((path, number));
            }
        }
    }
    after.dedup();
    let urls = match &drag.files {
        None => "nothing".to_owned(),
        Some(files) => format!("{} (the refused files' own paths among them: {among})", files.len()),
    };
    let promises = drag.types.iter().any(|kind| kind.to_lowercase().contains("promise"));
    sorted.log = Some(format!(
        "macOS refused {refused_first} of {total} dropped files with errno {NOT_PERMITTED}; other app's folder: {}; \
         the drag offers [{}]; file promises offered: {}; file URLs read from the drag: {urls}; \
         after reading them: {}; {}",
        ids.join(", "),
        types_said(&drag.types),
        if promises { "yes" } else { "no" },
        after.join(", "),
        match (sorted.let_in.len(), sorted.refused.len()) {
            (_, 0) => "all taken in".to_owned(),
            (0, still) => format!("the Open window asks for {still}"),
            (let_in, still) => format!("{let_in} taken in, the Open window asks for {still}"),
        },
    ));
    sorted
}

/// The kinds a drag offers, for the log: the system's identifiers alone, cut to a length and a
/// number a line can carry.
#[cfg(any(target_os = "macos", test))]
fn types_said(types: &[String]) -> String {
    const MOST: usize = 40;
    const LONGEST: usize = 100;
    let mut said: Vec<String> =
        types.iter().take(MOST).map(|kind| kind.chars().filter(|c| !c.is_control()).take(LONGEST).collect()).collect();
    if types.len() > MOST {
        said.push(format!("and {} more", types.len() - MOST));
    }
    said.join(", ")
}

/// The Open window's title, asking again for the files of a drop macOS refused: the file by its
/// name, or, for several, how many with the first one's name.
#[cfg(any(target_os = "macos", test))]
pub fn choose_again(refused: &[(PathBuf, i32)]) -> String {
    let name = |path: &Path| {
        crate::i18n::quoted(
            &path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned()),
        )
    };
    match refused {
        [] => String::new(),
        [(one, _)] => tf(
            "notices.dialog.choose_dropped",
            "Choose {name} again. macOS needs you to pick it here once before SoftPresenter can open it.",
            &[("name", &name(one))],
        ),
        [(first, _), ..] => tn(
            "notices.dialog.choose_dropped_many",
            refused.len() as u64,
            "Choose the {n} file you dropped again, starting with {name}. macOS needs you to pick it here once before SoftPresenter can open it.",
            "Choose the {n} files you dropped again, starting with {name}. macOS needs you to pick them here once before SoftPresenter can open them.",
            &[("name", &name(first))],
        ),
    }
}

/// What came of the Open window asking for the files a drop was refused.
#[cfg(any(target_os = "macos", test))]
#[derive(Debug, Default, PartialEq)]
pub struct Chosen {
    /// The files chosen that open, to take in as the drop would have.
    pub open: Vec<PathBuf>,
    /// What the operator is told of the rest.
    pub said: Vec<String>,
    /// The log's line.
    pub log: String,
}

/// Takes in the Open window's answer for the files a drop was `refused`. Only what matches what
/// was dropped is taken: a file chosen with a refused file's name (in another folder too: a copy
/// saved to Downloads is the same file to the operator), each refused file once, and only if it
/// opens now. A folder is never taken from this window, whatever the window let be chosen (a
/// chat program's whole folder of cached files once came in that way), and nor is a file of
/// any other name: those left out are said. A refused file not chosen, or still refused, is said
/// as when the window is cancelled (or couldn't be shown) and every refused file is; but when
/// nothing chosen was a dropped file, that alone is said.
#[cfg(any(target_os = "macos", test))]
pub fn chosen(refused: &[(PathBuf, i32)], chosen: Vec<PathBuf>, system: &dyn System) -> Chosen {
    let asked = refused.len();
    if chosen.is_empty() {
        let log = format!("the Open window for {asked} dropped files macOS refused: nothing chosen");
        return Chosen { open: Vec::new(), said: sentences(refused), log };
    }
    let count = chosen.len();
    // The refused files not chosen yet.
    let mut waiting: Vec<&(PathBuf, i32)> = refused.iter().collect();
    let (mut open, mut still, mut after) = (Vec::new(), Vec::new(), Vec::new());
    let (mut folders, mut others, mut elsewhere) = (0, 0, 0);
    for path in chosen {
        if system.is_folder(&path) {
            folders += 1;
            continue;
        }
        let same =
            |(dropped, _): &&(PathBuf, i32)| dropped.file_name().is_some() && dropped.file_name() == path.file_name();
        let Some(at) = waiting.iter().position(same) else {
            others += 1;
            continue;
        };
        let (dropped, _) = waiting.remove(at);
        if dropped.parent() != path.parent() {
            elsewhere += 1;
        }
        match system.refusal(&path).filter(|number| *number == NOT_PERMITTED) {
            None => {
                after.push("opens".to_owned());
                open.push(path);
            }
            Some(number) => {
                after.push(format!("errno {number}"));
                still.push((path, number));
            }
        }
    }
    after.dedup();
    let (left_out, not_chosen) = (folders + others, waiting.len());
    // None chosen was a dropped file: that alone is said.
    let none_dropped = count == left_out;
    let mut said = Vec::new();
    if !none_dropped {
        let not_in: Vec<(PathBuf, i32)> = waiting.into_iter().cloned().chain(still).collect();
        said = sentences(&not_in);
    }
    if left_out > 0 {
        said.push(match (none_dropped, asked) {
            (true, 1) => {
                crate::i18n::t("notices.open.not_dropped", "That wasn't the file you dropped, so nothing was added.")
                    .to_owned()
            }
            (true, _) => crate::i18n::t(
                "notices.open.not_dropped_files",
                "Those weren't the files you dropped, so nothing was added.",
            )
            .to_owned(),
            (false, _) => tn(
                "notices.open.not_dropped_some",
                left_out as u64,
                "{n} file you chose wasn't one you dropped, so it wasn't added.",
                "{n} files you chose weren't ones you dropped, so they weren't added.",
                &[],
            ),
        });
    }
    let mut parts = vec![format!("{count} chosen")];
    if folders > 0 {
        parts.push(format!("{folders} a folder, never taken from this window"));
    }
    if others > 0 {
        parts.push(format!("{others} named as no dropped file, not taken"));
    }
    if elsewhere > 0 {
        parts.push(format!("{elsewhere} a dropped file's name in another folder"));
    }
    if !after.is_empty() {
        parts.push(format!("after choosing: {}", after.join(", ")));
    }
    parts.push(format!("{} taken in", open.len()));
    if not_chosen > 0 {
        parts.push(format!("{not_chosen} of the dropped files not chosen"));
    }
    let log = format!("the Open window for {asked} dropped files macOS refused: {}", parts.join("; "));
    Chosen { open, said, log }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    use super::*;

    /// A system that refuses the files it is told to, until the drag has been read as many
    /// times as each says (never, for `u32::MAX`), and counts what it is asked.
    #[derive(Default)]
    struct StandIn {
        /// Each file refused: the system's number, and how many reads of the drag let it in.
        refuses: HashMap<PathBuf, (i32, u32)>,
        drag: Drag,
        drags_read: Cell<u32>,
        asked: RefCell<Vec<PathBuf>>,
        /// What is a folder.
        folders: Vec<PathBuf>,
    }

    impl StandIn {
        fn refusing(mut self, path: &Path, number: i32, until_read: u32) -> StandIn {
            self.refuses.insert(path.to_owned(), (number, until_read));
            self
        }

        fn with_folder(mut self, path: &Path) -> StandIn {
            self.folders.push(path.to_owned());
            self
        }

        fn offering(mut self, types: &[&str], files: Option<&[&Path]>) -> StandIn {
            self.drag = Drag {
                types: types.iter().map(ToString::to_string).collect(),
                files: files.map(|files| files.iter().map(|file| file.to_path_buf()).collect()),
            };
            self
        }
    }

    impl System for StandIn {
        fn refusal(&self, path: &Path) -> Option<i32> {
            self.asked.borrow_mut().push(path.to_owned());
            let (number, until_read) = *self.refuses.get(path)?;
            (self.drags_read.get() < until_read).then_some(number)
        }

        fn is_folder(&self, path: &Path) -> bool {
            self.folders.iter().any(|folder| folder == path)
        }

        fn drag(&self) -> Drag {
            self.drags_read.set(self.drags_read.get() + 1);
            self.drag.clone()
        }
    }

    const HOME: &str = "/Users/someone";

    fn in_chat(name: &str) -> PathBuf {
        Path::new(HOME).join("Library/Containers/org.example.Chat/Data/tmp").join(name)
    }

    fn sort(paths: &[&Path], system: &StandIn) -> Sorted {
        sort_dropped(paths.iter().map(|path| path.to_path_buf()).collect(), Some(Path::new(HOME)), system)
    }

    #[test]
    fn a_drop_that_opens_reads_no_drag_and_logs_only_where_its_files_came_from() {
        let (song, picture) = (PathBuf::from("/Users/someone/Downloads/Harbour Lights.pro"), in_chat("Sky.png"));
        // One that isn't there, or is closed anywhere else or some other way, is left to
        // whatever takes it in.
        let gone = in_chat("Gone.pro");
        let closed = PathBuf::from("/Users/someone/Downloads/Closed.pro");
        let system = StandIn::default().refusing(&gone, 2, u32::MAX).refusing(&closed, NOT_PERMITTED, u32::MAX);
        let sorted = sort(&[&song, &picture, &gone, &closed], &system);
        assert_eq!(sorted.open, [song, picture.clone(), gone.clone(), closed]);
        assert_eq!((sorted.let_in.len(), sorted.refused.len()), (0, 0));
        // The files from another program's folder are said, by that program's id alone.
        assert_eq!(
            sorted.log.as_deref(),
            Some(
                "2 of 4 dropped files are in another app's folder (org.example.Chat); macOS refused none with errno 1"
            )
        );
        assert_eq!(system.drags_read.get(), 0, "the drag pasteboard is left alone");
        assert_eq!(*system.asked.borrow(), [picture, gone], "only a file in another program's folder is tried");
        // A drop with none from another program's folder logs nothing.
        let plain = PathBuf::from("/Users/someone/Downloads/Plain.pro");
        assert_eq!(sort(&[&plain], &StandIn::default()).log, None);
        // Without a home folder to tell such a folder by, nothing is tried at all.
        let system = StandIn::default().refusing(&in_chat("Sky.png"), NOT_PERMITTED, u32::MAX);
        let sorted = sort_dropped(vec![in_chat("Sky.png")], None, &system);
        assert_eq!((sorted.open.len(), sorted.refused.len(), system.asked.borrow().len()), (1, 0, 0));
    }

    #[test]
    fn a_file_refused_and_let_in_once_the_drag_is_read_goes_in_with_the_rest() {
        let (bundle, song) = (in_chat("Sunday.proBundle"), PathBuf::from("/Users/someone/Downloads/Quiet River.pro"));
        let system = StandIn::default()
            .refusing(&bundle, NOT_PERMITTED, 1)
            .offering(&["public.file-url", "NSFilenamesPboardType"], Some(&[&song, &bundle]));
        let sorted = sort(&[&song, &bundle], &system);
        assert_eq!(sorted.open, [song, bundle.clone()], "in the drop's order");
        assert_eq!(sorted.let_in, [bundle]);
        assert!(sorted.refused.is_empty());
        assert_eq!(system.drags_read.get(), 1);
        assert_eq!(
            sorted.log.as_deref(),
            Some(
                "macOS refused 1 of 2 dropped files with errno 1; other app's folder: org.example.Chat; \
                 the drag offers [public.file-url, NSFilenamesPboardType]; file promises offered: no; \
                 file URLs read from the drag: 2 (the refused files' own paths among them: 1); \
                 after reading them: opens; all taken in"
            )
        );
    }

    #[test]
    fn a_file_the_drag_names_by_another_path_that_opens_goes_in_by_that_path() {
        let bundle = in_chat("Sunday.proBundle");
        let other = PathBuf::from("/private/var/folders/xy/T/Sunday.proBundle");
        let system = StandIn::default()
            .refusing(&bundle, NOT_PERMITTED, u32::MAX)
            .offering(&["public.file-url"], Some(&[&other]));
        let sorted = sort(&[&bundle], &system);
        assert_eq!((&sorted.open, &sorted.let_in), (&vec![other.clone()], &vec![other]));
        assert!(sorted.refused.is_empty());
        let log = sorted.log.unwrap();
        assert!(log.contains("file URLs read from the drag: 1 (the refused files' own paths among them: 0)"), "{log}");
        assert!(log.ends_with("after reading them: opens by the URL's own path; all taken in"), "{log}");
        // Another file there (the drag listed its files in another order) is never taken for it.
        let song = PathBuf::from("/Users/someone/Downloads/Quiet River.pro");
        let system = StandIn::default()
            .refusing(&bundle, NOT_PERMITTED, u32::MAX)
            .offering(&["public.file-url"], Some(&[&song, &bundle]));
        let sorted = sort(&[&bundle, &song], &system);
        assert_eq!(sorted.open, [song]);
        assert_eq!(sorted.refused, [(bundle, NOT_PERMITTED)]);
    }

    #[test]
    fn a_file_refused_both_times_is_asked_for_and_said_when_the_window_is_cancelled() {
        let (bundle, picture) = (in_chat("Sunday.proBundle"), in_chat("Sky.png"));
        let song = PathBuf::from("/Users/someone/Downloads/Quiet River.pro");
        let promises =
            ["public.file-url", "com.apple.NSFilePromiseItemMetaData", "com.apple.pasteboard.promised-file-url"];
        let system = StandIn::default()
            .refusing(&bundle, NOT_PERMITTED, u32::MAX)
            .refusing(&picture, NOT_PERMITTED, u32::MAX)
            .offering(&promises, None);
        let sorted = sort(&[&bundle, &song, &picture], &system);
        assert_eq!(sorted.open, [song], "what opens goes in at once");
        assert!(sorted.let_in.is_empty());
        assert_eq!(sorted.refused, [(bundle.clone(), NOT_PERMITTED), (picture.clone(), NOT_PERMITTED)]);
        assert_eq!(system.drags_read.get(), 1, "the drag is read once for the drop");
        let log = sorted.log.clone().unwrap();
        assert_eq!(
            log,
            "macOS refused 2 of 3 dropped files with errno 1; other app's folder: org.example.Chat; \
             the drag offers [public.file-url, com.apple.NSFilePromiseItemMetaData, \
             com.apple.pasteboard.promised-file-url]; file promises offered: yes; \
             file URLs read from the drag: nothing; after reading them: errno 1; the Open window asks for 2"
        );
        assert!(!log.contains("Sunday") && !log.contains("Sky") && !log.contains("someone"), "no file's name: {log}");
        // The window cancelled: each is said, as an import says a file it couldn't open.
        let cancelled = chosen(&sorted.refused, Vec::new(), &system);
        assert!(cancelled.open.is_empty());
        assert_eq!(cancelled.said, sentences(&sorted.refused));
        assert_eq!(cancelled.log, "the Open window for 2 dropped files macOS refused: nothing chosen");
        let one = chosen(&sorted.refused[..1], Vec::new(), &system);
        assert_eq!(one.said, [sentence(&bundle, &std::io::Error::from_raw_os_error(NOT_PERMITTED))]);
    }

    #[test]
    fn a_file_chosen_in_the_open_window_goes_in_when_it_opens_and_is_said_when_it_doesnt() {
        let (bundle, picture) = (in_chat("Sunday.proBundle"), in_chat("Sky.png"));
        let refused = [(bundle.clone(), NOT_PERMITTED), (picture.clone(), NOT_PERMITTED)];
        // Choosing let the bundle in, and not the picture.
        let system = StandIn::default().refusing(&picture, NOT_PERMITTED, u32::MAX);
        let answer = chosen(&refused, vec![bundle.clone(), picture.clone()], &system);
        assert_eq!(answer.open, [bundle]);
        assert_eq!(answer.said, [sentence(&picture, &std::io::Error::from_raw_os_error(NOT_PERMITTED))]);
        assert_eq!(
            answer.log,
            "the Open window for 2 dropped files macOS refused: 2 chosen; after choosing: opens, errno 1; 1 taken in"
        );
        assert_eq!(system.drags_read.get(), 0);
    }

    const NOT_DROPPED: &str = "That wasn't the file you dropped, so nothing was added.";

    #[test]
    fn a_folder_chosen_in_the_open_window_is_never_taken_in_and_that_is_said() {
        // The refused file's own folder, chosen as it opened there with nothing picked: every
        // file the chat program had kept there would have come in.
        let bundle = in_chat("Sunday.proBundle");
        let folder = bundle.parent().unwrap().to_owned();
        let system = StandIn::default().with_folder(&folder);
        let answer = chosen(&[(bundle.clone(), NOT_PERMITTED)], vec![folder.clone()], &system);
        assert!(answer.open.is_empty(), "nothing is taken in");
        assert_eq!(answer.said, [NOT_DROPPED], "said plainly, and only that");
        assert_eq!(
            answer.log,
            "the Open window for 1 dropped files macOS refused: 1 chosen; 1 a folder, never taken from this window; \
             0 taken in; 1 of the dropped files not chosen"
        );
        assert!(system.asked.borrow().is_empty(), "the folder isn't even tried");
        // Nor beside the file itself.
        let answer = chosen(&[(bundle.clone(), NOT_PERMITTED)], vec![folder.clone(), bundle.clone()], &system);
        assert_eq!(answer.open, std::slice::from_ref(&bundle));
        assert_eq!(answer.said, ["1 file you chose wasn't one you dropped, so it wasn't added."]);
        // The file chosen beside it, but still refused: that is said, and the folder as one
        // choice that wasn't a dropped file (not that nothing chosen was).
        let system = StandIn::default().with_folder(&folder).refusing(&bundle, NOT_PERMITTED, u32::MAX);
        let answer = chosen(&[(bundle.clone(), NOT_PERMITTED)], vec![folder, bundle.clone()], &system);
        assert!(answer.open.is_empty());
        assert_eq!(
            answer.said,
            [
                sentence(&bundle, &std::io::Error::from_raw_os_error(NOT_PERMITTED)),
                "1 file you chose wasn't one you dropped, so it wasn't added.".to_owned()
            ]
        );
    }

    #[test]
    fn a_file_of_another_name_chosen_in_the_open_window_is_not_taken_in_and_that_is_said() {
        let bundle = in_chat("Sunday.proBundle");
        let other = in_chat("Easter.proBundle");
        let answer = chosen(&[(bundle, NOT_PERMITTED)], vec![other], &StandIn::default());
        assert!(answer.open.is_empty());
        assert_eq!(answer.said, [NOT_DROPPED]);
        assert_eq!(
            answer.log,
            "the Open window for 1 dropped files macOS refused: 1 chosen; 1 named as no dropped file, not taken; \
             0 taken in; 1 of the dropped files not chosen"
        );
        assert!(!answer.log.contains("Easter") && !answer.log.contains("someone"), "no file's name: {}", answer.log);
        // Several dropped, none of them chosen.
        let refused = [(in_chat("Sky.png"), NOT_PERMITTED), (in_chat("Sea.png"), NOT_PERMITTED)];
        let answer = chosen(&refused, vec![in_chat("Hills.png")], &StandIn::default());
        assert!(answer.open.is_empty());
        assert_eq!(answer.said, ["Those weren't the files you dropped, so nothing was added."]);
    }

    #[test]
    fn the_dropped_file_chosen_from_another_folder_is_taken_in() {
        // Saved from the chat program to Downloads, and chosen there: the same file to the
        // operator.
        let bundle = in_chat("Sunday.proBundle");
        let saved = PathBuf::from("/Users/someone/Downloads/Sunday.proBundle");
        let answer = chosen(&[(bundle, NOT_PERMITTED)], vec![saved.clone()], &StandIn::default());
        assert_eq!(answer.open, [saved]);
        assert!(answer.said.is_empty());
        assert_eq!(
            answer.log,
            "the Open window for 1 dropped files macOS refused: 1 chosen; 1 a dropped file's name in another folder; \
             after choosing: opens; 1 taken in"
        );
    }

    #[test]
    fn of_several_refused_only_those_chosen_by_name_come_in_and_the_rest_are_said() {
        let (sky, sea, hills) = (in_chat("Sky.png"), in_chat("Sea.png"), in_chat("Hills.png"));
        let refused = [(sky.clone(), NOT_PERMITTED), (sea.clone(), NOT_PERMITTED), (hills.clone(), NOT_PERMITTED)];
        // Sky and Hills chosen, with a file nobody dropped and Hills a second time; Sea not.
        let stranger = in_chat("Stranger.png");
        let answer = chosen(&refused, vec![hills.clone(), stranger, sky.clone(), hills.clone()], &StandIn::default());
        assert_eq!(answer.open, [hills, sky], "each dropped file once, in the order chosen");
        let sea_said = sentence(&sea, &std::io::Error::from_raw_os_error(NOT_PERMITTED));
        assert_eq!(
            answer.said,
            [sea_said, "2 files you chose weren't ones you dropped, so they weren't added.".to_owned()],
            "Sea didn't come in, and two of the choices weren't dropped files"
        );
        assert_eq!(
            answer.log,
            "the Open window for 3 dropped files macOS refused: 4 chosen; 2 named as no dropped file, not taken; \
             after choosing: opens; 2 taken in; 1 of the dropped files not chosen"
        );
    }

    #[test]
    fn the_open_window_names_the_file_it_asks_for_again() {
        let one = choose_again(&[(in_chat("Sunday.proBundle"), NOT_PERMITTED)]);
        assert_eq!(
            one,
            "Choose \u{201c}Sunday.proBundle\u{201d} again. macOS needs you to pick it here once before \
             SoftPresenter can open it."
        );
        let several = choose_again(&[(in_chat("Sky.png"), NOT_PERMITTED), (in_chat("Sea.png"), NOT_PERMITTED)]);
        assert!(
            several.starts_with("Choose the 2 files you dropped again, starting with \u{201c}Sky.png\u{201d}."),
            "{several}"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn several_files_kept_in_other_programs_folders_are_said_once() {
        let home = std::env::var_os("HOME").unwrap();
        let kept = |name: &str| {
            (Path::new(&home).join("Library/Containers/org.example.Chat/Data/tmp").join(name), NOT_PERMITTED)
        };
        let said = sentences(&[kept("Sky.png"), kept("Sea.png"), kept("Sunday.proBundle")]);
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].starts_with("macOS didn't let SoftPresenter open 3 files in another app's folder."),
            "{said:?}"
        );
        // One alone is named, and so is each when one of them is somewhere else.
        assert!(sentences(&[kept("Sky.png")])[0].contains("open Sky.png in another app's folder"));
        let mixed = sentences(&[kept("Sky.png"), (PathBuf::from("/somewhere/Sea.png"), NOT_PERMITTED)]);
        assert_eq!(mixed.len(), 2, "{mixed:?}");
        assert!(mixed[1].starts_with("Sea.png couldn't be opened: "), "{mixed:?}");
    }

    #[test]
    fn the_kinds_a_drag_offers_are_cut_to_what_a_line_carries() {
        let many: Vec<String> = (0..45).map(|n| format!("org.example.kind-{n}")).collect();
        let said = types_said(&many);
        assert!(said.starts_with("org.example.kind-0, org.example.kind-1, "), "{said}");
        assert!(said.ends_with("org.example.kind-39, and 5 more"), "{said}");
        assert_eq!(types_said(&["x".repeat(300), "a\nb".to_owned()]), format!("{}, ab", "x".repeat(100)));
    }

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
