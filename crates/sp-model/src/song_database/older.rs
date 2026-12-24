//! The song library of EasyWorship 2009 and older: `Songs.DB`, a Paradox table with a row for each
//! song, and `Songs.MB`, the file its long texts (the songs' words, as rich text) are kept in.
//!
//! The words are the same rich text the later versions keep, and are read by the same reader.
//! The titles are not: they are bytes in a code page the file doesn't name truly (every file
//! seen says 437, whatever its letters are). So the page is worked out for the whole library:
//! a title mostly repeats a line of its song, whose letters are certain, and the page under which
//! titles and words agree is the one. When nothing settles it, the likeliest is taken and the
//! caller is handed a title to show, so nobody finds wrong letters weeks later.
//!
//! Both files are strangers' files. Every length, block number and offset in them is checked
//! against the bytes there are, the chain of blocks may use none twice and has to come to the
//! number of songs the file says, and each song's words have to be where, as long and as begun as
//! its row says. A file that breaks one of these is refused, or the one song left out.
//!
//! Learnt from public descriptions of Paradox tables and from looking at such files, with no
//! other program's code.

use std::collections::{HashMap, HashSet};

use super::{ALL_SLIDES, Details, LONGEST_WORDS, NoWords, SONGS, carried, one_line, song_number, song_of};
use crate::carried::CarriedSong;
use crate::import::{windows_1251, windows_1252, year_and_publisher};
use crate::reason::Reason;
use crate::rtf::rtf_paragraphs;
use crate::{Copyright, Presentation};

/// What a table is made of, as its header says.
struct Table<'a> {
    bytes: &'a [u8],
    fields: Vec<Field>,
    /// How long a row is, where the blocks begin, and how long each is.
    row: usize,
    header: usize,
    block: usize,
    /// The blocks the file has, the first of the chain, and how many rows it says there are.
    blocks: usize,
    first: usize,
    rows: usize,
}

struct Field {
    name: String,
    kind: u8,
    at: usize,
    size: usize,
}

impl Field {
    /// The field's bytes in a row.
    fn of<'a>(&self, row: &'a [u8]) -> &'a [u8] {
        row.get(self.at..self.at + self.size).unwrap_or_default()
    }

    /// The bytes of a text of a fixed width, which ends at its first zero.
    fn text<'a>(&self, row: &'a [u8]) -> &'a [u8] {
        self.of(row).split(|byte| *byte == 0).next().unwrap_or_default()
    }

    /// A whole number of 2 or 4 bytes, kept so that rows sort by their bytes: the highest first,
    /// its sign turned over, and all zeros for none.
    fn number(&self, row: &[u8]) -> String {
        match (self.kind, self.of(row)) {
            (SHORT, &[0, 0]) | (LONG, &[0, 0, 0, 0]) => String::new(),
            (SHORT, &[a, b]) => (i16::from_be_bytes([a, b]) ^ i16::MIN).to_string(),
            (LONG, &[a, b, c, d]) => (i32::from_be_bytes([a, b, c, d]) ^ i32::MIN).to_string(),
            _ => String::new(),
        }
    }
}

/// The kinds of field read: text of a fixed width, whole numbers, and long text kept in the
/// other file.
const TEXT: u8 = 1;
const SHORT: u8 = 3;
const LONG: u8 = 4;
const MEMOS: [u8; 2] = [12, 14];
/// A number kept in decimal digits, 17 bytes whatever its size says.
const DECIMAL: u8 = 23;
/// What the end of a long text's field holds: where it is, how long, and which change it is.
const POINTER: usize = 10;

fn short(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?)))
}

fn long(bytes: &[u8], at: usize) -> Option<usize> {
    usize::try_from(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?)).ok()
}

fn byte(bytes: &[u8], at: usize) -> Option<usize> {
    bytes.get(at).copied().map(usize::from)
}

impl<'a> Table<'a> {
    fn open(bytes: &'a [u8]) -> Result<Table<'a>, Reason> {
        // Where the fields are listed, in the versions there are such libraries of.
        const LISTED: usize = 0x78;
        // A table kept in the order of its key, or in no order; any other kind is no table.
        let version = byte(bytes, 0x39).unwrap_or(0);
        if bytes.len() < LISTED || !matches!(bytes.get(4), Some(0 | 2)) || !(5..=12).contains(&version) {
            return Err(Reason::NotOlderLibrary);
        }
        // A key other than 0 here: the table is scrambled with a password.
        let key = long(bytes, 0x25);
        if key != Some(0) && (key != Some(0xff00_ff00) || long(bytes, 0x5c) != Some(0)) {
            return Err(Reason::Password);
        }
        Table::laid_out(bytes, LISTED, version).ok_or(Reason::OlderDamaged)
    }

    fn laid_out(bytes: &'a [u8], listed: usize, version: usize) -> Option<Table<'a>> {
        let (row, header) = (short(bytes, 0)?, short(bytes, 2)?);
        let (kilobytes, count) = (byte(bytes, 5)?, short(bytes, 0x21)?);
        if !(1..=32).contains(&kilobytes) || !(1..=255).contains(&count) {
            return None;
        }
        let head = bytes.get(..header)?;
        // After the fields' kinds and sizes: places in memory, the table's name, the fields' names.
        let names = listed + 2 * count + 4 + 4 * count + if version >= 12 { 261 } else { 79 };
        let mut names = head.get(names..)?.split(|byte| *byte == 0);
        let mut fields = Vec::with_capacity(count);
        let mut at = 0;
        for index in 0..count {
            let (kind, size) = (*head.get(listed + 2 * index)?, byte(head, listed + 2 * index + 1)?);
            let size = if kind == DECIMAL { 17 } else { size };
            let name = String::from_utf8_lossy(names.next()?).into_owned();
            fields.push(Field { name, kind, at, size });
            at += size;
        }
        let (blocks, first, rows) = (short(bytes, 0x0c)?, short(bytes, 0x0e)?, long(bytes, 6)?);
        // (No row, and none of no length: `at` is the row's length once the fields come to it.)
        (row > 0 && at == row).then_some(Table {
            bytes,
            fields,
            row,
            header,
            block: kilobytes * 1024,
            blocks,
            first,
            rows,
        })
    }

    fn field(&self, name: &str) -> Option<&Field> {
        self.fields.iter().find(|field| field.name.eq_ignore_ascii_case(name))
    }

    /// Every row, by the chain of blocks from the first; some of them only, once `until` says to
    /// stop.
    fn rows(&self, until: &dyn Fn() -> bool) -> Result<Vec<&'a [u8]>, Reason> {
        if self.rows > SONGS.rows {
            return Err(Reason::TooManyRows);
        }
        let mut rows: Vec<&[u8]> = Vec::new();
        if self.rows == 0 {
            return Ok(rows);
        }
        let mut used = vec![false; self.blocks + 1];
        let (mut number, mut before) = (self.first, 0);
        while number != 0 {
            if until() {
                return Ok(rows);
            }
            let (next, held) = self
                .block(number, before, &mut used)
                .filter(|(_, held)| rows.len() + held.len() / self.row <= self.rows)
                .ok_or(Reason::OlderDamaged)?;
            rows.extend(held.chunks_exact(self.row));
            (before, number) = (number, next);
        }
        // Fewer than it says: half of a library is never brought in as if it were all.
        if rows.len() == self.rows { Ok(rows) } else { Err(Reason::OlderDamaged) }
    }

    /// The block of that number (from 1), which has to come after `before` and not to have been
    /// `used`: the next one's number, and its rows' bytes.
    fn block(&self, number: usize, before: usize, used: &mut [bool]) -> Option<(usize, &'a [u8])> {
        // A block's own header: the next one, the one before, and where its last row begins.
        const HEAD: usize = 6;
        if std::mem::replace(used.get_mut(number)?, true) {
            return None;
        }
        let start = self.header + number.checked_sub(1)? * self.block;
        // (The last block of a file may be cut to what it holds.)
        let block = self.bytes.get(start..)?;
        let block = &block[..block.len().min(self.block)];
        let (next, last) = (short(block, 0)?, short(block, 4)?);
        if short(block, 2)? != before {
            return None;
        }
        // Below nothing: a block with no rows.
        if last >= 0x8000 {
            return Some((next, &[]));
        }
        Some((next, block.get(HEAD..HEAD + last + self.row).filter(|_| last % self.row == 0)?))
    }
}

/// How long a long text is, and the text: whole in its field when it is short, else in the other
/// file. `None` when it isn't there as the field says.
fn memo<'a>(field: &'a [u8], memos: &'a [u8]) -> Option<&'a [u8]> {
    let (begun, pointer) = field.split_at(field.len().checked_sub(POINTER)?);
    let (place, length, change) = (long(pointer, 0)?, long(pointer, 4)?, short(pointer, 8)?);
    if length <= begun.len() {
        return begun.get(..length);
    }
    let (block, index) = (place & !0xff, place & 0xff);
    let start = match byte(memos, block)? {
        // A block, or several, of one text.
        2 => {
            let same = index == 0xff && long(memos, block + 3)? == length && short(memos, block + 7)? == change;
            same.then_some(block + 9)?
        }
        // A block of 4 KB shared by short ones, listed at its start; in steps of 16 bytes.
        3 => {
            const SHARED: usize = 4096;
            const LISTED: usize = 64;
            let entry = block + 12 + 5 * index;
            let (at, steps) = (byte(memos, entry)? * 16, byte(memos, entry + 1)?);
            let kept = steps.checked_sub(1)? * 16 + byte(memos, entry + 4)?;
            let within = index < LISTED && at >= 12 + 5 * LISTED && at.checked_add(length)? <= SHARED;
            (within && kept == length && short(memos, entry + 2)? == change).then_some(block + at)?
        }
        _ => return None,
    };
    memos.get(start..start.checked_add(length)?).filter(|words| words.starts_with(begun))
}

/// Reads every song of such a library (the two files' bytes, whole), handing each to `each` until
/// `until` says to stop, named by its record's number. An error is about a whole file; a damaged one is found out before any
/// song is handed on. When nothing tells the titles' letters for certain, gives one of them, to
/// be shown.
pub fn read_older_song_database(
    songs: &[u8],
    memos: &[u8],
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(CarriedSong),
) -> Result<Option<String>, Reason> {
    let table = Table::open(songs)?;
    let missing = |column: &str| Reason::NoColumn { table: "Songs".to_owned(), column: column.to_owned() };
    let texts = |name: &str| table.field(name).filter(|field| field.kind == TEXT);
    let title = texts("Title").ok_or_else(|| missing("Title"))?;
    let words = table
        .field("Words")
        .filter(|field| MEMOS.contains(&field.kind) && field.size >= POINTER)
        .ok_or_else(|| missing("Words"))?;
    let (author, copyright, administrator) = (texts("Author"), texts("Copyright"), texts("Administrator"));
    let (reference, vendor) = (texts("Song Number"), table.field("Vendor ID"));
    let record = table.field("RecID");
    let rows = table.rows(until)?;
    // Each song's words are its own bytes of the other file, so together they are no more than
    // it: many rows that name one long text would keep the reader busy for hours.
    let in_other_file = |row: &&[u8]| {
        let length = long(words.of(row), words.size - 6).unwrap_or(0);
        if length > words.size - POINTER { length } else { 0 }
    };
    if rows.iter().map(in_other_file).fold(0, usize::saturating_add) > memos.len() {
        return Err(Reason::OlderDamaged);
    }
    let details = [author, copyright, administrator];
    let lines: Vec<&[u8]> = rows
        .iter()
        .map(|row| title.text(row))
        .chain(rows.iter().flat_map(|row| details.iter().flatten().map(|field| field.text(row))))
        .filter(|line| says_a_letter(line))
        .collect();
    let song_words = |at: usize| {
        let kept = memo(words.of(rows.get(at)?), memos).filter(|kept| kept.len() as u64 <= LONGEST_WORDS)?;
        Some(rtf_paragraphs(kept).list.into_iter().map(|paragraph| paragraph.words).collect::<Vec<_>>().join("\n"))
    };
    let titles: Vec<&[u8]> = rows.iter().map(|row| title.text(row)).collect();
    let (page, sure) = page_of(&titles, &lines, &song_words, until);
    // (The titles come first of the lines.)
    let sample = lines.first().filter(|_| !sure).map(|line| one_line(&page.read(line)));

    let mut slides = 0;
    for (number, row) in rows.iter().enumerate() {
        if until() {
            break;
        }
        let said = |field: Option<&Field>| field.map(|field| one_line(&page.read(field.text(row)))).unwrap_or_default();
        let (year, mut publisher) = year_and_publisher(&said(copyright));
        if publisher.is_empty() {
            publisher = said(administrator);
        }
        let vendor = vendor.map(|field| field.number(row)).unwrap_or_default();
        let ccli_song = song_number(&said(reference), &vendor);
        let copyright = Copyright { artist: String::new(), author: said(author), publisher, year, ccli_song };
        let title = said(Some(title));
        let song = match memo(words.of(row), memos) {
            None => Err(NoWords::Damaged),
            Some(kept) if kept.len() as u64 > LONGEST_WORDS => Err(NoWords::TooLong),
            Some(kept) => song_of(Details { title: title.clone(), copyright }, kept),
        };
        let id = record.map(|field| field.number(row)).filter(|id| !id.is_empty());
        let stored = carried(id.unwrap_or_else(|| format!("row {number}")), title, song);
        slides += stored.song.as_ref().map_or(0, Presentation::slide_count);
        each(stored);
        if slides > ALL_SLIDES {
            return Err(Reason::TextTooLarge);
        }
    }
    Ok(sample)
}

/// Whether a line has a letter outside English. The signs of copyright and of a registered name
/// are the same bytes in both Windows pages, and no letter.
fn says_a_letter(line: &[u8]) -> bool {
    line.iter().any(|byte| *byte >= 0x80 && !matches!(byte, 0xa9 | 0xae))
}

/// The code pages such a library may be in: Windows's for Cyrillic and for Western letters, and
/// DOS's for the same two.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Page {
    Windows1251,
    Windows1252,
    Dos866,
    Dos437,
}

impl Page {
    const ALL: [Page; 4] = [Page::Windows1251, Page::Windows1252, Page::Dos866, Page::Dos437];

    fn read(self, bytes: &[u8]) -> String {
        const DOS_866: &str = "АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмноп░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀рстуфхцчшщъыьэюяЁёЄєЇїЎў°∙·√№¤■\u{a0}";
        const DOS_437: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";
        let dos =
            |half: &str, byte: u8| half.chars().nth(usize::from(byte & 0x7f)).unwrap_or(char::REPLACEMENT_CHARACTER);
        let letter = |byte: u8| match self {
            _ if byte < 0x80 => char::from(byte),
            Page::Windows1251 => windows_1251(byte),
            Page::Windows1252 => windows_1252(byte),
            Page::Dos866 => dos(DOS_866, byte),
            Page::Dos437 => dos(DOS_437, byte),
        };
        bytes.iter().map(|byte| letter(*byte)).collect()
    }
}

/// The library's code page, and whether the songs' own words settle it (or there is nothing to
/// settle). Each title's words with letters outside English are looked for among the words of its
/// song, whose letters are certain, under each page. `lines`: those of the songs' details that
/// have such letters.
fn page_of(
    titles: &[&[u8]],
    lines: &[&[u8]],
    song_words: &dyn Fn(usize) -> Option<String>,
    until: &dyn Fn() -> bool,
) -> (Page, bool) {
    // Titles enough to tell, however large the library.
    const ASKED: usize = 2_000;
    if lines.is_empty() {
        return (Page::Windows1252, true);
    }
    let split = |text: &str| -> HashSet<String> {
        text.to_lowercase().split(|c: char| !c.is_alphabetic()).map(str::to_owned).collect()
    };
    let mut votes: HashMap<Page, usize> = HashMap::new();
    for (at, title) in titles.iter().enumerate().filter(|(_, title)| says_a_letter(title)).take(ASKED) {
        if until() {
            break;
        }
        let Some(words) = song_words(at).map(|words| split(&words)) else { continue };
        for page in Page::ALL {
            let title = split(&page.read(title));
            let found =
                title.iter().filter(|word| !word.is_ascii() && word.chars().count() > 2 && words.contains(*word));
            *votes.entry(page).or_default() += found.count();
        }
    }
    let votes = |page: Page| votes.get(&page).copied().unwrap_or(0);
    let best = Page::ALL.into_iter().max_by_key(|page| votes(*page)).unwrap_or(Page::Windows1252);
    let next = Page::ALL.into_iter().filter(|page| *page != best).map(votes).max().unwrap_or(0);
    if votes(best) > 4 * next {
        return (best, true);
    }
    // Nothing settles it. A line of Cyrillic is nearly all such letters, one of a Western language
    // has a few; and of the two pages left, the one that makes more letters is the likelier.
    let bytes = || lines.iter().flat_map(|line| line.iter());
    let high = bytes().filter(|byte| **byte >= 0x80).count();
    let cyrillic = high > bytes().filter(|byte| byte.is_ascii_alphabetic()).count();
    let (windows, dos) = if cyrillic { (Page::Windows1251, Page::Dos866) } else { (Page::Windows1252, Page::Dos437) };
    let letters = |page: Page| -> usize {
        lines.iter().map(|line| page.read(line).chars().filter(|c| c.is_alphabetic()).count()).sum()
    };
    (if letters(dos) > letters(windows) { dos } else { windows }, false)
}

/// The two files made for tests, for other crates' tests too.
#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub mod example {
    use super::{LONG, MEMOS, TEXT};

    /// A song to put in the files, its details' bytes in whatever code page the test is of.
    #[derive(Clone, Default)]
    pub struct Song {
        pub title: Vec<u8>,
        pub author: Vec<u8>,
        pub copyright: Vec<u8>,
        pub number: Vec<u8>,
        pub vendor: i32,
        /// 0 for a song without one.
        pub record: i32,
        pub words: Vec<u8>,
    }

    /// The fields as the program has them (fewer of them), and how long a row is with them.
    const FIELDS: [(&str, u8, usize); 8] = [
        ("Title", TEXT, 50),
        ("Author", TEXT, 50),
        ("Copyright", TEXT, 100),
        ("Administrator", TEXT, 50),
        ("Words", MEMOS[0], WORDS),
        ("Song Number", TEXT, 10),
        ("Vendor ID", LONG, 4),
        ("RecID", LONG, 4),
    ];
    /// The width of the words' field, and where it is in a row.
    pub const WORDS: usize = 40;
    pub const WORDS_AT: usize = 250;
    pub const ROW: usize = WORDS_AT + WORDS + 18;
    pub const HEADER: usize = 2048;
    pub const BLOCK: usize = 4096;
    /// How many rows a block of these files has: fewer than fit, so that few songs make several.
    pub const IN_BLOCK: usize = 3;

    /// `Songs.DB` and `Songs.MB` of these songs. Words of up to 300 bytes go to blocks they
    /// share, longer ones have blocks of their own.
    pub fn files(songs: &[Song]) -> (Vec<u8>, Vec<u8>) {
        let mut memos = vec![0; BLOCK];
        // The shared block being filled, how many it has, and the next free step of 16 bytes.
        let mut shared: Option<(usize, usize, usize)> = None;
        let blocks = songs.len().div_ceil(IN_BLOCK);
        let mut table = header(songs.len(), blocks);
        for (index, some) in songs.chunks(IN_BLOCK).enumerate() {
            let next = if index + 1 < blocks { index + 2 } else { 0 };
            let mut block: Vec<u8> = Vec::new();
            for number in [next, index, (some.len() - 1) * ROW] {
                block.extend((number as u16).to_le_bytes());
            }
            for song in some {
                for (bytes, width) in [(&song.title, 50), (&song.author, 50), (&song.copyright, 100), (&Vec::new(), 50)]
                {
                    let mut bytes = bytes.clone();
                    bytes.resize(width, 0);
                    block.extend(bytes);
                }
                block.extend(field_of(&song.words, &mut memos, &mut shared));
                let mut number = song.number.clone();
                number.resize(10, 0);
                block.extend(number);
                block.extend((song.vendor ^ i32::MIN).to_be_bytes());
                block.extend((song.record ^ i32::MIN).to_be_bytes());
            }
            block.resize(BLOCK, 0);
            table.extend(block);
        }
        (table, memos)
    }

    fn header(rows: usize, blocks: usize) -> Vec<u8> {
        let mut out = vec![0; HEADER];
        let mut put = |at: usize, bytes: &[u8]| out[at..at + bytes.len()].copy_from_slice(bytes);
        put(0, &(ROW as u16).to_le_bytes());
        put(2, &(HEADER as u16).to_le_bytes());
        put(5, &[(BLOCK / 1024) as u8]);
        put(6, &(rows as u32).to_le_bytes());
        put(0x0c, &(blocks as u16).to_le_bytes());
        put(0x0e, &u16::from(blocks > 0).to_le_bytes());
        put(0x21, &(FIELDS.len() as u16).to_le_bytes());
        put(0x25, &0xff00_ff00_u32.to_le_bytes());
        put(0x39, &[12]);
        put(0x6a, &437_u16.to_le_bytes());
        let mut names = 0x78 + 6 * FIELDS.len() + 4 + 261;
        for (index, (name, kind, size)) in FIELDS.iter().enumerate() {
            put(0x78 + 2 * index, &[*kind, *size as u8]);
            put(names, name.as_bytes());
            names += name.len() + 1;
        }
        out
    }

    fn field_of(words: &[u8], memos: &mut Vec<u8>, shared: &mut Option<(usize, usize, usize)>) -> Vec<u8> {
        const CHANGE: u16 = 7;
        let mut field = words.to_vec();
        field.resize(WORDS - 10, 0);
        let length = words.len();
        let place = if length <= WORDS - 10 {
            0
        } else if length <= 300 {
            let steps = length.div_ceil(16);
            let (block, index, step) = match *shared {
                Some((block, index, step)) if index < 64 && step + steps <= BLOCK / 16 => (block, index, step),
                _ => {
                    let block = memos.len();
                    memos.resize(block + BLOCK, 0);
                    memos[block] = 3;
                    (block, 0, 21)
                }
            };
            *shared = Some((block, index + 1, step + steps));
            let entry = block + 12 + 5 * index;
            let [low, high] = CHANGE.to_le_bytes();
            let left = length - (steps - 1) * 16;
            memos[entry..entry + 5].copy_from_slice(&[step as u8, steps as u8, low, high, left as u8]);
            memos[block + step * 16..block + step * 16 + length].copy_from_slice(words);
            block | index
        } else {
            let block = memos.len();
            let kilobytes = (length + 9).div_ceil(BLOCK);
            memos.push(2);
            memos.extend((kilobytes as u16).to_le_bytes());
            memos.extend((length as u32).to_le_bytes());
            memos.extend(CHANGE.to_le_bytes());
            memos.extend(words);
            memos.resize(block + kilobytes * BLOCK, 0);
            block | 0xff
        };
        field.extend((place as u32).to_le_bytes());
        field.extend((length as u32).to_le_bytes());
        field.extend(CHANGE.to_le_bytes());
        field
    }
}

#[cfg(test)]
mod tests;
