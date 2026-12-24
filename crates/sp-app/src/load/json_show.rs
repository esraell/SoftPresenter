//! A song in a file of its own as JSON (`sp_model::read_json_show` reads it), and a folder of them:
//! telling such a file or folder from any other, and reading it. The files end in `.show`, or in
//! `.json`. They are opened for reading only, and each is read whole at once.

use std::collections::HashSet;
use std::path::Path;

use sp_model::carried::{Carried, CarriedSong, LeftBehind, MOST_CARRIED_SONGS};
use sp_model::{NoWords, Reason};

use super::library_folder::{
    add, entries, files_in, is_folder, is_kind, may_be_library, no_words, still_there, unknown,
};
use super::marked_song::{head_of, read_whole};
use super::{Refused, Why, file_name, has_extension, openlyrics, title_from_name, unreadable};
use crate::find_songs::{Marks, marks};

/// How much of a file is read to tell what it is.
const FIRST_READ: u64 = 64 * 1024;
/// The largest file read: one may have its pictures in it.
const LARGEST: u64 = 64 * 1024 * 1024;

/// True for a `.show` file of JSON, for a `.json` file that begins as such a song, and for a folder
/// that has `.show` files and no others.
pub fn is_one(path: &Path) -> bool {
    if is_folder(path) {
        let mut shows = entries(path).filter(|entry| is_kind(entry, false)).map(|entry| entry.path()).peekable();
        return may_be_library(path) && shows.peek().is_some() && shows.all(|file| has_extension(&file, "show"));
    }
    let is_show = has_extension(path, "show");
    if !is_show && !has_extension(path, "json") {
        return false;
    }
    if !std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() <= LARGEST) {
        return false;
    }
    head_of(path, FIRST_READ).is_some_and(|head| {
        if is_show { head.trim_start().starts_with(['{', '[']) } else { sp_model::begins_as_json_show(&head) }
    })
}

/// The song in the file, or each song in the folder, handed to `each` as it is read, until `until`
/// says to stop.
pub fn read_each(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    let name = file_name(path);
    let refused = |why: Why| Refused { said: unreadable(&name, &why.words()), why };
    if is_folder(path) {
        return read_folder(path, until, each, &marks).map_err(refused);
    }
    if let Some(song) = song_at(path, &name, until).map_err(refused)? {
        each(Carried::Song(Box::new(song)));
    }
    Ok(())
}

fn read_folder(
    path: &Path,
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(Carried),
    marks: &dyn Fn(&std::fs::DirEntry) -> Marks,
) -> Result<(), Why> {
    let mut left: Vec<LeftBehind> = Vec::new();
    // The songs' ids: a file copied in the folder has the same one, and is known by its place.
    let mut ids: HashSet<String> = HashSet::new();
    for file in files_in(path, MOST_CARRIED_SONGS, until, &mut left, marks)? {
        if until() {
            return Ok(());
        }
        let mut song = if !has_extension(&file.path, "show") {
            add(&mut left, unknown(&file.path));
            continue;
        } else if file.cloud {
            no_words(&file, NoWords::InCloud)
        } else {
            match song_at(&file.path, &file.key, until) {
                Ok(Some(song)) => song,
                Ok(None) => return Ok(()),
                Err(Why::Reader(Reason::DocumentTooLarge)) => no_words(&file, NoWords::TooLong),
                Err(Why::Reader(_)) => no_words(&file, NoWords::Damaged),
                Err(_) => {
                    still_there(path)?;
                    no_words(&file, NoWords::Missing)
                }
            }
        };
        if ids.contains(&song.key) {
            song.key.clone_from(&file.key);
        }
        ids.insert(song.key.clone());
        each(Carried::Song(Box::new(song)));
    }
    if !until() {
        left.into_iter().for_each(|kind| each(Carried::Left(kind)));
    }
    Ok(())
}

/// The song in the file; `None` once `until` says to stop.
fn song_at(path: &Path, key: &str, until: &dyn Fn() -> bool) -> Result<Option<CarriedSong>, Why> {
    let Some(bytes) = read_whole(path, LARGEST, until)? else { return Ok(None) };
    let text = sp_model::decode_unicode(&bytes);
    drop(bytes);
    let song = sp_model::read_json_show(&text, key, &title_from_name(path), &openlyrics::part_name, until);
    let song = song.map_err(Why::Reader)?;
    Ok((!until()).then_some(song))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find_songs::tests::Tree;
    use crate::i18n::{Language, with_language};

    const SONG: &str = r#"{ "settings": { "activeLayout": "one" }, "timestamps": {},
        "slides": { "a": { "group": "Verse", "items": [{ "lines": [{ "text": [{ "value": "Boats at rest" }] }] }] } },
        "layouts": { "one": { "name": "Default", "slides": [{ "id": "a" }] } } }"#;

    fn read(path: &Path) -> Vec<Carried> {
        let mut all = Vec::new();
        with_language(Language::English, || read_each(path, &|| false, &mut |thing| all.push(thing))).unwrap();
        all
    }

    /// Each song's key, its title and why it has no words.
    fn songs(all: &[Carried]) -> Vec<(&str, &str, Option<NoWords>)> {
        all.iter()
            .filter_map(|thing| match thing {
                Carried::Song(song) => {
                    Some((song.key.as_str(), song.title.as_str(), song.song.as_ref().err().copied()))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_song_is_told_by_its_ending_and_what_it_holds() {
        let tree = Tree::new("json-show");
        for (name, text, key) in [
            ("Harbour.show", SONG.to_owned(), "Harbour.show"),
            ("Harbour.JSON", SONG.to_owned(), "Harbour.JSON"),
            ("Saved.show", format!("[\"abc\", {SONG}]"), "abc"),
        ] {
            let path = tree.write(name, text.as_bytes());
            assert!(is_one(&path), "{name}");
            let all = read(&path);
            assert_eq!(songs(&all), [(key, name.split('.').next().unwrap(), None)]);
            let [Carried::Song(song)] = all.as_slice() else { panic!("{all:?}") };
            assert_eq!(song.song.as_ref().unwrap().groups[0].name, "Verse");
            assert_eq!(std::fs::read(&path).unwrap(), text.as_bytes(), "only read");
        }
        for (name, text) in [("Harbour.txt", SONG), ("Other.json", "{ \"slides\": {} }"), ("Other.show", "PK")] {
            assert!(!is_one(&tree.write(name, text.as_bytes())), "{name}");
        }
        assert!(!is_one(&tree.0) && !is_one(&tree.0.join("gone.show")));
        let mut given = 0;
        read_each(&tree.0.join("Harbour.show"), &|| true, &mut |_| given += 1).unwrap();
        assert_eq!(given, 0, "stopped");
    }

    #[test]
    fn one_damaged_byte_says_the_letters_cant_be_read() {
        let tree = Tree::new("json-show-letters");
        let song = SONG.replace("Boats at rest", "Мир");
        let mut bytes = song.into_bytes();
        let at = bytes.windows(2).position(|two| two == "и".as_bytes()).unwrap();
        bytes[at + 1] = b' ';
        assert_eq!(songs(&read(&tree.write("Peace.show", &bytes))), [("Peace.show", "Peace", Some(NoWords::Letters))]);
    }

    #[test]
    fn a_folder_of_songs_is_one_library() {
        let tree = Tree::new("json-show-folder");
        tree.write("Shows/Cut.show", b"[\"cut\", {");
        tree.write("Shows/Harbour.show", format!("[\"abc\", {SONG}]").as_bytes());
        let folder = tree.0.join("Shows");
        assert!(is_one(&folder) && !is_one(&tree.0));
        assert_eq!(songs(&read(&folder)), [("Cut.show", "Cut", Some(NoWords::Damaged)), ("abc", "Harbour", None)]);
        // A copied file has the same id: the second is known by its place.
        tree.write("Shows/Harbour copy.show", format!("[\"abc\", {SONG}]").as_bytes());
        let all = read(&folder);
        let keys: Vec<&str> = songs(&all).iter().map(|(key, ..)| *key).collect();
        assert_eq!(keys, ["Cut.show", "abc", "Harbour.show"]);
        // One only in the cloud isn't opened.
        let cloud = |entry: &std::fs::DirEntry| Marks { hidden: false, cloud: entry.file_name() == "Harbour.show" };
        let mut all = Vec::new();
        read_folder(&folder, &|| false, &mut |thing| all.push(thing), &cloud).unwrap();
        assert_eq!(songs(&all)[2], ("Harbour.show", "Harbour", Some(NoWords::InCloud)));
        // With files of other kinds in it, it is a folder of all kinds of things.
        tree.write("Shows/Notes.txt", b"Buy lamps");
        assert!(!is_one(&folder));
    }
}
