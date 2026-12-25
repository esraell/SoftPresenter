//! What becomes of the file of a song deleted in the app. The song leaves the list at once; its file
//! goes on the library writer's thread, after any save of it still on its way.
//!
//! The start reads every file in the Songs folder, so one left there would be a song again, days later,
//! with nobody told. The place of the file is therefore the one thing that says whether a song is deleted,
//! and nothing is ever erased:
//!
//! - **The Trash won't take it:** it is kept in the library, under the song's title (`put_away.rs`). The
//!   song stays deleted, and the notice says where its file is.
//! - **It can't be moved there either** (the Songs folder or the file can't be changed, or its drive is
//!   away): the song can't be deleted. It is in the list again at once, in the libraries it was in, and
//!   the notice says so.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Instant;

use sp_model::Uuid;

use crate::home::HomeState;
use crate::i18n::{quoted, tf, tn};
use crate::outside::{Now, Waiting};
use crate::put_away::{Kind, Went};

/// A song just deleted, whose file is to go.
#[derive(Clone, Debug)]
pub(crate) struct Deleted {
    /// Its place among the songs.
    pub(crate) at: usize,
    pub(crate) file: PathBuf,
    pub(crate) title: String,
    /// The libraries it was in.
    pub(crate) libraries: Vec<Uuid>,
    /// It had changes that may not be in its file yet.
    pub(crate) unsaved: bool,
}

/// One the Trash wouldn't take.
#[derive(Debug)]
pub(crate) struct Untrashed {
    song: Deleted,
    /// Its file is kept elsewhere in the library; else it is where it was.
    aside: bool,
}

/// Moves the files of songs deleted out of the library's Songs folder (`put_away.rs`). Gives the songs the
/// Trash (`trash`) wouldn't take. The log says why, by the file: a song's title is for the person.
pub(crate) fn put_away(
    songs: Vec<Deleted>,
    library: &Path,
    mut trash: impl FnMut(&Path) -> Result<(), String>,
) -> Vec<Untrashed> {
    let mut left = Vec::new();
    for song in songs {
        let went = crate::put_away::put_away(&song.file, Kind::Song, Some(&song.title), library, &mut trash);
        let (aside, why) = match went {
            Ok(Went::ToTrash | Went::Gone) => continue,
            Ok(Went::Aside(why)) => (true, why),
            Err(stays) => (false, stays.why),
        };
        let became = if aside { "is kept in the library" } else { "stays, and so does the song" };
        crate::applog::problem("songs", &format!("a deleted song's file {became}, not in the Trash: {why}"));
        left.push(Untrashed { song, aside });
    }
    left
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

/// What the notices say of songs deleted (`titles`) whose files the library keeps now: the one by its
/// title, several by how many. `None` for none.
fn aside_words(titles: &[String]) -> Option<String> {
    match titles {
        [] => None,
        [one] => Some(tf(
            "notices.song.deleted_aside",
            "{title} is deleted. Its file couldn\u{2019}t go to the Trash, so it is in the library\u{2019}s \u{201c}Removed\u{201d} folder.",
            &[("title", &quoted(one))],
        )),
        many => Some(tn(
            "notices.song.deleted_aside_many",
            many.len() as u64,
            "{n} song is deleted. Its file couldn\u{2019}t go to the Trash, so it is in the library\u{2019}s \u{201c}Removed\u{201d} folder.",
            "{n} songs are deleted. Their files couldn\u{2019}t go to the Trash, so they are in the library\u{2019}s \u{201c}Removed\u{201d} folder.",
            &[],
        )),
    }
}

/// The same of songs that couldn't be deleted.
fn stay_words(titles: &[String]) -> Option<String> {
    match titles {
        [] => None,
        [one] => Some(tf(
            "notices.song.not_deleted",
            "{title} couldn\u{2019}t be deleted: SoftPresenter couldn\u{2019}t move its file. It is in the library again; if it was in a playlist, add it there again.",
            &[("title", &quoted(one))],
        )),
        many => Some(tn(
            "notices.song.not_deleted_many",
            many.len() as u64,
            "{n} song couldn\u{2019}t be deleted: SoftPresenter couldn\u{2019}t move its file. It is in the library again; if it was in a playlist, add it there again.",
            "{n} songs couldn\u{2019}t be deleted: SoftPresenter couldn\u{2019}t move their files. They are in the library again. If any were in a playlist, add them there again.",
            &[],
        )),
    }
}

impl crate::App {
    /// Hands over the save of songs about to be deleted that have changes not saved yet, so their files go
    /// with the last words typed: the writer takes a file away only after its saves. Never over a file
    /// changed outside the app: that one goes as it is.
    pub(crate) fn save_before_delete(&mut self, gone: &[usize]) {
        for &at in gone {
            let Some(file) = self.song_file(at) else { continue };
            let changed = self.unsaved.contains(&at) || self.retries.waits(&file);
            if changed && !self.held_songs.contains(&at) && self.stamps.check(&file) == Now::Same {
                self.unsaved.retain(|have| *have != at);
                self.save_song_file(at, None, false);
            }
        }
    }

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
        // A save on its way counts too: one that fails while the song is out isn't tried again.
        let unsaved = self.holds_changes(at, &file) || self.stamps.is_writing(&file);
        Some(Deleted { at, file, title, libraries: libraries.unwrap_or_default(), unsaved })
    }

    /// Songs deleted whose files the Trash wouldn't take ([`put_away`]): it is said what became of them,
    /// and those whose files couldn't be moved at all are in the list again.
    pub(crate) fn deleted_songs_left(&mut self, left: Vec<Untrashed>) {
        let (aside, stay): (Vec<_>, Vec<_>) = left.into_iter().partition(|one| one.aside);
        let titles = |all: &[Untrashed]| all.iter().map(|one| one.song.title.clone()).collect::<Vec<String>>();
        let (aside, titles_back) = (titles(&aside), titles(&stay));
        let stay: Vec<Deleted> = stay.into_iter().map(|one| one.song).collect();
        self.with_state(|state| back_in_the_list(state, &stay));
        let logged = format!("{} deleted songs' files are kept in the library, not in the Trash", aside.len());
        self.say_kept(aside_words(&aside), &logged);
        self.say_songs_stay(&titles_back);
        for song in &stay {
            // Its file changed outside the app before: asked about again, the changes still held.
            if self.held_songs.contains(&song.at) {
                self.wait_on(Waiting::Song(song.at));
            } else if song.unsaved {
                self.unsaved.push(song.at);
                self.unsaved_since.get_or_insert_with(Instant::now);
            }
        }
    }

    /// Says that songs (`titles`) couldn't be taken out: their files are where they were.
    pub(crate) fn say_songs_stay(&mut self, titles: &[String]) {
        let Some(said) = stay_words(titles) else { return };
        self.say_at_next_start_too(&said);
        let logged = format!("{} deleted songs stay: their files can't be moved", titles.len());
        self.with_state(|state| state.notices.trouble_logged_as(said, &logged));
    }

    /// Says that something taken out is kept in the library, as the Trash wouldn't take it; the log says
    /// `logged`.
    pub(crate) fn say_kept(&mut self, said: Option<String>, logged: &str) {
        let Some(said) = said else { return };
        self.say_at_next_start_too(&said);
        self.with_state(|state| state.notices.warning_logged_as(said, logged));
    }

    /// Quitting, there is no window left to say it in: the next start does.
    fn say_at_next_start_too(&self, said: &str) {
        if self.quitting.is_some() {
            crate::whole_file::say(said.to_owned());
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
        let titles: Vec<String> = songs.into_iter().map(|song| song.title).collect();
        for words in [aside_words, stay_words] {
            assert_eq!(words(&[]), None);
            let one = words(&titles[..1]).unwrap();
            assert!(one.contains("Harbour") && !one.contains(&number), "{one}");
            assert!(words(&titles).unwrap().starts_with("2 songs "));
        }
        let _ = std::fs::remove_dir_all(&library);
    }
}
