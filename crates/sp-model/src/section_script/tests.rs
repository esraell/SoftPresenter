use super::example::{map, row, script, small};
use super::*;
use crate::sung_parts::seen;

fn part(kind: &'static str, number: Option<u32>) -> String {
    number.map_or_else(|| kind.to_owned(), |number| format!("{kind} {number}"))
}

fn read(script: &str, log: &str, translated: Option<usize>) -> Result<Vec<Carried>, Reason> {
    let mut all = Vec::new();
    read_section_script(script.as_bytes(), log.as_bytes(), translated, &part, &|| false, &mut |thing| all.push(thing))
        .map(|()| all)
}

/// The songs' titles, and what stays behind.
fn titles(script: &str, log: &str) -> Result<(Vec<String>, Vec<(LeftKind, usize)>), Reason> {
    let (mut songs, mut left) = (Vec::new(), Vec::new());
    for thing in read(script, log, None)? {
        match thing {
            Carried::Song(song) => songs.push(song.title),
            Carried::Left(kind) => left.push((kind.kind, kind.count)),
            other => panic!("{other:?}"),
        }
    }
    Ok((songs, left))
}

#[test]
fn a_song_comes_with_its_letters_its_order_and_its_details() {
    // "Лодки" and a sign past the first 65,536, as the engine writes them; a quote is written twice.
    let row = "INSERT INTO SONGS VALUES(7,'Ann Quay','0','1234567','2019 Quay Press','Slowly','G',\
               'Verse 1\\u000a\\u041b\\u043e\\u0434\\u043a\\u0438 don''t\\u000a\\u000aChorus\\u000aHold \\ud83d\\ude42',\
               '','C V1 C','Harbour',4,NULL,1)";
    let all = read(&script(&[row.to_owned()]), "", None).unwrap();
    let [Carried::Song(song), Carried::Left(languages)] = all.as_slice() else { panic!("{all:?}") };
    let (groups, order) = seen(song.song.as_ref().unwrap());
    assert_eq!(
        groups,
        [("verse 1".to_owned(), vec!["Лодки don't".to_owned()]), ("chorus".to_owned(), vec!["Hold 🙂".to_owned()])]
    );
    assert_eq!(order, ["chorus", "verse 1", "chorus"]);
    assert_eq!((song.key.as_str(), song.title.as_str()), ("7", "Harbour"));
    let copyright = &song.song.as_ref().unwrap().copyright;
    assert_eq!(
        [&copyright.author, &copyright.year, &copyright.publisher, &copyright.ccli_song],
        ["Ann Quay", "2019", "Quay Press", "1234567"]
    );
    let left: Vec<_> = song.left.iter().map(|left| (left.kind, left.count)).collect();
    // Its key (a capo of 0 is none), its remark and its theme.
    assert_eq!(left, [(LeftKind::Chords, 1), (LeftKind::Notes, 1), (LeftKind::Looks, 1)]);
    assert_eq!((languages.kind, languages.count), (LeftKind::Languages, 1));
}

#[test]
fn what_was_changed_since_is_read_from_the_log() {
    let changed = |id: i64, title: &str| row(id, title, "Boats");
    let log = [
        "/*C3*/SET SCHEMA PUBLIC".to_owned(),
        "DELETE FROM SONGS WHERE ID=1".to_owned(),
        changed(1, "Harbour again"),
        "COMMIT".to_owned(),
        changed(6, "Taken back"),
        "ROLLBACK".to_owned(),
        // Two sessions at once: each keeps its own.
        "/*C4*/SET SCHEMA PUBLIC".to_owned(),
        changed(8, "Of the fourth"),
        "/*C3*/DELETE FROM PUBLIC.SONGS WHERE ID=2".to_owned(),
        "COMMIT".to_owned(),
        "/*C4*/COMMIT".to_owned(),
        // Another table of the name, in another schema.
        "SET SCHEMA OTHER".to_owned(),
        "DELETE FROM SONGS WHERE ID=5".to_owned(),
        "COMMIT".to_owned(),
        "/*C5*/INSERT INTO THEMES VALUES(2,'x')".to_owned(),
        changed(9, "Never kept"),
    ];
    let expected = ["Harbour again", "Meadow", "Of the fourth"].map(str::to_owned).to_vec();
    // The last line as well, cut off when the computer stopped.
    let log = log.join("\r\n") + "\r\n/*C5*/INSERT INTO SON";
    assert_eq!(titles(&small(), &log).unwrap(), (expected, vec![(LeftKind::Cut, 2)]));
}

#[test]
fn a_column_added_later_is_read_and_a_change_not_followed_is_an_error() {
    let added = "ALTER TABLE SONGS ADD COLUMN MOOD VARCHAR(9)\n\
                 ALTER TABLE SONGS ADD COLUMN IF NOT EXISTS MOOD VARCHAR(9)\n\
                 INSERT INTO SONGS VALUES(6,NULL,NULL,NULL,NULL,NULL,NULL,'Boats',NULL,NULL,'Tide',NULL,NULL,NULL,'calm')\n\
                 COMMIT\n";
    let all = read(&small(), added, None).unwrap();
    let Some(Carried::Song(song)) = all.last() else { panic!("{all:?}") };
    assert_eq!(
        (song.title.as_str(), song.left[0].kind, song.left[0].names[0].as_str()),
        ("Tide", LeftKind::Unknown, "MOOD")
    );
    for unclear in [
        "UPDATE SONGS SET TITLE='a'",
        "UPDATE PUBLIC.SONGS SET TITLE='a' WHERE ID=1",
        "DELETE FROM SONGS",
        "DELETE FROM SONGS WHERE TITLE='a'",
        "DELETE FROM SONGS WHERE ID=1 OR ID=2",
        "TRUNCATE TABLE SONGS",
        "DROP TABLE PUBLIC.SONGS",
        "DROP SCHEMA PUBLIC CASCADE",
        "ALTER TABLE SONGS DROP COLUMN CAPO",
        "ALTER TABLE SONGS ADD COLUMN MOOD INTEGER BEFORE TITLE",
        "ALTER TABLE SONGS ALTER COLUMN CAPO RENAME TO FRET",
        "INSERT INTO SONGS VALUES(6,'too few')",
        "INSERT INTO SONGS(ID) VALUES(6)",
    ] {
        assert_eq!(titles(&small(), &format!("{unclear}\nCOMMIT\n")), Err(Reason::UnclearTable), "{unclear}");
    }
    let cached = small().replace("CREATE MEMORY TABLE PUBLIC.SONGS", "CREATE CACHED TABLE PUBLIC.SONGS");
    assert_eq!(titles(&cached, ""), Err(Reason::UnclearTable));
    assert_eq!(titles("SET SCHEMA PUBLIC\n", ""), Err(Reason::NoTable("SONGS".to_owned())));
}

#[test]
fn words_in_other_languages_are_counted() {
    let with = |id: i64, value: &str| row(id, "Tide", "Boats").replace("'Tide',NULL", &format!("'Tide',{value}"));
    let script = script(&[with(1, "11"), with(2, "12"), with(3, "NULL"), with(4, "X'aced'")]);
    let counted = |translated| match read(&script, "", translated).unwrap().pop() {
        Some(Carried::Left(left)) => (left.kind, left.count),
        other => panic!("{other:?}"),
    };
    assert_eq!(counted(None), (LeftKind::Languages, 2));
    assert_eq!(counted(Some(1)), (LeftKind::Languages, 1));
    // The file with the maps: two filled and an empty one, one across where a piece of it ends.
    let mut file = vec![0; 1024 * 1024 - 40];
    file.extend(map(2));
    file.extend([map(0), vec![9; 300], map(1)].concat());
    assert_eq!(count_translated(file.as_slice(), &|| false).unwrap(), 2);
    assert_eq!(count_translated(&file[..file.len() - 1], &|| false).unwrap(), 1);
}

#[test]
fn letters_not_written_as_they_should_be_are_said() {
    let of = |lyrics: &str| match read(&script(&[row(1, "Tide", lyrics)]), "", None).unwrap().remove(0) {
        Carried::Song(song) => song.song.map(|_| ()),
        other => panic!("{other:?}"),
    };
    assert_eq!(of("Лодки"), Err(NoWords::Letters));
    assert_eq!(of("\\ud83d alone"), Err(NoWords::Letters));
    assert_eq!(of(" "), Err(NoWords::Empty));
    assert_eq!(of(&"word ".repeat(MOST_TEXT / 5 + 1)), Err(NoWords::TooLong));
    assert_eq!(of("a \\ and \\u00zz"), Ok(()));
}

#[test]
fn it_is_told_by_its_table() {
    assert!(begins_as_section_script(small().as_bytes()));
    let table = small().find("LYRICS").unwrap();
    assert!(!begins_as_section_script(&small().as_bytes()[..table]));
    assert!(!begins_as_section_script(b"CREATE MEMORY TABLE PUBLIC.SONGS(ID INTEGER,LENGTH INTEGER)\n"));
    assert!(!begins_as_section_script(b"\x1f\x8b\x08\n\n") && !begins_as_section_script(b""));
}

#[test]
fn a_file_cut_short_or_changed_is_an_error_or_fewer_songs() {
    let (script, log) = (small(), format!("/*C3*/SET SCHEMA PUBLIC\n{}\nCOMMIT\n", row(6, "Tide", "Boats")));
    for end in 0..script.len() {
        let read = titles(&script[..end], "");
        assert!(read.is_err() || script[..end].ends_with('\n'), "cut at {end}: {read:?}");
        let _ = titles(&script, &log[..end.min(log.len())]);
    }
    for at in 0..script.len() {
        for change in [0x55, 0x80] {
            let mut bytes = script.clone().into_bytes();
            bytes[at] ^= change;
            let _ = read_section_script(&bytes, &bytes, None, &part, &|| false, &mut |_| {});
        }
    }
}

#[test]
fn a_stop_ends_it() {
    let given = std::cell::Cell::new(0);
    let until = || given.get() == 2;
    let mut each = |_: Carried| given.set(given.get() + 1);
    read_section_script(small().as_bytes(), b"", None, &part, &until, &mut each).unwrap();
    assert_eq!(given.get(), 2);
}
