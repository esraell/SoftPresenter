use super::*;
use crate::load::SONG_EXTENSION;
use crate::load::tests::load_library;
use sp_model::{Presentation, parse_song_text, to_json};

const SONGS: usize = FEWEST + 44;

/// A library of its own with its copy beside it, removed when dropped.
struct Library(PathBuf);

impl Library {
    /// With this many songs, and the copy written as the first start leaves it.
    fn new(name: &str) -> Library {
        let library = Library::uncopied(name);
        assert_eq!(library.start(), 0, "no copy yet");
        library.assert_all_packed();
        library
    }

    fn uncopied(name: &str) -> Library {
        let dir = crate::test_folder::folder().join(format!("sp-song-pack-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Songs")).unwrap();
        let library = Library(dir);
        for n in 0..SONGS {
            library.save(n, "in the morning");
        }
        library
    }

    fn songs(&self) -> PathBuf {
        self.0.join("Songs")
    }

    fn place(&self) -> PathBuf {
        self.0.join("songs-at-start.cache")
    }

    fn file(&self, n: usize) -> PathBuf {
        self.songs().join(format!("song {n:04}.{SONG_EXTENSION}"))
    }

    /// Writes song `n` with these words.
    fn save(&self, n: usize, words: &str) {
        std::fs::write(self.file(n), to_json(&song(n, words))).unwrap();
    }

    /// Starts on the library, and checks that what it reads is, to the byte, what opening every
    /// file reads. The next copy is written as if a minute had gone by. How many songs came from
    /// the copy.
    fn start(&self) -> usize {
        let (packed, next) = self.start_only();
        if let Some(next) = next {
            next.write(later()).unwrap();
        }
        packed
    }

    fn start_only(&self) -> (usize, Option<Next>) {
        let listed = listing(&self.songs()).unwrap();
        let pack = Pack::read(&self.place(), &folder_key(&self.songs())).ok();
        let packed = listed.iter().filter(|file| read_one(file, pack.as_ref()).is_ok_and(|read| read.packed)).count();
        let start = SongFiles::at(&self.songs(), Some(&self.place())).songs();
        let paths: Vec<PathBuf> = listed.into_iter().map(|file| file.path).collect();
        let (songs, unreadable) = load_library(&paths);
        let told = |songs: &[Loaded]| -> Vec<_> {
            songs.iter().map(|s| (s.path.clone(), to_json(&s.song), s.repaired_lyrics)).collect()
        };
        let (got, wanted) = (told(&start.songs), told(&songs));
        for (got, wanted) in got.iter().zip(&wanted) {
            assert!(got == wanted, "{}: not as its file is", wanted.0.display());
        }
        assert_eq!(got.len(), wanted.len());
        for (got, wanted) in start.songs.iter().zip(&songs) {
            assert!(crate::outside::same(got.stamp, wanted.stamp), "{}: another stamp", wanted.path.display());
        }
        assert_eq!(start.unreadable, unreadable);
        (packed, start.next)
    }

    fn assert_all_packed(&self) {
        let (packed, next) = self.start_only();
        assert_eq!((packed, next.is_none()), (SONGS, true), "every song from the copy, and nothing to write");
    }

    fn copy_has(&self, words: &str) -> bool {
        let copy = std::fs::read(self.place()).unwrap_or_default();
        copy.windows(words.len()).any(|part| part == words.as_bytes())
    }
}

/// The song files of a folder, each asked for its look.
fn listing(songs: &Path) -> io::Result<Vec<Listed>> {
    let (mut files, failed) = song_files(songs);
    failed.map_or(Ok(()), Err)?;
    ask_looks(songs, &mut files)?;
    Ok(files)
}

impl Drop for Library {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn song(n: usize, words: &str) -> Presentation {
    let mut song =
        parse_song_text(&format!("Song {n:04}"), &format!("[Verse 1]\nField {n:04} {words}\n--\nПоле {n:04}"));
    song.id = sp_model::Uuid::from_u128(n as u128 + 1);
    song
}

fn later() -> SystemTime {
    SystemTime::now() + Duration::from_secs(60)
}

fn modified(path: &Path) -> SystemTime {
    std::fs::metadata(path).unwrap().modified().unwrap()
}

fn set_modified(path: &Path, to: SystemTime) {
    File::options().write(true).open(path).unwrap().set_modified(to).unwrap();
}

#[test]
fn a_song_whose_file_changed_is_read_from_its_file() {
    let library = Library::new("changed");
    // Longer words; words of the same length; the same with the written time put back, as some
    // editors and sync programs do; and another file of the same size and time moved into place,
    // as a restored backup is.
    library.save(1, "in the long evening");
    library.save(2, "in the evening");
    let then = modified(&library.file(3));
    library.save(3, "in the evening");
    set_modified(&library.file(3), then);
    let then = modified(&library.file(4));
    let restored = library.0.join("restored");
    std::fs::write(&restored, to_json(&song(4, "in the evening"))).unwrap();
    set_modified(&restored, then);
    std::fs::rename(&restored, library.file(4)).unwrap();
    let size = |n: usize| std::fs::metadata(library.file(n)).unwrap().len();
    assert_eq!((size(2), size(3), size(4)), (size(0), size(0), size(0)), "the same length");

    assert_eq!(library.start(), SONGS - 4);
    library.assert_all_packed();
    assert!(library.copy_has("Field 0003 in the evening") && !library.copy_has("Field 0003 in the morning"));
}

#[test]
fn a_song_added_or_deleted_is_so_at_the_next_start_and_a_deleted_ones_words_leave_the_copy() {
    let library = Library::new("deleted");
    assert!(library.copy_has("Field 0007"));
    std::fs::remove_file(library.file(7)).unwrap();
    library.save(SONGS, "in the morning");
    assert_eq!(library.start(), SONGS - 1);
    assert!(!library.copy_has("Field 0007"));
    library.assert_all_packed();
    // One only deleted.
    std::fs::remove_file(library.file(8)).unwrap();
    assert_eq!(library.start(), SONGS - 1);
    assert!(!library.copy_has("Field 0008"));
}

/// A file that can't be read is told of at every start, never copied, and alone doesn't have the
/// copy written again.
#[test]
fn a_file_that_cant_be_read_is_told_at_every_start() {
    let library = Library::new("unreadable");
    std::fs::write(library.file(5), "{ not a song").unwrap();
    assert_eq!(library.start(), SONGS - 1);
    let written = modified(&library.place());
    let (packed, next) = library.start_only();
    assert_eq!((packed, next.unwrap().write(later()).unwrap()), (SONGS - 1, None));
    assert_eq!(modified(&library.place()), written);
}

#[test]
fn a_damaged_copy_never_changes_or_loses_a_song() {
    let library = Library::new("damaged");
    let good = std::fs::read(library.place()).unwrap();
    let texts: u64 = (0..SONGS).map(|n| std::fs::metadata(library.file(n)).unwrap().len()).sum();
    let list_ends = good.len() - texts as usize;
    let with = |copy: &[u8]| {
        std::fs::write(library.place(), copy).unwrap();
        library.start_only().0
    };
    // Cut short, at the seams and between them; longer; empty.
    let cuts =
        [0, 1, 23, 24, 31, 32, 63, 64, 65, list_ends - 1, list_ends, list_ends + 1, good.len() / 2, good.len() - 1];
    for cut in cuts {
        assert_eq!(with(&good[..cut]), 0, "cut short at {cut}");
    }
    assert_eq!(with(&[&good[..], b"more"].concat()), 0);
    // A bit changed: in the first bytes and the list the whole copy is refused; in a text, that
    // song alone is read from its file.
    let steps = (0..list_ends)
        .step_by(list_ends / 40)
        .chain((0..64).step_by(5))
        .chain((list_ends..good.len()).step_by(texts as usize / 40));
    for at in steps {
        let mut bad = good.clone();
        bad[at] ^= 1;
        assert_eq!(with(&bad), if at < list_ends { 0 } else { SONGS - 1 }, "a bit changed at {at} of {list_ends}");
    }
    assert_eq!(with(&good), SONGS);
    // And the start after a damaged one leaves a good one.
    std::fs::write(library.place(), &good[..good.len() / 2]).unwrap();
    assert_eq!(library.start(), 0);
    library.assert_all_packed();
}

/// Another version's copy, whole and with its own checksums right.
#[test]
fn a_copy_from_another_version_is_not_used() {
    let library = Library::new("version");
    let mut copy = std::fs::read(library.place()).unwrap();
    let digit = MAGIC.iter().position(|byte| *byte == b'1').unwrap();
    copy[digit] = b'2';
    std::fs::write(library.place(), copy).unwrap();
    assert_eq!(library.start_only().0, 0);
}

/// The copy made of a library, given to another whose files would look the same to it.
#[test]
fn a_copy_of_another_library_is_not_used() {
    let library = Library::new("this-one");
    let copy = std::fs::read(library.place()).unwrap();
    assert!(Pack::of(copy.clone(), &folder_key(&library.songs())).is_ok());
    let other = library.0.join("Other");
    std::fs::create_dir_all(&other).unwrap();
    assert_eq!(Pack::of(copy, &folder_key(&other)).err(), Some("it is of another folder"));
}

/// Files changed while the start reads them, or just before the copy is written, don't join it.
#[test]
fn a_file_changed_as_the_copy_is_made_does_not_join_it() {
    let library = Library::uncopied("racing");
    let (_, next) = library.start_only();
    // Between the reading and the writing.
    library.save(9, "in the evening");
    let deleted = std::fs::read(library.file(8)).unwrap();
    std::fs::remove_file(library.file(8)).unwrap();
    next.unwrap().write(later()).unwrap();
    assert!(!library.copy_has("Field 0008") && !library.copy_has("Field 0009"));
    assert_eq!(library.start(), SONGS - 2);
    std::fs::write(library.file(8), deleted).unwrap();
    assert_eq!(library.start(), SONGS - 1);
    library.assert_all_packed();
    // Between the listing and the reading.
    let listed = listing(&library.songs()).unwrap();
    let file = listed.iter().find(|file| file.path == library.file(10)).unwrap();
    assert!(read_one(file, None).is_ok_and(|read| read.text.is_some()));
    library.save(10, "in the evening");
    assert!(read_one(file, None).is_ok_and(|read| read.text.is_none()));
    // Just before the writing: as if it came a second after the oldest file was made, however long
    // making them all took here (many seconds on a slow computer).
    let library = Library::uncopied("just-now");
    let oldest = listing(&library.songs()).unwrap().iter().map(|file| file.look.unwrap().changed).min().unwrap();
    let (_, next) = library.start_only();
    assert_eq!(next.unwrap().write(SystemTime::UNIX_EPOCH + oldest + SETTLED / 2).unwrap(), None);
    assert!(!library.place().exists());
}

/// Texts read to settle the songs' ids come from the copy too, and join the next one from there; a
/// file written since is read as it is now. Many are read by several threads.
#[test]
fn a_text_read_before_the_songs_is_not_read_again() {
    use crate::load::opened;
    let library = Library::new("before");
    library.save(20, "in the evening");
    opened::take(&library.songs());
    let mut start = SongFiles::at(&library.songs(), Some(&library.place()));
    let seen = start.read_each(&[20, 21, 22], |_, text| text.is_ok_and(|(text, _)| text.contains("in the evening")));
    assert_eq!(seen, [true, false, false]);
    assert_eq!(opened::take(&library.songs()), 1, "the others came from the copy");
    let all: Vec<usize> = (0..SONGS).collect();
    let threads: HashSet<_> = start.read_each(&all, |_, _| std::thread::current().id()).into_iter().collect();
    assert!(threads.len() > 1, "{} threads", threads.len());
    library.save(22, "at noon");
    start.written(22);
    let start = start.songs();
    assert_eq!(opened::take(&library.songs()), 1);
    let of = |n: usize| to_json(&start.songs.iter().find(|loaded| loaded.path == library.file(n)).unwrap().song);
    assert!(of(20).contains("in the evening") && of(22).contains("at noon"));
    start.next.unwrap().write(later()).unwrap();
    assert!(library.copy_has("Field 0020 in the evening") && library.copy_has("Field 0022 at noon"));
    library.assert_all_packed();
}

/// A file a sync program deletes or renames between the listing and its reading isn't said to be one
/// that can't be read; a broken one is, and so is each while the whole folder is away.
#[test]
fn a_file_gone_since_the_listing_is_not_told_as_unreadable() {
    let library = Library::uncopied("gone");
    let mut start = SongFiles::at(&library.songs(), Some(&library.place()));
    // Whether or not it was read before.
    start.read_each(&[2], |_, text| assert!(text.is_ok()));
    for n in [2, 3] {
        std::fs::remove_file(library.file(n)).unwrap();
    }
    std::fs::rename(library.file(4), library.songs().join(format!("renamed.{SONG_EXTENSION}"))).unwrap();
    std::fs::write(library.file(5), "{broken").unwrap();
    let start = start.songs();
    let told: Vec<_> = start.unreadable.iter().map(|file| file.path.clone()).collect();
    assert_eq!(told, [library.file(5)]);
    assert_eq!(start.songs.len(), SONGS - 3);

    let start = SongFiles::at(&library.songs(), Some(&library.place()));
    let listed = start.files.len();
    std::fs::rename(library.songs(), library.0.join("away")).unwrap();
    let start = start.songs();
    assert_eq!((start.songs.len(), start.unreadable.len()), (0, listed));
}

/// Files changed or added after a start has listed them, while a packed copy has their old words:
/// the index never says the old song of the new file, a copy of a song given an id of its own isn't
/// put back to its old words, and the index has no song the start doesn't.
#[test]
fn a_file_changed_after_the_listing_is_never_indexed_or_written_as_it_was() {
    let library = Library::uncopied("raced");
    let double = library.songs().join(format!("double.{SONG_EXTENSION}"));
    let doubled = |words: &str| std::fs::write(&double, to_json(&song(1, words))).unwrap();
    doubled("in the morning");
    library.start();
    assert!(library.place().exists());

    let mut files = SongFiles::at(&library.songs(), Some(&library.place()));
    let other = song(5000, "in the long evening");
    std::fs::write(library.file(5), to_json(&other)).unwrap();
    doubled("in the long evening");
    let added = format!("added.{SONG_EXTENSION}");
    std::fs::write(library.songs().join(&added), to_json(&song(5001, "at noon"))).unwrap();
    crate::song_ids::settle(&library.0, true, &mut files);
    let index = || -> serde_json::Value {
        serde_json::from_str(&std::fs::read_to_string(library.0.join("song-ids-index.json")).unwrap()).unwrap()
    };
    let changed = library.file(5).file_name().unwrap().to_string_lossy().into_owned();
    let said = index()["songs"][&changed]["song"]["id"].clone();
    assert!(said.is_null() || said == other.id.to_string(), "the old id {said} for the new file");
    let words = std::fs::read_to_string(&double).unwrap();
    assert!(words.contains("in the long evening"), "the double's old words over its new ones");
    let start = files.songs();
    let has = start.songs.iter().any(|loaded| loaded.path.ends_with(&added));
    assert_eq!(!index()["songs"][&added].is_null(), has, "in the index, and in the library");

    // The next start has all of it, each song with an id of its own.
    let mut files = SongFiles::at(&library.songs(), Some(&library.place()));
    crate::song_ids::settle(&library.0, true, &mut files);
    let ids: HashSet<_> = files.songs().songs.iter().map(|loaded| loaded.song.id).collect();
    assert_eq!(ids.len(), SONGS + 2);
    assert!(ids.contains(&other.id));
    assert_eq!(index()["songs"][&changed]["song"]["id"], other.id.to_string());
    assert!(std::fs::read_to_string(&double).unwrap().contains("in the long evening"));
}

/// Windows' own listing of the folder doesn't tell of this one.
#[test]
fn a_file_another_program_has_written_and_still_holds_open_is_read_from_its_file() {
    let library = Library::new("held-open");
    let mut held = File::options().write(true).open(library.file(13)).unwrap();
    held.write_all(to_json(&song(13, "in the evening")).as_bytes()).unwrap();
    assert_eq!(library.start(), SONGS - 1);
    drop(held);
    library.start();
    library.assert_all_packed();
    assert!(library.copy_has("Field 0013 in the evening"));
}

/// Another file as long and as old in every way as the one copied, but not that file.
#[test]
fn a_file_with_another_number_is_read_from_its_file() {
    let library = Library::new("number");
    let files = listing(&library.songs()).unwrap();
    let numbers: HashSet<u64> = files.iter().map(|file| file.look.unwrap().number).collect();
    assert_eq!(numbers.len(), SONGS, "each file has its own");
    let mut pack = Pack::read(&library.place(), &folder_key(&library.songs())).unwrap();
    let file = &files[14];
    assert!(read_one(file, Some(&pack)).is_ok_and(|read| read.packed));
    let copied = pack.songs.iter_mut().find(|song| Some(song.name.as_str()) == file.name()).unwrap();
    copied.look.number ^= 1;
    assert!(read_one(file, Some(&pack)).is_ok_and(|read| !read.packed));
}

#[test]
fn a_library_too_large_to_hold_in_memory_has_no_copy() {
    let library = Library::new("large");
    let files = listing(&library.songs()).unwrap();
    let size = files.iter().map(|file| file.look.unwrap().size).sum();
    assert!(is_worth_a_copy(&files, size) && !is_worth_a_copy(&files, size - 1));
    assert!(!is_worth_a_copy(&files[1..FEWEST], size));
}

#[test]
fn a_file_with_two_names_or_behind_a_link_is_always_opened() {
    let library = Library::new("links");
    std::fs::hard_link(library.file(11), library.0.join("another name")).unwrap();
    #[cfg(unix)]
    {
        let elsewhere = library.0.join("elsewhere");
        std::fs::rename(library.file(12), &elsewhere).unwrap();
        std::os::unix::fs::symlink(&elsewhere, library.file(12)).unwrap();
    }
    let opened = if cfg!(unix) { 2 } else { 1 };
    assert_eq!(library.start(), SONGS - opened);
    assert_eq!(library.start(), SONGS - opened, "at every start");
    assert!(!library.copy_has("Field 0011"));
    // Changed through its other name.
    std::fs::write(library.0.join("another name"), to_json(&song(11, "in the evening"))).unwrap();
    assert_eq!(library.start(), SONGS - opened);
}

/// The copy can't be written, or is something else altogether: the songs are read all the same.
#[test]
fn a_copy_that_cant_be_read_or_written_stops_nothing() {
    let library = Library::uncopied("in-the-way");
    std::fs::create_dir_all(library.place().join("a folder in its place")).unwrap();
    let (packed, next) = library.start_only();
    assert_eq!(packed, 0);
    assert!(next.unwrap().write(later()).is_err());
    assert!(!library.place().with_extension("part").exists(), "nothing half-written is left");
}

#[test]
fn a_small_library_has_no_copy_and_leaves_none_behind() {
    let library = Library::new("small");
    for n in FEWEST - 1..SONGS {
        std::fs::remove_file(library.file(n)).unwrap();
    }
    let partial = library.place().with_extension("part");
    std::fs::write(&partial, "half-written when the app ended").unwrap();
    let start = SongFiles::at(&library.songs(), Some(&library.place())).songs();
    assert_eq!((start.songs.len(), start.next.is_none()), (FEWEST - 1, true));
    assert!(!library.place().exists() && !partial.exists());
}

#[cfg(unix)]
#[test]
fn only_this_user_may_read_the_copy() {
    use std::os::unix::fs::PermissionsExt;
    let library = Library::new("private");
    assert_eq!(std::fs::metadata(library.place()).unwrap().permissions().mode() & 0o777, 0o600);
}

#[test]
fn a_copy_is_kept_on_windows_unless_switched_off() {
    assert!(kept(None, true) && !kept(None, false));
    assert!(!kept(Some("off"), true) && !kept(Some("off"), false));
    assert!(kept(Some("on"), true) && kept(Some("on"), false));
}

#[test]
fn the_copy_is_kept_on_this_computer_and_a_test_copys_in_its_own_folder() {
    let at = |windows: bool, vars: &[(&str, &str)]| {
        place_on(windows, |name| vars.iter().find(|(var, _)| *var == name).map(|(_, value)| PathBuf::from(value)))
    };
    let in_folder = |folder: &str| Some(PathBuf::from(folder).join("songs-at-start.cache"));
    assert_eq!(at(true, &[("LOCALAPPDATA", "local"), ("APPDATA", "roaming")]), in_folder("local/SoftPresenter"));
    assert_eq!(at(true, &[("APPDATA", "roaming")]), None);
    assert_eq!(at(false, &[("HOME", "home")]), None);
    for windows in [true, false] {
        let vars = [("HOME", "home"), ("LOCALAPPDATA", "local"), ("SOFTPRESENTER_DATA", "own")];
        assert_eq!(at(windows, &vars), in_folder("own"));
    }
}

/// The app quit or was killed while it wrote the copy: the copy there is still the one before, and
/// what was half-written is never read and goes at the next writing.
#[test]
fn a_copy_half_written_when_the_app_ended_is_never_read() {
    let library = Library::new("killed");
    let good = std::fs::read(library.place()).unwrap();
    let partial = library.place().with_extension("part");
    for half in [0, 30, good.len() / 2, good.len() - 1] {
        std::fs::write(&partial, &good[..half]).unwrap();
        library.assert_all_packed();
    }
    library.save(20, "in the evening");
    assert_eq!(library.start(), SONGS - 1);
    assert!(!partial.exists());
    library.assert_all_packed();
    // And with no copy yet: every file is opened.
    std::fs::remove_file(library.place()).unwrap();
    std::fs::write(&partial, &good).unwrap();
    assert_eq!(library.start(), 0);
    library.assert_all_packed();
}

/// Where the time goes for the Songs folder SP_SONGS names and the copy SP_COPY names: listing,
/// and for each file opening, asking its look, reading, closing and taking its song apart, by one
/// thread (the sums) and by several (the whole).
#[test]
#[ignore = "a measurement, run by hand"]
fn where_the_time_of_reading_a_library_goes() {
    let songs = PathBuf::from(std::env::var_os("SP_SONGS").expect("SP_SONGS"));
    let ms = |took: Duration| took.as_secs_f64() * 1000.0;
    let began = Instant::now();
    let files = listing(&songs).unwrap();
    println!("listing and asking {} files: {:.1} ms", files.len(), ms(began.elapsed()));
    if let Some(copy) = std::env::var_os("SP_COPY") {
        let began = Instant::now();
        let copy = std::fs::read(copy).unwrap();
        println!("reading the copy of {} bytes: {:.1} ms", copy.len(), ms(began.elapsed()));
    }
    // One half by one thread, the other by several: a file read once is at hand the second time.
    let (one, several) = files.split_at(files.len() / 2);
    let mut parts = [Duration::ZERO; 5];
    for file in one {
        let mut last = Instant::now();
        let mut part = |nth: usize| {
            parts[nth] += last.elapsed();
            last = Instant::now();
        };
        let mut open = File::open(&file.path).unwrap();
        part(0);
        let _ = Look::of_open(&open);
        part(1);
        let mut text = String::new();
        io::Read::read_to_string(&mut open, &mut text).unwrap();
        part(2);
        drop(open);
        part(3);
        let _ = load::song_of(&file.path, &text, None, true);
        part(4);
    }
    let said: Vec<String> = ["opening", "its look", "reading", "closing", "taking apart"]
        .iter()
        .zip(parts)
        .map(|(what, took)| format!("{what} {:.1} ms", ms(took)))
        .collect();
    println!("{} files by one thread: {}", one.len(), said.join(", "));
    let began = Instant::now();
    load::read_files(several, |file| &file.path, |file| read_one(file, None));
    println!("{} files by several threads: {:.1} ms", several.len(), ms(began.elapsed()));
}

/// Has Windows let go of what it holds in memory of the files in the folder SP_SONGS names and of
/// the copy SP_COPY names, as far as an ordinary user can: opening a file unbuffered drops its
/// pages when nothing else has it open.
#[cfg(windows)]
#[test]
#[ignore = "a measurement's preparation, run by hand"]
fn have_windows_forget_the_files() {
    const FILE_FLAG_NO_BUFFERING: u32 = 0x2000_0000;
    let songs = std::env::var_os("SP_SONGS").expect("SP_SONGS");
    let copy = std::env::var_os("SP_COPY").map(PathBuf::from);
    let files = std::fs::read_dir(songs).unwrap().map(|entry| entry.unwrap().path()).chain(copy);
    let forget = |path: PathBuf| {
        let mut options = File::options();
        std::os::windows::fs::OpenOptionsExt::custom_flags(options.read(true), FILE_FLAG_NO_BUFFERING);
        options.open(path).is_ok()
    };
    println!("{} files let go", files.filter(|path| forget(path.clone())).count());
}
