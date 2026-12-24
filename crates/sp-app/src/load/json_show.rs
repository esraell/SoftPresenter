//! A song in a file of its own as a JSON object (`sp_model::read_json_show` reads it): telling
//! such a file from any other, and reading it. The files end in `.show`, or in `.json`. The file
//! is opened for reading only and read whole at once.

use std::path::Path;

use sp_model::carried::Carried;

use super::marked_song::{head_of, read_whole};
use super::{Refused, Why, file_name, has_extension, title_from_name, unreadable};

/// How much of a file is read to tell what it is.
const FIRST_READ: u64 = 64 * 1024;
/// The largest file read: one may have its pictures in it.
const LARGEST: u64 = 64 * 1024 * 1024;

/// True for a `.show` file of JSON, whatever is in it (so one in a form not known is said, not
/// passed over), and for a `.json` file that begins as such a song.
pub fn is_one(path: &Path) -> bool {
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

/// The song in the file, handed to `each`, unless `until` says to stop.
pub fn read_each(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    let name = file_name(path);
    let refused = |why: Why| Refused { said: unreadable(&name, &why.words()), why };
    let Some(bytes) = read_whole(path, LARGEST, until).map_err(refused)? else { return Ok(()) };
    let text = sp_model::decode_text(&bytes);
    drop(bytes);
    let song = sp_model::read_json_show(&text, &name, &title_from_name(path))
        .map_err(|reason| refused(Why::Reader(reason)))?;
    if !until() {
        each(Carried::Song(Box::new(song)));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find_songs::tests::Tree;
    use crate::i18n::{Language, with_language};
    use sp_model::Reason;

    const SONG: &str = r#"{ "settings": { "activeLayout": "one" }, "timestamps": {},
        "slides": { "a": { "group": "Verse", "items": [{ "lines": [{ "text": [{ "value": "Boats at rest" }] }] }] } },
        "layouts": { "one": { "name": "Default", "slides": [{ "id": "a" }] } } }"#;

    fn read(path: &Path) -> Result<Vec<Carried>, Refused> {
        let mut all = Vec::new();
        with_language(Language::English, || read_each(path, &|| false, &mut |thing| all.push(thing)))?;
        Ok(all)
    }

    #[test]
    fn a_song_is_told_by_its_ending_and_what_it_holds() {
        let tree = Tree::new("json-show");
        for name in ["Harbour.show", "Harbour.JSON"] {
            let path = tree.write(name, SONG.as_bytes());
            assert!(is_one(&path), "{name}");
            let all = read(&path).unwrap();
            let [Carried::Song(song)] = all.as_slice() else { panic!("{all:?}") };
            assert_eq!((song.key.as_str(), song.title.as_str()), (name, "Harbour"));
            assert_eq!(song.song.as_ref().unwrap().groups.len(), 1);
            assert_eq!(std::fs::read(&path).unwrap(), SONG.as_bytes(), "only read");
        }
        for (name, text) in [("Harbour.txt", SONG), ("Other.json", "{ \"slides\": {} }"), ("Other.show", "PK")] {
            assert!(!is_one(&tree.write(name, text.as_bytes())), "{name}");
        }
        assert!(!is_one(&tree.0) && !is_one(&tree.0.join("gone.show")));
    }

    #[test]
    fn a_file_in_another_form_is_offered_and_says_so() {
        let tree = Tree::new("json-show-form");
        let path = tree.write("Harbour.show", format!("[\"id\", {SONG}]").as_bytes());
        assert!(is_one(&path));
        let refused = read(&path).unwrap_err();
        assert_eq!(refused.why, Why::Reader(Reason::UnknownForm));
        assert_eq!(refused.said, "Harbour.show could not be read (it is saved in a form SoftPresenter doesn't know).");
        let mut given = 0;
        read_each(&tree.write("Harbour.show", SONG.as_bytes()), &|| true, &mut |_| given += 1).unwrap();
        assert_eq!(given, 0, "stopped");
    }
}
