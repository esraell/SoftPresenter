//! How an import knows a song the library has: by its title and words, and a presentation without
//! words by what its slides show.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use sp_model::carried::CarriedFile;
use sp_model::{ObjectKind, Presentation, Role, Uuid};

use crate::bundle::{self, Staged};
use crate::pro_media::Shown;

/// Where each picture and video of the media bin is.
pub type Bin = HashMap<Uuid, PathBuf>;

/// Which files the pictures and videos of a song are, for its key.
#[derive(Clone, Copy)]
pub enum Files<'a> {
    /// It isn't known, and nothing is looked at: a song without words that shows any is no other.
    Untold,
    /// Those a song document shows, as read with it.
    Document(&'a Shown),
    /// Those a song of a bundle shows, taken out of it.
    Bundle(&'a bundle::Song, &'a [Staged]),
    /// Those behind the slides and in the boxes of a song of another program's library. They are
    /// looked at, so where they are is held to the import's rules already (`pro_media::locate`).
    Carried(&'a [(Uuid, CarriedFile)], &'a [(Uuid, CarriedFile)]),
    /// Those of a song in the library, with its media bin. They are looked at.
    Library(&'a Bin),
}

/// What tells files from one another, each looked at once.
#[derive(Default)]
pub(crate) struct Marks(HashMap<PathBuf, String>);

impl Marks {
    /// A file's length: it stays the same when the file is copied into the library, under whatever
    /// name, and is known without opening the file (one only in the cloud would be downloaded). A
    /// kind of picture that may be as long whatever it shows is told by what is in it. A file that
    /// isn't there is told by where it would be.
    pub(crate) fn of(&mut self, path: &Path) -> String {
        if let Some(mark) = self.0.get(path) {
            return mark.clone();
        }
        crate::bringing::window_reads("a picture or video looked at, to know a song by it");
        let there = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file);
        let mark = match there.map(|meta| meta.len()) {
            None => path.to_string_lossy().into_owned(),
            Some(length) => match told_by_contents(path).then(|| contents(path)) {
                Some(Ok(hash)) => format!("{length} {hash:x}"),
                _ => length.to_string(),
            },
        };
        self.0.insert(path.to_owned(), mark.clone());
        mark
    }
}

/// Whether a picture is of a kind usually kept uncompressed, and can be read here.
fn told_by_contents(path: &Path) -> bool {
    let plain =
        |ending: &std::ffi::OsStr| ["bmp", "tif", "tiff", "psd"].iter().any(|kind| ending.eq_ignore_ascii_case(kind));
    path.extension().is_some_and(plain) && !crate::find_songs::only_in_cloud(path)
}

fn contents(path: &Path) -> std::io::Result<u64> {
    use std::hash::Hasher;
    use std::io::Read;
    const PIECE: u64 = 1024 * 1024;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = std::hash::DefaultHasher::new();
    let mut bytes = Vec::new();
    // (Pieces of one size, so that the same contents are always hashed alike.)
    while file.by_ref().take(PIECE).read_to_end(&mut bytes)? > 0 {
        hasher.write(&bytes);
        bytes.clear();
    }
    Ok(hasher.finish())
}

/// Whether a song has words, main ones or a translation, on any slide: those alone name it then.
pub(crate) fn has_words(song: &Presentation) -> bool {
    let roles = [Role::primary(), Role::translation()];
    song.slides()
        .any(|(_, slide)| roles.iter().filter_map(|role| slide.text_for(role)).any(|words| !words.trim().is_empty()))
}

/// How an import knows a song the library has: its title, in any case, and its words. A song
/// the library has word for word under the same title is never brought in twice.
///
/// Presentations without words may have one title and show different things ("Welcome" in two
/// libraries, or each month's "Announcements"), so what each of their slides shows is in the key
/// too: its pictures and videos ([`Marks::of`]), its other text, shapes and pages. Not where they
/// are on it. It is worked out from the song as it is, so one that an earlier version brought in
/// has the same key; and one whose files aren't known here has a key no other song has.
pub fn import_key(song: &Presentation, files: &Files) -> (String, String) {
    let mut words = sp_model::to_song_text(song);
    if !has_words(song) {
        match shown(song, files) {
            Some(shown) => words.push_str(&shown),
            None => words.push_str(&format!("\u{0}{}", song.id)),
        }
    }
    (song.title.trim().to_lowercase(), words)
}

/// What each slide shows, one after another; `None` when a file of one isn't known.
fn shown(song: &Presentation, files: &Files) -> Option<String> {
    let mut marks = Marks::default();
    // By the ids of the slides they are behind, and of the boxes they are in.
    let told: HashMap<Uuid, String> = match files {
        Files::Untold | Files::Library(_) => HashMap::new(),
        Files::Document(shown) => {
            shown.behind.iter().chain(&shown.boxes).map(|(at, found)| (*at, found.mark.clone())).collect()
        }
        Files::Bundle(read, staged) => {
            let mark = |at: usize| staged.get(at).map(|file| file.mark.clone());
            read.slides.iter().filter_map(|(slide, at)| Some((*slide, mark(*at)?))).collect()
        }
        Files::Carried(behind, boxes) => {
            behind.iter().chain(*boxes).map(|(at, file)| (*at, marks.of(&file.path))).collect()
        }
    };
    let mut all = String::new();
    for (_, slide) in song.slides() {
        all.push_str("\u{0}slide");
        let mut add = |what: &str| {
            all.push('\u{1}');
            all.push_str(what);
        };
        match (told.get(&slide.id), crate::home::media_of(slide), files) {
            (Some(mark), ..) => add(mark),
            (None, None, _) => {}
            (None, Some(id), Files::Library(bin)) => add(&marks.of(bin.get(&id)?)),
            (None, Some(_), _) => return None,
        }
        for object in &slide.objects {
            match &object.kind {
                ObjectKind::Text { text, .. } if text.trim().is_empty() => {}
                ObjectKind::Text { text, .. } => add(text.trim()),
                ObjectKind::Image { file, .. } => match files {
                    Files::Library(_) => add(&marks.of(&crate::images::resolve(file)?)),
                    _ => add(told.get(&object.id)?),
                },
                ObjectKind::Web { url } => add(url),
                other => add(&format!("{other:?} {:?}", object.frame)),
            }
        }
    }
    Some(all)
}

#[cfg(test)]
mod tests {
    use sp_model::{Object, Shape, Slide};

    use super::*;
    use crate::find_songs::tests::Tree;

    fn shows(objects: Vec<Object>) -> Presentation {
        let mut song = sp_model::parse_song_text("Welcome", "[Slides]\nA line");
        song.groups[0].slides = vec![Slide::new(objects)];
        song
    }

    #[test]
    fn a_song_with_words_is_known_by_them_alone_and_one_without_by_all_it_shows() {
        let key = |song: &Presentation| import_key(song, &Files::Untold);
        let words = |song: &str| sp_model::parse_song_text("Harbour", song);
        let mut pictured = words("[Verse 1]\nA line");
        let picture = || Object::image("Sky.png".to_owned(), "Sky".to_owned(), 16, 9);
        pictured.groups[0].slides[0].objects.push(picture());
        assert_eq!(key(&pictured), key(&words("[Verse 1]\nA line")));
        assert_ne!(key(&pictured), key(&words("[Verse 1]\nAnother line")));
        let own_words = |text: &str| Object { role: None, ..Object::text(Role::primary(), text) };
        assert_eq!(key(&shows(vec![own_words("Picnic at noon")])), key(&shows(vec![own_words("Picnic at noon ")])));
        let different = [
            shows(Vec::new()),
            shows(vec![own_words("Picnic at noon")]),
            shows(vec![own_words("Picnic at one")]),
            shows(vec![Object::web("https://example.com/a".to_owned())]),
            shows(vec![Object::web("https://example.com/b".to_owned())]),
            shows(vec![Object::shape(Shape::Rectangle)]),
            shows(vec![Object::shape(Shape::Ellipse)]),
            // Its file isn't known: it is no other, and itself.
            shows(vec![picture()]),
            shows(vec![picture()]),
        ];
        let keys: std::collections::HashSet<_> = different.iter().map(key).collect();
        assert_eq!(keys.len(), different.len());
        assert_eq!(key(&different[7]), key(&different[7]));
    }

    /// A picture's length stays the same in the copy the library makes, whatever that is called; kinds
    /// that are as long whatever they show are told by what is in them.
    #[test]
    fn a_file_is_told_by_its_length_or_what_is_in_it_and_one_that_isnt_there_by_its_place() {
        let tree = Tree::new("marks");
        let mark = |name: &str, bytes: &[u8]| Marks::default().of(&tree.write(name, bytes));
        assert_eq!(mark("Hall/Slide1.png", b"the hall"), mark("Media/Slide1 2.png", b"the hall"));
        assert_ne!(mark("Hall/Slide1.png", b"the hall"), mark("Garden/Slide1.png", b"the garden"));
        assert_eq!(mark("Hall/Slide1.bmp", b"red"), mark("Media/Slide1 2.BMP", b"red"));
        assert_ne!(mark("Hall/Slide1.bmp", b"red"), mark("Garden/Slide1.bmp", b"tan"));
        let gone = |folder: &str| Marks::default().of(&tree.0.join(folder).join("Slide9.png"));
        assert_ne!(gone("Hall"), gone("Garden"));
    }

    /// A box whose picture came into the library has the key of the box it was read from.
    #[test]
    fn a_picture_in_a_box_is_known_by_the_librarys_copy_of_it() {
        let tree = Tree::new("box-key");
        let (from, copy) = (tree.write("Hall/Slide1.png", b"hall"), tree.write("Media/Slide1 2.png", b"hall"));
        let boxed = |file: &Path| Object::image(file.to_string_lossy().into_owned(), "Slide1".to_owned(), 16, 9);
        let (read, here) = (shows(vec![boxed(&from)]), shows(vec![boxed(&copy)]));
        let shown = CarriedFile { path: from, other: None, name: "Slide1.png".to_owned(), looping: false };
        let boxes = [(read.groups[0].slides[0].objects[0].id, shown)];
        assert_eq!(import_key(&read, &Files::Carried(&[], &boxes)), import_key(&here, &Files::Library(&Bin::new())));
    }
}
