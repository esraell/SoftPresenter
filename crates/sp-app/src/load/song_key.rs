//! How an import knows a song the library has: by its title and words, and a presentation without
//! words by what its slides show ([`Lookup`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sp_model::carried::CarriedFile;
use sp_model::{ObjectKind, Presentation, Role, Uuid};

use crate::bundle::{self, Staged};
use crate::pro_media::Shown;

/// What each picture and video of the media bin is called there, and where it is.
pub type Bin = HashMap<Uuid, (String, PathBuf)>;

/// What a song is known by: its title and its words, or what it shows.
type Key = (String, String);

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

impl Files<'_> {
    /// What tells the song from another with files of the same lengths ([`Settled::apart`]).
    fn apart(&self) -> Option<u64> {
        match self {
            Files::Document(shown) => shown.apart,
            Files::Bundle(read, _) => read.apart,
            Files::Untold | Files::Carried(..) | Files::Library(_) => None,
        }
    }
}

/// What tells files from one another, each looked at once.
#[derive(Default)]
pub(crate) struct Marks {
    marks: HashMap<PathBuf, String>,
    /// What is in those that were opened; `None` for one that can't be.
    insides: HashMap<PathBuf, Option<u64>>,
}

impl Marks {
    /// A file's length: it stays the same when the file is copied into the library, under whatever
    /// name, and is known without opening the file (one only in the cloud would be downloaded). A
    /// file that isn't there is told by where it would be.
    pub(crate) fn of(&mut self, path: &Path) -> String {
        if let Some(mark) = self.marks.get(path) {
            return mark.clone();
        }
        crate::bringing::window_reads("a picture or video looked at, to know a song by it");
        let there = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file);
        let mark = there.map_or_else(|| path.to_string_lossy().into_owned(), |meta| meta.len().to_string());
        self.marks.insert(path.to_owned(), mark.clone());
        mark
    }

    /// What is in a file ([`inside`]); `None` when it can't be read, or is only in the cloud.
    fn inside(&mut self, path: &Path, until: &dyn Fn() -> bool) -> Option<u64> {
        if let Some(known) = self.insides.get(path) {
            return *known;
        }
        crate::bringing::window_reads("a picture or video opened, to tell a song from another");
        let read = if crate::find_songs::only_in_cloud(path) { None } else { inside(path, until).ok() };
        self.insides.insert(path.to_owned(), read);
        read
    }

    /// Whether two files are one, or one a copy of the other; `None` when it can't be told.
    fn are_one(&mut self, one: &File, other: &File, until: &dyn Fn() -> bool) -> Option<bool> {
        if one.path == other.path {
            return Some(true);
        }
        if one.mark != other.mark {
            return Some(false);
        }
        Some(self.inside(&one.path, until)? == self.inside(&other.path, until)?)
    }
}

/// A hash of a file's first and last 64 KB; of all of it, for a kind of picture that is as long
/// whatever it shows. An error when `until` said to stop.
fn inside(path: &Path, until: &dyn Fn() -> bool) -> std::io::Result<u64> {
    use std::hash::Hasher;
    use std::io::{Read, Seek, SeekFrom};
    const END: u64 = 64 * 1024;
    const PIECE: u64 = 1024 * 1024;
    let plain =
        |ending: &std::ffi::OsStr| ["bmp", "tif", "tiff", "psd"].iter().any(|kind| ending.eq_ignore_ascii_case(kind));
    let mut file = std::fs::File::open(path)?;
    let length = file.metadata()?.len();
    let mut hasher = std::hash::DefaultHasher::new();
    let mut bytes = Vec::new();
    if length > 2 * END && !path.extension().is_some_and(plain) {
        file.by_ref().take(END).read_to_end(&mut bytes)?;
        file.seek(SeekFrom::Start(length - END))?;
        file.by_ref().take(END).read_to_end(&mut bytes)?;
        hasher.write(&bytes);
        return Ok(hasher.finish());
    }
    // (Pieces of one size, so that the same contents are always hashed alike.)
    while file.by_ref().take(PIECE).read_to_end(&mut bytes)? > 0 {
        if until() {
            return Err(std::io::Error::other("stopped"));
        }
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
/// has the same key; and one whose files aren't known here has a key no other song has. Whether two
/// of one key do show the same is for [`Lookup::settle`] to say.
pub fn import_key(song: &Presentation, files: &Files) -> (String, String) {
    let words = if has_words(song) {
        sp_model::to_song_text(song)
    } else {
        match Looks::of(song, files, &mut Marks::default()) {
            Some(looks) => looks.words(files.apart()),
            None => format!("{}\u{0}{}", sp_model::to_song_text(song), song.id),
        }
    };
    (title_of(song), words)
}

fn title_of(song: &Presentation) -> String {
    song.title.trim().to_lowercase()
}

/// A picture or video that a song shows.
#[derive(Clone)]
struct File {
    path: PathBuf,
    /// [`Marks::of`].
    mark: String,
    /// What it is called where it is shown.
    name: String,
}

impl File {
    /// Whether one a document shows has the name of this one of the library, or this one the name of
    /// a copy of it (`bundle::place_file`: "Slide1 2.png").
    fn may_be_copy_of(&self, read: &File) -> bool {
        let parts = |name: &str| {
            let name = Path::new(name);
            let stem = name.file_stem().map_or_else(String::new, |stem| stem.to_string_lossy().into_owned());
            let ending = name.extension().map_or_else(String::new, |ending| ending.to_string_lossy().to_lowercase());
            (crate::pack::safe_file_name(stem.trim_start_matches('.')), ending)
        };
        let names = |file: &File| {
            let its_own = file.path.file_name().map(|name| name.to_string_lossy().into_owned());
            its_own
                .into_iter()
                .chain([file.name.clone()])
                .filter(|name| !name.is_empty())
                .map(|name| parts(&name))
                .collect::<Vec<_>>()
        };
        let read = names(read);
        names(self).iter().any(|(stem, ending)| {
            read.iter().any(|(its, its_ending)| {
                let number = stem.strip_prefix(its.as_str()).and_then(|rest| rest.strip_prefix(' '));
                let numbered = number.is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
                ending == its_ending && (stem == its || numbered)
            })
        })
    }
}

/// What the slides of a song without words show.
struct Looks {
    /// All of it, with the marks of the files.
    all: String,
    /// The hash of it without the files.
    text: u64,
    /// The files, slide after slide.
    files: Vec<File>,
}

impl Looks {
    /// `None` when a file of one isn't known.
    fn of(song: &Presentation, files: &Files, marks: &mut Marks) -> Option<Looks> {
        use std::hash::{Hash, Hasher};
        let mut looked =
            |path: &Path, name: &str| File { path: path.to_owned(), mark: marks.of(path), name: name.to_owned() };
        // By the ids of the slides they are behind, and of the boxes they are in.
        let told: HashMap<Uuid, File> = match files {
            Files::Untold | Files::Library(_) => HashMap::new(),
            Files::Document(shown) => {
                let file = |found: &crate::pro_media::Found| File {
                    path: found.path.clone(),
                    mark: found.mark.clone(),
                    name: found.name.clone(),
                };
                shown.behind.iter().chain(&shown.boxes).map(|(at, found)| (*at, file(found))).collect()
            }
            // (One without a mark doesn't come in, so the library's song has none there.)
            Files::Bundle(read, staged) => {
                let file = |at: usize| {
                    let staged = staged.get(at).filter(|staged| !staged.mark.is_empty())?;
                    Some(File { path: staged.file.clone(), mark: staged.mark.clone(), name: staged.name.clone() })
                };
                read.slides.iter().filter_map(|(slide, at)| Some((*slide, file(*at)?))).collect()
            }
            Files::Carried(behind, boxes) => {
                behind.iter().chain(*boxes).map(|(at, file)| (*at, looked(&file.path, &file.name))).collect()
            }
        };
        let mut all = sp_model::to_song_text(song);
        let mut hasher = std::hash::DefaultHasher::new();
        all.hash(&mut hasher);
        let mut shows = Vec::new();
        for (_, slide) in song.slides() {
            all.push_str("\u{0}slide");
            "slide".hash(&mut hasher);
            let mut add = |file: Option<File>, text: &str| {
                all.push('\u{1}');
                all.push_str(file.as_ref().map_or(text, |file| file.mark.as_str()));
                (file.is_some(), text).hash(&mut hasher);
                shows.extend(file);
            };
            match (told.get(&slide.id), crate::home::media_of(slide), files) {
                (Some(file), ..) => add(Some(file.clone()), ""),
                (None, None, _) => {}
                (None, Some(id), Files::Library(bin)) => {
                    let (name, path) = bin.get(&id)?;
                    add(Some(looked(path, name)), "");
                }
                (None, Some(_), _) => return None,
            }
            for object in &slide.objects {
                match &object.kind {
                    ObjectKind::Text { text, .. } if text.trim().is_empty() => {}
                    ObjectKind::Text { text, .. } => add(None, text.trim()),
                    ObjectKind::Image { file, file_name, .. } => {
                        let file = match files {
                            Files::Library(_) => {
                                looked(&crate::images::resolve(file)?, file_name.as_deref().unwrap_or_default())
                            }
                            _ => told.get(&object.id)?.clone(),
                        };
                        add(Some(file), "");
                    }
                    ObjectKind::Web { url } => add(None, url),
                    other => add(None, &format!("{other:?} {:?}", object.frame)),
                }
            }
        }
        Some(Looks { all, text: hasher.finish(), files: shows })
    }

    /// The words of the song's key.
    fn words(&self, apart: Option<u64>) -> String {
        match apart {
            Some(apart) => format!("{}\u{0}{apart:x}", self.all),
            None => self.all.clone(),
        }
    }

    /// Whether this one, read for an import, shows what `had` does. `by_name`: by the names of the
    /// files too, where one of this can't be looked into, as its folder was moved or its disk isn't
    /// there. That is for the library's songs: two of one import are never one by their names.
    fn is(&self, had: &Looks, by_name: bool, marks: &mut Marks, until: &dyn Fn() -> bool) -> bool {
        self.text == had.text
            && self.files.len() == had.files.len()
            && self.files.iter().zip(&had.files).all(|(read, had)| match marks.are_one(read, had, until) {
                Some(true) => true,
                Some(false) if read.path.is_file() => false,
                _ => by_name && had.may_be_copy_of(read),
            })
    }
}

/// A song without words, of the library or read before in this import.
struct Seen {
    looks: Looks,
    apart: Option<u64>,
    /// Its place, for one of the library's.
    at: Option<usize>,
}

/// The songs without words of one title.
#[derive(Default)]
struct Titled {
    /// Those of the library not looked at yet.
    waiting: Vec<(usize, Arc<Presentation>)>,
    seen: Vec<Seen>,
}

/// What an import is told of a song it read.
pub(crate) struct Settled {
    /// What it is known by; for one the library has, what that one is.
    pub(crate) key: Key,
    /// Where the library has it.
    pub(crate) at: Option<usize>,
    /// For the files it shows to keep ([`Files`]), so that its key is this one: another song shows
    /// files of the same lengths, and they aren't the same.
    pub(crate) apart: Option<u64>,
    /// The library's was found by the names of its files, so the song's own key isn't that one's.
    pub(crate) by_name: bool,
}

/// The library's songs as an import looks those it reads up in them, and with them the songs without
/// words it read before. The files that the library's songs show are looked at only when a song
/// of their title comes: never on the window's thread.
#[derive(Default)]
pub(crate) struct Lookup {
    /// The places of the library's songs by their keys. (One without words has its key here once it
    /// was looked at.)
    pub(crate) keys: HashMap<Key, usize>,
    /// By their titles.
    wordless: HashMap<String, Titled>,
    bin: Bin,
    marks: Marks,
}

impl Lookup {
    pub(crate) fn new(library: impl IntoIterator<Item = (usize, Arc<Presentation>)>, bin: Bin) -> Lookup {
        let mut lookup = Lookup { bin, ..Lookup::default() };
        for (at, song) in library {
            if has_words(&song) {
                lookup.keys.insert(import_key(&song, &Files::Untold), at);
            } else {
                lookup.wordless.entry(title_of(&song)).or_default().waiting.push((at, song));
            }
        }
        lookup
    }

    /// What this song read for an import, tidied as it comes in (`load::as_imported`), is known by,
    /// and whether the library has it. `until`: stop part way (what it says then counts for nothing).
    pub(crate) fn settle(&mut self, song: &Presentation, files: &Files, until: &dyn Fn() -> bool) -> Settled {
        let looks = if has_words(song) { None } else { Looks::of(song, files, &mut self.marks) };
        let Some(looks) = looks else {
            let key = import_key(song, files);
            return Settled { at: self.keys.get(&key).copied(), key, apart: None, by_name: false };
        };
        let title = title_of(song);
        let titled = self.wordless.entry(title.clone()).or_default();
        for (at, song) in std::mem::take(&mut titled.waiting) {
            if until() {
                break;
            }
            // (One whose picture isn't in the bin any more is no other.)
            let Some(looks) = Looks::of(&song, &Files::Library(&self.bin), &mut self.marks) else { continue };
            let same = titled.seen.iter().find(|had| looks.is(&had.looks, false, &mut self.marks, until));
            let apart = match same {
                Some(had) => had.apart,
                None => apart(&looks, &titled.seen, &mut self.marks, until),
            };
            self.keys.entry((title.clone(), looks.words(apart))).or_insert(at);
            titled.seen.push(Seen { looks, apart, at: Some(at) });
        }
        // The files taken out of a bundle are moved into the library next: they are read now.
        if matches!(files, Files::Bundle(..)) {
            for file in &looks.files {
                self.marks.inside(&file.path, until);
            }
        }
        let seen = &titled.seen;
        let had = seen.iter().find(|had| looks.is(&had.looks, false, &mut self.marks, until)).or_else(|| {
            let mut library = seen.iter().filter(|had| had.at.is_some());
            library.find(|had| looks.is(&had.looks, true, &mut self.marks, until))
        });
        if let Some(had) = had {
            let key = (title, had.looks.words(had.apart));
            let by_name = had.looks.all != looks.all;
            let at = had.at.or_else(|| self.keys.get(&key).copied());
            return Settled { key, at, apart: had.apart.filter(|_| !by_name), by_name };
        }
        let apart = apart(&looks, &titled.seen, &mut self.marks, until);
        let key = (title, looks.words(apart));
        titled.seen.push(Seen { looks, apart, at: None });
        Settled { at: self.keys.get(&key).copied(), key, apart, by_name: false }
    }

    /// Settles a song read from a file, which keeps what its key is, for the window's thread to find
    /// the same.
    pub(crate) fn settle_read(
        &mut self,
        read: &mut super::ImportedFile,
        path: &Path,
        until: &dyn Fn() -> bool,
    ) -> Settled {
        let song = super::as_imported(read.song.clone(), path);
        let settled = self.settle(&song, &read.files(), until);
        if let Some(shown) = &mut read.shown {
            shown.apart = settled.apart;
        }
        if settled.by_name {
            read.other_keys.push(settled.key.clone());
        }
        settled
    }
}

/// What a song's key needs besides what it shows, when another that isn't the same has that key
/// already: what is in its files, or where they are when they can't be read.
fn apart(looks: &Looks, seen: &[Seen], marks: &mut Marks, until: &dyn Fn() -> bool) -> Option<u64> {
    use std::hash::{Hash, Hasher};
    let alike: Vec<&Seen> = seen.iter().filter(|had| had.looks.all == looks.all).collect();
    if alike.is_empty() {
        return None;
    }
    let mut hasher = std::hash::DefaultHasher::new();
    for file in &looks.files {
        match marks.inside(&file.path, until) {
            Some(inside) => inside.hash(&mut hasher),
            None => file.path.hash(&mut hasher),
        }
    }
    let mut apart = hasher.finish();
    while alike.iter().any(|had| had.apart == Some(apart)) {
        apart = apart.wrapping_add(1);
    }
    Some(apart)
}

#[cfg(test)]
impl From<HashMap<Key, usize>> for Lookup {
    fn from(keys: HashMap<Key, usize>) -> Lookup {
        Lookup { keys, ..Lookup::default() }
    }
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

    /// A picture's length stays the same in the copy the library makes, whatever that is called.
    #[test]
    fn a_file_is_told_by_its_length_and_one_that_isnt_there_by_its_place() {
        let tree = Tree::new("marks");
        let mark = |name: &str, bytes: &[u8]| Marks::default().of(&tree.write(name, bytes));
        assert_eq!(mark("Hall/Slide1.png", b"the hall"), mark("Media/Slide1 2.png", b"the hall"));
        assert_ne!(mark("Hall/Slide1.png", b"the hall"), mark("Garden/Slide1.png", b"the garden"));
        let gone = |folder: &str| Marks::default().of(&tree.0.join(folder).join("Slide9.png"));
        assert_ne!(gone("Hall"), gone("Garden"));
    }

    /// The library's "Welcome", whose slide shows this file from its media bin.
    fn here(file: &Path) -> Lookup {
        let mut song = shows(Vec::new());
        let id = Uuid::new_v4();
        song.groups[0].slides[0].actions = vec![sp_model::ShowAction::Media { id }];
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        Lookup::new([(7, Arc::new(song))], Bin::from([(id, (name, file.to_owned()))]))
    }

    /// Where the library has a "Welcome" read from a document that shows this file, and its key.
    fn settled(lookup: &mut Lookup, file: &Path) -> (Option<usize>, Key) {
        let song = shows(Vec::new());
        let name = file.file_name().unwrap().to_string_lossy().into_owned();
        let shown = CarriedFile { path: file.to_owned(), other: None, name, looping: false };
        let behind = [(song.groups[0].slides[0].id, shown)];
        let settled = lookup.settle(&song, &Files::Carried(&behind, &[]), &|| false);
        (settled.at, settled.key)
    }

    /// The same slide with another date is often as long. It is told by what is in it, and by all of
    /// it for a kind of picture that is as long whatever it shows.
    #[test]
    fn songs_whose_files_are_as_long_are_told_by_what_is_in_them() {
        let tree = Tree::new("as-long");
        let long = |at: usize| {
            let mut bytes = vec![b'a'; 300 * 1024];
            bytes[at] = b'b';
            bytes
        };
        let middle = 150 * 1024;
        for (ending, first, second) in
            [("png", 10, 20), ("jpg", 299 * 1024, 300 * 1024 - 1), ("TIF", middle, middle + 1)]
        {
            let write = |place: &str, at: usize| tree.write(&format!("{ending}/{place}.{ending}"), &long(at));
            let mut lookup = here(&write("Media/Sunday 2", first));
            let june = settled(&mut lookup, &write("June/Slide1", first));
            assert_eq!(june.0, Some(7), "{ending}: the library's, under another name");
            let july = settled(&mut lookup, &write("July/Slide1", second));
            assert_eq!(july.0, None, "{ending}: it shows another date");
            assert_ne!(july.1, june.1);
            assert_eq!(settled(&mut lookup, &write("Copy/Slide1", second)), july, "{ending}: read twice, it is one");
        }
    }

    /// The pictures' folder was moved, renamed or isn't plugged in: the library has the song all the
    /// same, by the name its copy was given. Two songs of one import are never one by that.
    #[test]
    fn a_song_whose_files_are_gone_is_found_by_their_names_in_the_library_alone() {
        let tree = Tree::new("files-gone");
        let (hall, garden) = (tree.0.join("Hall/Slide1.png"), tree.0.join("Garden/Slide1.png"));
        for copy in ["Slide1.png", "Slide1 2.png"] {
            let mut lookup = here(&tree.write(&format!("Media/{copy}"), b"the hall"));
            assert_eq!(settled(&mut lookup, &hall).0, Some(7), "{copy}");
        }
        for other in ["Slide2.png", "Slide10.png", "Slide1 b.png", "Slide1.jpg"] {
            let mut lookup = here(&tree.write(&format!("Media/{other}"), b"the hall"));
            assert_eq!(settled(&mut lookup, &hall).0, None, "{other}");
        }
        // Not there either then: told by its place, it was moved since.
        assert_eq!(settled(&mut here(&tree.0.join("Before/Slide1.png")), &hall).0, Some(7));
        let mut empty = Lookup::default();
        let (first, second) = (settled(&mut empty, &hall), settled(&mut empty, &garden));
        assert_eq!((first.0, second.0), (None, None));
        assert_ne!(first.1, second.1);
        // One that is there, and is another, isn't found by its name.
        let other = tree.write("There/Slide1.png", b"the garden behind it");
        assert_eq!(settled(&mut here(&tree.write("Media/Slide1.png", b"the hall")), &other).0, None);
    }

    /// One only in the cloud isn't opened: its length and its name tell it from the library's.
    #[test]
    fn a_file_that_cant_be_opened_is_the_librarys_when_its_length_and_name_are() {
        let tree = Tree::new("in-the-cloud");
        let copy = tree.write("Media/Slide1 2.tif", b"red");
        let place = |lookup: &mut Lookup, name: &str, bytes: &[u8]| {
            let file = tree.write(name, bytes);
            lookup.marks.insides.insert(file.clone(), None);
            settled(lookup, &file).0
        };
        assert_eq!(place(&mut here(&copy), "Away/Slide1.tif", b"red"), Some(7));
        assert_eq!(place(&mut here(&copy), "Away/Slide3.tif", b"red"), None);
        assert_eq!(place(&mut here(&copy), "Away/Slide1.tif", b"green"), None);
    }

    /// What the library's songs show is looked at when a song of their title comes, and no sooner.
    #[test]
    fn the_librarys_files_are_looked_at_only_for_a_title_that_comes() {
        let tree = Tree::new("only-its-title");
        let copy = tree.write("Media/Slide1.png", b"the hall");
        let mut lookup = here(&copy);
        let mut other = shows(Vec::new());
        other.title = "Picnic".to_owned();
        assert_eq!(lookup.settle(&other, &Files::Untold, &|| false).at, None);
        assert!(lookup.marks.marks.is_empty() && lookup.keys.is_empty());
        assert_eq!(settled(&mut lookup, &copy).0, Some(7));
        assert_eq!((lookup.marks.marks.len(), lookup.keys.len()), (1, 1));
        // Told to stop, none is.
        let mut lookup = here(&copy);
        lookup.settle(&shows(Vec::new()), &Files::Untold, &|| true);
        assert!(lookup.marks.marks.is_empty());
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
