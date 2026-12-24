use super::*;
use crate::find_songs::tests::Tree;
use crate::i18n::{Language, with_language};
use sp_model::song_database_example::{Song, files, rich_text};

fn library() -> (Vec<u8>, Vec<u8>) {
    files(&[
        Song::new("Harbour Song", rich_text(&[("Verse 1", &["Morning on the water"])])),
        Song::new("Nothing There", rich_text(&[("Verse 1", &[])])),
        Song::new("River Song", rich_text(&[("Verse 1", &["Down to the river"])])),
    ])
}

/// The library written under `names`, and its first file.
fn written(tree: &Tree, names: [&str; 2]) -> PathBuf {
    let (songs, words) = library();
    tree.write(names[1], &words);
    tree.write(names[0], &songs)
}

fn read(path: &Path) -> Result<Vec<CarriedSong>, Refused> {
    Ok(read_all(path)?.0)
}

fn read_all(path: &Path) -> Result<(Vec<CarriedSong>, Vec<Said>), Refused> {
    let (mut songs, mut said) = (Vec::new(), Vec::new());
    read_each(path, &|| false, &mut |carried| match carried {
        Carried::Song(song) => songs.push(*song),
        Carried::Said(what) => said.push(what),
        other => panic!("{other:?}"),
    })?;
    Ok((songs, said))
}

/// Every file of a folder with its bytes and when it was changed.
fn inside(folder: &Path) -> Vec<(PathBuf, Vec<u8>, std::time::SystemTime)> {
    let mut all: Vec<_> = std::fs::read_dir(folder)
        .unwrap()
        .flatten()
        .map(|entry| {
            let modified = entry.metadata().unwrap().modified().unwrap();
            (entry.path(), std::fs::read(entry.path()).unwrap(), modified)
        })
        .collect();
    all.sort();
    all
}

#[test]
fn a_pair_is_read_by_either_file_in_any_case_and_nothing_in_its_folder_changes() {
    for names in [["Songs.db", "SongWords.db"], ["SONGS.DB", "songwords.DB"]] {
        let tree = Tree::new("pair");
        let songs = written(&tree, names);
        let before = inside(&tree.0);
        for path in [&songs, &tree.0.join(names[1])] {
            assert!(crate::load::is_songbook(path) && is_one(path));
            let all = read(path).unwrap();
            let titles: Vec<&str> = all.iter().map(|song| song.title.as_str()).collect();
            assert_eq!(titles, ["Harbour Song", "Nothing There", "River Song"]);
        }
        assert!(is_library(&songs));
        assert_eq!(inside(&tree.0), before);
    }
}

#[test]
fn a_library_open_in_its_program_is_never_read_in_part() {
    with_language(Language::English, || {
        let said =
            "Songs.db is open in EasyWorship, or was when it was copied. Close EasyWorship first, then try again.";
        let journal = b"\xd9\xd5\x05\xf9\x20\xa1\x63\xd7 and what the change is undone with";
        for (beside, bytes) in [
            ("Songs.db-wal", &b"changes"[..]),
            ("SongWords.db-wal", b"changes"),
            ("Songs.db-journal", journal),
            ("SongWords.db-journal", journal),
        ] {
            let tree = Tree::new("open");
            let songs = written(&tree, ["Songs.db", "SongWords.db"]);
            tree.write(beside, bytes);
            assert_eq!(read(&songs).unwrap_err(), Refused { said: said.to_owned(), why: Why::OpenElsewhere });
        }
        // What is left of a change that ended is no change waiting.
        let tree = Tree::new("ended");
        let songs = written(&tree, ["Songs.db", "SongWords.db"]);
        tree.write("Songs.db-wal", b"");
        tree.write("SongWords.db-journal", &[0; 512]);
        assert_eq!(read(&songs).unwrap().len(), 3);
    });
}

#[test]
fn files_changed_while_they_are_read_are_read_again_and_then_given_up() {
    let tree = Tree::new("changing");
    let songs = written(&tree, ["Songs.db", "SongWords.db"]);
    let words = tree.0.join("SongWords.db");
    let times = std::cell::Cell::new(0);
    let change = |until: usize| {
        times.set(times.get() + 1);
        if times.get() <= until {
            let mut bytes = std::fs::read(&words).unwrap();
            bytes.extend([0; 4096]);
            std::fs::write(&words, bytes).unwrap();
        }
    };
    let (_, read) = read_both(&songs, &words, &|| false, &|| change(1)).unwrap().unwrap();
    assert_eq!((times.get(), read), (2, std::fs::read(&words).unwrap()));
    times.set(0);
    assert_eq!(read_both(&songs, &words, &|| false, &|| change(usize::MAX)).unwrap_err(), Why::OpenElsewhere);
    assert_eq!(times.get(), TRIES);
}

#[test]
fn stop_reaches_the_reading_of_the_files() {
    let tree = Tree::new("stopped");
    let big = tree.write("big.db", &vec![7; 5 * 1024 * 1024]);
    let asked = std::cell::Cell::new(0);
    let after = |times: usize| {
        asked.set(asked.get() + 1);
        asked.get() > times
    };
    assert_eq!(read_whole(&big, &|| after(2)).unwrap().len(), 2 * 1024 * 1024);
    assert_eq!(read_whole(&big, &|| false).unwrap().len(), 5 * 1024 * 1024);
    // Stopped, it gives no song and says nothing is wrong with the file.
    let songs = written(&tree, ["Songs.db", "SongWords.db"]);
    let cautions = crate::load::read_songbook_file_each(&songs, &|| true, &mut |_, _| panic!("a song after Stop"));
    assert_eq!(cautions, Ok(Vec::new()));
}

#[test]
fn a_part_with_a_name_and_no_words_is_said() {
    with_language(Language::English, || {
        let tree = Tree::new("wordless");
        let song = |title| Song::new(title, rich_text(&[("Verse 1", &["Water"]), ("Interlude", &[]), ("Tag", &[])]));
        let import = |songs: &[Song]| {
            let (songs, words) = files(songs);
            tree.write("SongWords.db", &words);
            let songs = tree.write("Songs.db", &songs);
            crate::load::read_songbook_file_each(&songs, &|| false, &mut |_, _| {}).unwrap()
        };
        let cautions = import(&[song("One")]);
        assert_eq!(
            cautions[0].said,
            "1 song has a part with a name and no words, which was left out: One (Interlude, Tag)."
        );
        let cautions = import(&[song("One"), song("Two"), song("Three"), song("Four"), Song::new("None", None)]);
        assert_eq!(cautions[0].said, "1 song was left out: None (it has no words there).");
        assert_eq!(
            cautions[1].said,
            "4 songs have parts with a name and no words, which were left out: One (Interlude, Tag); Two (Interlude, Tag); Three (Interlude, Tag); and 1 more."
        );
    });
}

#[test]
fn a_file_without_its_other_one_and_one_of_another_kind_say_so() {
    let tree = Tree::new("alone");
    let (songs, words) = library();
    let alone = tree.write("one/Songs.db", &songs);
    assert_eq!(read(&alone).unwrap_err().why, Why::OtherFileMissing);
    assert!(!is_library(&alone), "any program's");
    let alone = tree.write("two/SongWords.db", &words);
    assert_eq!(read(&alone).unwrap_err().why, Why::OtherFileMissing);
    let older = tree.write("three/Songs.DB", b"\0\0 another kind of database");
    tree.write("three/Songs.MB", b"words");
    assert_eq!(read(&older).unwrap_err().why, Why::Reader(sp_model::Reason::NotOlderLibrary));
    assert!(is_library(&older), "listed, saying why it can't be read");
    let other = tree.write("four/Songs.db", b"something else altogether");
    tree.write("four/SongWords.db", &words);
    assert_eq!(read(&other).unwrap_err().why, Why::Reader(sp_model::Reason::NotDatabase));
}

#[test]
fn an_import_of_the_files_takes_the_pair_once_and_names_the_songs_left_out() {
    with_language(Language::English, || {
        let tree = Tree::new("import");
        let songs = written(&tree, ["Songs.db", "SongWords.db"]);
        let words = tree.0.join("SongWords.db");
        let files = |paths: &[PathBuf]| -> Vec<PathBuf> {
            crate::load::files_to_import(paths).into_iter().map(|(file, _)| file).collect()
        };
        let the_songs = std::slice::from_ref(&songs);
        assert_eq!(files(&[words.clone(), songs.clone()]), the_songs);
        assert_eq!(files(std::slice::from_ref(&words)), [words]);
        assert_eq!(files(std::slice::from_ref(&tree.0)), the_songs, "a folder chosen");
        let mut titles = Vec::new();
        let cautions = crate::load::read_songbook_file_each(&songs, &|| false, &mut |song, book| {
            assert_eq!(book, None);
            titles.push(song.title);
        })
        .unwrap();
        assert_eq!(titles, ["Harbour Song", "River Song"]);
        assert_eq!(cautions.len(), 1);
        assert_eq!(cautions[0].said, "1 song was left out: Nothing There (its words are empty).");
        // Many: the first five by name, and how many more.
        let empty: Vec<Song> = (0..7).map(|_| Song::new("", rich_text(&[]))).collect();
        let (songs, words) = sp_model::song_database_example::files(&empty);
        tree.write("many/SongWords.db", &words);
        let songs = tree.write("many/Songs.db", &songs);
        let cautions = crate::load::read_songbook_file_each(&songs, &|| false, &mut |_, _| {}).unwrap();
        let said = &cautions[0].said;
        assert!(said.starts_with("7 songs were left out: A song without a title (its words are empty); "), "{said}");
        assert!(said.ends_with("; and 2 more, all listed by Settings \u{203a} Song files \u{203a} Find."), "{said}");
    });
}

#[test]
fn an_older_library_comes_the_same_way_and_says_when_its_titles_may_be_wrong() {
    use sp_model::older_song_database_example::{Song, files};
    let tree = Tree::new("older");
    let song =
        |title: &[u8], words: &str| Song { title: title.to_vec(), words: words.as_bytes().to_vec(), ..Song::default() };
    let (songs, words) = files(&[song(b"Morning", "Verse 1\nMorning light"), song(b"Empty", "")]);
    let at = tree.write("one/Songs.DB", &songs);
    tree.write("one/Songs.MB", &words);
    let before = inside(&tree.0.join("one"));
    let mut came = Vec::new();
    let cautions = crate::load::read_songbook_file_each(&at, &|| false, &mut |song, _| came.push(song.title)).unwrap();
    let said: Vec<String> = cautions.into_iter().map(|caution| caution.said).collect();
    assert_eq!(came, ["Morning"]);
    assert_eq!(said, ["1 song was left out: Empty (its words are empty)."]);
    assert_eq!(inside(&tree.0.join("one")), before, "nothing in its folder changes");
    // A Cyrillic title that its song's words don't tell the alphabet of. What an import of files
    // says doesn't name it, as the log has that too.
    let (songs, words) = files(&[song(b"\xd2\xe8\xf5\xe0\xff \xed\xee\xf7\xfc", "Morning light")]);
    let at = tree.write("two/Songs.DB", &songs);
    tree.write("two/Songs.MB", &words);
    let cautions = crate::load::read_songbook_file_each(&at, &|| false, &mut |song, _| came.push(song.title)).unwrap();
    assert_eq!(came[1], "Тихая ночь");
    assert_eq!(cautions.len(), 1);
    assert!(cautions[0].said.contains("Songs.DB") && !cautions[0].said.contains("Тихая"), "{}", cautions[0].said);
    assert_eq!(read_all(&at).unwrap().1, [Said::UnsureLetters { songs: 1, example: "Тихая ночь".to_owned() }]);
    // A long one is cut.
    let (songs, words) = files(&[Song { copyright: vec![0xe0; 100], ..song(b"One", "Light") }]);
    tree.write("three/Songs.MB", &words);
    let at = tree.write("three/Songs.DB", &songs);
    assert_eq!(read_all(&at).unwrap().1, [Said::UnsureLetters { songs: 1, example: "а".repeat(60) }]);
}
