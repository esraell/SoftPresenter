//! The song library of EasyWorship 2009 and older: `Songs.DB`, a Paradox table with a row for each
//! song, and `Songs.MB`, the file its long texts (the songs' words, as rich text) are kept in.
//!
//! The words are the same rich text the later versions keep, and are read by the same reader. What
//! letters they are in isn't said truly. The table names a page that isn't so (every file seen says
//! 437, whatever its letters are), and the words seen write a letter as a byte of a page they don't
//! name. So nothing is called certain but plain letters and words that name their page. Everything
//! else is a guess, made song by song (a library has songs of several languages), and the caller is
//! told how many songs were guessed at and handed a line to show, so nobody finds wrong letters
//! weeks later.
//!
//! Both files are strangers' files. Every length, block number and offset in them is checked
//! against the bytes there are, the chain of blocks may use none twice and has to come to the
//! number of songs the file says, and each song's words have to be where, as long and as begun as
//! its row says. A file that breaks one of these is refused, or the one song left out.
//!
//! Learnt from public descriptions of Paradox tables and from looking at such files, with no
//! other program's code.

use std::cmp::Ordering;
use std::collections::HashSet;

use super::{ALL_SLIDES, Details, LONGEST_WORDS, NoWords, SONGS, carried, one_line, song_number, song_of};
use crate::carried::{CarriedSong, Said};
use crate::import::year_and_publisher;
use crate::reason::Reason;
use crate::rtf::{Paragraph, Paragraphs, is_shared_sign, letter, rtf_paragraphs, rtf_paragraphs_in};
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
            (SHORT, &[0, 0]) | (LONG | COUNTER, &[0, 0, 0, 0]) => String::new(),
            (SHORT, &[a, b]) => (i16::from_be_bytes([a, b]) ^ i16::MIN).to_string(),
            (LONG | COUNTER, &[a, b, c, d]) => (i32::from_be_bytes([a, b, c, d]) ^ i32::MIN).to_string(),
            _ => String::new(),
        }
    }
}

/// The kinds of field read: text of a fixed width, whole numbers, and long text kept in the
/// other file.
const TEXT: u8 = 1;
const SHORT: u8 = 3;
const LONG: u8 = 4;
/// A whole number the table counts up by itself.
const COUNTER: u8 = 22;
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
            // (Of the last step: 1 to 16, where a full one might as well be 0.)
            let last = byte(memos, entry + 4).map(|last| if last == 0 { 16 } else { last })?;
            let kept = steps.checked_sub(1)? * 16 + last;
            let within = index < LISTED && at >= 12 + 5 * LISTED && at.checked_add(length)? <= SHARED;
            (within && kept == length && short(memos, entry + 2)? == change).then_some(block + at)?
        }
        _ => return None,
    };
    memos.get(start..start.checked_add(length)?).filter(|words| words.starts_with(begun))
}

/// Reads every song of such a library (the two files' bytes, whole), handing each to `each` until
/// `until` says to stop, named by its record's number. An error is about a whole file; a damaged
/// one is found out before any song is handed on. Gives how many songs have letters that had to be
/// guessed, if any, with a line of one of them.
pub fn read_older_song_database(
    songs: &[u8],
    memos: &[u8],
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(CarriedSong),
) -> Result<Option<Said>, Reason> {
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
    // Each song's words are its own bytes of the two files, so together they are no more than
    // those: many rows that name one long text would keep the reader busy for hours. (A row whose
    // words aren't where it says costs nothing, and only that song.)
    let lengths = rows.iter().map(|row| memo(words.of(row), memos).map_or(0, <[u8]>::len));
    if lengths.fold(0, usize::saturating_add) > memos.len().saturating_add(songs.len()) {
        return Err(Reason::OlderDamaged);
    }
    let kept = |at: usize| memo(words.of(rows[at]), memos);
    let titles: Vec<&[u8]> = rows.iter().map(|row| title.text(row)).collect();
    let song_words = |at: usize| {
        let kept = kept(at).filter(|kept| kept.len() as u64 <= LONGEST_WORDS)?;
        Some(Words::of(kept, WESTERN, CYRILLIC))
    };
    let pages = Pages::of(&titles, &song_words, until);

    let (mut slides, mut guessed, mut example) = (0, 0, None);
    let mut named = HashSet::new();
    for (number, row) in rows.iter().enumerate() {
        if until() {
            break;
        }
        let read = match kept(number) {
            None => Err(NoWords::Damaged),
            Some(kept) if kept.len() as u64 > LONGEST_WORDS => Err(NoWords::TooLong),
            Some(kept) => Ok(Words::of(kept, pages.latin().number, pages.other().number)),
        };
        let page = pages.of_title(title.text(row), read.as_ref().ok());
        let line_of = |field: Option<&Field>| {
            field.map(|field| one_line(&pages.of_line(field.text(row), page).read(field.text(row)))).unwrap_or_default()
        };
        let title_said = one_line(&pages.all[page].read(title.text(row)));
        let (author_said, administrator_said) = (line_of(author), line_of(administrator));
        let (year, mut publisher) = year_and_publisher(&line_of(copyright));
        if publisher.is_empty() {
            publisher.clone_from(&administrator_said);
        }
        // Guessed at, and a line to show for it: the title when it has such letters.
        let tells = |field: Option<&Field>| field.is_some_and(|field| says_a_letter(field.text(row)));
        let title_tells = tells(Some(title));
        let words_guessed = read.as_ref().is_ok_and(|words| !words.certain);
        if title_tells || words_guessed || [author, copyright, administrator].into_iter().any(tells) {
            guessed += 1;
            example = example.or_else(|| {
                let of_words = read.as_ref().ok().filter(|_| words_guessed);
                let mut lines =
                    of_words.into_iter().flat_map(|words| &words.read.list).map(|line| one_line(&line.words));
                let line = if title_tells { Some(title_said.clone()) } else { lines.find(|line| !line.is_ascii()) };
                let details = [&author_said, &publisher, &administrator_said];
                line.or_else(|| details.into_iter().find(|line| !line.is_ascii()).cloned())
            });
        }
        let vendor = vendor.map(|field| field.number(row)).unwrap_or_default();
        let ccli_song = song_number(&line_of(reference), &vendor);
        let copyright = Copyright { artist: String::new(), author: author_said, publisher, year, ccli_song };
        let song = read.and_then(|words| song_of(Details { title: title_said.clone(), copyright }, &words.read));
        // By its record's number, where it has one that no song before it had.
        let id = record.map(|field| field.number(row)).filter(|id| !id.is_empty() && id != "0");
        let id = id.filter(|id| named.insert(id.clone())).unwrap_or_else(|| format!("row {number}"));
        let stored = carried(id, title_said, song);
        slides += stored.song.as_ref().map_or(0, Presentation::slide_count);
        each(stored);
        if slides > ALL_SLIDES {
            return Err(Reason::TextTooLarge);
        }
    }
    /// The longest line given to show, in letters.
    const EXAMPLE: usize = 60;
    Ok((guessed > 0).then(|| Said::UnsureLetters {
        songs: guessed,
        example: example.unwrap_or_default().chars().take(EXAMPLE).collect(),
    }))
}

/// Whether a line has a letter that tells the code pages apart: not the signs that are the same
/// byte in Windows's pages (a curly apostrophe, a dash), but where no such sign stands: a low or a
/// closing quotation mark, a dagger, a bullet and their like within a word are letters of a DOS
/// page ("Hören", whose second letter is Windows's closing mark), as is a low one after a word
/// ("Café").
fn says_a_letter(line: &[u8]) -> bool {
    let plain = |at: Option<usize>| at.and_then(|at| line.get(at)).is_some_and(u8::is_ascii_alphabetic);
    line.iter().enumerate().any(|(at, byte)| match byte {
        0x82 => plain(at.checked_sub(1)),
        0x84 | 0x86 | 0x87 | 0x89 | 0x8b | 0x94 | 0x95 | 0x99 => plain(at.checked_sub(1)) && plain(Some(at + 1)),
        byte => tells(*byte),
    })
}

fn tells(byte: u8) -> bool {
    byte >= 0x80 && !is_shared_sign(byte)
}

/// A code page such a library may be in: its number, and its letters from 128 up.
struct Page {
    number: i64,
    high: [char; 128],
}

impl Page {
    fn of(number: i64) -> Page {
        const DOS_866: &str = "АБВГДЕЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдежзийклмноп░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀рстуфхцчшщъыьэюяЁёЄєЇїЎў°∙·√№¤■\u{a0}";
        const DOS_437: &str = "ÇüéâäàåçêëèïîìÄÅÉæÆôöòûùÿÖÜ¢£¥₧ƒáíóúñÑªº¿⌐¬½¼¡«»░▒▓│┤╡╢╖╕╣║╗╝╜╛┐└┴┬├─┼╞╟╚╔╩╦╠═╬╧╨╤╥╙╘╒╓╫╪┘┌█▄▌▐▀αßΓπΣσµτΦΘΩδ∞φε∩≡±≥≤⌠⌡÷≈°∙·√ⁿ²■\u{a0}";
        let mut high = [char::REPLACEMENT_CHARACTER; 128];
        match number {
            866 => high.iter_mut().zip(DOS_866.chars()).for_each(|(at, c)| *at = c),
            437 => high.iter_mut().zip(DOS_437.chars()).for_each(|(at, c)| *at = c),
            _ => high.iter_mut().zip(0x80..=0xff).for_each(|(at, byte)| *at = letter(number, byte).0),
        }
        Page { number, high }
    }

    fn letter(&self, byte: u8) -> char {
        if byte < 0x80 { char::from(byte) } else { self.high[usize::from(byte & 0x7f)] }
    }

    fn read(&self, bytes: &[u8]) -> String {
        bytes.iter().map(|byte| self.letter(*byte)).collect()
    }

    /// How many of a title's telling words are among those of its song, read in this page.
    fn hits(&self, title: &[u8], there: &HashSet<String>) -> usize {
        telling_words(&self.read(title)).intersection(there).count()
    }
}

const WESTERN: i64 = 1252;
const CYRILLIC: i64 = 1251;

/// A song's words as they are read, and whether the document says what its letters are. (In the
/// files seen it doesn't: they are bytes in a font of no character set.)
struct Words {
    read: Paragraphs,
    certain: bool,
}

impl Words {
    /// `latin` and `other`: the library's pages for each look the letters may have, where the
    /// document names none.
    fn of(kept: &[u8], latin: i64, other: i64) -> Words {
        // Rich text is Windows's own, whatever the titles are in.
        let windows = |page: i64, or: i64| if page < 1000 { or } else { page };
        let read = rtf_paragraphs(kept);
        if !read.unsaid_page {
            return Words { read, certain: true };
        }
        let cyrillic = rtf_paragraphs_in(kept, CYRILLIC);
        let page = match look_of_words(&cyrillic.list) {
            Some(Look::Other) => windows(other, CYRILLIC),
            _ => windows(latin, WESTERN),
        };
        let read = match page {
            WESTERN => read,
            CYRILLIC => cyrillic,
            page => rtf_paragraphs_in(kept, page),
        };
        Words { read, certain: false }
    }

    fn telling(&self) -> HashSet<String> {
        self.read.list.iter().flat_map(|paragraph| telling_words(&paragraph.words)).collect()
    }
}

/// How the letters outside English lie in a text, by which its alphabet is told: among plain ones
/// (a Western language has one or two in a word), or as whole words (Cyrillic, Greek).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Latin,
    Other,
}

/// What a letter or byte is to its word.
#[derive(Clone, Copy)]
enum Part {
    Plain,
    Outside,
    /// Between two words.
    Between,
    /// Nothing that tells.
    Sign,
}

/// The look of most words of a text; `None` when none tells.
fn look(parts: impl Iterator<Item = Part>) -> Option<Look> {
    let (mut latin, mut other) = (0_usize, 0_usize);
    let (mut plain, mut outside) = (0_usize, 0_usize);
    for part in parts.chain([Part::Between]) {
        match part {
            Part::Plain => plain += 1,
            Part::Outside => outside += 1,
            Part::Sign => {}
            Part::Between => {
                match (plain, outside) {
                    (0, 2..) => other += 1,
                    (1.., 1..) => latin += 1,
                    _ => {}
                }
                (plain, outside) = (0, 0);
            }
        }
    }
    match latin.cmp(&other) {
        Ordering::Greater => Some(Look::Latin),
        Ordering::Less => Some(Look::Other),
        Ordering::Equal => None,
    }
}

/// The look of a line whose page isn't known.
fn look_of_line(line: &[u8]) -> Option<Look> {
    look(line.iter().map(|byte| match byte {
        byte if byte.is_ascii_alphabetic() => Part::Plain,
        // (Within a word, as in "l'été".)
        b'\'' => Part::Sign,
        0..0x80 => Part::Between,
        byte if tells(*byte) => Part::Outside,
        _ => Part::Sign,
    }))
}

/// The look of words, read rightly or as Cyrillic.
fn look_of_words(list: &[Paragraph]) -> Option<Look> {
    let letters = list.iter().flat_map(|paragraph| paragraph.words.chars().chain(['\n']));
    look(letters.map(|c| match c {
        // Greek and Cyrillic.
        '\u{370}'..='\u{52f}' => Part::Outside,
        '\'' => Part::Sign,
        c if c.is_alphabetic() => Part::Plain,
        c if c.is_ascii() => Part::Between,
        _ => Part::Sign,
    }))
}

/// The words of a text that have a letter outside English, of three letters or more.
fn telling_words(text: &str) -> HashSet<String> {
    let words = text.split(|c: char| !c.is_alphabetic());
    words.filter(|word| !word.is_ascii() && word.chars().count() > 2).map(str::to_lowercase).collect()
}

/// The code pages, and which of them the library's lines are likeliest in: one for each look, as a
/// library has songs of several languages.
struct Pages {
    all: Vec<Page>,
    latin: usize,
    other: usize,
}

impl Pages {
    /// Windows's pages of each look, the likeliest first, and DOS's.
    const LATIN: [i64; 5] = [WESTERN, 1250, 1254, 1257, 437];
    const OTHER: [i64; 3] = [CYRILLIC, 1253, 866];

    /// Each title's words with letters outside English are looked for among the words of its song
    /// under each page. Of each look, the page most are found under is taken, where words that name
    /// their letters go before those that were guessed at themselves.
    fn of(titles: &[&[u8]], song_words: &dyn Fn(usize) -> Option<Words>, until: &dyn Fn() -> bool) -> Pages {
        // Titles enough to tell, however large the library.
        const ASKED: usize = 2_000;
        let all: Vec<Page> = Self::LATIN.into_iter().chain(Self::OTHER).map(Page::of).collect();
        let mut found = vec![(0_usize, 0_usize); all.len()];
        let asked = titles.iter().enumerate().filter(|(_, title)| title.iter().any(|byte| *byte >= 0x80));
        for (at, title) in asked.take(ASKED) {
            if until() {
                break;
            }
            let Some(words) = song_words(at) else { continue };
            let there = words.telling();
            for (page, (certain, guessed)) in all.iter().zip(&mut found) {
                let hits = page.hits(title, &there);
                if words.certain { *certain += hits } else { *guessed += hits }
            }
        }
        let best = |from: usize, to: usize, look: Look| {
            let most = (from..to).map(|at| found[at]).max().unwrap_or_default();
            if most != (0, 0) {
                return (from..to).find(|at| found[*at] == most).unwrap_or(from);
            }
            // Nothing found: Windows's, but where DOS's makes clearly more letters of the titles
            // (it has letters where Windows has signs).
            let dos = to - 1;
            let bytes = || {
                let lines = titles.iter().filter(|title| look_of_line(title) == Some(look)).take(ASKED);
                lines
                    .flat_map(|title| title.iter())
                    .filter(|byte| **byte >= 0x80 && (look == Look::Other || tells(**byte)))
            };
            let letters = |at: usize| bytes().filter(|byte| all[at].letter(**byte).is_alphabetic()).count();
            if letters(dos) * 4 > letters(from) * 5 { dos } else { from }
        };
        let latin = best(0, Self::LATIN.len(), Look::Latin);
        let other = best(Self::LATIN.len(), all.len(), Look::Other);
        Pages { all, latin, other }
    }

    fn latin(&self) -> &Page {
        &self.all[self.latin]
    }

    fn other(&self) -> &Page {
        &self.all[self.other]
    }

    /// The page of a song's title: the one most of its words are found under in its song, or else
    /// the library's for its look.
    fn of_title(&self, title: &[u8], words: Option<&Words>) -> usize {
        if title.is_ascii() {
            return self.latin;
        }
        let look = look_of_line(title).or_else(|| look_of_words(&words?.read.list));
        let library = if look == Some(Look::Other) { self.other } else { self.latin };
        let there = words.map(Words::telling).unwrap_or_default();
        let hits: Vec<usize> = self.all.iter().map(|page| page.hits(title, &there)).collect();
        let most = hits.iter().copied().max().unwrap_or(0);
        if hits[library] == most { library } else { hits.iter().position(|hits| *hits == most).unwrap_or(library) }
    }

    /// The page of another line of the song: its title's, unless its look is another.
    fn of_line(&self, line: &[u8], title: usize) -> &Page {
        let titles_look = if title < Self::LATIN.len() { Look::Latin } else { Look::Other };
        match look_of_line(line) {
            Some(Look::Latin) if titles_look != Look::Latin => self.latin(),
            Some(Look::Other) if titles_look != Look::Other => self.other(),
            _ => &self.all[title],
        }
    }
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
