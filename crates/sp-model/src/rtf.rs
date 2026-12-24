//! The words of a rich-text (RTF) document, without its formatting. Enough of RTF for song
//! words: paragraphs and line breaks, Unicode characters (`\uN`), characters in a code page
//! (`\'hh`: the font's or the document's: Western, Central European, Cyrillic, Greek, Turkish or
//! Baltic Windows letters), the usual typographic marks, and skipping the parts that hold no words (font and colour
//! tables, pictures, document information).

use crate::import::{windows_1251, windows_1252};

/// Parts of a document that hold no words, skipped with everything inside them.
const NO_WORDS: [&str; 22] = [
    "fonttbl",
    "colortbl",
    "expandedcolortbl",
    "stylesheet",
    "info",
    "pict",
    "listtable",
    "listoverridetable",
    "rsidtbl",
    "generator",
    "header",
    "footer",
    "headerl",
    "headerr",
    "footerl",
    "footerr",
    "footnote",
    "xmlnstbl",
    "themedata",
    "colorschememapping",
    "latentstyles",
    "fldinst",
];

/// What holds inside one `{…}` group of a document.
#[derive(Clone, Copy)]
struct Group {
    /// Its words are not shown (a font table, a picture…).
    skip: bool,
    /// How many characters stand in for a Unicode character after `\uN` (`\ucN`).
    stand_ins: usize,
    /// The font chosen with `\fN`, which says which code page `\'hh` is in.
    font: Option<i64>,
    /// Inside the font table, where `\fN` names a font rather than choosing one.
    font_table: bool,
}

/// How deep `{` may nest before a further one is only counted: far past any document, and few
/// enough that a file of nothing but `{` fills no memory.
const DEEPEST: usize = 256;

/// The code page a font's `\fcharset` means; `None` for the document's own (0 and 1), and 0 for
/// one whose letters aren't known here.
fn charset_page(charset: i64) -> Option<i64> {
    match charset {
        0 | 1 => None,
        204 => Some(1251),
        238 => Some(1250),
        161 => Some(1253),
        162 => Some(1254),
        186 => Some(1257),
        _ => Some(0),
    }
}

/// One byte of a Windows code page as the character it stands for, and whether the page is one
/// known here (any other reads as Western, 1252). The upper halves are Unicode's published
/// tables; `\u{fffd}` where a page has no letter.
pub(crate) fn letter(page: i64, byte: u8) -> (char, bool) {
    const CENTRAL: &str = "€\u{fffd}‚\u{fffd}„…†‡\u{fffd}‰Š‹ŚŤŽŹ\u{fffd}‘’“”•–—\u{fffd}™š›śťžź\u{a0}ˇ˘Ł¤Ą¦§¨©Ş«¬\u{ad}®Ż°±˛ł´µ¶·¸ąş»Ľ˝ľżŔÁÂĂÄĹĆÇČÉĘËĚÍÎĎĐŃŇÓÔŐÖ×ŘŮÚŰÜÝŢßŕáâăäĺćçčéęëěíîďđńňóôőö÷řůúűüýţ˙";
    const GREEK: &str = "€\u{fffd}‚ƒ„…†‡\u{fffd}‰\u{fffd}‹\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{fffd}‘’“”•–—\u{fffd}™\u{fffd}›\u{fffd}\u{fffd}\u{fffd}\u{fffd}\u{a0}΅Ά£¤¥¦§¨©\u{fffd}«¬\u{ad}®―°±²³΄µ¶·ΈΉΊ»Ό½ΎΏΐΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡ\u{fffd}ΣΤΥΦΧΨΩΪΫάέήίΰαβγδεζηθικλμνξοπρςστυφχψωϊϋόύώ\u{fffd}";
    const BALTIC: &str = "€\u{fffd}‚\u{fffd}„…†‡\u{fffd}‰\u{fffd}‹\u{fffd}¨ˇ¸\u{fffd}‘’“”•–—\u{fffd}™\u{fffd}›\u{fffd}¯˛\u{fffd}\u{a0}\u{fffd}¢£¤\u{fffd}¦§Ø©Ŗ«¬\u{ad}®Æ°±²³´µ¶·ø¹ŗ»¼½¾æĄĮĀĆÄÅĘĒČÉŹĖĢĶĪĻŠŃŅÓŌÕÖ×ŲŁŚŪÜŻŽßąįāćäåęēčéźėģķīļšńņóōõö÷ųłśūüżž˙";
    if byte < 0x80 {
        return (char::from(byte), true);
    }
    let upper = |page: &str| page.chars().nth(usize::from(byte - 0x80)).unwrap_or(char::REPLACEMENT_CHARACTER);
    match page {
        1250 => (upper(CENTRAL), true),
        1251 => (windows_1251(byte), true),
        1253 => (upper(GREEK), true),
        1254 => {
            // Western but for six letters.
            let turkish = match byte {
                0xD0 => 'Ğ',
                0xDD => 'İ',
                0xDE => 'Ş',
                0xF0 => 'ğ',
                0xFD => 'ı',
                0xFE => 'ş',
                0x8E | 0x9E => char::REPLACEMENT_CHARACTER,
                _ => windows_1252(byte),
            };
            (turkish, true)
        }
        1257 => (upper(BALTIC), true),
        1252 => (windows_1252(byte), true),
        _ => (windows_1252(byte), false),
    }
}

/// A sign (a dash, a quotation mark, that of copyright) that is the same byte in the Windows pages,
/// so it tells none of them from another.
pub(crate) fn is_shared_sign(byte: u8) -> bool {
    matches!(byte, 0x82 | 0x84..=0x87 | 0x89 | 0x8b | 0x91..=0x97 | 0x99 | 0x9b | 0xa0 | 0xa6 | 0xa7 | 0xa9 | 0xab..=0xae | 0xb0 | 0xb1 | 0xb5..=0xb7 | 0xbb)
}

/// A paragraph of a song's words kept as rich text in a database (see [`rtf_paragraphs`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Paragraph {
    /// Its words, with a line break where it has one.
    pub words: String,
    /// It is marked as hidden from the slide: the name of the slide's part.
    pub label: bool,
    /// It is marked as where a new slide starts.
    pub slide: bool,
}

/// A document's paragraphs, and whether every letter in it could be read.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Paragraphs {
    pub list: Vec<Paragraph>,
    /// Some letters are in a code page not known here, so the words can't be trusted.
    pub unknown_letters: bool,
    /// Some letters are in a code page the document doesn't name (its fonts neither), or names only
    /// as Western: they were read in the page given.
    pub unsaid_page: bool,
}

/// Where a paragraph ends in the text read, and its marks.
struct End {
    at: usize,
    label: bool,
    slide: bool,
}

/// What a document read as.
#[derive(Default)]
struct Document {
    text: String,
    ends: Vec<End>,
    unknown_letters: bool,
    unsaid_page: bool,
}

/// The marks of the paragraph being read.
#[derive(Clone, Copy, Default)]
struct Marks {
    label: bool,
    slide: bool,
}

/// The paragraphs of a song's words as a database keeps them: rich text with a mark of its own on
/// a paragraph naming the slide's part and one on a paragraph between slides, and letters outside
/// ASCII, where any are written plainly, in the database's own UTF-8. Words that aren't rich text
/// at all are a paragraph a line.
pub(crate) fn rtf_paragraphs(bytes: &[u8]) -> Paragraphs {
    rtf_paragraphs_in(bytes, 1252)
}

/// The same, with the Windows code page to read letters in where nothing in the document says which
/// ([`Paragraphs::unsaid_page`]).
pub(crate) fn rtf_paragraphs_in(bytes: &[u8], unsaid: i64) -> Paragraphs {
    let start = bytes.iter().position(|b| !b.is_ascii_whitespace()).unwrap_or(bytes.len());
    let bytes = &bytes[start..];
    if !bytes.starts_with(b"{\\rtf") {
        // No text in Unicode, so in a page nothing names.
        let unsaid_page = bytes.iter().any(|byte| *byte >= 0x80 && !is_shared_sign(*byte))
            && std::str::from_utf8(bytes).is_err()
            && !bytes.starts_with(&[0xff, 0xfe])
            && !bytes.starts_with(&[0xfe, 0xff]);
        let text = if unsaid_page && unsaid != 1252 {
            bytes.iter().map(|byte| letter(unsaid, *byte).0).collect()
        } else {
            crate::decode_text(bytes)
        };
        let list = text.lines().map(|line| Paragraph { words: line.to_owned(), ..Paragraph::default() }).collect();
        return Paragraphs { list, unknown_letters: false, unsaid_page };
    }
    let Document { text, ends, unknown_letters, unsaid_page } = read(bytes, std::str::from_utf8(bytes).is_ok(), unsaid);
    let mut list = Vec::with_capacity(ends.len());
    let mut from = 0;
    for End { at, label, slide } in ends {
        let words = text.get(from..at).unwrap_or("").trim_end_matches('\n').to_owned();
        list.push(Paragraph { words, label, slide });
        from = at;
    }
    Paragraphs { list, unknown_letters, unsaid_page }
}

/// The words of an RTF document, one line for each paragraph or line break, with trailing
/// spaces and empty lines at the end left off. Not RTF at all: the bytes read as text.
pub fn rtf_to_text(bytes: &[u8]) -> String {
    if !bytes.starts_with(b"{\\rtf") {
        return crate::decode_text(bytes);
    }
    let out = read(bytes, false, 1252).text;
    let lines: Vec<&str> = out.lines().map(str::trim_end).collect();
    let end = lines.iter().rposition(|line| !line.is_empty()).map_or(0, |at| at + 1);
    lines[..end].join("\n").replace('\u{a0}', " ")
}

/// Reads a document. `utf8`: letters outside ASCII written plainly are UTF-8, not the document's
/// code page. `unsaid`: the page to read letters in where the document names none, or Western.
fn read(bytes: &[u8], utf8: bool, unsaid: i64) -> Document {
    let mut out = String::new();
    let mut ends: Vec<End> = Vec::new();
    let mut marks = Marks::default();
    let (mut unknown_letters, mut unsaid_page) = (false, false);
    // How many `{` past the deepest followed are open.
    let mut too_deep = 0_usize;
    let mut groups = vec![Group { skip: false, stand_ins: 1, font: None, font_table: false }];
    // The document's own code page (`\ansicpg1251`).
    let mut document_page = unsaid;
    // Each font's character set, from the font table, and the font used when none is chosen.
    // Text in a Cyrillic font is in Windows-1251 even when the document says Windows-1252,
    // as rich text saved on a Mac often is.
    let mut charsets: std::collections::HashMap<i64, i64> = std::collections::HashMap::new();
    let mut naming_font: Option<i64> = None;
    let mut default_font: Option<i64> = None;
    // Characters still to skip after a `\uN`, and the first half of a character written as
    // two UTF-16 halves.
    let mut stand_ins = 0usize;
    let mut high_half: Option<u16> = None;
    let mut at = 0;
    let push = |out: &mut String, c: char, groups: &[Group], stand_ins: &mut usize| {
        if *stand_ins > 0 {
            *stand_ins -= 1;
        } else if !groups.last().is_some_and(|g| g.skip) {
            out.push(c);
        }
    };
    // The code page of the font in use, or the document's, and whether neither says one.
    let page_of = |groups: &[Group],
                   charsets: &std::collections::HashMap<i64, i64>,
                   default_font: Option<i64>,
                   document_page: i64| {
        let font = groups.last().and_then(|g| g.font).or(default_font);
        font.and_then(|font| charsets.get(&font)).and_then(|charset| charset_page(*charset)).map_or(
            // (The document's is `unsaid` until it names another.)
            (document_page, document_page == unsaid),
            |page| (page, false),
        )
    };
    let shown = |groups: &[Group]| !groups.last().is_some_and(|g| g.skip);
    // Ends the paragraph being read.
    let end_paragraph = |out: &mut String, ends: &mut Vec<End>, marks: &mut Marks, groups: &[Group]| {
        if shown(groups) {
            out.push('\n');
            ends.push(End { at: out.len(), label: marks.label, slide: marks.slide });
            *marks = Marks::default();
        }
    };
    while at < bytes.len() {
        let byte = bytes[at];
        at += 1;
        match byte {
            b'{' => {
                let parent =
                    *groups.last().unwrap_or(&Group { skip: false, stand_ins: 1, font: None, font_table: false });
                // `{\*\…}` is a part a reader may skip when it doesn't know it.
                let starred = bytes[at..].starts_with(b"\\*");
                if groups.len() >= DEEPEST {
                    too_deep += 1;
                    continue;
                }
                groups.push(Group { skip: parent.skip || starred, ..parent });
                stand_ins = 0;
            }
            b'}' => {
                if too_deep > 0 {
                    too_deep -= 1;
                } else if groups.len() > 1 {
                    groups.pop();
                }
                stand_ins = 0;
            }
            b'\\' => {
                let Some(&next) = bytes.get(at) else { break };
                if next.is_ascii_alphabetic() {
                    let start = at;
                    while at < bytes.len() && bytes[at].is_ascii_alphabetic() {
                        at += 1;
                    }
                    let word = std::str::from_utf8(&bytes[start..at]).unwrap_or("");
                    let number_start = at;
                    if at < bytes.len() && (bytes[at] == b'-' || bytes[at].is_ascii_digit()) {
                        at += 1;
                        while at < bytes.len() && bytes[at].is_ascii_digit() {
                            at += 1;
                        }
                    }
                    let number: Option<i64> =
                        std::str::from_utf8(&bytes[number_start..at]).ok().and_then(|n| n.parse().ok());
                    // One space after a control word belongs to it.
                    if bytes.get(at) == Some(&b' ') {
                        at += 1;
                    }
                    if NO_WORDS.contains(&word)
                        && let Some(group) = groups.last_mut()
                    {
                        group.skip = true;
                        group.font_table |= word == "fonttbl";
                    }
                    let in_font_table = groups.last().is_some_and(|g| g.font_table);
                    match word {
                        "ansicpg" => document_page = number.filter(|page| *page != 1252).unwrap_or(unsaid),
                        // So many bytes of anything follow, none of them words or signs.
                        "bin" => {
                            let length = number.and_then(|n| usize::try_from(n).ok()).unwrap_or(0);
                            at = at.saturating_add(length).min(bytes.len());
                        }
                        "pard" if shown(&groups) => marks = Marks::default(),
                        "sdparawysiwghidden" if shown(&groups) => marks.label = number != Some(0),
                        "sdslidemarker" if shown(&groups) => marks.slide = number != Some(0),
                        "deff" => default_font = number,
                        "f" if in_font_table => naming_font = number,
                        "f" => {
                            if let Some(group) = groups.last_mut() {
                                group.font = number;
                            }
                        }
                        "fcharset" if in_font_table => {
                            if let (Some(font), Some(charset)) = (naming_font, number) {
                                charsets.insert(font, charset);
                            }
                        }
                        "uc" => {
                            if let Some(group) = groups.last_mut() {
                                group.stand_ins = number.unwrap_or(1).clamp(0, 8) as usize;
                            }
                        }
                        "u" => {
                            let unit = number.unwrap_or(0).rem_euclid(65536) as u16;
                            let c = match (high_half.take(), unit) {
                                (Some(high), 0xDC00..=0xDFFF) => {
                                    char::decode_utf16([high, unit]).next().and_then(Result::ok)
                                }
                                (_, 0xD800..=0xDBFF) => {
                                    high_half = Some(unit);
                                    None
                                }
                                (_, unit) => char::from_u32(u32::from(unit)),
                            };
                            stand_ins = 0;
                            if let Some(c) = c {
                                push(&mut out, c, &groups, &mut stand_ins);
                            }
                            stand_ins = groups.last().map_or(1, |g| g.stand_ins);
                        }
                        "par" | "sect" | "page" | "row" => end_paragraph(&mut out, &mut ends, &mut marks, &groups),
                        "line" => push(&mut out, '\n', &groups, &mut 0),
                        "tab" | "cell" => push(&mut out, ' ', &groups, &mut 0),
                        "emdash" => push(&mut out, '—', &groups, &mut stand_ins),
                        "endash" => push(&mut out, '–', &groups, &mut stand_ins),
                        "lquote" => push(&mut out, '‘', &groups, &mut stand_ins),
                        "rquote" => push(&mut out, '’', &groups, &mut stand_ins),
                        "ldblquote" => push(&mut out, '“', &groups, &mut stand_ins),
                        "rdblquote" => push(&mut out, '”', &groups, &mut stand_ins),
                        "bullet" => push(&mut out, '•', &groups, &mut stand_ins),
                        _ => {}
                    }
                } else {
                    at += 1;
                    match next {
                        b'\'' => {
                            let hex = bytes.get(at..at + 2).and_then(|h| std::str::from_utf8(h).ok());
                            if let Some(value) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                                at += 2;
                                let (page, guessed) = page_of(&groups, &charsets, default_font, document_page);
                                let (c, known) = letter(page, value);
                                if stand_ins == 0 && shown(&groups) {
                                    unknown_letters |= !known;
                                    unsaid_page |= guessed && value >= 0x80 && !is_shared_sign(value);
                                }
                                push(&mut out, c, &groups, &mut stand_ins);
                            }
                        }
                        // A backslash before a line break is a paragraph mark.
                        b'\n' | b'\r' => end_paragraph(&mut out, &mut ends, &mut marks, &groups),
                        b'~' => push(&mut out, '\u{a0}', &groups, &mut stand_ins),
                        b'_' => push(&mut out, '‑', &groups, &mut stand_ins),
                        b'\\' | b'{' | b'}' => push(&mut out, char::from(next), &groups, &mut stand_ins),
                        b'*' => {
                            if let Some(group) = groups.last_mut() {
                                group.skip = true;
                            }
                        }
                        // `\-`, an optional hyphen, and anything else: nothing to show.
                        _ => {}
                    }
                }
            }
            // Line breaks in the RTF itself mean nothing.
            b'\n' | b'\r' => {}
            _ if byte.is_ascii() => push(&mut out, char::from(byte), &groups, &mut stand_ins),
            _ if utf8 => {
                // The whole letter: the bytes were found to be UTF-8, so this one starts it.
                let length = match byte {
                    0xF0.. => 4,
                    0xE0.. => 3,
                    _ => 2,
                };
                let from = at - 1;
                let c = bytes.get(from..from + length).and_then(|c| std::str::from_utf8(c).ok()?.chars().next());
                if let Some(c) = c {
                    at = from + length;
                    push(&mut out, c, &groups, &mut stand_ins);
                }
            }
            // A byte outside ASCII shouldn't be in RTF, but some writers put one in: read it
            // in the document's code page.
            _ => {
                let (page, guessed) = page_of(&groups, &charsets, default_font, document_page);
                let (c, known) = letter(page, byte);
                if stand_ins == 0 && shown(&groups) {
                    unknown_letters |= !known;
                    unsaid_page |= guessed && !is_shared_sign(byte);
                }
                push(&mut out, c, &groups, &mut stand_ins);
            }
        }
    }
    // The last paragraph may have no mark at its end.
    if ends.last().map_or(0, |end| end.at) < out.len() || marks.label || marks.slide {
        ends.push(End { at: out.len(), label: marks.label, slide: marks.slide });
    }
    Document { text: out, ends, unknown_letters, unsaid_page }
}

/// The largest font size an RTF document sets, in half points, if it sets one: which of two
/// boxes holds a slide's main words is told by their size.
pub fn rtf_largest_font(bytes: &[u8]) -> Option<u32> {
    let mut largest = None;
    let mut at = 0;
    while let Some(found) = bytes[at..].windows(3).position(|w| w == b"\\fs") {
        at += found + 3;
        let digits: String = bytes[at..].iter().take_while(|b| b.is_ascii_digit()).map(|&b| char::from(b)).collect();
        if let Ok(size) = digits.parse::<u32>() {
            largest = largest.max(Some(size));
        }
    }
    largest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_line_breaks_without_the_formatting() {
        let rtf = br"{\rtf1\ansi\ansicpg1252\cocoartf2639 {\fonttbl\f0\fswiss\fcharset0 Helvetica;}{\colortbl;\red255\green255\blue255;}{\*\expandedcolortbl;;}\pard\qc\f0\fs120 \cf1 Light along the shore\
Home again\par
Caf\'e9 \ldblquote here\rdblquote }";
        assert_eq!(rtf_to_text(rtf), "Light along the shore\nHome again\nCafé “here”");
    }

    #[test]
    fn unicode_cyrillic_and_the_code_page() {
        // "Свет" as \uN with a stand-in "?" after each, as writers put them.
        assert_eq!(rtf_to_text(br"{\rtf1\ansi\uc1 \u1057?\u1074?\u1077?\u1090?}"), "Свет");
        // "Дом" in the Windows-1251 code page.
        assert_eq!(rtf_to_text(br"{\rtf1\ansi\ansicpg1251 \'c4\'ee\'ec}"), "Дом");
        // A character outside the first plane, in two halves.
        assert_eq!(rtf_to_text(br"{\rtf1 \u-10179?\u-8704?}"), "😀");
    }

    #[test]
    fn text_in_a_cyrillic_font_is_read_in_its_code_page_though_the_document_says_western() {
        // As a Mac saves it: the document in Windows-1252, the Cyrillic font naming charset 204.
        let rtf = br"{\rtf1\ansi\ansicpg1252 {\fonttbl\f0\fswiss\fcharset0 Helvetica;\f1\fnil\fcharset204 PTSans;}\f0 Caf\'e9 \f1 \'c4\'ee\'ec\par {\f0 \'e9}\'c4}";
        assert_eq!(rtf_to_text(rtf), "Café Дом\néД");
    }

    #[test]
    fn letters_of_other_code_pages() {
        for (page, bytes, words) in [
            (1250, r"\'8e\'9a\'e8\'ea\'b3", "Žščęł"),
            (1253, r"\'d6\'f9\'f2", "Φως"),
            (1254, r"\'dd\'fe\'fd\'f0\'e7", "İşığç"),
            (1257, r"\'d0\'e8\'eb\'fe", "Ščėž"),
        ] {
            assert_eq!(rtf_to_text(format!("{{\\rtf1\\ansi\\ansicpg{page} {bytes}}}").as_bytes()), words, "{page}");
        }
        // The font says so, the document doesn't.
        let rtf = br"{\rtf1\ansi{\fonttbl{\f0\fcharset238 A;}{\f1\fcharset128 B;}}\f0 \'e8}";
        assert_eq!(rtf_to_text(rtf), "č");
        assert!(!rtf_paragraphs(rtf).unknown_letters);
        // A page not known here says so, once a letter in it is to be shown.
        assert!(rtf_paragraphs(br"{\rtf1\ansi{\fonttbl{\f1\fcharset128 B;}}\f1 \'82\'a0}").unknown_letters);
        assert!(!rtf_paragraphs(br"{\rtf1\ansi\ansicpg932 \u12354\'82 plain}").unknown_letters);
    }

    #[test]
    fn a_databases_words_give_paragraphs_with_their_marks() {
        let rtf = r"{\rtf1\ansi\deff0{\fonttbl{\f0 Tahoma;}}
{\pard\sdparawysiwghidden\qc\plain\f0 Verse 1\par}
{\pard\qc\plain{\*\sdfsreal 32}\f0 One\line two\par}
{\pard\sdslidemarker\qc\plain\par}
{\pard\plain Тихо \u1074?\u1077?\par}}";
        let read = rtf_paragraphs(rtf.as_bytes());
        let list: Vec<_> = read.list.iter().map(|p| (p.words.as_str(), p.label, p.slide)).collect();
        assert_eq!(
            list,
            [("Verse 1", true, false), ("One\ntwo", false, false), ("", false, true), ("Тихо ве", false, false)]
        );
        // Not rich text: a paragraph a line.
        assert_eq!(rtf_paragraphs("Один\n\nTwo".as_bytes()).list.len(), 3);
        assert_eq!(rtf_paragraphs(b"").list, []);
    }

    #[test]
    fn groups_without_end_and_bytes_of_anything_are_passed_over() {
        let mut deep = b"{\\rtf1 ".to_vec();
        deep.extend(std::iter::repeat_n(b'{', 1_000_000));
        deep.extend(b"in".iter());
        deep.extend(std::iter::repeat_n(b'}', 1_000_000));
        deep.extend(b" out}");
        assert_eq!(rtf_to_text(&deep), "in out");
        assert_eq!(rtf_to_text(b"{\\rtf1 a{\\pict\\bin4 }}}}b}c}"), "ac");
        assert_eq!(rtf_to_text(b"{\\rtf1 a\\bin99999999999999999999 b"), "ab");
        assert_eq!(rtf_to_text(b"{\\rtf1 a\\bin99999999 b"), "a");
    }

    #[test]
    fn the_largest_font_size_is_found() {
        assert_eq!(rtf_largest_font(br"{\rtf1 \fs80 small \fs120 big}"), Some(120));
        assert_eq!(rtf_largest_font(br"{\rtf1 none}"), None);
    }

    #[test]
    fn escaped_braces_and_backslashes_stay_and_text_that_isnt_rtf_reads_as_text() {
        assert_eq!(rtf_to_text(br"{\rtf1 a \{b\} c\\d}"), "a {b} c\\d");
        assert_eq!(rtf_to_text("plain words".as_bytes()), "plain words");
        assert_eq!(rtf_to_text(b"{\\rtf1 unfinished \\"), "unfinished");
    }
}
