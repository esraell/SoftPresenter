//! The song library of EasyWorship 2009 and older: `Songs.DB`, a Paradox table with a row for each
//! song, and `Songs.MB`, the file its long texts (the songs' words, as rich text) are kept in.
//!
//! The words are the same rich text the later versions keep, and are read by the same reader. What
//! letters they are in isn't said truly. The table names a page that isn't so (every file seen says
//! 437, whatever its letters are), and the words seen write a letter as a byte of a page they don't
//! name. So the page is worked out for the whole library: a title mostly repeats a line of its
//! song, and the page under which titles and words agree is the one. Words that don't name theirs
//! are told by their look (Cyrillic read as Western is whole words of accents), and leave it
//! uncertain, as does anything that points to another page. Then the likeliest is taken and the
//! caller is handed a line to show, so nobody finds wrong letters weeks later.
//!
//! Both files are strangers' files. Every length, block number and offset in them is checked
//! against the bytes there are, the chain of blocks may use none twice and has to come to the
//! number of songs the file says, and each song's words have to be where, as long and as begun as
//! its row says. A file that breaks one of these is refused, or the one song left out.
//!
//! Learnt from public descriptions of Paradox tables and from looking at such files, with no
//! other program's code.

use std::collections::HashSet;

use super::{ALL_SLIDES, Details, LONGEST_WORDS, NoWords, SONGS, carried, one_line, song_number, song_of};
use crate::carried::CarriedSong;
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
/// `until` says to stop, named by its record's number. An error is about a whole file; a damaged one is found out before any
/// song is handed on. When nothing tells the letters for certain, gives a title
/// (or another line that has such letters), to be shown.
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
    // Each song's words are its own bytes of the two files, so together they are no more than
    // those: many rows that name one long text would keep the reader busy for hours. (A row whose
    // words aren't where it says costs nothing, and only that song.)
    let lengths = rows.iter().map(|row| memo(words.of(row), memos).map_or(0, <[u8]>::len));
    if lengths.fold(0, usize::saturating_add) > memos.len().saturating_add(songs.len()) {
        return Err(Reason::OlderDamaged);
    }
    let details = [author, copyright, administrator];
    // Lines enough to tell, however many the library has.
    const LINES: usize = 2_000;
    let lines: Vec<&[u8]> = rows
        .iter()
        .map(|row| title.text(row))
        .chain(rows.iter().flat_map(|row| details.iter().flatten().map(|field| field.text(row))))
        .take_while(|_| !until())
        .filter(|line| says_a_letter(line))
        .take(LINES)
        .collect();
    let song_words = |at: usize| {
        let kept = memo(words.of(rows.get(at)?), memos).filter(|kept| kept.len() as u64 <= LONGEST_WORDS)?;
        Some(Words::of(kept, WESTERN))
    };
    let titles: Vec<&[u8]> = rows.iter().map(|row| title.text(row)).collect();
    let Found { page, mut unsure } = page_of(&titles, &lines, &song_words, until);
    let surely_cyrillic = unsure.is_none() && page.number == CYRILLIC;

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
        // A letter the page doesn't have. (In a title, the song is left out, and named.)
        let broken = |line: &&String| line.contains(char::REPLACEMENT_CHARACTER);
        if let Some(line) = [&copyright.author, &copyright.publisher].into_iter().find(broken) {
            unsure.get_or_insert_with(|| line.clone());
        }
        let title_tells = says_a_letter(title.text(row));
        let title = said(Some(title));
        let song = match memo(words.of(row), memos) {
            None => Err(NoWords::Damaged),
            Some(kept) if kept.len() as u64 > LONGEST_WORDS => Err(NoWords::TooLong),
            Some(kept) => {
                let Words { read, certain } = Words::of(kept, page.number);
                // Taken for Cyrillic by their look alone, in a library not known to be so.
                if unsure.is_none() && !certain && !surely_cyrillic && is_cyrillic(&read.list) {
                    let mut lines = read.list.iter().map(|paragraph| one_line(&paragraph.words));
                    unsure = if title_tells { Some(title.clone()) } else { lines.find(|line| !line.is_ascii()) };
                }
                song_of(Details { title: title.clone(), copyright }, &read)
            }
        };
        let id = record.map(|field| field.number(row)).filter(|id| !id.is_empty());
        let stored = carried(id.unwrap_or_else(|| format!("row {number}")), title, song);
        slides += stored.song.as_ref().map_or(0, Presentation::slide_count);
        each(stored);
        if slides > ALL_SLIDES {
            return Err(Reason::TextTooLarge);
        }
    }
    Ok(unsure)
}

/// Whether a line has a letter that tells the code pages apart: not the signs that are the same
/// byte in Windows's pages (a curly apostrophe, a dash).
fn says_a_letter(line: &[u8]) -> bool {
    line.iter().any(|byte| tells(*byte))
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
    /// Windows's pages, the likeliest first, and DOS's for Cyrillic and for Western letters.
    const ALL: [i64; 8] = [WESTERN, CYRILLIC, 1250, 1253, 1254, 1257, 866, 437];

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
    /// `library`: the page the library was found to be in. Where nothing says a page and the words
    /// would be whole words of accents, they are Cyrillic, whatever the library is.
    fn of(kept: &[u8], library: i64) -> Words {
        let read = rtf_paragraphs(kept);
        if !read.unsaid_page {
            return Words { read, certain: true };
        }
        let cyrillic = rtf_paragraphs_in(kept, CYRILLIC);
        let read = if is_cyrillic(&cyrillic.list) {
            cyrillic
        } else if (1250..=1257).contains(&library) && library != WESTERN && library != CYRILLIC {
            rtf_paragraphs_in(kept, library)
        } else {
            read
        };
        Words { read, certain: false }
    }
}

/// Whether words whose code page isn't said, read here as Cyrillic, are that: whole words of such
/// letters, where a Western language has one or two among plain ones.
fn is_cyrillic(list: &[Paragraph]) -> bool {
    let (mut whole, mut mixed) = (0_usize, 0_usize);
    for word in list.iter().flat_map(|paragraph| paragraph.words.split(|c: char| !c.is_alphabetic())) {
        let letters = word.chars().count();
        let cyrillic = word.chars().filter(|c| ('\u{400}'..='\u{4ff}').contains(c)).count();
        if letters > 2 && cyrillic == letters {
            whole += 1;
        } else if cyrillic > 0 && word.contains(|c: char| c.is_ascii_alphabetic()) {
            mixed += 1;
        }
    }
    whole > mixed
}

/// The words of a text that have a letter outside English, of three letters or more.
fn telling_words(text: &str) -> HashSet<String> {
    let words = text.split(|c: char| !c.is_alphabetic());
    words.filter(|word| !word.is_ascii() && word.chars().count() > 2).map(str::to_lowercase).collect()
}

/// What the library's code page was found to be. `unsure`: one of its lines to show, when that
/// isn't certain.
struct Found {
    page: Page,
    unsure: Option<String>,
}

/// Finds the library's code page. Each title's words with letters outside English are looked for
/// among the words of its song under each page, and the page most are found under is taken. It is
/// certain only when words whose own letters are certain say so, no title is found better under
/// another page, few of the words looked for are missing, and no page as good would read any of the
/// `lines` otherwise. `lines`: those of the songs' details that have such letters, titles first.
fn page_of(
    titles: &[&[u8]],
    lines: &[&[u8]],
    song_words: &dyn Fn(usize) -> Option<Words>,
    until: &dyn Fn() -> bool,
) -> Found {
    // Titles enough to tell, however large the library.
    const ASKED: usize = 2_000;
    // One word in so many may be missing: a title need not be a line of its song.
    const MISSING: usize = 4;
    let mut pages: Vec<Page> = Page::ALL.into_iter().map(Page::of).collect();
    let count = pages.len();
    // For each title asked, how many of its words each page finds, and how many it doesn't.
    let mut asked: Vec<(&[u8], Vec<(usize, usize)>)> = Vec::new();
    let mut certain = vec![0_usize; count];
    // The letters the songs' words have.
    let mut known: HashSet<char> = HashSet::new();
    let has_high = |title: &[u8]| title.iter().any(|byte| *byte >= 0x80);
    for (at, title) in titles.iter().enumerate().filter(|(_, title)| has_high(title)).take(ASKED) {
        if until() {
            break;
        }
        let Some(words) = song_words(at) else { continue };
        let text = words.read.list.iter().map(|paragraph| paragraph.words.as_str()).collect::<Vec<_>>().join("\n");
        known.extend(text.chars().filter(|c| !c.is_ascii() && c.is_alphabetic()).flat_map(char::to_lowercase));
        let there = telling_words(&text);
        let mut found = Vec::with_capacity(count);
        for page in &pages {
            let looked_for = telling_words(&page.read(title));
            let hits = looked_for.intersection(&there).count();
            found.push((hits, looked_for.len() - hits));
        }
        if words.certain {
            certain.iter_mut().zip(&found).for_each(|(sum, (hits, _))| *sum += hits);
        }
        asked.push((title, found));
    }
    let hits: Vec<usize> = (0..count).map(|page| asked.iter().map(|(_, found)| found[page].0).sum()).collect();
    // Letters the songs' words never have: a sign that a page reads the lines wrongly.
    let strange: Vec<usize> = pages
        .iter()
        .map(|page| {
            let telling = lines.iter().flat_map(|line| line.iter()).filter(|byte| tells(**byte));
            telling.filter(|byte| !page.letter(**byte).to_lowercase().all(|c| known.contains(&c))).count()
        })
        .collect();
    let most = hits.iter().copied().max().unwrap_or(0);
    if most == 0 && lines.is_empty() {
        // Nothing but signs, if that: the same in all of Windows's pages.
        return Found { page: Page::of(WESTERN), unsure: None };
    }
    // (Of equals the first, so the likeliest.)
    let best = if most > 0 {
        (0..count).filter(|page| hits[*page] == most).min_by_key(|page| strange[*page])
    } else {
        let likeliest = likeliest(&pages, lines);
        (0..count).find(|page| strange[*page] == 0).or_else(|| pages.iter().position(|page| page.number == likeliest))
    };
    let best = best.unwrap_or(0);
    // What speaks against it, the first of these to be shown.
    let mut against: Option<&[u8]> = None;
    let mut missing = (0, None);
    for (title, found) in &asked {
        if found.iter().any(|(hits, _)| *hits > found[best].0) {
            against = against.or(Some(title));
        }
        if found[best].0 > 0 && found[best].1 > 0 {
            missing = (missing.0 + found[best].1, missing.1.or(Some(*title)));
        }
    }
    if missing.0 * MISSING > most {
        against = against.or(missing.1);
    }
    for rival in (0..count).filter(|page| *page != best && hits[*page] == most && strange[*page] == strange[best]) {
        let differs = |byte: &u8| tells(*byte) && pages[rival].letter(*byte) != pages[best].letter(*byte);
        against = against.or_else(|| lines.iter().copied().find(|line| line.iter().any(differs)));
    }
    if certain[best] == 0 {
        against = against.or(lines.first().copied());
    }
    let page = pages.swap_remove(best);
    let unsure = against.map(|line| one_line(&page.read(line)));
    Found { page, unsure }
}

/// The likeliest page of lines nothing else tells of. A line of Cyrillic is nearly all letters
/// outside English, one of a Western language has a few. A DOS page has to make clearly more
/// letters of them than Windows's does, as it has letters where Windows has signs.
fn likeliest(pages: &[Page], lines: &[&[u8]]) -> i64 {
    let bytes = || lines.iter().flat_map(|line| line.iter().copied());
    let cyrillic = bytes().filter(|byte| tells(*byte)).count() > bytes().filter(u8::is_ascii_alphabetic).count();
    let counts = |byte: u8| if cyrillic { byte >= 0x80 } else { tells(byte) };
    let letters = |number: i64| {
        let page = pages.iter().find(|page| page.number == number);
        page.map_or(0, |page| bytes().filter(|byte| counts(*byte) && page.letter(*byte).is_alphabetic()).count())
    };
    let (windows, dos) = if cyrillic { (CYRILLIC, 866) } else { (WESTERN, 437) };
    if letters(dos) * 4 > letters(windows) * 5 { dos } else { windows }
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
