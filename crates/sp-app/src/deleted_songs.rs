//! What becomes of the file of a song deleted in the app. The song leaves the list at once; its file
//! goes to the Trash on the library writer's thread, after any save of it still on its way.
//!
//! The Trash may refuse it. The start reads every file in the Songs folder, so one left there would be
//! a song again, days later, with nobody told. The place of the file is therefore the one thing that
//! says whether a song is deleted, and nothing is ever erased:
//!
//! - **The Trash won't take it:** it goes in the library's [`FOLDER`], under the song's title. The song
//!   stays deleted, and the notice says where its file is.
//! - **It can't be moved there either** (the Songs folder or the file can't be changed): the song can't
//!   be deleted. It is in the list again at once, in the libraries it was in, and the notice says so.

use std::collections::HashSet;
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};
use std::time::Instant;

use sp_model::Uuid;

use crate::home::HomeState;
use crate::i18n::{quoted, tf, tn};

/// The library's folder for the files of songs deleted that the Trash wouldn't take.
pub(crate) const FOLDER: &str = "Deleted songs";

/// A song just deleted, whose file is to go.
#[derive(Clone, Debug)]
pub(crate) struct Deleted {
    /// Its place among the songs.
    pub(crate) at: usize,
    pub(crate) file: PathBuf,
    pub(crate) title: String,
    /// The libraries it was in.
    pub(crate) libraries: Vec<Uuid>,
    /// It had changes not handed to the writer yet.
    pub(crate) unsaved: bool,
}

/// One the Trash wouldn't take.
#[derive(Debug)]
pub(crate) struct Untrashed {
    song: Deleted,
    /// Its file is in [`FOLDER`]; else it is where it was.
    aside: bool,
}

/// Moves the files of songs deleted out of the library's Songs folder: to the Trash (`trash`), else into
/// the `library`'s [`FOLDER`]. Gives the songs the Trash wouldn't take. A file already gone is no
/// trouble. The log says why, by the file: a song's title is for the person.
pub(crate) fn put_away(
    songs: Vec<Deleted>,
    library: &Path,
    trash: impl Fn(&Path) -> Result<(), String>,
) -> Vec<Untrashed> {
    let gone = |file: &Path| std::fs::symlink_metadata(file).is_err_and(|e| e.kind() == ErrorKind::NotFound);
    let mut left = Vec::new();
    for song in songs {
        if gone(&song.file) {
            continue;
        }
        let Err(refused) = trash(&song.file) else { continue };
        let rights = rights(&song.file);
        let aside = set_aside(&song, library);
        let became = match &aside {
            Ok(()) => format!("it is in {FOLDER}"),
            Err(e) => format!("nor into {FOLDER} ({e}): the song stays"),
        };
        crate::applog::problem(
            "songs",
            &format!("a deleted song's file didn't go to the Trash ({refused}; {rights}); {became}"),
        );
        left.push(Untrashed { song, aside: aside.is_ok() });
    }
    left
}

/// Moves a song's file into the library's [`FOLDER`], named by the song's title, never over a file there.
fn set_aside(song: &Deleted, library: &Path) -> std::io::Result<()> {
    let folder = library.join(FOLDER);
    std::fs::create_dir_all(&folder)?;
    let name = crate::pack::safe_file_name(&song.title);
    let ending = song.file.extension().unwrap_or_default().to_string_lossy();
    let to = std::iter::once(folder.join(format!("{name}.{ending}")))
        .chain((2..10_000).map(|n| folder.join(format!("{name} {n}.{ending}"))))
        .find(|to| std::fs::symlink_metadata(to).is_err_and(|e| e.kind() == ErrorKind::NotFound))
        .ok_or_else(|| Error::other("no name is free there"))?;
    std::fs::rename(&song.file, to)
}

/// Whose a file and its folder are and what may be done with them, for the log: what tells a file the
/// app may not move from a Trash it may not use.
#[cfg(unix)]
fn rights(file: &Path) -> String {
    use std::os::unix::fs::MetadataExt;
    let of = |path: &Path| match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            #[cfg(target_os = "macos")]
            let flags = format!(" flags {:#x}", std::os::macos::fs::MetadataExt::st_flags(&meta));
            #[cfg(not(target_os = "macos"))]
            let flags = "";
            format!("user {} mode {:o}{flags}", meta.uid(), meta.mode() & 0o7777)
        }
        Err(e) => e.to_string(),
    };
    let folder = file.parent().map_or_else(String::new, of);
    format!("the file: {}, its folder: {folder}, the app: user {}", of(file), nix::unistd::getuid())
}

#[cfg(not(unix))]
fn rights(file: &Path) -> String {
    let read_only = std::fs::symlink_metadata(file).is_ok_and(|meta| meta.permissions().readonly());
    format!("read-only: {read_only}")
}

/// Puts songs whose files stayed where they were back into the list, and into the libraries they were in
/// that are still there.
fn back_in_the_list(state: &mut HomeState, songs: &[Deleted]) {
    let back: HashSet<usize> = songs.iter().map(|song| song.at).collect();
    state.removed_songs.retain(|at| !back.contains(at));
    for song in songs {
        let Some(key) = state.song_keys.get(song.at) else { continue };
        for library in state.libraries.iter_mut().filter(|library| song.libraries.contains(&library.id)) {
            if !library.has(key) {
                library.songs.push(key.clone());
                state.libraries_changed = true;
            }
        }
    }
}

/// What the notices say of songs deleted whose files are in [`FOLDER`] now: the one by its title, several
/// by how many. `None` for none.
fn aside_words(songs: &[Deleted]) -> Option<String> {
    match songs {
        [] => None,
        [one] => Some(tf(
            "notices.song.deleted_aside",
            "{title} is deleted. Its file couldn\u{2019}t go to the Trash, so it is in the library\u{2019}s \u{201c}Deleted songs\u{201d} folder.",
            &[("title", &quoted(&one.title))],
        )),
        many => Some(tn(
            "notices.song.deleted_aside_many",
            many.len() as u64,
            "{n} song is deleted. Its file couldn\u{2019}t go to the Trash, so it is in the library\u{2019}s \u{201c}Deleted songs\u{201d} folder.",
            "{n} songs are deleted. Their files couldn\u{2019}t go to the Trash, so they are in the library\u{2019}s \u{201c}Deleted songs\u{201d} folder.",
            &[],
        )),
    }
}

/// The same of songs that couldn't be deleted.
fn stay_words(songs: &[Deleted]) -> Option<String> {
    match songs {
        [] => None,
        [one] => Some(tf(
            "notices.song.not_deleted",
            "{title} couldn\u{2019}t be deleted: this computer doesn\u{2019}t let SoftPresenter move its file. It is in the library again; if it was in a playlist, add it there again.",
            &[("title", &quoted(&one.title))],
        )),
        many => Some(tn(
            "notices.song.not_deleted_many",
            many.len() as u64,
            "{n} song couldn\u{2019}t be deleted: this computer doesn\u{2019}t let SoftPresenter move its file. It is in the library again; if it was in a playlist, add it there again.",
            "{n} songs couldn\u{2019}t be deleted: this computer doesn\u{2019}t let SoftPresenter move their files. They are in the library again; those that were in a playlist, add there again.",
            &[],
        )),
    }
}

impl crate::App {
    /// The song at `at`, about to be deleted, if its file is one of the library's own (in `songs_folder`):
    /// one opened from elsewhere stays put.
    pub(crate) fn song_to_delete(&self, at: usize, songs_folder: &Path) -> Option<Deleted> {
        let file = self.sources.get(at)?.clone().filter(|file| file.starts_with(songs_folder))?;
        let title = self.show.presentations().get(at)?.title.clone();
        let state = self.running.as_ref().map(|running| &running.home_state);
        let libraries = state.and_then(|state| {
            let key = state.song_keys.get(at)?;
            Some(state.libraries.iter().filter(|library| library.has(key)).map(|library| library.id).collect())
        });
        Some(Deleted {
            at,
            file,
            title,
            libraries: libraries.unwrap_or_default(),
            unsaved: self.unsaved.contains(&at),
        })
    }

    /// Songs deleted whose files the Trash wouldn't take ([`put_away`]): it is said what became of them,
    /// and those whose files couldn't be moved at all are in the list again.
    pub(crate) fn deleted_songs_left(&mut self, left: Vec<Untrashed>) {
        let Some(running) = self.running.as_mut() else { return };
        let (aside, stay): (Vec<_>, Vec<_>) = left.into_iter().partition(|one| one.aside);
        let songs = |all: Vec<Untrashed>| all.into_iter().map(|one| one.song).collect::<Vec<Deleted>>();
        let (aside, stay) = (songs(aside), songs(stay));
        let state = &mut running.home_state;
        back_in_the_list(state, &stay);
        if let Some(said) = aside_words(&aside) {
            state.notices.warning(said);
        }
        if let Some(said) = stay_words(&stay) {
            // Quitting, there is no window left to say it in: the next start does.
            if self.quitting.is_some() {
                crate::whole_file::say(said.clone());
            }
            let logged = format!("{} deleted songs stay: their files can't be moved", stay.len());
            state.notices.trouble_logged_as(said, &logged);
        }
        running.home_window.request_redraw();
        for song in stay.iter().filter(|song| song.unsaved) {
            self.unsaved.push(song.at);
            self.unsaved_since.get_or_insert_with(Instant::now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::libraries::Library;

    fn refuses(_: &Path) -> Result<(), String> {
        Err("no Trash here".to_owned())
    }

    fn deleted(folder: &Path, at: usize, title: &str) -> Deleted {
        let songs = folder.join("Songs");
        std::fs::create_dir_all(&songs).unwrap();
        let file = songs.join(format!("{}.sppres", Uuid::new_v4()));
        std::fs::write(&file, format!("song {at}")).unwrap();
        Deleted { at, file, title: title.to_owned(), libraries: Vec::new(), unsaved: false }
    }

    fn folder(name: &str) -> PathBuf {
        let folder = crate::test_folder::folder().join(format!("sp-deleted-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Two of one title have a file each in the folder, and a title no file could have (or one that names
    /// another folder) is made into one that can be. What the Trash took is none of them.
    #[test]
    fn files_the_trash_refuses_are_kept_by_title_and_none_goes_over_another() {
        let library = folder("aside");
        let titles = ["Harbour", "Harbour", "../Dawn: road?", "Taken"];
        let songs: Vec<Deleted> = titles.iter().enumerate().map(|(at, title)| deleted(&library, at, title)).collect();
        let files: Vec<PathBuf> = songs.iter().map(|song| song.file.clone()).collect();
        let taken = files[3].clone();
        let trash = |file: &Path| {
            if file == taken { std::fs::remove_file(file).map_err(|e| e.to_string()) } else { refuses(file) }
        };
        let left = put_away(songs, &library, trash);
        let became: Vec<(usize, bool)> = left.iter().map(|one| (one.song.at, one.aside)).collect();
        assert_eq!(became, [(0, true), (1, true), (2, true)]);
        assert!(files.iter().all(|file| !file.exists()), "none is a song of the library any more");
        let kept = library.join("Removed/Deleted songs");
        let read = |name: &str| std::fs::read_to_string(kept.join(name)).unwrap_or_default();
        assert_eq!([read("Harbour.sppres"), read("Harbour 2.sppres")], ["song 0", "song 1"]);
        assert_eq!(std::fs::read_dir(&kept).unwrap().count(), 3, "all in the folder itself");
        let _ = std::fs::remove_dir_all(&library);
    }

    /// A file stands in the folder's place: the song's file stays where it was, whole. One gone already
    /// is no trouble.
    #[test]
    fn a_file_that_cant_be_moved_stays_and_one_already_gone_is_no_trouble() {
        let library = folder("stays");
        std::fs::write(library.join("Removed"), "in the way").unwrap();
        let songs = vec![deleted(&library, 4, "Harbour"), deleted(&library, 5, "Dawn")];
        let file = songs[0].file.clone();
        std::fs::remove_file(&songs[1].file).unwrap();
        let left = put_away(songs, &library, refuses);
        assert_eq!(left.iter().map(|one| (one.song.at, one.aside)).collect::<Vec<_>>(), [(4, false)]);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "song 4");
        let _ = std::fs::remove_dir_all(&library);
    }

    /// The Songs folder isn't there (its drive or share is away): nobody can say the file is gone, and the
    /// song would be back with the folder. It stays, and that is said.
    #[test]
    fn a_song_whose_folder_is_away_stays() {
        let library = folder("away");
        let song = deleted(&library, 3, "Harbour");
        std::fs::rename(library.join("Songs"), library.join("Songs away")).unwrap();
        let left = put_away(vec![song], &library, refuses);
        assert_eq!(left.iter().map(|one| (one.song.at, one.aside)).collect::<Vec<_>>(), [(3, false)]);
        assert!(!library.join("Songs").exists(), "nothing is made in its place");
        // Nor with the whole library away: no library is made where it was.
        let gone = library.join("Drive");
        let mut song = deleted(&library, 4, "Dawn");
        song.file = gone.join("Songs/a.sppres");
        let left = put_away(vec![song], &gone, refuses);
        assert!(left.len() == 1 && !left[0].aside && !gone.exists());
        let _ = std::fs::remove_dir_all(&library);
    }

    /// A title longer than a file's name may be (counted in bytes: three for each of these letters): the
    /// file keeps its own name. One that begins with dots isn't hidden there.
    #[test]
    fn a_title_too_long_for_a_file_leaves_it_its_own_name() {
        let library = folder("long");
        let songs = vec![deleted(&library, 0, &"光".repeat(130)), deleted(&library, 1, "...And So It Is")];
        let own = songs[0].file.file_name().unwrap().to_owned();
        let left = put_away(songs, &library, refuses);
        assert!(left.len() == 2 && left.iter().all(|one| one.aside), "{left:?}");
        let kept = library.join("Removed/Deleted songs");
        assert_eq!(std::fs::read_to_string(kept.join(own)).unwrap(), "song 0");
        assert_eq!(std::fs::read_to_string(kept.join("And So It Is.sppres")).unwrap(), "song 1");
        let _ = std::fs::remove_dir_all(&library);
    }

    /// A song that can't be deleted is back in the list and in the libraries it was in, once, and the
    /// others deleted stay so.
    #[test]
    fn a_song_that_stays_is_back_in_its_libraries() {
        let mut state = HomeState { song_keys: vec!["a".to_owned(), "b".to_owned()], ..HomeState::default() };
        state.libraries = ["Hymns", "Choir"].map(|name| Library::new(name.to_owned())).into();
        let hymns = state.libraries[0].id;
        state.removed_songs = vec![0, 1];
        state.libraries_changed = false;
        let song = Deleted {
            at: 1,
            file: PathBuf::from("/l/Songs/b.sppres"),
            title: "Harbour".to_owned(),
            libraries: vec![hymns],
            unsaved: false,
        };
        back_in_the_list(&mut state, &[song.clone(), song]);
        assert_eq!(state.removed_songs, [0]);
        assert_eq!(state.libraries[0].songs, ["b"]);
        assert!(state.libraries[1].songs.is_empty() && state.libraries_changed);
    }

    /// What is said names the song, or counts them, and never a file.
    #[test]
    fn what_is_said_names_the_song_and_never_its_file() {
        let library = folder("said");
        let songs = vec![deleted(&library, 0, "Harbour"), deleted(&library, 1, "Dawn")];
        let number = songs[0].file.file_stem().unwrap().to_string_lossy().into_owned();
        for words in [aside_words, stay_words] {
            assert_eq!(words(&[]), None);
            let one = words(&songs[..1]).unwrap();
            assert!(one.contains("Harbour") && !one.contains(&number), "{one}");
            assert!(words(&songs).unwrap().starts_with("2 songs "));
        }
        let _ = std::fs::remove_dir_all(&library);
    }
}
