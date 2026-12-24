//! A SoftProjector schedule (`.spsc`): a service with its songs, in one database
//! (`sp_model::read_service_database` reads it). The file is opened for reading only. What it has is
//! handed on once all of it is read and the file is seen not to have changed meanwhile, so half of a
//! service being saved is never brought in as if it were all.

use std::path::Path;

use sp_model::carried::Carried;

use super::marked_song::head_of;
use super::song_pair::{has_changes_waiting, look};
use super::{Refused, Why, file_name, has_extension, title_from_name, unreadable};

/// True for a `.spsc` file that is a database.
pub fn is_one(path: &Path) -> bool {
    has_extension(path, "spsc")
        && std::fs::metadata(path).is_ok_and(|meta| meta.is_file())
        && head_of(path, 16).is_some_and(|head| sp_model::sqlite_read::is_database(head.as_bytes()))
}

/// The service's songs, each once, then the service as a playlist, handed to `each`, until `until`
/// says to stop.
pub fn read_each(path: &Path, until: &dyn Fn() -> bool, each: &mut dyn FnMut(Carried)) -> Result<(), Refused> {
    let name = file_name(path);
    let read = read_unchanged(path, until, &|| {});
    let all = read.map_err(|why| Refused { said: unreadable(&name, &why.words()), why })?;
    for thing in all {
        if until() {
            break;
        }
        each(thing);
    }
    Ok(())
}

/// All of it as it is at one moment. `between`: called when it is read (tests change the file there).
fn read_unchanged(path: &Path, until: &dyn Fn() -> bool, between: &dyn Fn()) -> Result<Vec<Carried>, Why> {
    // (Opening a pipe would wait for ever.)
    if !std::fs::metadata(path).map_err(|error| Why::System(error.to_string()))?.is_file() {
        return Err(Why::NoSongs);
    }
    if has_changes_waiting(path) {
        return Err(Why::OpenElsewhere);
    }
    let before = look(path)?;
    let file = std::fs::File::open(path).map_err(|error| Why::System(error.to_string()))?;
    let mut all = Vec::new();
    let read = sp_model::read_service_database(file, &title_from_name(path), until, &mut |mut thing| {
        if let Carried::Song(song) = &mut thing
            && let Ok(song) = &mut song.song
        {
            song.name_chorus_after(&crate::home::chorus_after_name());
        }
        all.push(thing);
    });
    between();
    // (A file that changed may look damaged.)
    if look(path)? != before || has_changes_waiting(path) {
        return Err(Why::OpenElsewhere);
    }
    read.map_err(Why::Reader)?;
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::find_songs::tests::Tree;
    use sp_model::Reason;
    use sp_model::service_database_example::service;

    #[test]
    fn a_schedule_is_told_by_its_ending_and_what_it_holds_and_only_read() {
        let tree = Tree::new("service-database");
        let path = tree.write("Sunday.spsc", &service());
        assert!(is_one(&path));
        let mut all = Vec::new();
        read_each(&path, &|| false, &mut |thing| all.push(thing)).unwrap();
        let [Carried::Song(_), Carried::Song(_), Carried::Playlist(playlist), Carried::Left(_), ..] = all.as_slice()
        else {
            panic!("{all:?}")
        };
        assert_eq!((playlist.name.as_str(), playlist.items.len()), ("Sunday", 9));
        assert_eq!(std::fs::read(&path).unwrap(), service());
        assert_eq!(std::fs::read_dir(&tree.0).unwrap().count(), 1, "nothing left beside it");
        assert_eq!(read_each(&tree.0, &|| false, &mut |_| {}).unwrap_err().why, Why::NoSongs, "a folder");
        let mut given = 0;
        read_each(&path, &|| true, &mut |_| given += 1).unwrap();
        assert_eq!(given, 0, "stopped");
        assert!(!is_one(&tree.write("Sunday.db", &service())) && !is_one(&tree.write("Text.spsc", b"Sunday")));
        let cut = tree.write("Cut.spsc", &service()[..200]);
        assert!(matches!(read_each(&cut, &|| false, &mut |_| {}).unwrap_err().why, Why::Reader(_)));
        let text = tree.0.join("Text.spsc");
        let refused = read_each(&text, &|| false, &mut |_| {}).unwrap_err();
        assert_eq!(refused.why, Why::Reader(Reason::NotDatabase));
    }

    #[test]
    fn a_schedule_being_saved_is_not_read() {
        let tree = Tree::new("service-database-open");
        let path = tree.write("Sunday.spsc", &service());
        let changed = read_unchanged(&path, &|| false, &|| {
            tree.write("Sunday.spsc", b"cut");
        });
        assert_eq!(changed.unwrap_err(), Why::OpenElsewhere);
        let path = tree.write("Sunday.spsc", &service());
        tree.write("Sunday.spsc-wal", b"more");
        assert_eq!(read_each(&path, &|| false, &mut |_| {}).unwrap_err().why, Why::OpenElsewhere);
    }
}
