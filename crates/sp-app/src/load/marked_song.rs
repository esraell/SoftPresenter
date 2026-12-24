//! A song in a file of its own as XML with marked lyrics (`sp_model::read_marked_song` reads it):
//! telling such a file from any other, and reading it. The files have no ending, or `.xml`. The
//! file is opened for reading only and read whole at once.

use std::io::Read;
use std::path::Path;

use sp_model::Reason;
use sp_model::carried::{Carried, CarriedSong};

use super::{Refused, Why, file_name, has_extension, openlyrics, title_from_name, unreadable};

/// How much of a file is read to tell what it is: the lyrics begin well within it, after a song's
/// title and details.
const FIRST_READ: u64 = 64 * 1024;
/// The largest file read. A song comes to a few kilobytes.
pub(super) const LARGEST: u64 = 16 * 1024 * 1024;

/// Whether a file's name has an ending. The files are named after their songs, and a title may have
/// a full stop in it ("St. Anne", "No.23"): what follows that has a space, is long or is a number.
fn has_ending(path: &Path) -> bool {
    path.extension().is_some_and(|ending| {
        let ending = ending.to_string_lossy();
        ending.len() <= 8
            && ending.chars().all(|c| c.is_ascii_alphanumeric())
            && ending.chars().any(|c| c.is_ascii_alphabetic())
    })
}

/// True for a file that begins as such a song and has no ending, or `.xml`.
pub fn is_one(path: &Path) -> bool {
    if !has_extension(path, "xml") && has_ending(path) {
        return false;
    }
    if !std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() <= LARGEST) {
        return false;
    }
    head_of(path, FIRST_READ).is_some_and(|head| sp_model::begins_as_marked_song(&head))
}

/// The text of a file's first `length` bytes, to tell by its signs what it is: letters of an older
/// encoding, or one cut in two at the end, aren't read. `None` when the file can't be.
pub(super) fn head_of(path: &Path, length: u64) -> Option<String> {
    let mut head = Vec::new();
    std::fs::File::open(path).ok()?.take(length).read_to_end(&mut head).ok()?;
    Some(sp_model::decode_unicode(&head))
}

/// The song in the file, handed to `each`, unless `until` says to stop.
pub fn read_each(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    let name = file_name(path);
    let song = song_at(path, &name, until).map_err(|why| Refused { said: unreadable(&name, &why.words()), why })?;
    if let Some(song) = song
        && !until()
    {
        each(Carried::Song(Box::new(song)));
    }
    Ok(())
}

/// The song in the file, by `key` in its library; `None` once `until` says to stop.
pub(super) fn song_at(path: &Path, key: &str, until: &dyn Fn() -> bool) -> Result<Option<CarriedSong>, Why> {
    let Some(bytes) = read_whole(path, LARGEST, until)? else { return Ok(None) };
    let text = sp_model::decode_xml(&bytes);
    let mut song =
        sp_model::read_marked_song(&text, key, &title_of(path), &openlyrics::part_name).map_err(Why::Reader)?;
    if let Ok(song) = &mut song.song {
        song.name_chorus_after(&crate::home::chorus_after_name());
    }
    Ok(Some(song))
}

/// The title a file's name gives it.
pub(super) fn title_of(path: &Path) -> String {
    if has_ending(path) { title_from_name(path) } else { file_name(path) }
}

/// The file's bytes, a piece at a time and no more than `largest`; `None` once `until` says to
/// stop.
pub(super) fn read_whole(path: &Path, largest: u64, until: &dyn Fn() -> bool) -> Result<Option<Vec<u8>>, Why> {
    const PIECE: u64 = 1024 * 1024;
    let system = |error: std::io::Error| Why::System(error.to_string());
    // (Opening a pipe would wait for ever.)
    let meta = std::fs::metadata(path).map_err(system)?;
    if !meta.is_file() {
        return Err(Why::NoSongs);
    }
    if meta.len() > largest {
        return Err(Why::Reader(Reason::DocumentTooLarge));
    }
    let mut file = std::fs::File::open(path).map_err(system)?;
    let mut bytes = Vec::new();
    loop {
        if until() {
            return Ok(None);
        }
        if file.by_ref().take(PIECE).read_to_end(&mut bytes).map_err(system)? == 0 {
            return Ok(Some(bytes));
        }
        if bytes.len() as u64 > largest {
            return Err(Why::Reader(Reason::DocumentTooLarge));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find_songs::tests::Tree;
    use crate::i18n::{Language, with_language};

    const SONG: &str =
        "<song><title>Harbour</title><lyrics>[V1]\n Boats at rest\n[C]\n Hold us\n[V2]\n Morning\n</lyrics></song>";

    fn read(path: &Path) -> Result<Vec<Carried>, Refused> {
        let mut all = Vec::new();
        with_language(Language::English, || read_each(path, &|| false, &mut |thing| all.push(thing)))?;
        Ok(all)
    }

    #[test]
    fn a_song_is_told_by_what_it_holds_and_read_with_the_apps_names() {
        let tree = Tree::new("marked-song");
        for name in ["Harbour", "Harbour.xml", "St. Anne's Harbour"] {
            let path = tree.write(name, SONG.as_bytes());
            assert!(is_one(&path), "{name}");
            let all = read(&path).unwrap();
            let [Carried::Song(song)] = all.as_slice() else { panic!("{all:?}") };
            assert_eq!((song.key.as_str(), song.title.as_str()), (name, "Harbour"));
            let song = song.song.as_ref().unwrap();
            let groups: Vec<&str> = song.groups.iter().map(|group| group.name.as_str()).collect();
            assert_eq!(groups, ["Verse 1", "Chorus", "Verse 2"]);
            assert_eq!(std::fs::read(&path).unwrap(), SONG.as_bytes(), "only read");
        }
        let untitled = tree.write("Harbour No.23", b"<song><lyrics> Boats</lyrics></song>");
        assert!(is_one(&untitled));
        let all = read(&untitled).unwrap();
        assert!(matches!(all.as_slice(), [Carried::Song(song)] if song.title == "Harbour No.23"), "{all:?}");
        for (name, text) in [("Harbour.txt", SONG), ("Notes", "Buy lamps"), ("Feed.xml", "<rss><song/></rss>")] {
            assert!(!is_one(&tree.write(name, text.as_bytes())), "{name}");
        }
        assert!(!is_one(&tree.0) && !is_one(&tree.0.join("gone")));
    }

    #[cfg(unix)]
    #[test]
    fn what_is_no_file_is_not_opened_and_a_long_one_is_not_read() {
        // A device that never ends, as a pipe nobody writes to never begins.
        let device = Path::new("/dev/zero");
        assert_eq!(read_whole(device, LARGEST, &|| false).unwrap_err(), Why::NoSongs);
        let tree = Tree::new("marked-song-long");
        let long = tree.write("Long", b"12345");
        let asked = std::cell::Cell::new(false);
        let refused = read_whole(&long, 4, &|| asked.replace(true)).unwrap_err();
        assert_eq!((refused, asked.get()), (Why::Reader(Reason::DocumentTooLarge), false));
    }

    #[test]
    fn a_letter_cut_in_two_where_the_first_look_ends_changes_no_other() {
        let tree = Tree::new("marked-song-cut");
        let path = tree.write("Long", "жжж".as_bytes());
        assert_eq!(head_of(&path, 5).unwrap(), "жж\u{fffd}");
    }

    #[test]
    fn a_song_comes_in_the_encoding_it_names_or_says_its_letters_cant_be_read() {
        let tree = Tree::new("marked-song-letters");
        // "Мир" in Windows-1251, among more plain letters than a guess would take for Russian.
        let song = |encoding: &str, words: &[u8]| {
            let mut song = format!("<?xml version=\"1.0\" encoding=\"{encoding}\"?>\n").into_bytes();
            song.extend_from_slice(b"<song><title>Light</title><author>A. Writer</author><lyrics>[V1]\n Peace ");
            song.extend_from_slice(words);
            song.extend_from_slice(b"\n</lyrics></song>");
            let path = tree.write("Light", &song);
            assert!(is_one(&path), "{encoding}");
            let all = read(&path).unwrap();
            let [Carried::Song(song)] = all.as_slice() else { panic!("{all:?}") };
            let words = |song: &sp_model::Presentation| {
                song.groups[0].slides[0].text_for(&sp_model::Role::primary()).map(str::to_owned)
            };
            song.song.as_ref().map(words).map_err(|why| *why)
        };
        assert_eq!(song("windows-1251", b"\xcc\xe8\xf0"), Ok(Some("Peace Мир".to_owned())));
        assert_eq!(song("ISO-8859-1", b"fa\xe7ade"), Ok(Some("Peace façade".to_owned())));
        assert_eq!(song("windows-1250", b"p\xedse\xf2"), Err(sp_model::NoWords::Letters));
        assert_eq!(song("windows-1250", b"plain"), Ok(Some("Peace plain".to_owned())));
        // One damaged byte in a song in UTF-8.
        assert_eq!(song("UTF-8", b"\xd0\x9c\xd0\xb8\xff"), Err(sp_model::NoWords::Letters));
    }

    #[test]
    fn a_damaged_or_too_large_file_says_so_and_a_stop_gives_nothing() {
        let tree = Tree::new("marked-song-bad");
        let damaged = read(&tree.write("Cut", &SONG.as_bytes()[..60])).unwrap_err();
        assert_eq!(damaged.why, Why::Reader(Reason::DocumentDamaged));
        assert!(damaged.said.starts_with("Cut could not be read ("), "{}", damaged.said);
        let large = tree.write("Large", &vec![b' '; LARGEST as usize + 1]);
        assert!(!is_one(&large));
        assert_eq!(read(&large).unwrap_err().why, Why::Reader(Reason::DocumentTooLarge));
        assert!(matches!(read(&tree.0.join("gone")).unwrap_err().why, Why::System(_)));
        let path = tree.write("Harbour", SONG.as_bytes());
        let mut given = 0;
        read_each(&path, &|| true, &mut |_| given += 1).unwrap();
        assert_eq!(given, 0);
    }
}
