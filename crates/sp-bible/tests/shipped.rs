//! Checks on the Bibles that ship with the app.

use sp_bible::{BOOKS, Bible, Numbering, VerseRef, convert, parse_reference};

fn load(name: &str) -> Bible {
    // Testing aid: SOFTPRESENTER_TEST_ROOT=<a copy of the repository> reads the Bibles there, for
    // test programs built on one computer and run on another.
    let path = match std::env::var("SOFTPRESENTER_TEST_ROOT") {
        Ok(root) => format!("{root}/assets/bibles/{name}.spbible"),
        Err(_) => format!("{}/../../assets/bibles/{name}.spbible", env!("CARGO_MANIFEST_DIR")),
    };
    Bible::from_bytes(&std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
}

fn name(v: VerseRef) -> String {
    format!("{} {}:{}", BOOKS[v.book].code, v.chapter, v.verse)
}

#[test]
fn each_shipped_bible_reads_and_knows_john_3_16() {
    for (id, words) in [
        ("kjv", "For God so loved"),
        ("web", "For God so loved"),
        ("bsb", "For God so loved"),
        ("syn", "Ибо так возлюбил"),
    ] {
        let bible = load(id);
        assert_eq!(bible.info.id, id);
        assert!(bible.verse_count() > 31_000, "{id} has {} verses", bible.verse_count());
        let found = bible.verses(parse_reference("John 3:16").unwrap());
        assert_eq!(found.len(), 1);
        assert!(found[0].1.contains(words), "{id}: {}", found[0].1);
    }
}

#[test]
fn the_king_james_text_carries_no_source_marks() {
    let kjv = load("kjv");
    assert!(kjv.all().all(|(_, words)| !words.contains(['[', ']', '¶']) && !words.contains("  ")));
    assert_eq!(
        kjv.verses(parse_reference("Psalm 23:1").unwrap())[0].1,
        "A Psalm of David. The LORD is my shepherd; I shall not want."
    );
}

#[test]
fn english_and_russian_psalms_line_up() {
    let (kjv, syn) = (load("kjv"), load("syn"));
    let english = parse_reference("Psalm 23:1").unwrap().start;
    let russian = convert(english, Numbering::English, Numbering::Synodal);
    assert!(syn.verse(russian).unwrap().contains("Пастырь"));
    let english = parse_reference("Psalm 51:1").unwrap().start;
    let russian = convert(english, Numbering::English, Numbering::Synodal);
    assert!(kjv.verse(english).unwrap().contains("Have mercy upon me"));
    assert!(syn.verse(russian).unwrap().contains("Помилуй меня"));
}

/// Every King James verse has a Synodal one, and every Synodal verse a King James one but those
/// English Bibles leave out.
#[test]
fn every_verse_has_a_partner_in_the_other_numbering() {
    let (kjv, syn) = (load("kjv"), load("syn"));
    let lost = |from: &Bible, to: &Bible| -> Vec<String> {
        from.all().map(|(v, _)| v).filter(|v| to.verse(convert(*v, from, to)).is_none()).map(name).collect()
    };
    assert_eq!(lost(&kjv, &syn), Vec::<String>::new(), "King James verses with no Synodal partner");
    assert_eq!(
        lost(&syn, &kjv),
        ["JOS 24:34", "JOS 24:35", "JOS 24:36", "PRO 4:28", "PRO 4:29"],
        "Synodal verses with no King James partner"
    );
    // The Synodal's extra proverb in chapter 13 is told another way: the number is there in
    // English, with another verse's words.
    let alone: Vec<String> =
        syn.all().map(|(v, _)| v).filter(|v| sp_bible::stands_alone(*v, &syn, &kjv)).map(name).collect();
    assert_eq!(alone, ["PRO 13:14"]);
}

/// Two English verses don't land on the same Russian verse, apart from those the Russian text
/// joins into one.
#[test]
fn english_verses_land_on_different_russian_verses() {
    let (kjv, syn) = (load("kjv"), load("syn"));
    let mut seen = std::collections::HashMap::new();
    let mut shared = Vec::new();
    for (verse, _) in kjv.all() {
        let there = convert(verse, &kjv, &syn);
        if let Some(first) = seen.insert(there, verse) {
            shared.push(format!("{} and {} -> {}", name(first), name(verse), name(there)));
        }
    }
    assert_eq!(
        shared,
        [
            "LEV 14:55 and LEV 14:56 -> LEV 14:55",
            "EST 1:7 and EST 1:8 -> EST 1:8",
            "PSA 13:5 and PSA 13:6 -> PSA 12:6",
            "PSA 87:1 and PSA 87:2 -> PSA 86:2",
            "PSA 90:5 and PSA 90:6 -> PSA 89:6",
            "SOL 1:1 and SOL 1:2 -> SOL 1:1",
            "ISA 3:19 and ISA 3:20 -> ISA 3:19",
            "ACT 19:40 and ACT 19:41 -> ACT 19:40",
            "2CO 11:32 and 2CO 11:33 -> 2CO 11:32",
            "2CO 13:12 and 2CO 13:13 -> 2CO 13:12",
            "REV 20:7 and REV 20:8 -> REV 20:7",
        ]
    );
}

/// The numbering judged from each shipped Bible's chapter lengths, as an imported Bible's is
/// judged, is the one its file names, and none is a loose fit.
#[test]
fn each_shipped_bibles_numbering_is_judged_from_its_chapters() {
    for id in ["kjv", "web", "bsb", "syn"] {
        let bible = load(id);
        let mut chapters = std::collections::BTreeMap::new();
        for (verse, _) in bible.all() {
            let last = chapters.entry((verse.book, verse.chapter)).or_insert(0);
            *last = verse.verse.max(*last);
        }
        let fit = sp_bible::fit(&chapters);
        assert_eq!((fit.numbering, fit.loose), (bible.info.numbering, false), "{id}: {fit:?}");
        assert!(fit.by_psalms, "{id}");
    }
}
