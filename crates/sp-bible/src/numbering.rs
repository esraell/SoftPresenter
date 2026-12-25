//! Bibles do not all number their verses the same way. The Russian Synodal text counts a
//! psalm's title as a verse, joins and splits a few psalms, and starts some chapters a verse
//! or two earlier or later than English Bibles do; the Hebrew text differs from both. This
//! turns a verse's number in one tradition into its number in another, so two Bibles can be
//! shown side by side.
//!
//! The numbers come from the standard tables in `data/` (see its README): each says how its
//! tradition's verses map to the original-language numbering, so any two can be matched by
//! going through the original. Where the tables have a verse beside the wrong words, or beside
//! none, our own pairs (`AGAINST_BOTH` and those after it) come first. A Bible may divide some
//! chapters as another tradition than its own does: see `chapters_apart`.

use std::collections::HashMap;
use std::sync::OnceLock;

use crate::books::{BOOKS, book_by_standard_code};
use crate::{Bible, Info, Range, VerseRef};

/// A way of numbering verses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Numbering {
    /// As in the King James Version and most English Bibles.
    English,
    /// As in the Russian Synodal translation (its Protestant edition).
    Synodal,
    /// As in the Hebrew and Greek texts.
    Original,
}

impl Numbering {
    pub fn name(self) -> &'static str {
        match self {
            Numbering::English => "english",
            Numbering::Synodal => "synodal",
            Numbering::Original => "original",
        }
    }

    pub fn from_name(name: &str) -> Option<Numbering> {
        match name {
            "english" => Some(Numbering::English),
            "synodal" => Some(Numbering::Synodal),
            "original" => Some(Numbering::Original),
            _ => None,
        }
    }

    /// How many chapters the versification table has for a book.
    pub fn chapter_count(self, book: usize) -> u16 {
        lengths(self).keys().filter(|(at, _)| *at == book).map(|(_, chapter)| *chapter).max().unwrap_or(0)
    }

    /// The last verse of a chapter in the versification table, or 0 when absent.
    pub fn last_verse(self, book: usize, chapter: u16) -> u16 {
        lengths(self).get(&(book, chapter)).copied().unwrap_or(0)
    }
}

/// One tradition's verses and the original-numbering verse each one is.
struct Table {
    to_original: HashMap<VerseRef, VerseRef>,
    from_original: HashMap<VerseRef, VerseRef>,
}

/// The tables name books by their standard codes; a few differ from the codes in Bible files.
fn book_of(code: &str) -> Option<usize> {
    book_by_standard_code(code)
}

/// Reads `3:1-8` into chapter 3, verses 1 to 8.
fn span(text: &str) -> Option<(u16, u16, u16)> {
    let (chapter, verses) = text.split_once(':')?;
    let (from, to) = verses.split_once('-').unwrap_or((verses, verses));
    Some((chapter.parse().ok()?, from.parse().ok()?, to.parse().ok()?))
}

/// Reads a table's mapping lines, such as `PSA 51:1-19 = PSA 51:3-21`. Other lines (the lists
/// of chapter lengths, notes, books beyond the sixty-six) are passed over.
fn read(table: &str) -> Table {
    let mut to_original = HashMap::new();
    let mut from_original = HashMap::new();
    for line in table.lines() {
        let line = line.split('#').next().unwrap_or_default();
        let parts: Vec<&str> = line.split_whitespace().collect();
        let [book, here, "=", original_book, there] = parts.as_slice() else { continue };
        let (Some(book), Some(original_book)) = (book_of(book), book_of(original_book)) else { continue };
        let (Some((chapter, from, to)), Some((original_chapter, original_from, _))) = (span(here), span(there)) else {
            continue;
        };
        for step in 0..=to.saturating_sub(from) {
            let ours = VerseRef { book, chapter, verse: from + step };
            let original = VerseRef { book: original_book, chapter: original_chapter, verse: original_from + step };
            // Where a table gives a verse two partners, the first stands.
            to_original.entry(ours).or_insert(original);
            from_original.entry(original).or_insert(ours);
        }
    }
    Table { to_original, from_original }
}

fn table(numbering: Numbering) -> Option<&'static Table> {
    static ENGLISH: OnceLock<Table> = OnceLock::new();
    static SYNODAL: OnceLock<Table> = OnceLock::new();
    match numbering {
        Numbering::English => Some(ENGLISH.get_or_init(|| read(include_str!("../data/eng.vrs")))),
        Numbering::Synodal => Some(SYNODAL.get_or_init(|| read(include_str!("../data/rsc.vrs")))),
        Numbering::Original => None,
    }
}

/// Which ways one of our own pairs is read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Both,
    /// Only towards the second numbering, which joins the verse to one that is another's partner
    /// already.
    ToSecond,
    /// Only from the second, for the same reason.
    FromSecond,
}

/// Which Bibles one of our own pairs is for, of those whose chapters have its lengths.
#[derive(Clone, Copy)]
enum Between {
    /// All of them, and one whose chapter isn't at hand.
    Any,
    /// Only where the second side has the first of these verses of its chapter longer than the
    /// other, and the first side hasn't. Chapters as long as each other are divided in two ways,
    /// which only shows in how long their verses are.
    Longer(u16, u16),
    /// Only the Bible with this id on the first side.
    Text(&'static str),
}

/// A run of verses whose words stand beside each other, whatever the tables say.
struct Pair {
    book: &'static str,
    /// The first verse in one numbering, how many verses its chapter has, and the same in the
    /// second (the Synodal, but for [`ORIGINAL_AGAINST_ENGLISH`]). A Bible whose chapter is of
    /// another length numbers it some other way (many end 2 Corinthians at 13:13, few have the
    /// Synodal's extra Proverbs 13:14): the tables answer for it.
    first: (u16, u16),
    first_length: u16,
    second: (u16, u16),
    second_length: u16,
    /// How many verses, one after another.
    run: u16,
    way: Way,
    between: Between,
}

impl Pair {
    const fn between(self, between: Between) -> Pair {
        Pair { between, ..self }
    }
}

const fn pair(
    book: &'static str,
    (first, first_length): ((u16, u16), u16),
    (second, second_length): ((u16, u16), u16),
    run: u16,
    way: Way,
) -> Pair {
    Pair { book, first, first_length, second, second_length, run, way, between: Between::Any }
}

/// Verses numbered alike in English and in the Hebrew and Greek, and the Synodal's, each read in the
/// texts the app ships with. The tables can't split a verse, and miss an extra one.
const AGAINST_BOTH: &[Pair] = &[
    // The Synodal's 26:1 begins with "After the plague", a verse of its own in the Hebrew.
    pair("NUM", ((26, 1), 65), ((26, 1), 65), 1, Way::FromSecond),
    // The couches end the English 1:6, and the English 1:7, the vessels of gold, begins the
    // Synodal's 1:8.
    pair("EST", ((1, 6), 22), ((1, 7), 22), 1, Way::FromSecond).between(ESTHER_1),
    pair("EST", ((1, 7), 22), ((1, 8), 22), 1, Way::Both).between(ESTHER_1),
    // "His foundation is in the holy mountains" begins the Synodal's 86:2; its 86:1 is the title.
    pair("PSA", ((87, 1), 7), ((86, 2), 7), 1, Way::ToSecond),
    // "Lord, thou hast been our dwelling place"; the Synodal's 89:1 is the title alone.
    pair("PSA", ((90, 1), 17), ((89, 2), 17), 1, Way::Both),
    // The Synodal has a verse more here, from the Greek: see [`stands_alone`].
    pair("PRO", ((13, 14), 25), ((13, 15), 26), 12, Way::Both),
    // Both begin with the sand of the sea, a verse of its own in the Greek.
    pair("REV", ((13, 1), 18), ((13, 1), 18), 1, Way::FromSecond),
    // Gog and Magog end the Synodal's 20:7; its 20:8 and 9 are the English 20:9. Others numbered
    // as it, such as the new Ukrainian translation, divide the chapter as English Bibles do.
    pair("REV", ((20, 8), 15), ((20, 7), 15), 1, Way::ToSecond).between(REVELATION_20),
    pair("REV", ((20, 9), 15), ((20, 8), 15), 1, Way::Both).between(REVELATION_20),
];

/// The Synodal's 1:8 has the vessels of gold too, and its 1:6 not the couches. So it is in Kulish's
/// Ukrainian Bible of 1905, numbered as English Bibles are.
const ESTHER_1: Between = Between::Longer(8, 6);

/// The Synodal's 20:7 has Gog and Magog too, and its 20:8 is the camp of the saints alone.
const REVELATION_20: Between = Between::Longer(7, 8);

/// The same for English numbers alone.
const AGAINST_ENGLISH: &[Pair] = &[
    // "Go in peace"; its last words ("And he arose and departed") are the Synodal's 20:43.
    pair("1SA", ((20, 42), 42), ((20, 42), 43), 1, Way::ToSecond),
    // "Their horses", which the Hebrew leaves out.
    pair("NEH", ((7, 68), 73), ((7, 68), 73), 1, Way::Both),
    // "Oh that thou wouldest rend the heavens".
    pair("ISA", ((64, 1), 12), ((64, 1), 12), 1, Way::Both),
    // "He dismissed the assembly" ends the Synodal's 19:40.
    pair("ACT", ((19, 41), 41), ((19, 40), 40), 1, Way::ToSecond),
    // "All the saints salute you" ends the Synodal's 13:12, and its 13:13 is the grace.
    pair("2CO", ((13, 13), 14), ((13, 12), 13), 1, Way::ToSecond),
    pair("2CO", ((13, 14), 14), ((13, 13), 13), 1, Way::Both),
    // "Peace be to thee" ends the English 14.
    pair("3JO", ((1, 14), 14), ((1, 15), 15), 1, Way::FromSecond),
];

/// The same for the numbers of the Hebrew and Greek alone.
const AGAINST_ORIGINAL: &[Pair] = &[
    // The title, which begins the Synodal's 141:1.
    pair("PSA", ((142, 1), 8), ((141, 1), 7), 1, Way::ToSecond),
    // Two verses there, one in the Synodal: "And he walked in all the way of Asa his father".
    // The Reina-Valera joins the chapter's last two.
    pair("1KI", ((22, 43), 54), ((22, 43), 53), 1, Way::Both).between(KINGS_22),
    pair("1KI", ((22, 43), 53), ((22, 43), 53), 1, Way::Both).between(KINGS_22),
    // The French Darby Bible has the horses, which the Hebrew leaves out, with the camels.
    pair("NEH", ((7, 68), 72), ((7, 68), 73), 1, Way::Both).between(Between::Text("frdby")),
];

/// The numbers of the Hebrew and Greek first, and the English second.
const ORIGINAL_AGAINST_ENGLISH: &[Pair] = &[
    // As beside the Synodal.
    pair("1KI", ((22, 43), 54), ((22, 43), 53), 1, Way::Both).between(KINGS_22),
    pair("1KI", ((22, 43), 53), ((22, 43), 53), 1, Way::Both).between(KINGS_22),
    pair("NEH", ((7, 68), 72), ((7, 68), 73), 1, Way::Both).between(Between::Text("frdby")),
];

/// The high places end the English and the Synodal's 22:43. Luther's Bible of 1912 has them alone
/// there, and the rest in 22:42.
const KINGS_22: Between = Between::Longer(43, 42);

/// Chapters the Bibles of a numbering end otherwise than its table does: their last verses.
const ENDS: &[(Numbering, &str, u16, u16)] = &[
    (Numbering::English, "REV", 12, 17),
    (Numbering::Synodal, "JOS", 24, 36),
    (Numbering::Synodal, "PRO", 4, 29),
    (Numbering::Synodal, "PRO", 13, 26),
];

/// What a verse is counted in: a Bible, or a way of numbering when no Bible of it is at hand.
#[derive(Clone, Copy)]
pub struct Counted<'a> {
    numbering: Numbering,
    bible: Option<&'a Bible>,
}

impl<'a> Counted<'a> {
    /// A way of numbering, with the first of these Bibles that has every chapter in it, if one has:
    /// a Bible with chapters in another way counts only what is counted in itself.
    pub fn among(numbering: Numbering, bibles: &[&'a Bible]) -> Counted<'a> {
        let whole = |bible: &&Bible| bible.info.numbering == numbering && bible.apart.is_empty();
        Counted { numbering, bible: bibles.iter().copied().find(whole) }
    }

    /// Its way of numbering, but for the chapters its Bible has in another.
    pub fn numbering(self) -> Numbering {
        self.numbering
    }

    /// The Bible verses are counted in, if there is one.
    pub fn bible(self) -> Option<&'a Bible> {
        self.bible
    }

    /// Whether a verse has the same number in both: the same Bible, or one way of numbering and no
    /// chapter of either read in another (two Bibles with such chapters may differ in them).
    pub fn alike(self, other: Counted) -> bool {
        let same = self.bible.zip(other.bible).is_some_and(|(one, other)| std::ptr::eq(one, other));
        let whole = |counted: Counted| counted.bible.is_none_or(|bible| bible.apart.is_empty());
        same || self.numbering == other.numbering && whole(self) && whole(other)
    }

    /// The way of numbering a verse's chapter is read in.
    fn read_in(self, verse: VerseRef) -> Numbering {
        let place = (verse.book, verse.chapter);
        let apart = self.bible.map_or(&[][..], |bible| bible.apart.as_slice());
        apart.binary_search_by_key(&place, |(place, _)| *place).map_or(self.numbering, |at| apart[at].1)
    }

    /// The same, read in another way of numbering.
    fn read_as(self, numbering: Numbering) -> Counted<'a> {
        Counted { numbering, ..self }
    }

    fn has(self, verse: VerseRef) -> bool {
        self.bible.is_some_and(|bible| bible.verse(verse).is_some())
    }

    /// How many chapters a book has: in the Bible, or in the numbering when there is no Bible or it
    /// lacks the book.
    pub fn chapter_count(self, book: usize) -> u16 {
        match self.bible.map_or(0, |bible| bible.chapter_count(book)) {
            0 => self.numbering.chapter_count(book),
            chapters => chapters,
        }
    }

    /// The last verse of a chapter: the Bible's own, or the numbering's when there is no Bible or
    /// it lacks the chapter.
    pub fn last_verse(self, book: usize, chapter: u16) -> u16 {
        match self.bible.map_or(0, |bible| bible.last_verse(book, chapter)) {
            0 => {
                let here = |end: &&(Numbering, &str, u16, u16)| {
                    end.0 == self.numbering
                        && BOOKS.get(book).is_some_and(|book| book.code == end.1)
                        && end.2 == chapter
                };
                ENDS.iter().find(here).map_or_else(|| self.numbering.last_verse(book, chapter), |end| end.3)
            }
            last => last,
        }
    }

    /// Whether its chapter may have this many verses: yes when that isn't known.
    fn may_have(self, book: usize, chapter: u16, verses: u16) -> bool {
        let has = self.bible.map_or(0, |bible| bible.last_verse(book, chapter));
        has == 0 || has == verses
    }

    /// Whether one verse of a chapter is longer than another: no when that isn't known.
    fn longer(self, book: usize, chapter: u16, (one, other): (u16, u16)) -> bool {
        let long =
            |verse| self.bible.and_then(|bible| bible.verse(VerseRef { book, chapter, verse })).map_or(0, str::len);
        long(one) > long(other)
    }

    fn is(self, id: &str) -> bool {
        self.bible.is_some_and(|bible| bible.info.id == id)
    }
}

impl From<Numbering> for Counted<'_> {
    fn from(numbering: Numbering) -> Self {
        Counted { numbering, bible: None }
    }
}

impl<'a> From<&'a Bible> for Counted<'a> {
    fn from(bible: &'a Bible) -> Self {
        Counted { numbering: bible.info.numbering, bible: Some(bible) }
    }
}

/// The same verse in another Bible, or under another way of numbering. Where the traditions
/// agree the number is unchanged. A chapter a Bible divides as another numbering does (see
/// [`chapters_apart`]) is read in that one.
pub fn convert<'a, 'b>(verse: VerseRef, from: impl Into<Counted<'a>>, to: impl Into<Counted<'b>>) -> VerseRef {
    let (from, to) = (from.into(), to.into());
    let from = from.read_as(from.read_in(verse));
    let turned = |to: Counted| {
        by_our_pairs(verse, from, to).unwrap_or_else(|| by_the_tables(verse, from.numbering, to.numbering))
    };
    let own = turned(to);
    if to.bible.is_none_or(|bible| bible.apart.is_empty()) {
        return own;
    }
    // The verse each way of numbering gives, where its chapter there is read in that one: first
    // one the Bible has.
    let there: Vec<VerseRef> = std::iter::once(to.numbering)
        .chain(others(to.numbering))
        .map(|numbering| (turned(to.read_as(numbering)), numbering))
        .filter(|(verse, numbering)| to.read_in(*verse) == *numbering)
        .map(|(verse, _)| verse)
        .collect();
    let Some(there) = there.iter().find(|verse| to.has(**verse)).or(there.first()).copied() else { return own };
    // In a chapter read apart with fewer verses than its numbering has, the last ones are joined
    // (see [`KNOWN`]).
    let last = to.last_verse(there.book, there.chapter);
    let read = to.read_in(there);
    let joined = read != to.numbering && (last + 1..=read.last_verse(there.book, there.chapter)).contains(&there.verse);
    if joined { VerseRef { verse: last, ..there } } else { there }
}

/// The verses of the other Bible that are this one: [`convert`]'s, and those after it in its
/// chapter that are this verse too (the English 1 Samuel 20:42 is the Synodal's 20:42 and 43).
pub fn parts<'a, 'b>(verse: VerseRef, from: impl Into<Counted<'a>>, to: impl Into<Counted<'b>>) -> Range {
    let (from, to) = (from.into(), to.into());
    let start = convert(verse, from, to);
    let mut end = start;
    if !from.alike(to) {
        while end.verse < to.last_verse(end.book, end.chapter) {
            let next = VerseRef { verse: end.verse + 1, ..end };
            if convert(next, to, from) != verse {
                break;
            }
            end = next;
        }
    }
    Range { start, end }
}

/// The verse as our own pairs have it, when they have it and both Bibles number its chapter so.
fn by_our_pairs(verse: VerseRef, from: Counted, to: Counted) -> Option<VerseRef> {
    let (both, pairs, to_second) = match (from.numbering, to.numbering) {
        (Numbering::English, Numbering::Synodal) => (AGAINST_BOTH, AGAINST_ENGLISH, true),
        (Numbering::Synodal, Numbering::English) => (AGAINST_BOTH, AGAINST_ENGLISH, false),
        (Numbering::Original, Numbering::Synodal) => (AGAINST_BOTH, AGAINST_ORIGINAL, true),
        (Numbering::Synodal, Numbering::Original) => (AGAINST_BOTH, AGAINST_ORIGINAL, false),
        (Numbering::Original, Numbering::English) => (&[][..], ORIGINAL_AGAINST_ENGLISH, true),
        (Numbering::English, Numbering::Original) => (&[][..], ORIGINAL_AGAINST_ENGLISH, false),
        _ => return None,
    };
    let code = BOOKS.get(verse.book)?.code;
    let (first_bible, second_bible) = if to_second { (from, to) } else { (to, from) };
    both.iter().chain(pairs).filter(|pair| pair.book == code).find_map(|pair| {
        let (first, second) = ((pair.first, pair.first_length), (pair.second, pair.second_length));
        let ((here, here_length), (there, there_length), other_way) =
            if to_second { (first, second, Way::FromSecond) } else { (second, first, Way::ToSecond) };
        let step = verse.verse.checked_sub(here.1).filter(|step| *step < pair.run)?;
        let ours = pair.way != other_way
            && verse.chapter == here.0
            && from.may_have(verse.book, here.0, here_length)
            && to.may_have(verse.book, there.0, there_length)
            && match pair.between {
                Between::Any => true,
                Between::Longer(one, than) => {
                    second_bible.longer(verse.book, pair.second.0, (one, than))
                        && !first_bible.longer(verse.book, pair.first.0, (one, than))
                }
                Between::Text(id) => first_bible.is(id),
            };
        ours.then_some(VerseRef { book: verse.book, chapter: there.0, verse: there.1 + step })
    })
}

/// Whether a verse has no words of its own in the other Bible, though [`convert`] names a verse
/// that is there: the Synodal's Proverbs 13:14, from the Greek. That verse is another's partner,
/// so its words don't belong beside this one.
pub fn stands_alone<'a, 'b>(verse: VerseRef, from: impl Into<Counted<'a>>, to: impl Into<Counted<'b>>) -> bool {
    let (from, to) = (from.into(), to.into());
    from.numbering == Numbering::Synodal
        && to.numbering != Numbering::Synodal
        && (verse.chapter, verse.verse) == (13, 14)
        && BOOKS.get(verse.book).is_some_and(|book| book.code == "PRO")
        && from.may_have(verse.book, 13, 26)
        && to.may_have(verse.book, 13, 25)
}

/// The verse as the standard tables have it.
fn by_the_tables(verse: VerseRef, from: Numbering, to: Numbering) -> VerseRef {
    if from == to {
        return verse;
    }
    let original = table(from).and_then(|t| t.to_original.get(&verse)).copied().unwrap_or(verse);
    let there = table(to).and_then(|t| t.from_original.get(&original)).copied().unwrap_or(original);
    // The tables count a psalm's title as verse 0 where a tradition leaves it unnumbered.
    // Bible files keep such a title in verse 1.
    VerseRef { verse: there.verse.max(1), ..there }
}

/// How many verses each chapter has under one way of numbering, from the lists at the top of
/// its table (`PSA 1:6 2:12 3:8 …`, a chapter and its last verse).
fn chapter_lengths(table: &str) -> HashMap<(usize, u16), u16> {
    let mut lengths = HashMap::new();
    for line in table.lines() {
        let line = line.split('#').next().unwrap_or_default();
        if line.contains('=') {
            continue;
        }
        let mut parts = line.split_whitespace();
        let Some(book) = parts.next().and_then(book_of) else { continue };
        for part in parts {
            if let Some((chapter, last)) = part.split_once(':')
                && let (Ok(chapter), Ok(last)) = (chapter.parse(), last.parse())
            {
                lengths.insert((book, chapter), last);
            }
        }
    }
    lengths
}

type Lengths = HashMap<(usize, u16), u16>;

fn lengths(numbering: Numbering) -> &'static Lengths {
    static ENGLISH: OnceLock<Lengths> = OnceLock::new();
    static SYNODAL: OnceLock<Lengths> = OnceLock::new();
    static ORIGINAL: OnceLock<Lengths> = OnceLock::new();
    match numbering {
        Numbering::English => ENGLISH.get_or_init(|| chapter_lengths(include_str!("../data/eng.vrs"))),
        Numbering::Synodal => SYNODAL.get_or_init(|| chapter_lengths(include_str!("../data/rsc.vrs"))),
        Numbering::Original => ORIGINAL.get_or_init(|| chapter_lengths(include_str!("../data/org.vrs"))),
    }
}

/// The ways of numbering, the one to take first where two would do.
const ALL: [Numbering; 3] = [Numbering::English, Numbering::Synodal, Numbering::Original];

fn others(than: Numbering) -> impl Iterator<Item = Numbering> {
    ALL.into_iter().filter(move |numbering| *numbering != than)
}

/// Chapters read in another numbering than the Bible's own though their lengths don't tell: shorter
/// than its own has them, which alone may only be a verse missing, or (in the Reina-Valera) as long
/// as its own, with two verses joined at the end of this chapter or the one before.
const KNOWN: &[(&str, &str, u16, Numbering)] = &[
    ("lsg", "NUM", 25, Numbering::English),
    ("lsg", "1CH", 12, Numbering::English),
    ("gnv", "SOL", 1, Numbering::Synodal),
    ("gnv", "2CO", 13, Numbering::Synodal),
    ("ukr1905", "SOL", 1, Numbering::Synodal),
    ("ukr1905", "2CO", 13, Numbering::Synodal),
    ("rv1909", "NUM", 13, Numbering::Synodal),
    ("rv1909", "NUM", 30, Numbering::Synodal),
    ("rv1909", "1SA", 24, Numbering::Synodal),
    ("rv1909", "1KI", 22, Numbering::Original),
    ("rv1909", "HOS", 12, Numbering::Original),
    ("rv1909", "JON", 2, Numbering::Synodal),
    ("rv1909", "ACT", 19, Numbering::Synodal),
    ("rv1909", "2CO", 13, Numbering::Synodal),
];

/// The chapters a Bible divides as another numbering than its own has them, in order: Segond's
/// Exodus 21 and 22 are the English ones, though it is mostly numbered as the Hebrew. A chapter is
/// one when its length isn't its own numbering's but is another's, and a chapter one or two away
/// says the same, or it is longer and only counts its verses otherwise. Job is left as it is: the
/// Geneva Bible, Segond and the Reina-Valera divide its chapters 38 to 41 in ways no numbering here
/// has. `verses` are the Bible's, in order.
pub(crate) fn chapters_apart(info: &Info, verses: impl Iterator<Item = VerseRef>) -> Vec<((usize, u16), Numbering)> {
    let lasts: std::collections::BTreeMap<_, _> =
        verses.map(|verse| ((verse.book, verse.chapter), verse.verse)).collect();
    let own = info.numbering;
    let is = |place: (usize, u16), numbering| {
        lasts.get(&place).is_some_and(|last| lengths(numbering).get(&place) == Some(last))
    };
    let apart = |(&(book, chapter), &last): (&(usize, u16), &u16)| {
        let (place, code) = ((book, chapter), BOOKS[book].code);
        let known = KNOWN.iter().find(|(id, known, at, _)| (*id, *known, *at) == (info.id.as_str(), code, chapter));
        if let Some((.., numbering)) = known {
            return Some((place, *numbering));
        }
        if is(place, own) || code == "JOB" {
            return None;
        }
        let numbering = others(own).filter(|numbering| is(place, *numbering)).find(|numbering| {
            let mut near = [-2, -1, 1, 2].into_iter().filter_map(|by| chapter.checked_add_signed(by));
            near.any(|at| lasts.contains_key(&(book, at)) && !is((book, at), own) && is((book, at), *numbering))
                || (last > own.last_verse(book, chapter) && keeps_its_verses(place, own, *numbering))
        })?;
        Some((place, numbering))
    };
    lasts.iter().filter_map(apart).collect()
}

/// Whether no verse of a chapter stands in another chapter in the other numbering.
fn keeps_its_verses((book, chapter): (usize, u16), one: Numbering, other: Numbering) -> bool {
    [(one, other), (other, one)].into_iter().all(|(from, to)| {
        (1..=from.last_verse(book, chapter))
            .all(|verse| by_the_tables(VerseRef { book, chapter, verse }, from, to).chapter == chapter)
    })
}

/// The way a Bible numbers its verses, as judged from how long its chapters are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fit {
    pub numbering: Numbering,
    /// True when more than one chapter in fifty is longer or shorter than that numbering has
    /// it, so that beside another Bible a verse here and there may be one off. A few differ in
    /// nearly every Bible (the King James ends 3 John at verse 14, where the table has 15), and
    /// those only add or leave out a verse at a chapter's end.
    pub loose: bool,
    /// How many of its chapters differ in length from that numbering.
    pub differ: usize,
    /// How many of its chapters tell the ways of numbering apart (their length differs between
    /// them). With none there was nothing to judge by, and English is taken.
    pub telling: usize,
    /// True when its Psalms alone would have decided the same: they tell the Synodal numbering
    /// from the others.
    pub by_psalms: bool,
}

/// Judges the way a Bible numbers its verses from each chapter's last verse number (`chapters`:
/// book and chapter, and the last verse): the way of numbering fewest of its chapters differ
/// from. With nothing to tell them apart, or a tie, English is taken (then the Synodal, then the
/// original's).
pub fn fit(chapters: &std::collections::BTreeMap<(usize, u16), u16>) -> Fit {
    let telling = |place: &(usize, u16)| {
        let [english, synodal, original] = ALL.map(|numbering| lengths(numbering).get(place));
        english != synodal || english != original
    };
    let psalm = |place: &(usize, u16)| BOOKS[place.0].code == "PSA";
    let differ = |numbering: Numbering, psalms_only: bool| {
        let table = lengths(numbering);
        chapters
            .iter()
            .filter(|(place, _)| !psalms_only || psalm(place))
            .filter(|(place, last)| table.get(*place) != Some(*last))
            .count()
    };
    // `min_by_key` keeps the first of equals, so a tie goes to the earlier in `ALL`.
    let best = |psalms_only: bool| {
        ALL.into_iter().min_by_key(|numbering| differ(*numbering, psalms_only)).unwrap_or(Numbering::English)
    };
    let telling_chapters = chapters.keys().filter(|place| telling(place)).count();
    let numbering = if telling_chapters == 0 { Numbering::English } else { best(false) };
    let telling_psalms = chapters.keys().filter(|place| psalm(place) && telling(place)).count();
    let differ_count = differ(numbering, false);
    Fit {
        numbering,
        loose: differ_count * 50 > chapters.len(),
        differ: differ_count,
        telling: telling_chapters,
        by_psalms: telling_psalms > 0 && best(true) == numbering,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(code: &str, chapter: u16, verse: u16) -> VerseRef {
        VerseRef { book: crate::books::book_by_code(code).unwrap(), chapter, verse }
    }

    fn both_ways(code: &str, english: (u16, u16), synodal: (u16, u16)) {
        let (e, s) = (at(code, english.0, english.1), at(code, synodal.0, synodal.1));
        assert_eq!(convert(e, Numbering::English, Numbering::Synodal), s, "{code} {english:?} to Synodal");
        assert_eq!(convert(s, Numbering::Synodal, Numbering::English), e, "{code} {synodal:?} to English");
    }

    #[test]
    fn the_tables_are_read() {
        assert!(table(Numbering::English).unwrap().to_original.len() > 2000);
        assert!(table(Numbering::Synodal).unwrap().to_original.len() > 2000);
    }

    #[test]
    fn psalms_line_up() {
        both_ways("PSA", (1, 1), (1, 1));
        both_ways("PSA", (3, 1), (3, 2));
        both_ways("PSA", (9, 1), (9, 2));
        both_ways("PSA", (10, 1), (9, 22));
        both_ways("PSA", (23, 1), (22, 1));
        both_ways("PSA", (51, 1), (50, 3));
        both_ways("PSA", (115, 1), (113, 9));
        both_ways("PSA", (116, 10), (115, 1));
        both_ways("PSA", (119, 105), (118, 105));
        both_ways("PSA", (147, 12), (147, 1));
        both_ways("PSA", (150, 6), (150, 6));
    }

    #[test]
    fn a_title_verse_belongs_to_the_first_english_verse() {
        assert_eq!(convert(at("PSA", 50, 1), Numbering::Synodal, Numbering::English), at("PSA", 51, 1));
        assert_eq!(convert(at("PSA", 50, 2), Numbering::Synodal, Numbering::English), at("PSA", 51, 1));
        assert_eq!(convert(at("PSA", 3, 1), Numbering::Synodal, Numbering::English), at("PSA", 3, 1));
    }

    #[test]
    fn chapters_that_start_differently_line_up() {
        both_ways("JON", (1, 17), (2, 1));
        both_ways("JON", (2, 1), (2, 2));
        both_ways("DAN", (4, 1), (3, 31));
        both_ways("DAN", (4, 37), (4, 34));
        both_ways("JOB", (41, 1), (40, 20));
        both_ways("ROM", (16, 25), (14, 24));
        both_ways("JOH", (3, 16), (3, 16));
    }

    #[test]
    fn hebrew_numbering_is_reached_from_both() {
        // "Have mercy upon me, O God": English 51:1, Synodal 50:3, Hebrew 51:3.
        assert_eq!(convert(at("PSA", 51, 1), Numbering::English, Numbering::Original), at("PSA", 51, 3));
        assert_eq!(convert(at("PSA", 50, 3), Numbering::Synodal, Numbering::Original), at("PSA", 51, 3));
        assert_eq!(convert(at("PSA", 51, 3), Numbering::Original, Numbering::Synodal), at("PSA", 50, 3));
        // Malachi 4 in English is the end of chapter 3 in Hebrew.
        assert_eq!(convert(at("MAL", 4, 1), Numbering::English, Numbering::Original), at("MAL", 3, 19));
    }

    #[test]
    fn the_same_numbering_changes_nothing() {
        let verse = at("PSA", 23, 1);
        assert_eq!(convert(verse, Numbering::English, Numbering::English), verse);
    }

    /// A shipped Bible. Testing aid: SOFTPRESENTER_TEST_ROOT, as in `tests/shipped.rs`.
    fn shipped(name: &str) -> Bible {
        let path = match std::env::var("SOFTPRESENTER_TEST_ROOT") {
            Ok(root) => format!("{root}/assets/bibles/{name}.spbible"),
            Err(_) => format!("{}/../../assets/bibles/{name}.spbible", env!("CARGO_MANIFEST_DIR")),
        };
        Bible::from_bytes(&std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))).unwrap()
    }

    #[test]
    fn our_pairs_name_books_there_are() {
        let pairs = [AGAINST_BOTH, AGAINST_ENGLISH, AGAINST_ORIGINAL, ORIGINAL_AGAINST_ENGLISH];
        let named = pairs.into_iter().flatten().map(|pair| pair.book).chain(KNOWN.iter().map(|known| known.1));
        for code in named {
            assert!(BOOKS.iter().any(|book| book.code == code), "{code}");
        }
    }

    #[test]
    fn our_pairs_put_the_same_words_beside_each_other() {
        for step in 0..12 {
            both_ways("PRO", (13, 14 + step), (13, 15 + step));
        }
        both_ways("2CO", (13, 12), (13, 12));
        both_ways("2CO", (13, 14), (13, 13));
        both_ways("PSA", (90, 1), (89, 2));
        both_ways("PSA", (90, 2), (89, 3));
        both_ways("ISA", (64, 1), (64, 1));
        both_ways("ISA", (64, 2), (64, 2));
        both_ways("NEH", (7, 68), (7, 68));
        both_ways("NEH", (7, 69), (7, 69));
        both_ways("1SA", (20, 42), (20, 42));
        both_ways("NUM", (26, 1), (26, 1));
        both_ways("REV", (13, 1), (13, 1));
        let to_synodal =
            |code, chapter, verse| convert(at(code, chapter, verse), Numbering::English, Numbering::Synodal);
        let to_english =
            |code, chapter, verse| convert(at(code, chapter, verse), Numbering::Synodal, Numbering::English);
        assert_eq!(to_synodal("2CO", 13, 13), at("2CO", 13, 12));
        assert_eq!(to_synodal("ACT", 19, 41), at("ACT", 19, 40));
        assert_eq!(to_english("3JO", 1, 15), at("3JO", 1, 14));
        assert_eq!(to_english("PSA", 89, 1), at("PSA", 90, 1), "the title is the first verse's");
        // The verse English Bibles haven't: its number stays, and none of their words are its.
        assert_eq!(to_english("PRO", 13, 14), at("PRO", 13, 14));
        assert!(stands_alone(at("PRO", 13, 14), Numbering::Synodal, Numbering::English));
        assert!(!stands_alone(at("PRO", 13, 15), Numbering::Synodal, Numbering::English));
        assert!(!stands_alone(at("PRO", 13, 14), Numbering::English, Numbering::Synodal));
        // The Hebrew and Greek numbering.
        let original =
            |code, chapter, verse| convert(at(code, chapter, verse), Numbering::Original, Numbering::Synodal);
        assert_eq!(original("PRO", 13, 20), at("PRO", 13, 21));
        assert_eq!(convert(at("PRO", 13, 21), Numbering::Synodal, Numbering::Original), at("PRO", 13, 20));
        assert_eq!(original("PSA", 90, 1), at("PSA", 89, 2));
        assert_eq!(original("PSA", 142, 1), at("PSA", 141, 1));
        assert_eq!(original("2CO", 13, 13), at("2CO", 13, 13));
    }

    /// A Bible of one chapter, `verses` long.
    fn of_one_chapter(numbering: Numbering, code: &str, chapter: u16, verses: u16) -> Bible {
        of_chapters("test", numbering, &[(code, chapter, verses)])
    }

    /// A Bible of these chapters, each with how many verses it has.
    fn of_chapters(id: &str, numbering: Numbering, chapters: &[(&str, u16, u16)]) -> Bible {
        let info = crate::Info {
            id: id.to_owned(),
            name: "Test".to_owned(),
            short: "T".to_owned(),
            language: "en".to_owned(),
            terms: "Written for a test".to_owned(),
            credit: String::new(),
            source: "a test".to_owned(),
            numbering,
            loose: false,
        };
        let lines: Vec<String> = chapters
            .iter()
            .flat_map(|(code, chapter, verses)| {
                (1..=*verses).map(move |verse| format!("{code} {chapter}:{verse} Words."))
            })
            .collect();
        Bible::from_verse_lines(info, &lines.join("\n"), str::to_owned)
    }

    /// Where the Synodal text divides the verses otherwise than others numbered as it.
    #[test]
    fn our_pairs_of_one_text_are_for_it_alone() {
        let (kjv, web, syn) = (shipped("kjv"), shipped("web"), shipped("syn"));
        let to_synodal = |code, chapter, verse| convert(at(code, chapter, verse), &kjv, &syn);
        let to_english = |code, chapter, verse| convert(at(code, chapter, verse), &syn, &kjv);
        for (code, english, synodal) in [
            // Gog and Magog, and the camp of the saints.
            ("REV", (20, 7), (20, 7)),
            ("REV", (20, 8), (20, 7)),
            ("REV", (20, 9), (20, 8)),
            ("REV", (20, 10), (20, 10)),
            // The hangings, the vessels of gold, and "the drinking was according to the law".
            ("EST", (1, 6), (1, 6)),
            ("EST", (1, 7), (1, 8)),
            ("EST", (1, 8), (1, 8)),
            ("PSA", (87, 1), (86, 2)),
            ("PSA", (87, 2), (86, 2)),
        ] {
            assert_eq!(to_synodal(code, english.0, english.1), at(code, synodal.0, synodal.1), "{code} {english:?}");
        }
        assert_eq!((to_english("REV", 20, 8), to_english("REV", 20, 9)), (at("REV", 20, 9), at("REV", 20, 9)));
        assert_eq!((to_english("EST", 1, 7), to_english("EST", 1, 8)), (at("EST", 1, 6), at("EST", 1, 7)));
        // Nothing of either is left out of a passage.
        let run = |code, chapter, (from, to)| Range { start: at(code, chapter, from), end: at(code, chapter, to) };
        for (code, chapter, verse, there) in [("REV", 20, 9, (8, 9)), ("EST", 1, 6, (6, 7)), ("EST", 1, 7, (8, 8))] {
            assert_eq!(parts(at(code, chapter, verse), &kjv, &syn), run(code, chapter, there), "{code} {verse}");
        }
        for (code, chapter, verse, there) in [("REV", 20, 7, (7, 8)), ("EST", 1, 8, (7, 8))] {
            assert_eq!(parts(at(code, chapter, verse), &syn, &kjv), run(code, chapter, there), "{code} {verse}");
        }
        // The last verses of Romans, after chapter 14 in the World English Bible too.
        for verse in 24..=26 {
            assert_eq!(convert(at("ROM", 14, verse), &syn, &web), at("ROM", 14, verse));
            assert_eq!(convert(at("ROM", 14, verse), &web, &syn), at("ROM", 14, verse));
            assert_eq!(convert(at("ROM", 14, verse), &syn, &kjv), at("ROM", 16, verse + 1));
            assert_eq!(convert(at("ROM", 14, verse), &syn, Numbering::English), at("ROM", 16, verse + 1));
        }
        // Told by the verses' lengths, so by the Synodal text under any other id too. Others
        // numbered as it divide Revelation 20 as English Bibles do, and with no Bible at hand it
        // isn't known.
        let mut imported = shipped("syn");
        imported.info.id = "synodal-2".to_owned();
        assert_eq!(convert(at("REV", 20, 8), &kjv, &imported), at("REV", 20, 7));
        assert_eq!(convert(at("EST", 1, 7), &kjv, &imported), at("EST", 1, 8));
        let another = of_one_chapter(Numbering::Synodal, "REV", 20, 15);
        for verse in 7..=9 {
            assert_eq!(convert(at("REV", 20, verse), &kjv, &another), at("REV", 20, verse));
            assert_eq!(convert(at("REV", 20, verse), &another, &kjv), at("REV", 20, verse));
            assert_eq!(convert(at("REV", 20, verse), &kjv, Numbering::Synodal), at("REV", 20, verse));
        }
        // The Ukrainian Bible of 1905 divides Esther 1 as the Synodal does; the Ukrainian New
        // Testament numbered as the Synodal has a 2 Corinthians 11:33.
        let kulish = {
            let info = crate::Info { id: "ukr1905".to_owned(), numbering: Numbering::English, ..syn.info.clone() };
            Bible::from_verses(
                info,
                syn.all().filter(|(verse, _)| (verse.book, verse.chapter) == (at("EST", 1, 1).book, 1)),
            )
        };
        let ukrainian = of_one_chapter(Numbering::Synodal, "2CO", 11, 33);
        for verse in 6..=8 {
            assert_eq!(convert(at("EST", 1, verse), &kulish, &syn), at("EST", 1, verse));
            assert_eq!(convert(at("EST", 1, verse), &syn, &kulish), at("EST", 1, verse));
        }
        assert_eq!(convert(at("2CO", 11, 33), &kjv, &ukrainian), at("2CO", 11, 33));
        // It has the last verses of Romans at the end of the letter, as English Bibles have them.
        let ukrainian = of_chapters("test", Numbering::Synodal, &[("ROM", 14, 23), ("ROM", 16, 27)]);
        for verse in 24..=27 {
            assert_eq!(convert(at("ROM", 16, verse), &kjv, &ukrainian), at("ROM", 16, verse));
            assert_eq!(convert(at("ROM", 16, verse), &ukrainian, &kjv), at("ROM", 16, verse));
        }
        for verse in 25..=27 {
            assert_eq!(convert(at("ROM", 16, verse), &kjv, &syn), at("ROM", 14, verse - 1));
            // The Synodal text beside it, though both are numbered as the Synodal.
            assert_eq!(convert(at("ROM", 14, verse - 1), &syn, &ukrainian), at("ROM", 16, verse));
            assert_eq!(convert(at("ROM", 16, verse), &ukrainian, &syn), at("ROM", 14, verse - 1));
        }
        assert_eq!(convert(at("2CO", 11, 33), &kjv, &syn), at("2CO", 11, 32));
    }

    /// A Bible that numbers such a chapter some other way keeps what the tables say.
    #[test]
    fn our_pairs_are_only_for_bibles_that_number_the_chapter_so() {
        let syn = shipped("syn");
        // English Bibles that end 2 Corinthians at 13:13 have the saints in 13:12, as the Synodal.
        let ends_at_13 = of_one_chapter(Numbering::English, "2CO", 13, 13);
        for verse in [12, 13] {
            assert_eq!(convert(at("2CO", 13, verse), &ends_at_13, &syn), at("2CO", 13, verse));
            assert_eq!(convert(at("2CO", 13, verse), &syn, &ends_at_13), at("2CO", 13, verse));
        }
        // A Bible numbered as the Synodal without its extra proverb.
        let without = of_one_chapter(Numbering::Synodal, "PRO", 13, 25);
        assert_eq!(convert(at("PRO", 13, 20), Numbering::English, &without), at("PRO", 13, 20));
        assert_eq!(convert(at("PRO", 13, 20), &without, Numbering::English), at("PRO", 13, 20));
        assert!(!stands_alone(at("PRO", 13, 14), &without, Numbering::English));
    }

    /// Every verse of the shipped Bibles, each against each: these and no others differ from what
    /// the tables say.
    #[test]
    fn only_these_verses_differ_from_the_tables() {
        let bibles = ["kjv", "bsb", "web", "syn"].map(shipped);
        let run = |from: u16| (0..12).map(move |step| format!("PRO 13:{}", from + step));
        let mut to_synodal: Vec<String> =
            ["1SA 20:42", "NEH 7:68", "PSA 90:1", "ISA 64:1", "ACT 19:41", "2CO 13:13", "2CO 13:14"]
                .into_iter()
                .chain(["EST 1:7", "PSA 87:1", "REV 20:8", "REV 20:9"])
                .map(str::to_owned)
                .collect();
        to_synodal.extend(run(14));
        to_synodal.sort();
        let mut to_english: Vec<String> = ["NUM 26:1", "NEH 7:68", "ISA 64:1", "2CO 13:13", "3JO 1:15", "REV 13:1"]
            .into_iter()
            .chain(["EST 1:7", "EST 1:8", "REV 20:8"])
            .map(str::to_owned)
            .collect();
        to_english.extend(run(15));
        to_english.sort();
        // The World English Bible has the end of Romans where the Synodal has it.
        let web_romans = ["ROM 14:24", "ROM 14:25", "ROM 14:26"].map(str::to_owned);
        let english_romans = ["ROM 16:25", "ROM 16:26", "ROM 16:27"].map(str::to_owned);
        let mut to_web = to_english.clone();
        to_web.extend(web_romans.clone());
        to_web.sort();
        for from in &bibles {
            for to in &bibles {
                let mut differ: Vec<String> = from
                    .all()
                    .map(|(verse, _)| verse)
                    .filter(|v| convert(*v, from, to) != by_the_tables(*v, from.info.numbering, to.info.numbering))
                    .map(|v| format!("{} {}:{}", BOOKS[v.book].code, v.chapter, v.verse))
                    .collect();
                differ.sort();
                let expected = match (from.info.numbering, to.info.numbering) {
                    (Numbering::English, Numbering::Synodal) => to_synodal.as_slice(),
                    (Numbering::Synodal, Numbering::English) if to.info.id == "web" => to_web.as_slice(),
                    (Numbering::Synodal, Numbering::English) => to_english.as_slice(),
                    _ if from.info.id != "web" && to.info.id == "web" => &english_romans,
                    _ if from.info.id == "web" && to.info.id != "web" => &web_romans,
                    _ => &[],
                };
                assert_eq!(differ, expected, "{} beside {}", from.info.id, to.info.id);
            }
        }
    }

    /// Among the English Bibles, whose words can be compared: no verse stands beside words further
    /// from its own than where its number, or the tables, had it.
    #[test]
    fn no_verse_fits_its_words_less_than_by_the_tables() {
        let bibles = ["kjv", "bsb", "web"].map(shipped);
        let words = |bible: &Bible, verse: VerseRef| -> std::collections::HashSet<String> {
            let text = bible.verse(verse).unwrap_or_default().to_lowercase();
            text.split(|c: char| !c.is_alphabetic()).filter(|word| word.len() > 2).map(str::to_owned).collect()
        };
        let mut moved = 0;
        for from in &bibles {
            for to in &bibles {
                for (verse, _) in from.all() {
                    let (now, before) =
                        (convert(verse, from, to), by_the_tables(verse, from.info.numbering, to.info.numbering));
                    if now != before {
                        let own = words(from, verse);
                        let shared = |there| own.intersection(&words(to, there)).count();
                        assert!(shared(now) > shared(before), "{} {verse:?} beside {}", from.info.id, to.info.id);
                        moved += 1;
                    }
                }
            }
        }
        // The end of Romans, both ways between the World English Bible and the two others.
        assert_eq!(moved, 12);
    }

    /// The King James text with its verses numbered as `own`, but for these chapters: and where each
    /// of its verses is then.
    fn divided(
        kjv: &Bible,
        id: &str,
        own: Numbering,
        apart: &[(usize, u16, Numbering)],
    ) -> (Bible, Vec<(VerseRef, VerseRef)>) {
        let there = |verse: VerseRef| {
            ALL.into_iter()
                .map(|numbering| (by_the_tables(verse, Numbering::English, numbering), numbering))
                .find(|(there, numbering)| apart.contains(&(there.book, there.chapter, *numbering)))
                .map_or_else(|| by_the_tables(verse, Numbering::English, own), |(there, _)| there)
        };
        let places: Vec<_> = kjv.all().map(|(verse, _)| (verse, there(verse))).collect();
        let info = crate::Info { id: id.to_owned(), numbering: own, ..kjv.info.clone() };
        let bible = Bible::from_verses(info, places.iter().map(|(verse, there)| (*there, kjv.verse(*verse).unwrap())));
        (bible, places)
    }

    /// Bibles divided as Segond, Kulish and the Geneva Bible are, made of the King James words so
    /// that each verse's partner is known.
    #[test]
    fn a_chapter_divided_otherwise_stands_beside_its_own_words() {
        use Numbering::{English, Original, Synodal};
        let kjv = shipped("kjv");
        let chapters = |numbering: Numbering, listed: &[(&str, &[u16])]| -> Vec<(usize, u16, Numbering)> {
            listed
                .iter()
                .flat_map(|(code, chapters)| {
                    chapters.iter().map(move |chapter| (at(code, 1, 1).book, *chapter, numbering))
                })
                .collect()
        };
        let mut segond = chapters(
            English,
            &[
                ("GEN", &[31, 32]),
                ("EXO", &[21, 22]),
                ("NUM", &[16, 17, 25]),
                ("DEU", &[12, 13, 22, 23, 28, 29]),
                ("2SA", &[18, 19]),
                ("1KI", &[4, 5]),
                ("2KI", &[11, 12]),
                ("1CH", &[5, 6, 12]),
                ("2CH", &[1, 2]),
                ("NEH", &[3, 4, 7, 9, 10]),
                ("JER", &[8, 9]),
                ("DAN", &[3, 4, 5, 6]),
                ("HOS", &[13, 14]),
                ("JOE", &[2, 3]),
                ("ZEC", &[1, 2]),
                ("MAL", &[3, 4]),
                // Not Segond's own, but the King James text has them as long as this.
                ("ACT", &[19]),
                ("2CO", &[13]),
            ],
        );
        segond.extend(chapters(Synodal, &[("1SA", &[20, 21])]));
        let both: &[(&str, &[u16])] = &[
            ("1SA", &[20, 23, 24]),
            ("ECC", &[4, 5]),
            ("SOL", &[1]),
            ("DAN", &[3, 4]),
            ("HOS", &[13, 14]),
            ("2CO", &[13]),
        ];
        let mut geneva = chapters(Synodal, both);
        geneva.extend(chapters(Synodal, &[("NUM", &[12, 13, 29, 30])]));
        let mut kulish = chapters(Synodal, both);
        kulish.extend(chapters(Synodal, &[("SOL", &[6, 7]), ("JON", &[1, 2])]));
        kulish.extend(chapters(Original, &[("PSA", &[60])]));
        for (id, own, mut apart) in [("lsg", Original, segond), ("gnv", English, geneva), ("ukr1905", English, kulish)]
        {
            let (bible, places) = divided(&kjv, id, own, &apart);
            apart.sort_by_key(|(book, chapter, _)| (*book, *chapter));
            let found: Vec<_> =
                bible.apart.iter().map(|((book, chapter), numbering)| (*book, *chapter, *numbering)).collect();
            assert_eq!(found, apart, "{id}");
            let mut times = HashMap::new();
            for (_, there) in &places {
                *times.entry(*there).or_insert(0) += 1;
            }
            for (verse, there) in places {
                // Two verses joined into one, and the two that are really two there.
                let two = [at("1SA", 20, 42), at("1KI", 22, 43)].contains(&verse);
                if times[&there] == 1 && !two {
                    assert_eq!(convert(verse, &kjv, &bible), there, "{verse:?} in {id}");
                    assert_eq!(convert(there, &bible, &kjv), verse, "{there:?} of {id}");
                }
            }
        }
    }

    #[test]
    fn a_short_chapter_alone_is_only_short() {
        let kjv = shipped("kjv");
        assert!(kjv.apart.is_empty());
        // Every fifth chapter without its last verse, whichever fifth.
        for fifth in 0..5 {
            let verses = kjv.all().map(|(verse, _)| verse);
            let short = verses
                .filter(|verse| verse.chapter % 5 != fifth || verse.verse < kjv.last_verse(verse.book, verse.chapter));
            assert!(chapters_apart(&kjv.info, short).is_empty(), "{fifth}");
        }
        // With its neighbour not there, a chapter keeps the Bible's numbering; with it, not.
        let exodus = at("EXO", 1, 1).book;
        let alone = of_chapters("test", Numbering::Original, &[("EXO", 21, 36)]);
        assert!(alone.apart.is_empty());
        let both = of_chapters("test", Numbering::Original, &[("EXO", 21, 36), ("EXO", 22, 31)]);
        assert_eq!(both.apart, [21, 22].map(|chapter| ((exodus, chapter), Numbering::English)));
        assert_eq!(convert(at("EXO", 22, 1), &kjv, &both), at("EXO", 22, 1));
        assert_eq!(convert(at("EXO", 22, 1), &kjv, Numbering::Original), at("EXO", 21, 37));
    }

    /// The Reina-Valera's Numbers 30 begins with the English 29:40, and joins the last two verses.
    #[test]
    fn a_verse_joined_to_the_last_is_beside_it() {
        let kjv = shipped("kjv");
        let reina = of_chapters("rv1909", Numbering::English, &[("NUM", 29, 39), ("NUM", 30, 16)]);
        for (english, spanish) in [((29, 39), (29, 39)), ((29, 40), (30, 1)), ((30, 1), (30, 2)), ((30, 16), (30, 16))]
        {
            assert_eq!(convert(at("NUM", english.0, english.1), &kjv, &reina), at("NUM", spanish.0, spanish.1));
        }
        assert_eq!(parts(at("NUM", 30, 16), &reina, &kjv), Range { start: at("NUM", 30, 15), end: at("NUM", 30, 16) });
    }

    /// The two verses that are two on one side, both shown and neither lost.
    #[test]
    fn a_verse_that_is_two_begins_with_the_first() {
        let (kjv, syn) = (shipped("kjv"), shipped("syn"));
        let two = |code, chapter, verse| Range { start: at(code, chapter, verse), end: at(code, chapter, verse + 1) };
        let hebrew = of_one_chapter(Numbering::Original, "1KI", 22, 54);
        for bible in [&kjv, &syn] {
            assert_eq!(parts(at("1KI", 22, 43), bible, &hebrew), two("1KI", 22, 43));
            assert_eq!(convert(at("1KI", 22, 43), &hebrew, bible), at("1KI", 22, 43));
            assert_eq!(convert(at("1KI", 22, 44), &hebrew, bible), at("1KI", 22, 43));
        }
        let darby = of_chapters("frdby", Numbering::Original, &[("NEH", 7, 72)]);
        for bible in [&kjv, &syn] {
            assert_eq!(parts(at("NEH", 7, 68), &darby, bible), two("NEH", 7, 68));
            assert_eq!(convert(at("NEH", 7, 68), bible, &darby), at("NEH", 7, 68));
            assert_eq!(convert(at("NEH", 7, 69), bible, &darby), at("NEH", 7, 68));
        }
        // The Hebrew leaves the horses out: its 7:68 is the camels alone.
        let hebrew = of_one_chapter(Numbering::Original, "NEH", 7, 72);
        assert_eq!(convert(at("NEH", 7, 68), &hebrew, &kjv), at("NEH", 7, 69));
    }
}
