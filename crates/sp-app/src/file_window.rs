//! A file picked out in the computer's own file window: "Show in Finder" on a Mac, "Show in Folder"
//! elsewhere. One row ([`row`]) in the menu of every song, picture, video and sound that has a file
//! ([`Place`]), and the key of the notice that says a song pack was saved.
//!
//! Only a press in the app's own window asks for it. There is no command for it, so a phone, a paired
//! program and an assistant have no way to open a window on the computer the show runs on; a notice's
//! key is refused to them where notices are answered.
//!
//! A drive or share that doesn't answer keeps whoever looks at it waiting, so the file is looked for and
//! the file window opened on a thread of its own: neither the window nor what saves the library waits.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use sp_model::{MediaItem, Uuid};

use crate::i18n::{t, tf};
use crate::kit;
use crate::quick_help::Hint;
use crate::{App, AppEvent};

/// What a menu was opened on, if it has a file: a song by its place in the show, an item of the media
/// bin, or a track of the Audio tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    Song(usize),
    Media(Uuid),
    Track(Uuid),
}

impl Place {
    /// A song, by the keys the window knows the songs by: one with no file is known by its title, until
    /// a save gives it one (`given`).
    pub(crate) fn of_song(keys: &[String], given: &[usize], index: usize) -> Option<Place> {
        let key = keys.get(index)?;
        (!key.starts_with("title:") || given.contains(&index)).then_some(Place::Song(index))
    }

    /// A picture or a video; a video input (NDI, a camera, AirPlay) has no file.
    pub(crate) fn of_media(item: &MediaItem) -> Option<Place> {
        item.ndi.is_none().then_some(Place::Media(item.id))
    }
}

/// How the menu a [`row`] stands in is drawn.
#[derive(Clone, Copy)]
pub(crate) enum Look {
    /// The toolkit's own menu of buttons.
    Buttons,
    /// The app's plate (`kit::menu`), with room for ticks at the left or without.
    Plate { ticks: bool },
}

/// What the row, and the key of a saved pack's notice, reads on this computer.
pub(crate) fn label() -> &'static str {
    if cfg!(target_os = "macos") {
        t("pack.show_in_finder", "Show in Finder")
    } else {
        t("pack.show_in_folder", "Show in Folder")
    }
}

/// The one row, in every menu that has it: none for what has no file, greyed with why while the file is
/// known to be `missing`. A press is put in `asked`, which the app takes ([`App::handle_show_file`]).
pub(crate) fn row(ui: &mut egui::Ui, look: Look, place: Option<Place>, missing: bool, asked: &mut Option<Place>) {
    if place.is_none() {
        return;
    }
    let hint = t("notices.file.show.hint", "Open the folder its file is in");
    let why = if missing {
        t(
            "notices.file.missing",
            "Its file isn't on this computer now (it was moved, or is on a drive that isn't plugged in)",
        )
    } else {
        ""
    };
    let pressed = match look {
        Look::Buttons => ui.add_enabled(!missing, egui::Button::new(label())).hint(hint).reason(why).clicked(),
        Look::Plate { ticks } if missing => {
            kit::menu_row_greyed(ui, ticks, label()).greyed(why);
            false
        }
        Look::Plate { ticks } => kit::menu_row(ui, ticks.then_some(false), None, label()).hint(hint).clicked(),
    };
    if pressed {
        *asked = place;
        ui.close();
    }
}

/// The systems, whose file windows are each asked in their own way.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum System {
    Mac,
    Windows,
    Linux,
}

const HERE: System = if cfg!(target_os = "macos") {
    System::Mac
} else if cfg!(windows) {
    System::Windows
} else {
    System::Linux
};

/// A program to start and what it is given, each word as it is: no shell reads them.
#[derive(Debug, PartialEq, Eq)]
struct Ask {
    program: &'static str,
    words: Vec<OsString>,
}

impl Ask {
    fn new<W: Into<OsString>>(program: &'static str, words: impl IntoIterator<Item = W>) -> Ask {
        Ask { program, words: words.into_iter().map(Into::into).collect() }
    }

    fn command(&self) -> Command {
        let mut command = Command::new(self.program);
        // Explorer, the one program asked on Windows, reads its own command line: its words have the
        // quotes it wants already.
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            for word in &self.words {
                command.raw_arg(word);
            }
        }
        #[cfg(not(windows))]
        command.args(&self.words);
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        command
    }

    /// Starts it and waits for what comes of it.
    fn run(&self) -> std::io::Result<()> {
        /// One that ran this long was the file window itself, closed since: that is no failure.
        const A_WHILE: Duration = Duration::from_secs(10);
        let begun = Instant::now();
        let ended = self.command().spawn()?.wait()?;
        // Explorer ends the same way whether it opened anything or not.
        if cfg!(windows) || ended.success() || begun.elapsed() > A_WHILE {
            Ok(())
        } else {
            Err(std::io::Error::other(ended.to_string()))
        }
    }
}

/// What opens a folder.
fn ask_to_open(system: System, folder: &Path) -> Ask {
    match system {
        System::Mac => Ask::new("open", [folder]),
        System::Windows => Ask::new("explorer", [for_explorer("", folder)]),
        System::Linux => Ask::new("xdg-open", [folder]),
    }
}

/// What opens a file's folder with the file picked out.
fn ask_to_show(system: System, file: &Path) -> Ask {
    match system {
        System::Mac => Ask::new("open", [OsStr::new("-R"), file.as_os_str()]),
        System::Windows => Ask::new("explorer", [for_explorer("/select,", file)]),
        // The way every desktop's file manager that can do it is asked. An address holds no comma of a
        // name, which would part it in two here. It waits for an answer for less than `Ask::run`'s while,
        // so that a file manager that doesn't give one counts as a failure.
        System::Linux => Ask::new(
            "dbus-send",
            [
                "--session".to_owned(),
                "--print-reply".to_owned(),
                "--reply-timeout=5000".to_owned(),
                "--type=method_call".to_owned(),
                "--dest=org.freedesktop.FileManager1".to_owned(),
                "/org/freedesktop/FileManager1".to_owned(),
                "org.freedesktop.FileManager1.ShowItems".to_owned(),
                format!("array:string:{}", address(file)),
                "string:".to_owned(),
            ],
        ),
    }
}

/// A path as Explorer reads it, after `before`: in quotes (a comma in a name parts Explorer's words
/// otherwise, and no name on Windows can hold a quote), and never in the form with `\\?\` before it,
/// which Explorer doesn't know.
fn for_explorer(before: &str, path: &Path) -> OsString {
    let mut word = OsString::from(before);
    word.push("\"");
    match path.to_str().filter(|path| path.starts_with(r"\\?\")) {
        Some(path) => word.push(&*crate::applog::plain_paths(path)),
        None => word.push(path),
    }
    word.push("\"");
    word
}

/// A file as an address (`file:///Songs/Amazing%20Grace.txt`), everything but plain letters, figures and
/// `-._~/` written as its bytes.
fn address(file: &Path) -> String {
    let mut address = "file://".to_owned();
    for &byte in file.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            address.push(char::from(byte));
        } else {
            address.push_str(&format!("%{byte:02X}"));
        }
    }
    address
}

/// Opens a folder in the computer's own file window.
pub(crate) fn open_folder(folder: &Path) -> std::io::Result<()> {
    ask_to_open(HERE, &std::path::absolute(folder)?).command().spawn().map(|_| ())
}

/// What there is of a file to show.
#[derive(Debug, PartialEq, Eq)]
enum Found<'a> {
    File(&'a Path),
    /// The file isn't there, and the folder it was in is.
    Folder(&'a Path),
    Nothing,
}

fn look_for(file: &Path) -> Found<'_> {
    if file.exists() {
        return Found::File(file);
    }
    file.parent().filter(|folder| folder.is_dir()).map_or(Found::Nothing, Found::Folder)
}

/// Why nothing was shown.
#[derive(Debug)]
enum Trouble {
    NotHere,
    NotOpened(std::io::Error),
}

impl Trouble {
    fn words(&self, name: &str) -> String {
        match self {
            Trouble::NotHere => tf(
                "notices.file.not_here",
                "The file of {name} isn't on this computer now (it was moved, or is on a drive that isn't plugged in).",
                &[("name", &crate::i18n::quoted(name))],
            ),
            Trouble::NotOpened(error) => tf(
                "ready.not_opened",
                "That couldn't be opened on this computer: {error}",
                &[("error", &error.to_string())],
            ),
        }
    }
}

/// Shows a file picked out in its folder, or the folder alone when the file has gone from it or the file
/// manager can't pick one out. It may wait as long as the drive takes: never on the window's thread.
fn show(file: &Path) -> Result<(), Trouble> {
    // Whole, so a name that begins with a `-` is never taken for a choice of the program asked.
    let file = std::path::absolute(file).map_err(Trouble::NotOpened)?;
    let done = match look_for(&file) {
        Found::File(file) => ask_to_show(HERE, file).run().or_else(|problem| match file.parent() {
            Some(folder) if HERE == System::Linux => ask_to_open(HERE, folder).run(),
            _ => Err(problem),
        }),
        // A Mac's `open` starts a folder that is an app: there the folder itself is picked out.
        Found::Folder(folder) if HERE == System::Mac => ask_to_show(HERE, folder).run(),
        Found::Folder(folder) => ask_to_open(HERE, folder).run(),
        Found::Nothing => return Err(Trouble::NotHere),
    };
    done.map_err(Trouble::NotOpened)
}

/// The file a song is really read from: its song file, or the text file it came from while there is no
/// song file beside that. It looks at the disk.
fn song_file(source: &Path) -> PathBuf {
    let own = crate::load::song_file_for(source);
    if !own.is_file() && source.is_file() { source.to_path_buf() } else { own }
}

impl App {
    /// Shows the file a menu's row asked for. A song's edits still to be written go to its file first.
    pub(crate) fn handle_show_file(&mut self) {
        let asked = self.running.as_mut().and_then(|running| running.home_state.show_file_request.take());
        match asked {
            None => {}
            Some(Place::Song(index)) => {
                self.take_pending_edit();
                self.save_unsaved();
                let source = self.sources.get(index).cloned().flatten();
                let title = self.show.presentations().get(index).map(|song| song.title.clone());
                if let (Some(source), Some(title)) = (source, title) {
                    let begin = self.file_shower(title, move || song_file(&source));
                    // In its turn after the song's last save, and off at once to a thread of its own.
                    self.writer.then(Vec::new(), move || {
                        begin();
                        Ok(())
                    });
                }
            }
            Some(Place::Media(id)) => {
                if let Some(item) = self.show.media().iter().find(|item| item.id == id && item.ndi.is_none()) {
                    self.show_file(item.name.clone(), item.path.clone());
                }
            }
            Some(Place::Track(id)) => {
                let track = self.running.as_ref().and_then(|running| running.home_state.audio.track(id));
                if let Some(track) = track {
                    self.show_file(track.name.clone(), track.path.clone());
                }
            }
        }
    }

    /// Shows a file picked out in its folder. `name` is what it is called if it can't be.
    pub(crate) fn show_file(&self, name: String, file: PathBuf) {
        self.file_shower(name, move || file)();
    }

    /// What shows the file that `find` gives, on a thread of its own, and tells the window what went
    /// wrong. A test copy only writes it in its log. While [`Looking::MOST`] are still at it (on a drive
    /// that doesn't answer), another press starts none.
    fn file_shower(&self, name: String, find: impl FnOnce() -> PathBuf + Send + 'static) -> Box<dyn FnOnce() + Send> {
        let quiet = self.quiet() || crate::testing_aids::test_copy();
        let waker = self.waker.clone();
        Box::new(move || {
            let Some(looking) = Looking::begin() else {
                crate::applog::event(
                    "files",
                    "not showing a file: the ones asked for before still wait for their drive",
                );
                return;
            };
            let work = move || {
                let _looking = looking;
                let file = find();
                let does = if quiet { "would show" } else { "showing" };
                crate::applog::event("files", &format!("{does} {}", file.display()));
                if quiet {
                    return;
                }
                if let Err(trouble) = show(&file) {
                    crate::applog::event("files", &format!("could not show {}: {trouble:?}", file.display()));
                    if let Some(waker) = waker {
                        let _ = waker.send_event(AppEvent::FileNotShown(trouble.words(&name)));
                    }
                }
            };
            if let Err(e) = std::thread::Builder::new().name("file window".to_owned()).spawn(work) {
                crate::applog::problem("files", &format!("could not start showing a file: {e}"));
            }
        })
    }
}

/// One thread that is showing a file, counted until it is done.
struct Looking;

static LOOKING: AtomicUsize = AtomicUsize::new(0);

impl Looking {
    const MOST: usize = 8;

    fn begin() -> Option<Looking> {
        let more = |now: usize| (now < Self::MOST).then_some(now + 1);
        LOOKING.try_update(Ordering::Relaxed, Ordering::Relaxed, more).ok().map(|_| Looking)
    }
}

impl Drop for Looking {
    fn drop(&mut self) {
        LOOKING.fetch_sub(1, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Language, with_language};
    use crate::studio::tests::{drawn, place_of, styled};

    fn words(ask: &Ask) -> Vec<&str> {
        ask.words.iter().map(|word| word.to_str().expect("plain words")).collect()
    }

    #[test]
    fn only_what_has_a_file_has_the_row() {
        let keys = ["5d1c-id", "/songs/Harbour", "title:Sample", "title:Bible"].map(str::to_owned);
        let of = |index| Place::of_song(&keys, &[], index);
        assert_eq!([of(0), of(1)], [Some(Place::Song(0)), Some(Place::Song(1))], "in the library, and elsewhere");
        assert_eq!([of(2), of(3), of(4)], [None; 3], "no file, a Bible passage, no song");
        assert_eq!(Place::of_song(&keys, &[2], 2), Some(Place::Song(2)), "saved since: it has one now");
        let picture = MediaItem::new("Candle.jpg".into(), "/media/Candle.jpg".into());
        assert_eq!(Place::of_media(&picture), Some(Place::Media(picture.id)));
        let input = sp_model::NdiMedia { source: Some("PC (Camera)".to_owned()), muted: false };
        assert_eq!(Place::of_media(&MediaItem::ndi(Uuid::new_v4(), "Camera".to_owned(), input)), None);
    }

    #[test]
    fn the_row_asks_for_the_file_and_is_greyed_while_the_file_is_missing() {
        let place = Some(Place::Track(Uuid::new_v4()));
        for look in [Look::Buttons, Look::Plate { ticks: true }, Look::Plate { ticks: false }] {
            for missing in [false, true] {
                let (ctx, mut asked) = (styled(), None);
                let mut frame = |events| {
                    let output = drawn(&ctx, events, |ui| row(ui, look, place, missing, &mut asked));
                    let at = place_of(&output, label());
                    output.drop_without_applying_deltas();
                    at
                };
                let at = frame(vec![]).expect("the row");
                let press = |pressed| egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                };
                for events in [vec![egui::Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]] {
                    frame(events);
                }
                assert_eq!(asked, if missing { None } else { place }, "missing: {missing}");
            }
        }
        let output = drawn(&styled(), vec![], |ui| row(ui, Look::Buttons, None, false, &mut None));
        assert_eq!(place_of(&output, label()), None, "nothing without a file");
        output.drop_without_applying_deltas();
    }

    #[test]
    fn each_system_is_given_the_name_as_it_is() {
        let file = Path::new("/Songs/-Грейс, \"1\" & $HOME.txt");
        let mac = ask_to_show(System::Mac, file);
        assert_eq!((mac.program, words(&mac)), ("open", vec!["-R", "/Songs/-Грейс, \"1\" & $HOME.txt"]));
        let folder = ask_to_open(System::Mac, Path::new("/Songs, old"));
        assert_eq!((folder.program, words(&folder)), ("open", vec!["/Songs, old"]));

        let windows = |path: &str| words(&ask_to_show(System::Windows, Path::new(path))).join("|");
        assert_eq!(windows(r"C:\Songs\-Грейс, 1.txt"), r#"/select,"C:\Songs\-Грейс, 1.txt""#);
        assert_eq!(windows(r"\\?\C:\Songs\a.txt"), r#"/select,"C:\Songs\a.txt""#);
        assert_eq!(windows(r"\\?\UNC\server\share\a.txt"), r#"/select,"\\server\share\a.txt""#);
        let folder = ask_to_open(System::Windows, Path::new(r"C:\Songs, old"));
        assert_eq!((folder.program, words(&folder)), ("explorer", vec![r#""C:\Songs, old""#]));

        let linux = ask_to_show(System::Linux, file);
        assert_eq!(linux.program, "dbus-send");
        assert_eq!(
            words(&linux)[6..],
            [
                "org.freedesktop.FileManager1.ShowItems",
                "array:string:file:///Songs/-%D0%93%D1%80%D0%B5%D0%B9%D1%81%2C%20%221%22%20%26%20%24HOME.txt",
                "string:",
            ]
        );
        let folder = ask_to_open(System::Linux, Path::new("/Songs, old"));
        assert_eq!((folder.program, words(&folder)), ("xdg-open", vec!["/Songs, old"]));
    }

    #[test]
    fn a_file_that_has_gone_leaves_its_folder_and_with_no_folder_that_is_said() {
        let folder = crate::test_folder::folder().join(format!("softpresenter-file-window-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&folder).expect("a folder");
        let (text, song) = (folder.join("Grace.txt"), folder.join("Grace.sppres"));
        assert_eq!(look_for(&text), Found::Folder(&folder), "not there");
        std::fs::write(&text, "Words").expect("written");
        assert_eq!(look_for(&text), Found::File(&text));
        // The text file a song was read from, until the song has a file of its own beside it.
        assert_eq!(song_file(&text), text);
        std::fs::write(&song, "{}").expect("written");
        assert_eq!((song_file(&text), song_file(&song)), (song.clone(), song.clone()));
        std::fs::remove_dir_all(&folder).expect("removed");
        assert_eq!(look_for(&text), Found::Nothing);
        assert!(matches!(show(&text), Err(Trouble::NotHere)), "nothing is opened");
        with_language(Language::English, || {
            let said = Trouble::NotHere.words("Grace");
            assert!(said.contains("Grace") && said.contains("isn't on this computer now"), "{said}");
        });
    }

    #[test]
    fn files_that_wait_for_their_drive_are_not_waited_for_without_end() {
        let mut waiting: Vec<Looking> = std::iter::from_fn(Looking::begin).take(Looking::MOST + 1).collect();
        assert!((1..=Looking::MOST).contains(&waiting.len()), "{} at once", waiting.len());
        assert!(Looking::begin().is_none());
        waiting.pop();
        assert!(Looking::begin().is_some(), "one is done");
    }

    /// Nothing but the window's own row asks for a file to be shown: no command does, so no phone,
    /// paired program or assistant can.
    #[test]
    fn only_the_windows_own_row_asks_for_a_file() {
        fn sources(folder: &Path, into: &mut Vec<(PathBuf, String)>) {
            for entry in std::fs::read_dir(folder).expect("the program's text").flatten() {
                let path = entry.path();
                if path.is_dir() {
                    sources(&path, into);
                } else if path.extension().is_some_and(|ending| ending == "rs") {
                    let text = std::fs::read_to_string(&path).expect("read");
                    into.push((path, text));
                }
            }
        }
        let mut all = Vec::new();
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        let named: Vec<String> = all
            .iter()
            .filter(|(_, text)| text.contains("show_file_request"))
            .map(|(path, _)| path.file_name().unwrap_or_default().to_string_lossy().into_owned())
            .collect();
        assert!(named.iter().any(|name| name == "studio.rs"), "the menus: {named:?}");
        let window = ["file_window.rs", "home.rs", "studio.rs", "media_row.rs", "live_tabs.rs"];
        assert!(named.iter().all(|name| window.contains(&name.as_str())), "{named:?}");
        for spec in crate::commands::catalog::CATALOG {
            assert!(!spec.id.contains("finder") && !spec.id.contains("show-file"), "{}", spec.id);
        }
    }
}
