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
//! at, and only when it names a picture or video by its ending: never one that climbs out of its
//! folder (`..`), nor one on another computer (`//server/…`, `file://server/…`, or a Mac's `/net`
//! and `/Network`, unless the document is there itself), which looking at would reach over the
//! network.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use sp_model::{
    ImageFit, Object, ObjectKind, Presentation, ProDocument, ProFolder, ProLeftOut, ProMedia, ProShows, Uuid,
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
}

/// What a document's slides show besides their boxes, and the files of their boxes, for its
/// song to bring in when it comes in.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// The picture or video behind each slide, by the slide's id.
    pub behind: Vec<(Uuid, Found)>,
    /// The file of each picture or video box, by the box's id.
    pub boxes: Vec<(Uuid, Found)>,
    /// What its slides show that doesn't come across, by how many slides show it.
    pub left_out: ProLeftOut,
}

impl Shown {
    /// The names of its files that aren't on this computer, each once.
    pub fn missing(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for (_, found) in self.behind.iter().chain(&self.boxes).filter(|(_, found)| !found.there) {
            if !names.contains(&found.name) {
                names.push(found.name.clone());
            }
        }
        names
    }
}

/// The presentation a document of no words comes in as (`read`, from the file at `document`):
/// its slides with their boxes under anything else on them, from the back to the front, and what
/// its slides show besides, with each file found on this computer or not.
pub fn presentation(read: ProDocument, document: &Path) -> (Presentation, Shown) {
    let ProDocument { mut song, media, boxes, left_out, .. } = read;
    let mut shown = Shown { left_out, ..Shown::default() };
    // Each file looked for once, however many slides show it.
    let mut looked: HashMap<(Vec<String>, ProFolder), Found> = HashMap::new();
    let mut find = |media: &ProMedia| {
        let found = looked.entry((media.names.clone(), media.folder)).or_insert_with(|| locate(media, document));
        Found { video: media.video, looping: media.video && media.looping, fit: media.fit, ..found.clone() }
    };
    for (slide, media) in &media {
        shown.behind.push((*slide, find(media)));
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
                let found = find(&media);
                let object = picture_box(&found, placed.frame);
                shown.boxes.push((object.id, found));
                object
            }
            ProShows::Web(address) if sp_video::web::allowed(&address) => {
                Object { frame: Some(placed.frame), ..Object::web(address) }
            }
            ProShows::Web(_) => {
                shown.left_out.web_pages += 1;
                continue;
            }
        };
        // Each slide's boxes in the order given, from the back, under what the slide has.
        let at = under.entry(slide).or_default();
        song.groups[g].slides[s].objects.insert(*at, object);
        *at += 1;
    }
    (song, shown)
}

/// A box showing a picture or video at a place, named after its file.
fn picture_box(found: &Found, frame: sp_model::SlideRect) -> Object {
    let name =
        Path::new(&found.name).file_stem().map_or_else(|| found.name.clone(), |s| s.to_string_lossy().into_owned());
    Object {
        frame: Some(frame),
        kind: ObjectKind::Image {
            file: found.path.to_string_lossy().into_owned(),
            file_name: Some(found.name.clone()).filter(|name| !name.is_empty()),
            fit: found.fit,
        },
        ..Object::image(String::new(), name, 16, 9)
    }
}

/// Where a picture or video a document shows is on this computer, by the first of its names
/// (see [`places`]) that is a file there; when none is, where it was, as the first of them
/// says.
pub fn locate(media: &ProMedia, document: &Path) -> Found {
    let folder = document.parent().map(Path::to_path_buf).unwrap_or_default();
    let name = file_name(media);
    let places = places(media, &folder, home().as_deref());
    let there = places.iter().find(|place| is_media_file(place)).cloned();
    let path = there.clone().or_else(|| places.first().cloned()).unwrap_or_else(|| folder.join(&name));
    let path = std::path::absolute(&path).unwrap_or(path);
    Found {
        path,
        there: there.is_some(),
        name,
        video: media.video,
        looping: media.video && media.looping,
        fit: media.fit,
    }
}

/// The places a picture or video may be, in the order looked: its address (a `file://` address
/// on this computer, or a name beside the document); its path from the known folder the
/// document names (the program's own folder being the one above the document's folder that
/// holds it, so each of the four folders from the document's folder up); and its path from the
/// document's folder. Only paths naming a picture or video by their ending.
fn places(media: &ProMedia, folder: &Path, home: Option<&Path>) -> Vec<PathBuf> {
    let name = |at: usize| media.names.get(at).map(|name| name.trim()).filter(|name| !name.is_empty());
    let mut places = Vec::new();
    if let Some(address) = name(0) {
        match file_address(address) {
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
    // A file on another computer is looked for only beside a document that is there itself.
    let on_network = on_the_network(&folder.to_string_lossy());
    places.retain(|place| crate::media::is_media(place) && (on_network || !on_the_network(&place.to_string_lossy())));
    let mut seen = Vec::new();
    places.retain(|place| {
        let new = !seen.contains(place);
        seen.push(place.clone());
        new
    });
    places
}

/// The path a `file://` address names on this computer: `None` for any other address, an
/// address on another computer, or a path that isn't whole or climbs out of its folder.
fn file_address(address: &str) -> Option<PathBuf> {
    let rest = address.get(..7).filter(|scheme| scheme.eq_ignore_ascii_case("file://")).map(|_| &address[7..])?;
    // `file:///path`, or `file://localhost/path`: any other computer's name is another computer.
    let host = rest.split('/').next().unwrap_or_default();
    if !host.is_empty() && !host.eq_ignore_ascii_case("localhost") {
        return None;
    }
    let path = crate::bundle::address_path(address);
    // On Windows, `/C:/Users/…`.
    let bytes = path.as_bytes();
    let path =
        if cfg!(windows) && bytes.len() > 2 && bytes[0] == b'/' && bytes[2] == b':' { &path[1..] } else { &path };
    if path.starts_with("//") || path.starts_with("\\\\") || path.chars().any(char::is_control) {
        return None;
    }
    let path = PathBuf::from(path);
    let whole = path.is_absolute() && path.components().all(|part| !matches!(part, Component::ParentDir));
    whole.then_some(path)
}

/// A Mac's folders that reach other computers when looked in (`/net` mounts a server's shares
/// as its paths are asked for).
fn on_the_network(path: &str) -> bool {
    cfg!(target_os = "macos") && ["/net/", "/Network/"].iter().any(|folder| path.starts_with(folder))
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
        .map(|(at, name)| if at == 0 { crate::bundle::address_path(name) } else { name.clone() });
    names
        .filter_map(|name| name.rsplit(['/', '\\']).next().map(str::trim).filter(|n| !n.is_empty()).map(str::to_owned))
        .next()
        .unwrap_or_default()
}

/// True for a file this computer has whose ending says it is a picture or video.
fn is_media_file(path: &Path) -> bool {
    crate::media::is_media(path) && std::fs::metadata(path).is_ok_and(|meta| meta.is_file())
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
            let dir = std::env::temp_dir().join(format!("softpresenter-pro-media-{}-{name}", std::process::id()));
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
        let found = locate(&media([&gone, "Media/Pictures/Hills 1.png", ""], ProFolder::Program), &document);
        assert!(found.there);
        assert_eq!(found.path, assets.join("Hills 1.png"));
        assert_eq!(found.name, "Hills 1.png");
        // At its address.
        let at = file_url(&assets.join("Hills 1.png"));
        assert!(locate(&media([&at, "", ""], ProFolder::Unknown), &document).there);
        // Beside the document, by a path from its folder.
        std::fs::write(library.join("Beside.jpg"), b"made up").unwrap();
        assert!(locate(&media(["", "", "Beside.jpg"], ProFolder::Unknown), &document).there);
        assert!(locate(&media(["Beside.jpg", "", ""], ProFolder::Unknown), &document).there, "a bare name");
        // Nowhere: where its address says it was, marked as not here.
        let missing = locate(&media([&gone, "Media/Pictures/Other.png", ""], ProFolder::Program), &document);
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
            let found = locate(&media(names, ProFolder::Document), &document);
            assert!(!found.there, "{names:?}");
        }
        assert_eq!(file_address("file://server/share/a.png"), None);
        if cfg!(target_os = "macos") {
            // A Mac's folder of other computers, by a path from the disk: never looked at.
            let on_network = media(["", "net/server/Secret.png", ""], ProFolder::Disk);
            assert!(places(&on_network, &library, None).is_empty());
            assert!(!locate(&on_network, &document).there);
        }
        assert_eq!(file_address("https://example.org/a.png"), None);
        assert_eq!(plain("/etc/a.png"), Some(PathBuf::from("etc").join("a.png")), "taken from the folder");
        assert_eq!(plain("a/../../b.png"), None);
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
