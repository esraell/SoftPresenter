//! What the readers of other programs' song files share: the count of what a file holds that
//! doesn't come across, XML read within limits, and a line or a name made safe to show.

use crate::carried::{LeftBehind, LeftKind};
use crate::import::{windows_1251, windows_1252};
use crate::{Reason, decode_text};

/// The name of a song's part in the language the app speaks: `"verse"` and its number give
/// "Verse 2". The kinds are `verse`, `chorus`, `bridge`, `prechorus`, `ending`, `intro`, `outro`
/// and `tag`.
pub type PartNames<'a> = &'a dyn Fn(&'static str, Option<u32>) -> String;

/// The most slides one song gives.
pub(crate) const MOST_SLIDES: usize = 2_000;
/// The most text one song gives, in bytes. A slide can be used by many parts, so it is added up
/// before the slides are made.
pub(crate) const MOST_TEXT: usize = 4 * 1024 * 1024;
/// The most parts an order of singing has.
pub(crate) const MOST_IN_ORDER: usize = 2_000;

/// The most names kept with a kind that is left behind, and the most letters of one.
const NAMES: usize = 5;
const LONGEST_NAME: usize = 60;

/// Counts what a file holds that doesn't come across, by kind.
#[derive(Default)]
pub(crate) struct Tally(Vec<LeftBehind>);

impl Tally {
    pub fn add(&mut self, kind: LeftKind, count: usize) {
        if count > 0 {
            self.of(kind).count += count;
        }
    }

    /// One more of a kind, with a name a person would look for it by.
    pub fn named(&mut self, kind: LeftKind, name: &str) {
        let left = self.of(kind);
        left.count += 1;
        let name = short_name(name);
        if left.names.len() < NAMES && !name.is_empty() && !left.names.contains(&name) {
            left.names.push(name);
        }
    }

    fn of(&mut self, kind: LeftKind) -> &mut LeftBehind {
        let at = self.0.iter().position(|left| left.kind == kind).unwrap_or(self.0.len());
        if at == self.0.len() {
            self.0.push(LeftBehind { kind, count: 0, names: Vec::new() });
        }
        &mut self.0[at]
    }

    /// The kinds counted, in the order the report has them.
    pub fn done(mut self) -> Vec<LeftBehind> {
        self.0.sort_by_key(|left| left.kind);
        self.0
    }
}

/// Text as one tidy line: breaks and other signs that aren't letters as spaces, one at a time.
pub(crate) fn one_line(text: &str) -> String {
    let spaced: String = text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The most letters of a title, or of another detail of a song.
const LONGEST_DETAIL: usize = 1_000;

/// A detail of a song on one line; one that is longer than any is cut, and counted.
pub(crate) fn detail(text: &str, tally: &mut Tally) -> String {
    let mut letters = text.trim().chars();
    let start: String = letters.by_ref().take(LONGEST_DETAIL).collect();
    tally.add(LeftKind::Cut, usize::from(letters.next().is_some()));
    one_line(&start)
}

/// The song's number in the CCLI catalogue, from a field a person fills in, which may hold anything:
/// only what looks like that number is taken, 4 to 8 digits, written together or apart, with nothing
/// before them but a word for it ("CCLI No. 1234567"). Any other is counted.
pub(crate) fn ccli_number(field: &str, tally: &mut Tally) -> String {
    const WORDS: [&str; 5] = ["ccli", "song", "no", "nr", "number"];
    let field = field.trim();
    let (before, number) = field.split_at(field.find(|c: char| c.is_ascii_digit()).unwrap_or(field.len()));
    let before = before.to_lowercase();
    let mut words = before.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
    let digits: String = number.chars().filter(char::is_ascii_digit).take(9).collect();
    let is_one = words.all(|word| WORDS.contains(&word))
        && number.chars().all(|c| c.is_ascii_digit() || matches!(c, ' ' | '-' | '.'))
        && (4..=8).contains(&digits.len())
        && !digits.starts_with('0');
    if is_one {
        return digits;
    }
    tally.add(LeftKind::Notes, usize::from(!field.is_empty()));
    String::new()
}

/// A name on one line, no longer than a name is.
pub(crate) fn short_name(name: &str) -> String {
    // (Only so much of it is looked at: a file may give a name of megabytes.)
    let start: String = name.trim_start().chars().take(LONGEST_NAME * 4).collect();
    one_line(&start).chars().take(LONGEST_NAME).collect::<String>().trim_end().to_owned()
}

/// Text that is Unicode by its format, as JSON is: UTF-8, or UTF-16 with its mark. What can't be read
/// is U+FFFD, so that a song says its letters are broken; an older encoding is never guessed at.
pub fn decode_unicode(bytes: &[u8]) -> String {
    const MARKS: [&[u8]; 3] = [&[0xef, 0xbb, 0xbf], &[0xff, 0xfe], &[0xfe, 0xff]];
    if MARKS.iter().any(|mark| bytes.starts_with(mark)) {
        decode_text(bytes)
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// The text of an XML file, in the encoding it says it has: UTF-8 when it says none, as XML has it.
/// Of an encoding not known here only the letters every one of them shares are read, and the others
/// are U+FFFD. A file can say an older encoding and be in UTF-8, as one saved again by another
/// program is: letters past the plain ones that are right as UTF-8 are that, as an older encoding's
/// hardly ever make it by chance.
pub fn decode_xml(bytes: &[u8]) -> String {
    let each = |letter: fn(u8) -> char| bytes.iter().map(|byte| letter(*byte)).collect();
    if !bytes.is_ascii() && std::str::from_utf8(bytes).is_ok() {
        return decode_unicode(bytes);
    }
    match encoding_said(bytes).as_deref() {
        None | Some("utf-8" | "utf8" | "utf-16" | "us-ascii" | "ascii") => decode_unicode(bytes),
        Some("windows-1251" | "cp1251") => each(windows_1251),
        Some("windows-1252" | "cp1252" | "iso-8859-1" | "latin1") => each(windows_1252),
        Some(_) => each(|byte| if byte.is_ascii() { char::from(byte) } else { char::REPLACEMENT_CHARACTER }),
    }
}

/// The encoding an XML file's first line names, in small letters.
fn encoding_said(bytes: &[u8]) -> Option<String> {
    let head = String::from_utf8_lossy(bytes.get(..256).unwrap_or(bytes)).to_lowercase();
    let (line, _) = head.strip_prefix("<?xml")?.split_once("?>")?;
    let (_, said) = line.split_once("encoding")?;
    let said = said.trim_start().strip_prefix('=')?.trim_start();
    let quote = said.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    said.strip_prefix(quote)?.split_once(quote).map(|(name, _)| name.trim().to_owned())
}

/// Whether a path is on another computer (`//server/share`, with either slash): only opening it would
/// reach out to whatever computer a file names.
pub(crate) fn is_on_server(path: &str) -> bool {
    matches!(path.as_bytes(), [b'/' | b'\\', b'/' | b'\\', ..])
}

/// The last part of a path of any system.
pub(crate) fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The most nodes (elements and pieces of text), namespace declarations and attributes a song's
/// XML has. The last two are counted before it is read: the time the XML reader takes grows with
/// their square.
const MOST_NODES: u32 = 100_000;
const MOST_NAMESPACES: usize = 64;
const MOST_ATTRIBUTES: usize = 10_000;
/// How many elements deep a song's XML goes: the forms read here go six deep. What is asked of an
/// element and of each one above it (all the text inside, say) then stays in bounds.
const MOST_DEEP: usize = 32;

/// A song's XML, within limits. A document type is refused, so no entity of its own is expanded
/// and nothing is fetched.
pub(crate) fn song_xml(text: &str) -> Result<roxmltree::Document<'_>, Reason> {
    if text.matches("xmlns").count() > MOST_NAMESPACES
        || text.bytes().filter(|byte| *byte == b'=').count() > MOST_ATTRIBUTES
    {
        return Err(Reason::DocumentTooLarge);
    }
    let options =
        roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: MOST_NODES, ..roxmltree::ParsingOptions::default() };
    let document = roxmltree::Document::parse_with_options(text, options).map_err(|error| match error {
        roxmltree::Error::NodesLimitReached => Reason::DocumentTooLarge,
        _ => Reason::DocumentDamaged,
    })?;
    if is_deeper_than(&document, MOST_DEEP) { Err(Reason::DocumentTooLarge) } else { Ok(document) }
}

/// Whether an element of the document is inside `most` others or more. One walk, without recursion,
/// that keeps the depth as it goes and ends at the first such element.
fn is_deeper_than(document: &roxmltree::Document, most: usize) -> bool {
    let mut node = document.root();
    let mut depth = 0;
    loop {
        if node.is_element() && depth > most {
            return true;
        }
        if let Some(child) = node.first_child() {
            node = child;
            depth += 1;
            continue;
        }
        // The next beside it, or beside the nearest one above that has another.
        node = loop {
            if let Some(next) = node.next_sibling() {
                break next;
            }
            let Some(above) = node.parent() else { return false };
            node = above;
            depth -= 1;
        };
    }
}

/// All the text in an element, its descendants' too, in order. Walked without recursion.
pub(crate) fn text_in(node: roxmltree::Node) -> String {
    node.descendants().filter(|inside| inside.is_text()).filter_map(|text| text.text()).collect()
}

/// Whether an element holds anything: words, elements or attributes.
pub(crate) fn holds_something(node: roxmltree::Node) -> bool {
    node.attributes().next().is_some()
        || node.children().any(|child| child.is_element() || child.text().is_some_and(|text| !text.trim().is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_is_read_in_the_encoding_it_names() {
        let named = |encoding: &str, words: &[u8]| {
            let mut bytes = format!("<?xml version=\"1.0\" encoding=\"{encoding}\"?>").into_bytes();
            bytes.extend(words);
            decode_xml(&bytes).split_once("?>").unwrap().1.to_owned()
        };
        // "Мир", beside far more plain letters than a guess would take for Russian.
        assert_eq!(named("windows-1251", b"Light and peace \xcc\xe8\xf0"), "Light and peace Мир");
        assert_eq!(named("Windows-1251", b"\xcc\xe8\xf0"), "Мир");
        assert_eq!(named("ISO-8859-1", b"Fa\xe7ade"), "Façade");
        assert_eq!(named("windows-1250", b"P\xedse\xf2 one"), "P\u{fffd}se\u{fffd} one");
        assert_eq!(named("UTF-8", b"\xd0\x9c\xd0\xb8\xd1 r"), "Ми\u{fffd} r", "one letter cut");
        assert_eq!(decode_xml(b"<a>\xcc</a>"), "<a>\u{fffd}</a>", "UTF-8 when none is named");
        assert_eq!(decode_xml(&[0xff, 0xfe, b'<', 0, 0x1c, 0x04]), "<М");
        assert_eq!(decode_unicode("\u{feff}Мир".as_bytes()), "Мир");
        assert_eq!(decode_unicode(b"\xcc\xe8\xf0"), "\u{fffd}\u{fffd}\u{fffd}");
    }

    #[test]
    fn utf_8_under_the_name_of_an_older_encoding_is_read_as_utf_8() {
        for encoding in ["windows-1251", "ISO-8859-1", "windows-1250"] {
            let text = format!("<?xml version=\"1.0\" encoding=\"{encoding}\"?><a>Мир, façade</a>");
            assert_eq!(decode_xml(text.as_bytes()), text);
        }
    }

    #[test]
    fn a_kind_is_counted_once_with_its_first_names() {
        let mut tally = Tally::default();
        tally.add(LeftKind::Unknown, 0);
        assert!(tally.0.is_empty(), "nothing is no kind");
        for name in ["one", "two", "two", "", "three\nlines", "four", "five", "six"] {
            tally.named(LeftKind::Unknown, name);
        }
        tally.add(LeftKind::Chords, 3);
        let names = ["one", "two", "three lines", "four", "five"].map(str::to_owned).to_vec();
        assert_eq!(
            tally.done(),
            [
                LeftBehind { kind: LeftKind::Chords, count: 3, names: Vec::new() },
                LeftBehind { kind: LeftKind::Unknown, count: 8, names },
            ]
        );
    }

    #[test]
    fn a_ccli_number_is_taken_only_from_what_looks_like_one() {
        let of = |field: &str| {
            let mut tally = Tally::default();
            let number = ccli_number(field, &mut tally);
            (number, tally.done().iter().map(|left| left.count).sum::<usize>())
        };
        for field in ["1234567", " 123 4567 ", "No. 1234567", "CCLI Song # 1234567", "CCLI-Nr.: 1234567", "№ 1234567"]
        {
            assert_eq!(of(field), ("1234567".to_owned(), 0), "{field}");
        }
        for field in ["Public domain 1772", "Hymn 1234", "12", "012345", "123456789", "1234567 or 7654321", "none"] {
            assert_eq!(of(field), (String::new(), 1), "{field}");
        }
        assert_eq!(of(" "), (String::new(), 0));
    }

    #[test]
    fn a_name_is_one_short_line() {
        assert_eq!(short_name("  Псалом\t 23\n"), "Псалом 23");
        assert_eq!(short_name(&"ж".repeat(100_000)).chars().count(), LONGEST_NAME);
    }

    #[test]
    fn xml_made_to_hold_up_the_reader_is_refused() {
        let many = |piece: &str, times: usize| format!("<song>{}</song>", piece.repeat(times));
        assert_eq!(song_xml(&many("<a/>", 200_000)).unwrap_err(), Reason::DocumentTooLarge);
        assert_eq!(song_xml(&many("<a xmlns:b='c'/>", 100)).unwrap_err(), Reason::DocumentTooLarge);
        assert_eq!(song_xml(&many("<a b='c'/>", 20_000)).unwrap_err(), Reason::DocumentTooLarge);
        // Elements inside each other: each is asked for the text of all that is in it.
        let nested = |times: usize| format!("<b/>{}words{}<b><c/></b>", "<a>".repeat(times), "</a>".repeat(times));
        let nested = |times: usize| format!("<song>{}</song>", nested(times - 1));
        assert!(song_xml(&nested(MOST_DEEP)).is_ok());
        assert_eq!(song_xml(&nested(MOST_DEEP + 1)).unwrap_err(), Reason::DocumentTooLarge);
        assert_eq!(song_xml(&nested(40_000)).unwrap_err(), Reason::DocumentTooLarge);
        let entity = "<!DOCTYPE song [<!ENTITY a \"aaaa\">]><song>&a;</song>";
        assert_eq!(song_xml(entity).unwrap_err(), Reason::DocumentDamaged);
    }
}
