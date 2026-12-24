//! A service in one file as JSON, with the songs it shows (`sp_model::read_json_project` reads
//! it): telling such a file from any other, and reading it. The files end in `.project` or
//! `.shows`, or in `.json`; zipped, a `.zip` is read too, but isn't known for one by its first
//! bytes. The file is opened for reading only and read whole at once.

use std::path::Path;

use sp_model::carried::Carried;

use super::marked_song::{head_of, read_whole};
use super::{Refused, Why, file_name, has_extension, openlyrics, title_from_name, unreadable};

/// How much of a file is read to tell what it is.
const FIRST_READ: u64 = 64 * 1024;
/// The largest file read. Zipped, it may have its pictures and videos in it.
const LARGEST: u64 = 512 * 1024 * 1024;

/// True for a `.project` or `.shows` file that is JSON or a zip, and for a `.json` file that begins
/// as such a service.
pub fn is_one(path: &Path) -> bool {
    let by_name = has_extension(path, "project") || has_extension(path, "shows");
    if !by_name && !has_extension(path, "json") {
        return false;
    }
    if !std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() <= LARGEST) {
        return false;
    }
    head_of(path, FIRST_READ).is_some_and(|head| {
        if by_name {
            head.starts_with("PK\u{3}\u{4}") || head.trim_start().starts_with('{')
        } else {
            sp_model::begins_as_json_project(&head)
        }
    })
}

/// The songs in the file, handed to `each` one by one, then the service as a playlist, until
/// `until` says to stop.
pub fn read_each(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    let name = file_name(path);
    let refused = |why: Why| Refused { said: unreadable(&name, &why.words()), why };
    let Some(bytes) = read_whole(path, LARGEST, until).map_err(refused)? else { return Ok(()) };
    sp_model::read_json_project(&bytes, &title_from_name(path), &openlyrics::part_name, until, each)
        .map_err(|reason| refused(Why::Reader(reason)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find_songs::tests::Tree;
    use sp_model::Reason;

    const SERVICE: &str = r#"{ "project": { "shows": [{ "id": "a", "name": "Harbour" }] },
        "shows": { "a": { "slides": { "b": { "items": [{ "lines": [{ "text": [{ "value": "Boats" }] }] }] } } } } }"#;

    fn read(path: &Path) -> Result<Vec<Carried>, Refused> {
        let mut all = Vec::new();
        read_each(path, &|| false, &mut |thing| all.push(thing))?;
        Ok(all)
    }

    #[test]
    fn a_service_is_told_by_its_ending_and_what_it_holds() {
        let tree = Tree::new("json-project");
        for name in ["Sunday.project", "Sunday.shows", "Sunday.json"] {
            let path = tree.write(name, SERVICE.as_bytes());
            assert!(is_one(&path) && !crate::load::json_show::is_one(&path), "{name}");
            let all = read(&path).unwrap();
            let [Carried::Song(song), Carried::Playlist(playlist)] = all.as_slice() else { panic!("{all:?}") };
            assert_eq!((song.title.as_str(), playlist.name.as_str()), ("Harbour", "Sunday"));
            assert_eq!(std::fs::read(&path).unwrap(), SERVICE.as_bytes(), "only read");
        }
        assert!(is_one(&tree.write("Zipped.project", b"PK\x03\x04\xff\xfe")));
        for (name, text) in [("Sunday.txt", SERVICE), ("Other.json", "{ \"shows\": 1 }"), ("Other.project", "<?xml")] {
            assert!(!is_one(&tree.write(name, text.as_bytes())), "{name}");
        }
        let other = tree.write("Other.project", b"{ \"shows\": {} }");
        assert_eq!(read(&other).unwrap_err().why, Why::Reader(Reason::DocumentDamaged));
    }
}
