//! A song document (`.pro`) brought in as the program that made it shows it: its slides, each
//! with its words as ever, the picture or video behind it, and its boxes of pictures, videos and
//! web pages at their places, under the words (read by `sp_model::read_pro_document`). One with
//! no words is a presentation of its pictures.
//!
//! Each picture or video is looked for on this computer where the document says it is: at its
//! address; under the known folder its path is from (the program's own folder is the one its
//! libraries are in, so it is looked for in the folders above the document's); and beside the
//! document. Here a file is only looked at, never opened.
//!
//! When the song comes in (`App::bring_document_media`), each file is copied into the library's
//! Media folder as a bundle's are, so the library stands on its own; the file itself is never
//! moved or changed. What a slide shows behind it becomes a media bin item; a box shows its
//! copy. One that isn't on this computer is kept as the document names it: marked missing in
//! the bin, with Locate…, or shown as the missing picture's cross in its box. One too large to
//! copy, or with no room for it, is shown from where it is. A web page comes in at its place, at
//! an address SoftPresenter opens.
//!
//! The document comes from another computer and is not trusted. A path it gives is only looked
//! at, and only when it names a picture or video by its ending (not `.ts`, which is as often
//! program code), is a plain file (never a link, which could lead anywhere), climbs out of no
//! folder (`..`) and stays on this computer ([`stays_here`]): on Windows only a path on a drive
//! (`C:\…`), never a server's (`\\server\…`, `/\server\…`, `\\?\UNC\…`), whose very looking
//! at would send the user's sign-in to it; elsewhere never `//…`, nor a Mac's `/net` and
//! `/Network`. A file beside a document on a server is still looked for there. A path that
//! fails is never kept in a box or the media bin.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use sp_model::{
    ImageFit, Object, ObjectKind, Presentation, ProCheck, ProDocument, ProFolder, ProKind, ProLeftOut, ProMedia,
    ProShows, Uuid,
};

/// A picture or video a document shows, as found on this computer.
#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    /// Where it is; or, when it isn't on this computer, where the document says it was.
    pub path: PathBuf,
    pub there: bool,
    /// Its file's name, to show.
    pub name: String,
    pub video: bool,
    /// A video that plays again from the start when it ends.
    pub looping: bool,
    pub fit: ImageFit,
    /// What tells it from another file (`load::Marks`), for a document without words, which is known
    /// by what it shows; empty otherwise.
    pub mark: String,
}

/// What a document's slides show besides their boxes, and the files of their boxes, for its
/// song to bring in when it comes in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// The picture or video behind each slide, by the slide's id.
    pub behind: Vec<(Uuid, Found)>,
    /// The file of each picture or video box, by the box's id.
    pub boxes: Vec<(Uuid, Found)>,
    /// What it holds that doesn't come across.
    pub left_out: ProLeftOut,
    /// What tells it from another document with files of the same lengths (`load::Settled`).
    pub apart: Option<u64>,
}

impl Shown {
    /// The names of its files that aren't on this computer, each once.
    pub fn missing(&self) -> Vec<String> {
        let mut seen = std::collections::HashSet::new();
        let missing = self.behind.iter().chain(&self.boxes).filter(|(_, found)| !found.there);
        missing.filter(|(_, found)| seen.insert(found.name.as_str())).map(|(_, found)| found.name.clone()).collect()
    }
}

/// The most file names a notice lists; any more are counted ("and 12 more (see the log)").
pub const MOST_NAMED: usize = 10;

/// File names for a notice: the first [`MOST_NAMED`], and how many more.
pub fn named(names: &[String]) -> String {
    let more = names.len().saturating_sub(MOST_NAMED);
    let mut said = names[..names.len() - more].join(", ");
    if more > 0 {
        said.push_str(&crate::i18n::tf(
            "notices.bundle.more_in_log",
            " and {n} more (see the log)",
            &[("n", &crate::i18n::count(more as u64))],
        ));
    }
    said
}

/// The presentation a document of no words comes in as (`read`, from the file at `document`):
/// its slides with their boxes under anything else on them, from the back to the front, and what
/// its slides show besides, with each file found on this computer or not.
pub fn presentation(read: ProDocument, document: &Path) -> (Presentation, Shown) {
    let ProDocument { mut song, media, boxes, left_out, to_check, .. } = read;
    mark_to_check(&mut song, &to_check);
    let mut shown = Shown { left_out, ..Shown::default() };
    // Each file looked for once, however many slides show it.
    let mut looked: HashMap<(Vec<String>, ProFolder), Option<Found>> = HashMap::new();
    let mut find = |media: &ProMedia| {
        let found = looked.entry((media.names.clone(), media.folder)).or_insert_with(|| locate(media, document));
        found.clone().map(|found| Found {
            video: media.video,
            looping: media.video && media.looping,
            fit: media.fit,
            ..found
        })
    };
    // One with no name a file could have here shows nothing, and is counted.
    for (slide, media) in &media {
        match find(media) {
            Some(found) => shown.behind.push((*slide, found)),
            None => shown.left_out.add(ProKind::NoFile, 1),
        }
    }
    let places: HashMap<Uuid, (usize, usize)> = song
        .groups
        .iter()
        .enumerate()
        .flat_map(|(g, group)| group.slides.iter().enumerate().map(move |(s, slide)| (slide.id, (g, s))))
        .collect();
    let mut under: HashMap<Uuid, usize> = HashMap::new();
    for (slide, placed) in boxes {
        let Some(&(g, s)) = places.get(&slide) else { continue };
        let object = match placed.shows {
            ProShows::Media(media) => {
                let Some(found) = find(&media) else {
                    shown.left_out.add(ProKind::NoFile, 1);
                    continue;
                };
                let object = picture_box(&found, placed.frame);
                shown.boxes.push((object.id, found));
                object
            }
            ProShows::Web(address) if sp_video::web::allowed(&address) => {
                Object { frame: Some(placed.frame), ..Object::web(address) }
            }
            ProShows::Web(_) => {
                shown.left_out.add(ProKind::WebPages, 1);
                continue;
            }
        };
        // Each slide's boxes in the order given, from the back, under what the slide has.
        let at = under.entry(slide).or_default();
        song.groups[g].slides[s].objects.insert(*at, object);
        *at += 1;
    }
    // One without words is known by its pictures and videos.
    if !crate::load::has_words(&song) {
        let mut marks = crate::load::Marks::default();
        for (_, found) in shown.behind.iter_mut().chain(&mut shown.boxes) {
            found.mark = marks.of(&found.path);
        }
    }
    (song, shown)
}

/// Marks the slides that need a look before they are used (`to_check`, by their ids) with why, in
/// the language set. The mark is kept with the slide until the person marks it as checked.
pub fn mark_to_check(song: &mut Presentation, to_check: &[(Uuid, ProCheck)]) {
    let why: HashMap<Uuid, String> = to_check
        .iter()
        .map(|(slide, check)| (*slide, check_words(*check)))
        .filter(|(_, words)| !words.is_empty())
        .collect();
    for slide in song.groups.iter_mut().flat_map(|group| &mut group.slides) {
        if let Some(words) = why.get(&slide.id) {
            slide.check = Some(words.clone());
        }
    }
}

/// Why a slide needs a look, as its mark says it; empty when it needs none.
fn check_words(check: ProCheck) -> String {
    let mut why = Vec::new();
    if check.text_boxes > 0 {
        why.push(crate::i18n::tn(
            "notices.pro.check_text",
            check.text_boxes as u64,
            "{n} more text box came in at its own place",
            "{n} more text boxes came in at their own places",
            &[],
        ));
    }
    if check.pictures > 0 {
        why.push(crate::i18n::tn(
            "notices.pro.check_pictures",
            check.pictures as u64,
            "{n} more picture came in as a box under the words",
            "{n} more pictures came in as boxes under the words",
            &[],
        ));
    }
    why.join("; ")
}

/// A box showing a picture or video at a place, named after its file.
fn picture_box(found: &Found, frame: sp_model::SlideRect) -> Object {
    let name =
        Path::new(&found.name).file_stem().map_or_else(|| found.name.clone(), |s| s.to_string_lossy().into_owned());
    Object {
        frame: Some(frame),
        kind: ObjectKind::image(
            found.path.to_string_lossy().into_owned(),
            Some(found.name.clone()).filter(|name| !name.is_empty()),
            found.fit,
        ),
        ..Object::image(String::new(), name, 16, 9)
    }
}

/// Where a picture or video a document shows is on this computer, by the first of its names
/// (see [`places`]) that is a file there; when none is, where it was, as the first of them says,
/// else beside the document under its file's name made safe. `None` when it has no name a
/// picture or video could have here.
pub fn locate(media: &ProMedia, document: &Path) -> Option<Found> {
    let folder = document.parent().map(Path::to_path_buf).unwrap_or_default();
    let name = file_name(media);
    let places = places(media, &folder, home().as_deref(), Rules::here());
    let there = places.iter().find(|place| is_media_file(place)).cloned();
    // Where it isn't: never a link, which the media bin would follow.
    let kept = |path: &PathBuf| !std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink());
    let beside =
        || Some(folder.join(crate::pack::safe_file_name(&name))).filter(|path| shows_media(path) && kept(path));
    let path = there.clone().or_else(|| places.iter().find(|&place| kept(place)).cloned()).or_else(beside)?;
    let path = std::path::absolute(&path).unwrap_or(path);
    Some(Found {
        path,
        there: there.is_some(),
        name,
        video: media.video,
        looping: media.video && media.looping,
        fit: media.fit,
        mark: String::new(),
    })
}

/// The places a picture or video may be, in the order looked: its address (a `file://` address
/// on this computer, or a name beside the document); its path from the known folder the
/// document names (the program's own folder being the one above the document's folder that
/// holds it, so each of the four folders from the document's folder up); and its path from the
/// document's folder. Only paths naming a picture or video by their ending that stay on this
/// computer, by `rules` (or are on the same server as a document that is on one).
fn places(media: &ProMedia, folder: &Path, home: Option<&Path>, rules: Rules) -> Vec<PathBuf> {
    let name = |at: usize| media.names.get(at).map(|name| name.trim()).filter(|name| !name.is_empty());
    let mut places = Vec::new();
    if let Some(address) = name(0) {
        match file_address(address, rules) {
            Some(path) => places.push(path),
            None if !address.contains("://") => places.extend(plain(address).map(|path| folder.join(path))),
            None => {}
        }
    }
    if let Some(path) = name(1).and_then(plain) {
        let from: Vec<PathBuf> = match media.folder {
            ProFolder::Program => folder.ancestors().take(4).map(Path::to_path_buf).collect(),
            ProFolder::Document => vec![folder.to_path_buf()],
            ProFolder::Disk if cfg!(unix) => vec![PathBuf::from("/")],
            ProFolder::Home => home.map(Path::to_path_buf).into_iter().collect(),
            ProFolder::Documents => home.map(|home| home.join("Documents")).into_iter().collect(),
            ProFolder::Downloads => home.map(|home| home.join("Downloads")).into_iter().collect(),
            ProFolder::Music => home.map(|home| home.join("Music")).into_iter().collect(),
            ProFolder::Pictures => home.map(|home| home.join("Pictures")).into_iter().collect(),
            ProFolder::Videos => home
                .map(|home| home.join(if cfg!(target_os = "macos") { "Movies" } else { "Videos" }))
                .into_iter()
                .collect(),
            ProFolder::Desktop => home.map(|home| home.join("Desktop")).into_iter().collect(),
            ProFolder::Disk | ProFolder::Unknown => Vec::new(),
        };
        places.extend(from.into_iter().map(|from| from.join(&path)));
    }
    if let Some(path) = name(2).and_then(plain) {
        places.push(folder.join(path));
    }
    // A file on a server is looked for only beside a document that is on it itself: in the
    // folders the document's own lookups reach.
    let server = (!stays_here(&folder.to_string_lossy(), rules)).then(|| folder.ancestors().take(4).last()).flatten();
    places.retain(|place| {
        shows_media(place)
            && (stays_here(&place.to_string_lossy(), rules) || server.is_some_and(|top| place.starts_with(top)))
    });
    let mut seen = Vec::new();
    places.retain(|place| {
        let new = !seen.contains(place);
        seen.push(place.clone());
        new
    });
    places
}

/// How a system's paths start, for telling one on this computer from one on another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rules {
    Windows,
    Mac,
    /// Linux and the other Unix systems.
    Unix,
}

impl Rules {
    fn here() -> Rules {
        if cfg!(windows) {
            Rules::Windows
        } else if cfg!(target_os = "macos") {
            Rules::Mac
        } else {
            Rules::Unix
        }
    }
}

/// The path a `file://` address names on this computer, by `rules`: `None` for any other
/// address, an address on another computer, or a path that doesn't stay here ([`stays_here`]).
fn file_address(address: &str, rules: Rules) -> Option<PathBuf> {
    let rest = address.get(..7).filter(|scheme| scheme.eq_ignore_ascii_case("file://")).map(|_| &address[7..])?;
    // `file:///path`, or `file://localhost/path`: any other computer's name is another computer.
    let host = rest.split('/').next().unwrap_or_default();
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        return None;
    }
    // Its `%5C`s and the like put back first, so a server's name can't hide in them.
    let path = sp_model::address_path(address);
    // On Windows, `/C:/Users/…`.
    let bytes = path.as_bytes();
    let drive = bytes.len() > 2 && bytes[0] == b'/' && bytes[1].is_ascii_alphabetic() && bytes[2] == b':';
    let path = if rules == Rules::Windows && drive { &path[1..] } else { &path };
    stays_here(path, rules).then(|| PathBuf::from(path))
}

/// Whether a whole path stays on this computer, by `rules`, and climbs out of no folder: on
/// Windows, only one on a drive (`C:\…` or `C:/…`), as every other start (`\\server`,
/// `/\server`, `\\?\…`, `\\.\…`, a drive's own root `\…`) may be a server's or a device's;
/// elsewhere, one from the root (`/…`, not `//…`), and on a Mac not under `/net` or `/Network`,
/// whose folders reach other computers when looked in (in any case, and however written: `/./NET`).
fn stays_here(path: &str, rules: Rules) -> bool {
    if path.chars().any(char::is_control) {
        return false;
    }
    match rules {
        Rules::Windows => {
            let bytes = path.as_bytes();
            let on_a_drive = bytes.len() > 2
                && bytes[0].is_ascii_alphabetic()
                && bytes[1] == b':'
                && (bytes[2] == b'\\' || bytes[2] == b'/')
                && !path[2..].contains(':');
            on_a_drive && parts(path, &['\\', '/']).all(|part| part != "..") && windows_drive_path(path)
        }
        Rules::Mac | Rules::Unix => {
            let from_root = path.starts_with('/') && !path.starts_with("//");
            let first = parts(path, &['/']).next().unwrap_or_default();
            let network =
                rules == Rules::Mac && (first.eq_ignore_ascii_case("net") || first.eq_ignore_ascii_case("network"));
            from_root && !network && parts(path, &['/']).all(|part| part != "..")
        }
    }
}

/// Whether a whole path, from whichever system wrote it, stays on the computer it is opened on,
/// whichever system that has: one on a Windows drive, or from the root as a Mac's is. So a song
/// file keeps its paths as it goes between computers of two kinds. What Windows would read as
/// another start (`/\server`, `/??/…`) is neither.
pub(crate) fn stays_on_any_computer(path: &str) -> bool {
    let from_root = || stays_here(path, Rules::Mac) && !matches!(path.as_bytes().get(1), Some(b'\\' | b'?'));
    stays_here(path, Rules::Windows) || from_root()
}

/// The parts of a path between its separators, but for empty ones and `.`.
fn parts<'a>(path: &'a str, separators: &'a [char]) -> impl Iterator<Item = &'a str> + 'a {
    path.split(separators).filter(|part| !part.is_empty() && *part != ".")
}

/// On Windows, whether the system itself reads a path as one on a drive (`Prefix::Disk`), so no
/// way of writing a server's path gets past [`stays_here`]. Elsewhere the rules above suffice.
#[cfg(windows)]
fn windows_drive_path(path: &str) -> bool {
    use std::path::Prefix;
    matches!(Path::new(path).components().next(), Some(Component::Prefix(prefix)) if matches!(prefix.kind(), Prefix::Disk(_)))
}

#[cfg(not(windows))]
fn windows_drive_path(_path: &str) -> bool {
    true
}

/// A path from a folder, with either kind of slash, as this computer writes it: `None` for one
/// that is whole (from a disk or a drive), climbs out of its folder or holds a character no file
/// name has.
fn plain(path: &str) -> Option<PathBuf> {
    if path.chars().any(char::is_control) {
        return None;
    }
    let parts: Vec<&str> = path.split(['/', '\\']).filter(|part| !part.is_empty() && *part != ".").collect();
    let joined: PathBuf = parts.iter().collect();
    let plain = !parts.is_empty() && joined.components().all(|part| matches!(part, Component::Normal(_)));
    plain.then_some(joined)
}

/// The name of a picture or video's file, from the first of its names that gives one.
fn file_name(media: &ProMedia) -> String {
    let names = media
        .names
        .iter()
        .enumerate()
        .map(|(at, name)| if at == 0 { sp_model::address_path(name) } else { name.clone() });
    names
        .filter_map(|name| name.rsplit(['/', '\\']).next().map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned))
        .next()
        .unwrap_or_default()
}

/// Whether a path's ending says it is a picture or video: not `.ts`, a video's ending that is as
/// often program code.
fn shows_media(path: &Path) -> bool {
    crate::media::is_media(path) && !path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("ts"))
}

/// True for a plain file this computer has (never a link) whose ending says it is a picture or
/// video.
fn is_media_file(path: &Path) -> bool {
    shows_media(path) && std::fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
}

/// The user's home folder.
fn home() -> Option<PathBuf> {
    let var = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    std::env::var_os(var).filter(|home| !home.is_empty()).map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sp_model::pro_example::*;

    /// A fresh folder under the system temporary folder, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let dir =
                crate::test_folder::folder().join(format!("softpresenter-pro-media-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn media(names: [&str; 3], folder: ProFolder) -> ProMedia {
        ProMedia { names: names.iter().map(|n| (*n).to_owned()).collect(), folder, ..ProMedia::default() }
    }

    fn file_url(path: &Path) -> String {
        let path = path.to_string_lossy().replace('\\', "/").replace(' ', "%20");
        if path.starts_with('/') { format!("file://{path}") } else { format!("file:///{path}") }
    }

    #[test]
    fn a_file_is_found_at_its_address_in_the_programs_folder_or_beside_the_document() {
        let dir = TempDir::new("found");
        // The program's folder: its libraries in a folder in it, and its media.
        let library = dir.0.join("Program").join("Libraries").join("Sunday");
        let assets = dir.0.join("Program").join("Media").join("Pictures");
        std::fs::create_dir_all(&library).unwrap();
        std::fs::create_dir_all(&assets).unwrap();
        std::fs::write(assets.join("Hills 1.png"), b"made up").unwrap();
        let document = library.join("Talk.pro");
        // Gone from where it was, found under the program's folder.
        let gone = file_url(&dir.0.join("Elsewhere").join("Hills 1.png"));
        let found = locate(&media([&gone, "Media/Pictures/Hills 1.png", ""], ProFolder::Program), &document).unwrap();
        assert!(found.there);
        assert_eq!(found.path, assets.join("Hills 1.png"));
        assert_eq!(found.name, "Hills 1.png");
        // At its address.
        let at = file_url(&assets.join("Hills 1.png"));
        assert!(locate(&media([&at, "", ""], ProFolder::Unknown), &document).unwrap().there);
        // Beside the document, by a path from its folder.
        std::fs::write(library.join("Beside.jpg"), b"made up").unwrap();
        assert!(locate(&media(["", "", "Beside.jpg"], ProFolder::Unknown), &document).unwrap().there);
        assert!(locate(&media(["Beside.jpg", "", ""], ProFolder::Unknown), &document).unwrap().there, "a bare name");
        // Nowhere: where its address says it was, marked as not here.
        let missing = locate(&media([&gone, "Media/Pictures/Other.png", ""], ProFolder::Program), &document).unwrap();
        assert!(!missing.there);
        assert_eq!(missing.path, dir.0.join("Elsewhere").join("Hills 1.png"));
        assert_eq!(missing.name, "Hills 1.png");
    }

    #[test]
    fn a_path_that_climbs_out_names_another_computer_or_isnt_a_picture_is_never_looked_at() {
        let dir = TempDir::new("refused");
        let library = dir.0.join("Library");
        std::fs::create_dir_all(&library).unwrap();
        std::fs::write(dir.0.join("Secret.png"), b"made up").unwrap();
        std::fs::write(library.join("Notes.txt"), b"made up").unwrap();
        let document = library.join("Talk.pro");
        for names in [
            ["", "", "../Secret.png"],
            ["../Secret.png", "", ""],
            ["", "..\\Secret.png", ""],
            ["file://server/share/Secret.png", "", ""],
            ["file:////server/share/Secret.png", "", ""],
            ["", "", "Notes.txt"],
        ] {
            // Not looked at; kept, if at all, only beside the document, under a name made safe.
            let found = locate(&media(names, ProFolder::Document), &document);
            assert!(
                found.as_ref().is_none_or(|found| !found.there && found.path.starts_with(&library)),
                "{names:?}: {found:?}"
            );
        }
        assert_eq!(file_address("file://server/share/a.png", Rules::here()), None);
        if cfg!(target_os = "macos") {
            // A Mac's folder of other computers, by a path from the disk: never looked at.
            let on_network = media(["", "net/server/Secret.png", ""], ProFolder::Disk);
            assert!(places(&on_network, &library, None, Rules::Mac).is_empty());
            assert!(!locate(&on_network, &document).unwrap().there);
        }
        assert_eq!(file_address("https://example.org/a.png", Rules::here()), None);
        assert_eq!(plain("/etc/a.png"), Some(PathBuf::from("etc").join("a.png")), "taken from the folder");
        assert_eq!(plain("a/../../b.png"), None);
    }

    /// The ways a document can name a file on a server, which Windows would reach (sending the
    /// user's sign-in) just by looking: none is taken on any system's rules, and a path on a drive
    /// is. Pure path logic, so it is tried on every system.
    #[test]
    fn an_address_on_a_server_is_never_taken_however_it_is_written() {
        for address in [
            "file:///\\host\\share\\a.png",
            "file:///%5Chost%5Cshare%5Ca.png",
            "file:///\\.\\UNC\\host\\share\\a.png",
            "file:///\\?\\UNC\\host\\share\\a.png",
            "file:////host/share/a.png",
            "file://host/share/a.png",
            "file:///%5C%5Chost%5Cshare%5Ca.png",
        ] {
            assert_eq!(file_address(address, Rules::Windows), None, "{address}");
        }
        assert_eq!(
            file_address("file:///C:/Users/Ann/Sky%20Blue.png", Rules::Windows),
            Some(PathBuf::from("C:/Users/Ann/Sky Blue.png"))
        );
        assert_eq!(file_address("file:///C:/a.png:hidden.png", Rules::Windows), None, "a second stream");
        for path in
            ["\\host\\share\\a.png", "/\\host\\a.png", "\\a.png", "C:a.png", "C:\\..\\a.png", "\\\\?\\C:\\a.png"]
        {
            assert!(!stays_here(path, Rules::Windows), "{path}");
        }
        assert!(stays_here("C:\\Users\\Ann\\a.png", Rules::Windows));
        // Elsewhere: from the root, and on a Mac never its folders of other computers, however written.
        for path in [
            "//host/share/a.png",
            "/net/host/a.png",
            "/NET/host/a.png",
            "/./net/host/a.png",
            "//./Network/a.png",
            "/Network/Servers/a.png",
            "/a/../b.png",
        ] {
            assert!(!stays_here(path, Rules::Mac), "{path}");
        }
        assert!(stays_here("/Volumes/Church/a.png", Rules::Mac));
        assert!(stays_here("/net/host/a.png", Rules::Unix), "Linux has no such folder");
        assert!(!stays_here("relative/a.png", Rules::Unix));
    }

    #[test]
    fn a_link_is_never_taken_for_a_picture() {
        let dir = TempDir::new("links");
        let library = dir.0.join("Library");
        std::fs::create_dir_all(&library).unwrap();
        std::fs::write(dir.0.join("key"), b"made up, and private").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(dir.0.join("key"), library.join("Song.png")).unwrap();
        #[cfg(windows)]
        if std::os::windows::fs::symlink_file(dir.0.join("key"), library.join("Song.png")).is_err() {
            return; // Windows makes links only for some users.
        }
        // Neither taken nor kept as where it was: the media bin would follow it.
        let found = locate(&media(["Song.png", "", ""], ProFolder::Unknown), &library.join("Talk.pro"));
        assert_eq!(found, None, "a link isn't a picture");
        // Nor is a file with a video's ending that is as often program code.
        std::fs::write(library.join("Notes.ts"), b"made up").unwrap();
        assert!(locate(&media(["Notes.ts", "", ""], ProFolder::Unknown), &library.join("Talk.pro")).is_none());
    }

    #[test]
    fn a_notice_names_ten_files_and_counts_the_rest() {
        let names: Vec<String> = (1..=13).map(|n| format!("{n}.png")).collect();
        let said = crate::i18n::with_language(crate::i18n::Language::English, || named(&names));
        assert_eq!(
            said,
            "1.png, 2.png, 3.png, 4.png, 5.png, 6.png, 7.png, 8.png, 9.png, 10.png and 3 more (see the log)"
        );
        assert_eq!(named(&names[..2]), "1.png, 2.png");
    }

    #[test]
    fn a_slide_with_more_than_the_words_is_marked_to_check_and_a_file_that_cant_be_is_counted() {
        use crate::i18n::{Language, with_language};
        let line = |rtf: &str| text_element(rtf, [100.0, 900.0, 400.0, 60.0]);
        let boxes =
            [line(r"{\rtf1 \fs90 Shine on}"), line(r"{\rtf1 \fs80 Brilla}"), line(r"{\rtf1 \fs40 Sung by the choir}")];
        let shown = |name: &str| typed_media_action(&item(name, PICTURE, &[]));
        let doc = presentation_of(
            "Harbour",
            &[
                ("a", slide_of("a", &boxes, [1920.0, 1080.0], &[shown("Sky.png"), shown("Sea.png")])),
                // A name with a video's ending that is as often program code: never looked for.
                ("b", slide_of("b", &boxes[..2], [1920.0, 1080.0], &[shown("Notes.ts")])),
            ],
        );
        let dir = TempDir::new("check");
        let read = || sp_model::read_pro_document(&doc, "Harbour").unwrap();
        let bring = |language| with_language(language, || presentation(read(), &dir.0.join("Harbour.pro")));
        let (song, shown) = bring(Language::English);
        let slides: Vec<&sp_model::Slide> = song.slides().map(|(_, slide)| slide).collect();
        assert_eq!(
            slides[0].check.as_deref(),
            Some("1 more text box came in at its own place; 1 more picture came in as a box under the words")
        );
        assert_eq!(slides[1].check, None);
        let kinds: Vec<&str> = slides[0].objects.iter().map(|o| o.as_text().unwrap_or("a picture")).collect();
        assert_eq!(kinds, ["a picture", "Shine on", "Brilla", "Sung by the choir"]);
        assert_eq!(shown.left_out.list().collect::<Vec<_>>(), [(ProKind::NoFile, 1)]);
        let (song, _) = bring(Language::German);
        let said = song.slide(0).unwrap().1.check.clone().unwrap();
        assert!(said.starts_with("1 weiteres Textfeld"), "{said}");
    }

    #[test]
    fn a_picture_only_document_comes_in_as_slides_with_their_boxes_and_media() {
        let dir = TempDir::new("slides");
        std::fs::write(dir.0.join("Scene.png"), b"made up").unwrap();
        std::fs::write(dir.0.join("Clip.mp4"), b"made up").unwrap();
        let scene = file_url(&dir.0.join("Scene.png"));
        let clip = file_url(&dir.0.join("Clip.mp4"));
        let doc = presentation_of(
            "Harvest Day",
            &[
                (
                    "a",
                    slide_of(
                        "a",
                        &[
                            filled_element(&item("Badge.png", PICTURE, &[]), Some([600.0, 300.0, 700.0, 400.0])),
                            filled_element(&item(&scene, PICTURE, &picture_stretched()), None),
                        ],
                        [1920.0, 1080.0],
                        &[],
                    ),
                ),
                (
                    "b",
                    slide_of(
                        "b",
                        &[],
                        [1920.0, 1080.0],
                        &[typed_media_action(&item(&clip, VIDEO, &video_playing(true)))],
                    ),
                ),
                (
                    "c",
                    slide_of(
                        "c",
                        &[filled_element(&item("", WEB_PAGE, &web_page_at("https://example.org/live")), None)],
                        [1920.0, 1080.0],
                        &[],
                    ),
                ),
            ],
        );
        let read = sp_model::read_pro_document(&doc, "Harvest Day").unwrap();
        let (song, shown) = presentation(read, &dir.0.join("Harvest Day.pro"));
        let slides: Vec<&sp_model::Slide> = song.slides().map(|(_, slide)| slide).collect();
        assert_eq!(slides.len(), 3, "in the document's order");
        // The first slide: the picture filling it at the back, the badge in front at its place.
        let files: Vec<&str> = slides[0]
            .objects
            .iter()
            .filter_map(|object| match &object.kind {
                ObjectKind::Image { file_name, .. } => file_name.as_deref(),
                _ => None,
            })
            .collect();
        assert_eq!(files, ["Scene.png", "Badge.png"]);
        assert_eq!(slides[0].objects[0].frame, Some(sp_model::WHOLE_SLIDE));
        assert_eq!(slides[0].objects[1].frame, Some(sp_model::SlideRect { x: 600.0, y: 300.0, w: 700.0, h: 400.0 }));
        assert!(matches!(slides[0].objects[0].kind, ObjectKind::Image { fit: ImageFit::Stretch, .. }));
        // The video behind the second, found, looping as the document says.
        assert_eq!(shown.behind.len(), 1);
        assert_eq!(shown.behind[0].0, slides[1].id);
        assert!(shown.behind[0].1.there && shown.behind[0].1.video && shown.behind[0].1.looping);
        // The web page, at its place.
        assert!(matches!(&slides[2].objects[0].kind, ObjectKind::Web { url } if url == "https://example.org/live"));
        // The badge isn't on this computer: named, its box showing it missing.
        assert_eq!(shown.missing(), ["Badge.png"]);
        assert_eq!(shown.boxes.len(), 2);
        assert!(shown.left_out.is_empty());
    }
}
