//! A service in one file as JSON, with the songs it shows (`sp_model::read_json_project` reads
//! it): telling such a file from any other, and reading it. The files end in `.project` or
//! `.shows`, or in `.json`; zipped, one can end in `.zip`, and is told by
//! what is in it. The file is opened for reading only and read whole at once.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use sp_model::Reason;
use sp_model::carried::Carried;

use super::marked_song::{head_of, read_whole};
use super::{Refused, Why, file_name, has_extension, openlyrics, title_from_name, unreadable};

/// How much of a file is read to tell what it is.
const FIRST_READ: u64 = 64 * 1024;
/// The largest file read. Zipped, it may have its pictures and videos in it.
const LARGEST: u64 = 512 * 1024 * 1024;

/// The most bytes read of a zip to list what is in it: the list of ten thousand files is about one
/// megabyte, and one of millions, made to fill the memory, isn't read.
const LIST: u64 = 8 * 1024 * 1024;

/// A file read only so far.
struct Short<R> {
    from: R,
    left: u64,
}

impl<R: Read> Read for Short<R> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 && !into.is_empty() {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        let most = usize::try_from(self.left).unwrap_or(usize::MAX).min(into.len());
        let read = self.from.read(&mut into[..most])?;
        self.left -= read as u64;
        Ok(read)
    }
}

impl<R: Seek> Seek for Short<R> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.from.seek(to)
    }
}

/// A zip whose list of files isn't longer than any; `None` for any other.
fn listed<R: Read + Seek>(from: R) -> Option<zip::ZipArchive<Short<R>>> {
    zip::ZipArchive::new(Short { from, left: LIST }).ok()
}

/// Whether a `.zip` has such a service in it: its `data.json` begins as one.
fn is_zipped(path: &Path) -> bool {
    if !std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() <= LARGEST) {
        return false;
    }
    let head = || {
        let mut zip = listed(std::io::BufReader::new(std::fs::File::open(path).ok()?))?;
        let mut head = Vec::new();
        zip.by_name("data.json").ok()?.take(FIRST_READ).read_to_end(&mut head).ok()?;
        Some(sp_model::decode_unicode(&head))
    };
    head().is_some_and(|head| sp_model::begins_as_json_project(&head))
}

/// True for a `.project` or `.shows` file that is JSON or a zip, and for a `.json` file that begins
/// as such a service, or a `.zip` with one in it.
pub fn is_one(path: &Path) -> bool {
    if has_extension(path, "zip") {
        return is_zipped(path);
    }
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
    if sp_model::bounded_zip::is_zip(&bytes) && listed(std::io::Cursor::new(&bytes)).is_none() {
        return Err(refused(Why::Reader(Reason::DocumentDamaged)));
    }
    sp_model::read_json_project(&bytes, &title_from_name(path), &openlyrics::part_name, until, each)
        .map_err(|reason| refused(Why::Reader(reason)))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;
    use crate::find_songs::tests::Tree;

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
        let zipped = |name: &str, inside: &str| {
            let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(inside.as_bytes()).unwrap();
            zip.finish().unwrap().into_inner()
        };
        let zip = tree.write("Sunday.zip", &zipped("data.json", SERVICE));
        assert!(is_one(&zip));
        assert_eq!(read(&zip).unwrap().len(), 2);
        assert!(!is_one(&tree.write("Songs.zip", &zipped("songs.txt", SERVICE))));
        assert!(!is_one(&tree.write("Other.zip", &zipped("data.json", "{}"))));
        for (name, text) in [("Sunday.txt", SERVICE), ("Other.json", "{ \"shows\": 1 }"), ("Other.project", "<?xml")] {
            assert!(!is_one(&tree.write(name, text.as_bytes())), "{name}");
        }
        let other = tree.write("Other.project", b"{ \"shows\": {} }");
        assert_eq!(read(&other).unwrap_err().why, Why::Reader(Reason::DocumentDamaged));
    }

    #[test]
    fn a_zip_that_lists_more_than_any_is_not_listed() {
        // Names of 60,000 letters, each written twice in the file: once in its list.
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for at in 0..150 {
            let name = format!("{at}{}", "a".repeat(60_000));
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        }
        zip.start_file("data.json", zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(SERVICE.as_bytes()).unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let tree = Tree::new("json-project-list");
        assert!(!is_one(&tree.write("Long.zip", &bytes)));
        let refused = read(&tree.write("Long.project", &bytes)).unwrap_err();
        assert_eq!(refused.why, Why::Reader(Reason::DocumentDamaged));
    }
}
