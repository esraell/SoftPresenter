//! Songs in the OpenLyrics format: XML files whose root element is `song` in the OpenLyrics
//! namespace (`http://openlyrics.info/namespace/2009/song`), which open-source church tools
//! export. They come in as every song file does (see [`super`]).
//!
//! What is read: under `properties`, `titles/title` (the song's title: the one without a `lang`,
//! else the first), `authors/author`, `copyright` (its year and its publisher), `ccliNo` and
//! `verseOrder` (the song's arrangement); and `lyrics/verse`, each of whose `lines` elements is a
//! slide, with `<br/>` a line break, chords' names and `<comment>` left out (the words a chord
//! holds, as the format's newer files write them, are kept) and `lines@part` ignored.
//! A verse's `name` in its short form (`v1`, `c`, `b`, `p`…) becomes its group's name as the app
//! names that part in its language ("Verse 1", "Chorus", "Bridge", "Pre-Chorus"…); any other name
//! is kept as the text import keeps it.
//!
//! Verses in two languages, the format's translation pattern (the same `name` with another
//! `lang`; a transliteration, `translit="true"`, counts as the other language too), come in as
//! the main words and the translation on the same slides, as the text import pairs two
//! languages; the language of the first verse is the main one. The layout as written is kept
//! beside it for "Import as written" and `--as-written` ([`super::ImportedFile`]).
//!
//! The file is not trusted: a document type is refused (so no entity is expanded and nothing is
//! fetched), its size is bounded as every song file's is, and so are the number of its nodes, of
//! its namespace declarations, of its attributes and of the names in its verse order. Whether a
//! file is a song at all is told from its first part only, as files held over the window are
//! asked it.

use std::collections::HashMap;
use std::path::Path;

use roxmltree::Node;
use sp_model::{
    AS_SUNG, Arrangement, CHORUS_AFTER_EACH_VERSE, Copyright, Group, Object, Presentation, Role, Slide, SongTextMode,
    Uuid, group_color, section_name, year_and_publisher,
};

use super::{
    ImportedFile, LARGEST_SONG_FILE, as_imported, file_name, has_extension, import_key, title_from_name, too_large,
    unreadable,
};
use crate::i18n::{t, tf, tg};

/// The namespace an OpenLyrics song's elements are in.
pub const NAMESPACE: &str = "http://openlyrics.info/namespace/2009/song";
/// The ending OpenLyrics files have.
pub const ENDING: &str = "xml";
/// The most nodes (elements and pieces of text) one file may have: many times any song's.
const MOST_NODES: u32 = 100_000;
/// How much of a file is read to tell whether it is an OpenLyrics song: its root element's start
/// tag ends within it in any song's file.
const FIRST_READ: usize = 16 * 1024;
/// The most namespace declarations (`xmlns`) a file may have: a song's has one or two. The XML
/// reader copies the namespaces in scope for each element that declares one, so a file of many
/// thousands of them takes minutes to read, whatever its number of nodes.
const MOST_NAMESPACES: usize = 64;
/// The most attributes a file may have, counted by their `=` (each attribute has one; any other
/// `=` only counts against it): many times any song's. The XML reader compares each attribute
/// of an element with every one before it, so its time grows with their square: one element of
/// 500,000 took nearly six minutes, in a file no larger than any song file may be. The
/// OpenLyrics project's own 36 example songs, chords and all, have 452 at most; and 10,000 on one
/// element, the most this lets by, read in about a seventh of a second.
const MOST_ATTRIBUTES: usize = 10_000;
/// The most names of the verse order read: many times any song's. Names past it are left out, so
/// "As sung" plays the first this many parts.
const MOST_IN_ORDER: usize = 1_000;

/// The letters a verse's `name` may be, with a number after them (`v1`, `c2`), and the part of a
/// song each names.
const KINDS: [(&str, &str); 8] = [
    ("v", "verse"),
    ("c", "chorus"),
    ("b", "bridge"),
    ("p", "prechorus"),
    ("e", "ending"),
    ("i", "intro"),
    ("o", "outro"),
    ("t", "tag"),
];

/// True for an OpenLyrics song file: a `.xml` file, no larger than any song file, whose root
/// element is `song` in the OpenLyrics namespace. Any other XML (a Bible, a songbook saved as
/// XML, a web feed…) is not one, and no song comes from it.
///
/// Told from the file's first part alone ([`FIRST_READ`]), never the whole of it: files held over
/// the window are asked this on the window's thread as the pointer moves. A file that begins as a
/// song and is damaged further on is taken for one, and its import says it can't be read.
pub fn is_openlyrics(path: &Path) -> bool {
    has_extension(path, ENDING)
        && std::fs::metadata(path).is_ok_and(|meta| meta.is_file() && meta.len() <= LARGEST_SONG_FILE)
        && first_part(path).is_some_and(|head| begins_as_song(&head))
}

/// The first part of a file, up to [`FIRST_READ`] bytes.
fn first_part(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut head = Vec::new();
    std::fs::File::open(path).ok()?.take(FIRST_READ as u64).read_to_end(&mut head).ok()?;
    Some(head)
}

/// Whether the first part of a file begins an OpenLyrics song: what comes before the root element
/// (the XML declaration, comments, processing instructions) and the root element's start tag,
/// read as a document of their own with the root closed there, have `song` in the OpenLyrics
/// namespace as the root. A document type, or anything else, before the root is no song's.
fn begins_as_song(head: &[u8]) -> bool {
    // A first part of UTF-8 may end part way through a letter: read without it, it is the UTF-8
    // it is, not taken for an older encoding.
    let head = match std::str::from_utf8(head) {
        Err(cut) if cut.error_len().is_none() => &head[..cut.valid_up_to()],
        _ => head,
    };
    let text = sp_model::decode_text(head);
    let Some(end) = root_tag_end(&text) else { return false };
    let tag = &text[..end];
    let closed = if tag.ends_with('/') { format!("{tag}>") } else { format!("{tag}/>") };
    parse(&closed).is_ok_and(|document| document.root_element().has_tag_name((NAMESPACE, "song")))
}

/// Where the root element's start tag ends in `text` (the place of its `>`), past the XML
/// declaration, comments, processing instructions and white space before it. `None` when anything
/// else comes first (a document type, words) or the tag doesn't end in `text`.
fn root_tag_end(text: &str) -> Option<usize> {
    let mut at = 0;
    loop {
        let rest = &text[at..];
        let start = rest.trim_start_matches([' ', '\t', '\r', '\n']);
        at += rest.len() - start.len();
        if start.starts_with("<?") {
            at += start.find("?>")? + 2;
        } else if start.starts_with("<!--") {
            at += start.find("-->")? + 3;
        } else if start.starts_with('<') && !start.starts_with("<!") {
            let mut quote = None;
            for (place, letter) in start.char_indices() {
                match (quote, letter) {
                    (None, '"' | '\'') => quote = Some(letter),
                    (Some(open), _) if letter == open => quote = None,
                    (None, '>') => return Some(at + place),
                    _ => {}
                }
            }
            return None;
        } else {
            return None;
        }
    }
}

/// Why a file isn't an OpenLyrics song.
#[derive(Debug, PartialEq, Eq)]
enum Refused {
    /// Not well-formed XML, with a document type in it, with a root that is no `song` of the
    /// OpenLyrics namespace, or with more namespace declarations or attributes than any song has.
    NotASong,
    /// More nodes than any song has.
    TooLarge,
}

/// The file parsed: no document type allowed, no more namespace declarations than
/// [`MOST_NAMESPACES`] nor attributes than [`MOST_ATTRIBUTES`] (both counted first, as the
/// reader's time grows with their square), and no more nodes than [`MOST_NODES`].
fn parse(text: &str) -> Result<roxmltree::Document<'_>, Refused> {
    if text.matches("xmlns").count() > MOST_NAMESPACES
        || text.bytes().filter(|byte| *byte == b'=').count() > MOST_ATTRIBUTES
    {
        return Err(Refused::NotASong);
    }
    let options =
        roxmltree::ParsingOptions { allow_dtd: false, nodes_limit: MOST_NODES, ..roxmltree::ParsingOptions::default() };
    match roxmltree::Document::parse_with_options(text, options) {
        Ok(document) => Ok(document),
        Err(roxmltree::Error::NodesLimitReached) => Err(Refused::TooLarge),
        Err(_) => Err(Refused::NotASong),
    }
}

/// An OpenLyrics song as its file says it.
#[derive(Debug, Default, PartialEq, Eq)]
struct Song {
    /// The song's title, when the file gives one.
    title: Option<String>,
    authors: Vec<String>,
    copyright: String,
    /// The song's number in the CCLI catalogue.
    ccli_no: String,
    /// The names of the verses in the order they are sung, when the file says.
    verse_order: Vec<String>,
    verses: Vec<Verse>,
}

/// One verse of the lyrics, by its name and its language: each of its `lines` elements a slide.
/// A verse of the same name and language written again has its slides added to this one's.
#[derive(Debug, PartialEq, Eq)]
struct Verse {
    name: String,
    lang: String,
    /// A transliteration of the verse of that name and language (`translit="true"`), which the
    /// format gives the same `lang`: it is taken as the other of a song's two languages.
    translit: bool,
    slides: Vec<String>,
}

impl Verse {
    /// Whether this verse and `other` are in the same language of the song: the same `lang`, and
    /// both a transliteration or neither.
    fn same_language(&self, other: &Verse) -> bool {
        self.lang == other.lang && self.translit == other.translit
    }
}

/// The elements inside `parent` named `name` in the OpenLyrics namespace.
fn children<'a, 'input>(parent: Node<'a, 'input>, name: &'static str) -> impl Iterator<Item = Node<'a, 'input>> {
    parent.children().filter(move |child| child.has_tag_name((NAMESPACE, name)))
}

/// An element's attribute with nothing on either side of it; empty when it has none.
fn trimmed(node: Node, name: &str) -> String {
    node.attribute(name).unwrap_or_default().trim().to_owned()
}

/// The words of an element: its text and its descendants', in order, a `<br/>` a line break, and
/// nothing of a `<comment>` (nor of what is inside it). A `<chord>` names its chord in its
/// attributes, which are left out; the words it holds (`<chord root="G">Amaz</chord>ing`, as the
/// format's version 0.9 writes a chord over its syllable) are words of the line. Walked without
/// recursion, so no nesting is too deep.
fn words_of(node: Node) -> String {
    // The nodes still to read, the first of them last in: the words come in written order.
    let mut stack = vec![node];
    let mut out = String::new();
    while let Some(node) = stack.pop() {
        if node.is_text() {
            out.push_str(node.text().unwrap_or_default());
        } else if node.is_element() {
            let name = node.tag_name();
            let ours = name.namespace() == Some(NAMESPACE);
            if ours && name.name() == "br" {
                out.push('\n');
            } else if !ours || name.name() != "comment" {
                stack.extend(node.children().rev());
            }
        }
    }
    out
}

/// A name or a title: its words on one line.
fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The words of one `lines` element as a slide: one line for each line it has, with nothing on
/// either side of a line. `None` when it has no words.
fn slide_of(lines: Node) -> Option<String> {
    let lines: Vec<String> = words_of(lines).lines().map(one_line).filter(|line| !line.is_empty()).collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Reads an OpenLyrics song from its text.
fn read(text: &str) -> Result<Song, Refused> {
    let document = parse(text)?;
    let root = document.root_element();
    if !root.has_tag_name((NAMESPACE, "song")) {
        return Err(Refused::NotASong);
    }
    let mut song = Song::default();
    for properties in children(root, "properties") {
        // Each title with whether it is in a language. The song's own title is the one that is
        // in none; else the first.
        let mut titles: Vec<(bool, String)> = Vec::new();
        for title in children(properties, "titles").flat_map(|titles| children(titles, "title")) {
            let said = one_line(&words_of(title));
            if !said.is_empty() {
                titles.push((!trimmed(title, "lang").is_empty(), said));
            }
        }
        if let Some((_, title)) = titles.iter().find(|(in_a_language, _)| !in_a_language).or_else(|| titles.first()) {
            song.title = Some(title.clone());
        }
        for author in children(properties, "authors").flat_map(|authors| children(authors, "author")) {
            let said = one_line(&words_of(author));
            if !said.is_empty() && !song.authors.contains(&said) {
                song.authors.push(said);
            }
        }
        for copyright in children(properties, "copyright") {
            let said = one_line(&words_of(copyright));
            if !said.is_empty() {
                song.copyright = said;
            }
        }
        for number in children(properties, "ccliNo") {
            song.ccli_no = words_of(number).chars().filter(char::is_ascii_digit).collect();
        }
        for order in children(properties, "verseOrder") {
            song.verse_order = words_of(order).split_whitespace().take(MOST_IN_ORDER).map(str::to_owned).collect();
        }
    }
    for verse in children(root, "lyrics").flat_map(|lyrics| children(lyrics, "verse")) {
        let made = Verse {
            name: trimmed(verse, "name"),
            lang: trimmed(verse, "lang"),
            translit: verse.attribute("translit").is_some_and(|said| said.trim().eq_ignore_ascii_case("true")),
            slides: children(verse, "lines").filter_map(slide_of).collect(),
        };
        if made.slides.is_empty() {
            continue;
        }
        // Found on its own line: so that a verse not found leaves no borrow behind, and it is added.
        let found = song.verses.iter_mut().find(|have| have.name == made.name && have.same_language(&made));
        match found {
            Some(have) => have.slides.extend(made.slides),
            None => song.verses.push(made),
        }
    }
    Ok(song)
}

/// A verse's `name` in its short form: the letter that says what part of a song it is, and the
/// number after it when it has one (`v1`, `C2`, `p`, `b 2`); `None` for any other name.
fn short_name(name: &str) -> Option<(&'static str, Option<u32>)> {
    let lower = name.trim().to_lowercase();
    let letters = lower.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(lower.len());
    let (code, rest) = lower.split_at(letters);
    let (_, kind) = KINDS.iter().find(|(letter, _)| *letter == code)?;
    let digits = rest.trim_matches([' ', '.', '_', '-']);
    let number = match digits {
        "" => None,
        digits if digits.bytes().all(|b| b.is_ascii_digit()) => Some(digits.parse().ok()?),
        _ => return None,
    };
    Some((kind, number))
}

/// What a verse's `name`, or a name in the verse order, stands for, as group naming has it: `c`
/// and `c1` are the one Chorus (as `b` and `b1`, `p` and `p1`, `e` and `e1` are one part each),
/// `C 2` is `c2`; any other name as written, without case.
fn part_key(name: &str) -> String {
    match short_name(name) {
        Some((kind, number)) => {
            let first_unnumbered = matches!(kind, "chorus" | "bridge" | "prechorus" | "ending");
            match number.or(first_unnumbered.then_some(1)) {
                Some(n) => format!("{kind} {n}"),
                None => kind.to_owned(),
            }
        }
        None => name.trim().to_ascii_lowercase(),
    }
}

/// The name of the group a verse's `name` gives it, as the app names that part in its language:
/// `v1`, `c`, `c2`, `b`, `p`, `e` are "Verse 1", "Chorus", "Chorus 2", "Bridge", "Pre-Chorus",
/// "Ending" (each in the language set, as the Group menu has them), and a number the menu has no
/// name for follows its part's name ("Verse 7"). A name that is no such short form names a part
/// as the text import reads one ("Verse 3", "Куплет 2"); one that reads as no part is kept as
/// written.
fn group_name(name: &str) -> String {
    match short_name(name) {
        Some((kind, number)) => part_name(kind, number),
        None => section_name(name).unwrap_or_else(|| name.trim().to_owned()),
    }
}

/// A part's name with its number, in the language set: the Group menu's name where it has one
/// ("Verse 1", "Chorus 2", "Мост 3"), and where the number is past the menu's ("Verse 7"), that
/// name with its number changed. The first chorus, bridge and pre-chorus, and the ending, have no
/// number, as the menu has them (`c1` is the Chorus, as `c` is).
pub(super) fn part_name(kind: &'static str, number: Option<u32>) -> String {
    let said = |key: &'static str, english: &'static str| tg(key, english).to_owned();
    match (kind, number) {
        ("verse", Some(1)) => said("slides.group.verse_1", "Verse 1"),
        ("verse", Some(2)) => said("slides.group.verse_2", "Verse 2"),
        ("verse", Some(3)) => said("slides.group.verse_3", "Verse 3"),
        ("verse", Some(4)) => said("slides.group.verse_4", "Verse 4"),
        ("verse", Some(5)) => said("slides.group.verse_5", "Verse 5"),
        ("verse", Some(6)) => said("slides.group.verse_6", "Verse 6"),
        ("verse", None) => unnumbered(&said("slides.group.verse_1", "Verse 1")),
        ("chorus", None | Some(1)) => said("slides.group.chorus", "Chorus"),
        ("chorus", Some(2)) => said("slides.group.chorus_2", "Chorus 2"),
        ("chorus", Some(3)) => said("slides.group.chorus_3", "Chorus 3"),
        ("chorus", Some(4)) => said("slides.group.chorus_4", "Chorus 4"),
        ("bridge", None | Some(1)) => said("slides.group.bridge", "Bridge"),
        ("bridge", Some(2)) => said("slides.group.bridge_2", "Bridge 2"),
        ("bridge", Some(3)) => said("slides.group.bridge_3", "Bridge 3"),
        ("prechorus", None | Some(1)) => said("slides.group.prechorus", "Pre-Chorus"),
        ("ending", None | Some(1)) => said("slides.group.ending", "Ending"),
        ("intro", _) => said("slides.group.intro", "Intro"),
        ("outro", _) => said("slides.group.outro", "Outro"),
        ("tag", _) => said("slides.group.tag", "Tag"),
        // A verse, chorus, bridge, pre-chorus or ending numbered past the Group menu's names.
        (_, Some(n)) => numbered(&menu_name(kind), n),
        _ => unnumbered(&menu_name(kind)),
    }
}

/// The Group menu's name for a part with the last number it has a name for ("Verse 6", "Chorus
/// 4"), or its only name where it has no number: what another number of that part is named from.
fn menu_name(kind: &str) -> String {
    let said = |key: &'static str, english: &'static str| tg(key, english).to_owned();
    match kind {
        "verse" => said("slides.group.verse_6", "Verse 6"),
        "chorus" => said("slides.group.chorus_4", "Chorus 4"),
        "bridge" => said("slides.group.bridge_3", "Bridge 3"),
        "prechorus" => said("slides.group.prechorus", "Pre-Chorus"),
        "ending" => said("slides.group.ending", "Ending"),
        "intro" => said("slides.group.intro", "Intro"),
        "outro" => said("slides.group.outro", "Outro"),
        _ => said("slides.group.tag", "Tag"),
    }
}

/// The Group menu's name for a part with another number: "Verse 6" is "Verse 12", «Куплет 6» is
/// «Куплет 12».
fn numbered(menu: &str, n: u32) -> String {
    format!("{} {n}", without_number(menu))
}

/// The Group menu's name for a part with no number: "Verse 1" is "Verse", «Куплет 1» is «Куплет».
fn unnumbered(menu: &str) -> String {
    without_number(menu).to_owned()
}

/// A part's name as the Group menu gives it, without the number on its end.
fn without_number(name: &str) -> &str {
    name.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end()
}

/// The slides of a verse's words alone, each in the main box.
fn own(slides: &[String]) -> Vec<Slide> {
    slides.iter().map(|words| Slide::new(vec![Object::text(Role::primary(), words.clone())])).collect()
}

/// The slides of a verse with its translation's under them, one to one; what the translation has
/// over the main words goes with the last slide.
fn paired(main: &[String], other: &[String]) -> Vec<Slide> {
    let last = main.len().saturating_sub(1);
    main.iter()
        .enumerate()
        .map(|(at, words)| {
            let mut objects = vec![Object::text(Role::primary(), words.clone())];
            let below = if at == last { other.get(at..).map(|rest| rest.join("\n")) } else { other.get(at).cloned() };
            if let Some(below) = below.filter(|text| !text.is_empty()) {
                objects.push(Object::text(Role::translation(), below));
            }
            Slide::new(objects)
        })
        .collect()
}

/// The song as the app keeps it, titled `title`. With `pair`, a verse that comes in two languages
/// (the same name in the language of another verse: the format's translation pattern) has the
/// other language's words under its own on the same slides, the first verse's language the main
/// one; a verse in the other language with no partner is a group of its own. Without, every verse
/// is a group of its own, as written. Says how many pairs were made.
fn present(song: &Song, title: &str, pair: bool) -> (Presentation, usize) {
    // The main language is the first verse's that is no transliteration, and the other language
    // the first verse's that is in another.
    let main = song.verses.iter().find(|verse| !verse.translit).or_else(|| song.verses.first());
    let in_main = |verse: &Verse| main.is_some_and(|first| verse.same_language(first));
    let other = song.verses.iter().find(|verse| !in_main(verse));
    // The translation of each verse in the main language: the first verse in the other language
    // with its name, wherever it is written. Found before any group is made, so a translation
    // written before its verse is no group of its own.
    let mut taken = vec![false; song.verses.len()];
    let mut partner = vec![None; song.verses.len()];
    let mut pairs = 0;
    if pair && let Some(other) = other {
        for (at, verse) in song.verses.iter().enumerate() {
            if !in_main(verse) {
                continue;
            }
            let found = (0..song.verses.len()).find(|&have| {
                !taken[have] && song.verses[have].same_language(other) && song.verses[have].name == verse.name
            });
            if let Some(have) = found {
                taken[have] = true;
                partner[at] = Some(have);
                pairs += 1;
            }
        }
    }
    // Each group with the place of the verse it was made from, for the verse order.
    let mut groups: Vec<(usize, Group)> = Vec::new();
    for (at, verse) in song.verses.iter().enumerate() {
        if taken[at] {
            continue;
        }
        let slides = match partner[at] {
            Some(have) => paired(&verse.slides, &song.verses[have].slides),
            None => own(&verse.slides),
        };
        let name = group_name(&verse.name);
        groups.push((at, Group { id: Uuid::new_v4(), color: group_color(&name), name, slides }));
    }
    let (year, publisher) = year_and_publisher(&song.copyright);
    let copyright = Copyright {
        author: song.authors.join(", "),
        publisher,
        year,
        ccli_song: song.ccli_no.clone(),
        ..Copyright::default()
    };
    let mut made = Presentation {
        id: Uuid::new_v4(),
        title: title.to_owned(),
        groups: groups.iter().map(|(_, group)| group.clone()).collect(),
        copyright,
        theme: None,
        arrangements: Vec::new(),
        arrangement: None,
        loops: false,
        transition: None,
        catalog: None,
    };
    // The verse order plays the verses it names, a name meaning the main language's verse first:
    // the verse of that name (without case), else the verse of the part it names, as the groups
    // are named (`c1` finds the verse `c`, both being the Chorus).
    let (mut by_name, mut by_part) = (HashMap::new(), HashMap::new());
    for main in [true, false] {
        for (at, group) in groups.iter().filter(|(at, _)| in_main(&song.verses[*at]) == main) {
            let name = &song.verses[*at].name;
            by_name.entry(name.to_ascii_lowercase()).or_insert(group.id);
            by_part.entry(part_key(name)).or_insert(group.id);
        }
    }
    let named = |want: &str| by_name.get(&want.to_ascii_lowercase()).or_else(|| by_part.get(&part_key(want))).copied();
    let order: Vec<Uuid> = song.verse_order.iter().filter_map(|want| named(want)).collect();
    if !order.is_empty() {
        let arrangement = Arrangement { id: Uuid::new_v4(), name: AS_SUNG.to_owned(), groups: order, auto: false };
        made.arrangement = Some(arrangement.id);
        made.arrangements.push(arrangement);
    }
    // As a text import's: without an order of its own, the chorus is sung after each verse where
    // that changes the written order.
    // XML escaping has been read by the parser. Decode any HTML references carried in the
    // resulting title and lyrics, as for lyrics from a plain-text file.
    made.decode_lyric_references();
    made.follow_parts_as_text(CHORUS_AFTER_EACH_VERSE);
    (made, pairs)
}

/// Why the file isn't an OpenLyrics song, as the end of "could not be read (…)".
fn not_a_song() -> String {
    t("notices.import.reason.not_openlyrics", "the file is damaged or isn't an OpenLyrics song file").to_owned()
}

/// Reads an OpenLyrics song file as an import takes it in (see [`super::import_other`]): its song
/// in the layout `mode` asks for; a song in two languages comes in paired unless asked for as
/// written, with the other layout beside it for "Import as written", and the key of the reading
/// the library may already have ([`super::ImportedFile`]). A song with no words in it says so.
pub fn import(path: &Path, mode: SongTextMode) -> Result<ImportedFile, String> {
    let name = file_name(path);
    let size = std::fs::metadata(path).map_err(|e| unreadable(&name, &e.to_string()))?.len();
    if size > LARGEST_SONG_FILE {
        return Err(too_large(&name));
    }
    let bytes = std::fs::read(path).map_err(|e| unreadable(&name, &e.to_string()))?;
    let text = sp_model::decode_text(&bytes);
    let song = read(&text).map_err(|why| match why {
        Refused::TooLarge => too_large(&name),
        Refused::NotASong => unreadable(&name, &not_a_song()),
    })?;
    let title = song.title.clone().unwrap_or_else(|| title_from_name(path));
    let chorus_after = crate::home::chorus_after_name();
    let (mut paired, pairs) = present(&song, &title, true);
    let (mut written, _) = present(&song, &title, false);
    paired.name_chorus_after(&chorus_after);
    written.name_chorus_after(&chorus_after);
    let key = |song: &Presentation| import_key(&as_imported(song.clone(), path));
    let read = match (mode, pairs > 0) {
        (SongTextMode::PairLanguages, true) => {
            let other_keys = vec![key(&written)];
            ImportedFile { as_written: Some(Box::new(written)), other_keys, ..ImportedFile::words(paired) }
        }
        (SongTextMode::PairLanguages, false) => ImportedFile::words(paired),
        (_, true) => {
            let other_keys = vec![key(&paired)];
            ImportedFile { other_keys, ..ImportedFile::words(written) }
        }
        (_, false) => ImportedFile::words(written),
    };
    if read.song.slide_count() == 0 {
        return Err(tf("notices.import.no_words", "{name} has no words in it.", &[("name", &name)]));
    }
    Ok(read)
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::i18n::{Language, english_of, with_language};

    /// A fresh folder under the system temporary folder, removed when dropped.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> TempDir {
            let dir = std::env::temp_dir().join(format!("softpresenter-openlyrics-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            TempDir(dir)
        }

        /// A file in the folder.
        fn write(&self, name: &str, text: &str) -> PathBuf {
            let path = self.0.join(name);
            std::fs::write(&path, text.as_bytes()).unwrap();
            path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// An OpenLyrics song around `inner`: its properties and its lyrics.
    fn xml(inner: &str) -> String {
        format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<song xmlns=\"{NAMESPACE}\" version=\"0.8\" createdIn=\"Test\">\n{inner}\n</song>\n"
        )
    }

    /// The first verse of "Amazing Grace" (John Newton, 1779), `<br/>` between its lines.
    const GRACE: &str = "Amazing grace how sweet the sound<br/>That saved a wretch like me<br/>I once was lost but now am found<br/>Was blind but now I see";
    /// The same lines in German, written for this test.
    const GNADE: &str = "Erstaunliche Gnade, wie süß der Klang<br/>Der einen Verlorenen wie mich errettete<br/>Ich war verloren, aber jetzt bin ich gefunden<br/>War blind, aber jetzt sehe ich";

    /// A verse with the given name and language, and one `lines` element.
    fn verse(name: &str, lang: &str, lines: &str) -> String {
        format!("<verse name=\"{name}\" lang=\"{lang}\"><lines>{lines}</lines></verse>")
    }

    /// Each slide with its group's name, its main words and its translation.
    fn slides(song: &Presentation) -> Vec<(String, Option<String>, Option<String>)> {
        song.groups
            .iter()
            .flat_map(|group| {
                group.slides.iter().map(move |slide| {
                    (
                        group.name.clone(),
                        slide.text_for(&Role::primary()).map(str::to_owned),
                        slide.text_for(&Role::translation()).map(str::to_owned),
                    )
                })
            })
            .collect()
    }

    /// The names of the groups an arrangement plays, in its order.
    fn sung(song: &Presentation) -> Vec<&str> {
        let order = song.active_arrangement().expect("an arrangement is chosen");
        order
            .groups
            .iter()
            .map(|id| song.groups.iter().find(|group| group.id == *id).expect("a group of the song").name.as_str())
            .collect()
    }

    /// What the import takes in, in English, as a drop or File › Import does.
    fn imported(path: &Path) -> Result<ImportedFile, String> {
        with_language(Language::English, || import(path, SongTextMode::PairLanguages))
    }

    /// What the import says of a file it refuses, in English.
    fn refused(path: &Path) -> String {
        imported(path).unwrap_err()
    }

    #[test]
    fn title_authors_copyright_and_ccli_number_are_read() {
        let dir = TempDir::new("details");
        let file = dir.write(
            "grace.xml",
            &xml(&format!(
                "<properties>\n\
                 <titles><title lang=\"de\">Eine Gnade</title><title>Amazing Grace</title><title lang=\"es\">Sublime gracia</title></titles>\n\
                 <authors><author type=\"words\">John Newton</author><author type=\"music\">  Newton  </author><author type=\"words\">John Newton</author></authors>\n\
                 <copyright>© 1779 Olney Press</copyright>\n\
                 <ccliNo>22025</ccliNo>\n\
                 <songbooks><songbook name=\"Hymns\" entry=\"1\"/></songbooks>\n\
                 </properties>\n\
                 <lyrics>{}</lyrics>",
                verse("v1", "en", GRACE)
            )),
        );
        let read = imported(&file).unwrap();
        assert_eq!(read.song.title, "Amazing Grace", "the title that is in no language");
        assert_eq!(read.song.copyright.author, "John Newton, Newton", "each author once, in order");
        assert_eq!(
            (read.song.copyright.year.as_str(), read.song.copyright.publisher.as_str()),
            ("1779", "Olney Press")
        );
        assert_eq!(read.song.copyright.ccli_song, "22025");
        assert_eq!(read.song.copyright.artist, "");
        assert_eq!(slides(&read.song), [("Verse 1".to_owned(), Some(GRACE.replace("<br/>", "\n")), None)]);
        assert!(read.as_written.is_none() && read.other_keys.is_empty(), "one language: as ever");
        assert!(is_openlyrics(&file));
        // A copyright line without a year gives the publisher alone.
        let plain = dir.write(
            "Plain.xml",
            &xml(&format!(
                "<properties><copyright>Public Domain</copyright></properties><lyrics>{}</lyrics>",
                verse("v1", "en", GRACE)
            )),
        );
        let song = imported(&plain).unwrap().song;
        assert_eq!((song.copyright.year.as_str(), song.copyright.publisher.as_str()), ("", "Public Domain"));
        // Without a title in no language, the first is the song's; without any, the file's name is.
        let first = dir.write(
            "First.xml",
            &xml(&format!(
                "<properties><titles><title lang=\"en\">Amazing Grace</title><title lang=\"de\">Eine Gnade</title></titles></properties>\
                 <lyrics>{}</lyrics>",
                verse("v1", "en", GRACE)
            )),
        );
        assert_eq!(imported(&first).unwrap().song.title, "Amazing Grace");
        let named =
            dir.write("Amazing_Grace_file.xml", &xml(&format!("<lyrics>{}</lyrics>", verse("v1", "en", GRACE))));
        assert_eq!(
            imported(&named).unwrap().song.title,
            "Amazing Grace file",
            "from the file's name, as other songs are"
        );
        assert!(!is_openlyrics(&dir.0), "a folder is no song file");
    }

    #[test]
    fn verse_names_become_the_groups_the_app_names_in_its_language() {
        let dir = TempDir::new("names");
        let names = [
            "v1", "v2", "c", "c2", "c1", "b", "b2", "p", "e", "i", "o", "t", "v7", "v", "V3", "c5", "v.1", "x",
            "Verse 4", "v1a",
        ];
        let lyrics: String = names.iter().map(|name| verse(name, "en", "One line")).collect();
        let file = dir.write("Parts.xml", &xml(&format!("<lyrics>{lyrics}</lyrics>")));
        let read = imported(&file).unwrap();
        let groups: Vec<&str> = read.song.groups.iter().map(|group| group.name.as_str()).collect();
        assert_eq!(
            groups,
            [
                "Verse 1",
                "Verse 2",
                "Chorus",
                "Chorus 2",
                "Chorus",
                "Bridge",
                "Bridge 2",
                "Pre-Chorus",
                "Ending",
                "Intro",
                "Outro",
                "Tag",
                "Verse 7",
                "Verse",
                "Verse 3",
                "Chorus 5",
                "Verse 1",
                "x",
                "Verse 4",
                "v1a"
            ],
            "c1 is the chorus, with c; a name in capitals and one with a dot are read; a number the Group menu has no name for follows the part's; a name that reads as no part is kept as written"
        );
        assert_eq!(read.song.groups[17].name, "x", "a name that reads as no part is kept as written");
        // In the app's language, as the Group menu names the parts.
        let russian = with_language(Language::Russian, || import(&file, SongTextMode::PairLanguages)).unwrap();
        let groups: Vec<&str> = russian.song.groups.iter().map(|group| group.name.as_str()).collect();
        assert_eq!(
            groups,
            [
                "Куплет 1",
                "Куплет 2",
                "Припев",
                "Припев 2",
                "Припев",
                "Мост",
                "Мост 2",
                "Предприпев",
                "Окончание",
                "Вступление",
                "Кода",
                "Тег",
                "Куплет 7",
                "Куплет",
                "Куплет 3",
                "Припев 5",
                "Куплет 1",
                "x",
                "Verse 4",
                "v1a"
            ],
            "a number the Group menu has no name for takes the menu's name for the part"
        );
        assert_eq!(russian.song.groups[5].color, group_color("Bridge"), "coloured as the part is, in any language");
        assert_eq!(russian.song.groups[2].color, group_color("Chorus"));
        assert_eq!(russian.song.groups[12].color, group_color("Verse 1"));
        assert_eq!(sp_model::part_of(&russian.song.groups[0].name), sp_model::Part::Verse);
        assert_eq!(sp_model::part_of(&russian.song.groups[7].name), sp_model::Part::PreChorus);
    }

    #[test]
    fn line_breaks_are_lines_and_chord_names_and_comments_are_left_out() {
        let dir = TempDir::new("lines");
        let file = dir.write(
            "Lines.xml",
            &xml(
                "<lyrics>\n\
                 <verse name=\"v1\" lang=\"en\" lines=\"auto\">\n\
                 <lines part=\"women\">Amazing <chord name=\"G\"/>grace how sweet the sound<chord name=\"C\"/>&#160;&#160;<br/>\n\
                 \tThat saved a <comment>remember to breathe</comment>wretch like me<br/></lines>\n\
                 <lines>I once was <chord root=\"D\">lo</chord>st<br/>   <br/>  </lines>\n\
                 <lines>   </lines>\n\
                 </verse>\n\
                 <verse name=\"v1\" lang=\"en\"><lines>Was blind but now I see</lines></verse>\n\
                 <verse name=\"v2\" lang=\"en\"><lines>Through &lt;i&gt;many&lt;/i&gt; dangers &amp; toils</lines></verse>\n\
                 <verse name=\"v9\" lang=\"en\"><lines></lines></verse>\n\
                 <!-- a comment in the XML -->\n\
                 </lyrics>",
            ),
        );
        let read = imported(&file).unwrap();
        assert_eq!(
            slides(&read.song),
            [
                (
                    "Verse 1".to_owned(),
                    Some("Amazing grace how sweet the sound\nThat saved a wretch like me".to_owned()),
                    None
                ),
                ("Verse 1".to_owned(), Some("I once was lost".to_owned()), None),
                ("Verse 1".to_owned(), Some("Was blind but now I see".to_owned()), None),
                ("Verse 2".to_owned(), Some("Through <i>many</i> dangers & toils".to_owned()), None),
            ],
            "each lines element a slide, a br a line, chords' names and comments gone (a chord's words kept), a verse \
             written again more slides of its group"
        );
        assert_eq!(read.song.groups.len(), 2, "a verse with no words makes no group");
    }

    #[test]
    fn the_verse_order_becomes_the_arrangement() {
        let dir = TempDir::new("order");
        let lyrics = format!(
            "{}{}{}{}",
            verse("v1", "en", "One"),
            verse("c", "en", "Sing"),
            verse("v2", "en", "Two"),
            verse("b", "en", "High")
        );
        let sung_file = dir.write(
            "Sung.xml",
            &xml(&format!("<properties><verseOrder>v1 c v2 C b v9</verseOrder></properties><lyrics>{lyrics}</lyrics>")),
        );
        let read = imported(&sung_file).unwrap();
        let order = read.song.active_arrangement().expect("the order is the song's arrangement");
        assert_eq!(order.name, sp_model::AS_SUNG);
        assert!(!order.auto);
        assert_eq!(
            sung(&read.song),
            ["Verse 1", "Chorus", "Verse 2", "Chorus", "Bridge"],
            "a name in any case, and one with no verse is skipped"
        );
        assert_eq!(
            read.song.arrangements.len(),
            1,
            "the file's order is the song's: no chorus-after arrangement beside it"
        );
        // A name in the order finds the verse of the part it names, as the groups are named: `c1`
        // is the Chorus the verse `c` makes. A name that is a verse's own finds that verse first.
        let lyrics = format!(
            "{}{}{}{}{}",
            verse("v1", "en", "One"),
            verse("c", "en", "Sing"),
            verse("v2", "en", "Two"),
            verse("i1", "en", "Hum"),
            verse("i2", "en", "Hum again")
        );
        let numbered = dir.write(
            "Numbered.xml",
            &xml(&format!(
                "<properties><verseOrder>i2 v1 c1 v2 C1 i1</verseOrder></properties><lyrics>{lyrics}</lyrics>"
            )),
        );
        let read = imported(&numbered).unwrap();
        assert_eq!(sung(&read.song), ["Intro", "Verse 1", "Chorus", "Verse 2", "Chorus", "Intro"]);
        let order = &read.song.active_arrangement().unwrap().groups;
        let words = |id: &Uuid| {
            let group = read.song.groups.iter().find(|group| group.id == *id).unwrap();
            group.slides[0].text_for(&Role::primary()).unwrap_or_default().to_owned()
        };
        assert_eq!((words(&order[0]), words(&order[5])), ("Hum again".to_owned(), "Hum".to_owned()));
        // An order far longer than any song's: the first thousand names are sung, the rest left out.
        let lyrics = format!("{}{}", verse("v1", "en", "One"), verse("c", "en", "Sing"));
        let long = dir.write(
            "Long.xml",
            &xml(&format!(
                "<properties><verseOrder>{}</verseOrder></properties><lyrics>{lyrics}</lyrics>",
                "v1 c ".repeat(5_000)
            )),
        );
        let read = imported(&long).unwrap();
        assert_eq!(read.song.active_arrangement().unwrap().groups.len(), MOST_IN_ORDER);
        // Without an order: as a text import, the chorus is sung after each verse where that
        // changes the written order, named in the app's language.
        let written = dir.write(
            "Written.xml",
            &xml(&format!(
                "<lyrics>{}{}{}</lyrics>",
                verse("v1", "en", "One"),
                verse("c", "en", "Sing"),
                verse("v2", "en", "Two")
            )),
        );
        let read = imported(&written).unwrap();
        let order = read.song.active_arrangement().expect("the chorus follows the parts");
        assert!(order.auto);
        assert_eq!(order.name, "Chorus after each verse");
        assert_eq!(sung(&read.song), ["Verse 1", "Chorus", "Verse 2", "Chorus"]);
        // Sung as written: no arrangement at all.
        let plain = dir.write(
            "Plain.xml",
            &xml(&format!(
                "<lyrics>{}{}{}</lyrics>",
                verse("v1", "en", "One"),
                verse("c", "en", "Sing"),
                verse("b", "en", "High")
            )),
        );
        let read = imported(&plain).unwrap();
        assert!(read.song.arrangements.is_empty() && read.song.arrangement.is_none());
    }

    #[test]
    fn two_languages_come_in_paired_and_as_written() {
        let dir = TempDir::new("two-languages");
        let chorus = "A line written for the chorus of this test";
        let file = dir.write(
            "Grace.xml",
            &xml(&format!(
                "<properties><titles><title>Amazing Grace</title><title lang=\"de\">Erstaunliche Gnade</title></titles></properties>\n\
                 <lyrics>\n\
                   {}\n\
                   <verse name=\"c\" lang=\"en\"><lines>{chorus}</lines></verse>\n\
                   <verse name=\"v1\" lang=\"de\"><lines>{GNADE}</lines></verse>\n\
                   <verse name=\"c\" lang=\"de\"><lines>Eine Zeile, für den Refrain dieses Tests geschrieben</lines></verse>\n\
                   <verse name=\"v2\" lang=\"de\"><lines>Zweite Strophe auf Deutsch</lines></verse>\n\
                 </lyrics>",
                verse("v1", "en", GRACE)
            )),
        );
        let read = imported(&file).unwrap();
        // The key of the paired reading, as the library would have it.
        let paired_key = import_key(&as_imported(read.song.clone(), &file));
        assert_eq!(read.song.title, "Amazing Grace");
        assert_eq!(
            slides(&read.song),
            [
                ("Verse 1".to_owned(), Some(GRACE.replace("<br/>", "\n")), Some(GNADE.replace("<br/>", "\n"))),
                (
                    "Chorus".to_owned(),
                    Some(chorus.to_owned()),
                    Some("Eine Zeile, für den Refrain dieses Tests geschrieben".to_owned())
                ),
                ("Verse 2".to_owned(), Some("Zweite Strophe auf Deutsch".to_owned()), None),
            ],
            "the translation under the main words on the same slides; a verse only the other language has is a group of its own"
        );
        let written = read.as_written.expect("the layout as written is kept beside it");
        let written_slides = slides(&written);
        assert_eq!(written_slides.len(), 5);
        assert!(written_slides.iter().all(|(_, main, below)| main.is_some() && below.is_none()));
        assert_eq!(
            written_slides.iter().map(|(name, _, _)| name.as_str()).collect::<Vec<_>>(),
            ["Verse 1", "Chorus", "Verse 1", "Chorus", "Verse 2"],
            "every verse a group, in the file's order"
        );
        assert_eq!(written_slides[2].1.as_deref(), Some(GNADE.replace("<br/>", "\n").as_str()));
        assert_eq!(read.other_keys.len(), 1, "the library may have it as written");
        // Asked for as written, the song comes so, and the paired reading is the one looked for.
        let as_written = with_language(Language::English, || import(&file, SongTextMode::AsWritten)).unwrap();
        assert!(as_written.as_written.is_none());
        assert_eq!(slides(&as_written.song), written_slides);
        assert_eq!(as_written.other_keys, vec![paired_key]);
        // The same through the import's own way in, as `sp song import` and a drop use it.
        let document =
            with_language(Language::English, || super::super::import_document_with(&file, SongTextMode::PairLanguages))
                .unwrap();
        assert!(document.as_written.is_some() && document.shown.is_none());
        assert_eq!(slides(&document.song), slides(&read.song));
        assert_eq!(
            with_language(Language::English, || super::super::import_file(&file)).unwrap().slide_count(),
            5,
            "import_file reads it as written"
        );
        // A song in one language has nothing to pair: the same either way.
        let one = dir.write("One.xml", &xml(&format!("<lyrics>{}</lyrics>", verse("v1", "en", GRACE))));
        assert!(imported(&one).unwrap().other_keys.is_empty());
        // The language of the first verse is the main one, whichever it is.
        let french_first = dir.write(
            "French.xml",
            &xml(&format!(
                "<lyrics>{}{}</lyrics>",
                verse("v1", "fr", "Étonnante grâce, qu'il est doux le son"),
                verse("v1", "en", GRACE)
            )),
        );
        let slides = slides(&imported(&french_first).unwrap().song);
        assert_eq!(slides[0].1.as_deref(), Some("Étonnante grâce, qu'il est doux le son"));
        assert_eq!(slides[0].2.as_deref(), Some(GRACE.replace("<br/>", "\n").as_str()));
    }

    #[test]
    fn a_translation_with_other_slides_keeps_its_verse_and_what_it_has_over_goes_with_the_last() {
        let dir = TempDir::new("uneven");
        let file = dir.write(
            "Uneven.xml",
            &xml(&format!(
                "<lyrics>{}{}</lyrics>",
                r#"<verse name="v1" lang="en"><lines>One<br/>Two</lines><lines>Three</lines></verse>"#,
                r#"<verse name="v1" lang="de"><lines>Eins</lines><lines>Zwei</lines><lines>Drei</lines></verse>"#,
            )),
        );
        let uneven = slides(&imported(&file).unwrap().song);
        assert_eq!(
            uneven,
            [
                ("Verse 1".to_owned(), Some("One\nTwo".to_owned()), Some("Eins".to_owned())),
                ("Verse 1".to_owned(), Some("Three".to_owned()), Some("Zwei\nDrei".to_owned())),
            ],
            "one slide of the translation to one of the words; what it has over goes with the last"
        );
        // The other way round: the later slides of the words have no translation.
        let file = dir.write(
            "Other.xml",
            &xml(&format!(
                "<lyrics>{}{}</lyrics>",
                r#"<verse name="v1" lang="en"><lines>One</lines><lines>Two</lines><lines>Three</lines></verse>"#,
                r#"<verse name="v1" lang="de"><lines>Eins</lines><lines>Zwei</lines></verse>"#,
            )),
        );
        let other = slides(&imported(&file).unwrap().song);
        assert_eq!(
            other.iter().map(|slide| slide.2.as_deref()).collect::<Vec<_>>(),
            [Some("Eins"), Some("Zwei"), None]
        );
    }

    #[test]
    fn a_transliteration_comes_in_under_the_words_it_transliterates() {
        let dir = TempDir::new("translit");
        // Words written for this test: a verse, its transliteration in the same `lang`, and a chorus.
        let file = dir.write(
            "Kotoba.xml",
            &xml(&format!(
                "<lyrics>{}{}{}</lyrics>",
                r#"<verse name="v1" lang="ja"><lines>あさの ひかりを<br/>うたおう</lines></verse>"#,
                r#"<verse name="v1" lang="ja" translit="true"><lines>Asa no hikari o<br/>Utaou</lines></verse>"#,
                r#"<verse name="c" lang="ja"><lines>ひかりの うた</lines></verse>"#,
            )),
        );
        let read = imported(&file).unwrap();
        assert_eq!(
            slides(&read.song),
            [
                (
                    "Verse 1".to_owned(),
                    Some("あさの ひかりを\nうたおう".to_owned()),
                    Some("Asa no hikari o\nUtaou".to_owned())
                ),
                ("Chorus".to_owned(), Some("ひかりの うた".to_owned()), None),
            ],
            "the transliteration is the other language, under the words: not more slides of the verse"
        );
        assert_eq!(read.as_written.expect("kept beside it").groups.len(), 3, "as written, every verse a group");
        // Written before the verse it transliterates, it is still the one under the words.
        let first = dir.write(
            "First.xml",
            &xml(&format!(
                "<lyrics>{}{}</lyrics>",
                r#"<verse name="v1" lang="ja" translit="true"><lines>Asa no hikari o</lines></verse>"#,
                r#"<verse name="v1" lang="ja"><lines>あさの ひかりを</lines></verse>"#,
            )),
        );
        let slides = slides(&imported(&first).unwrap().song);
        assert_eq!(
            slides,
            [("Verse 1".to_owned(), Some("あさの ひかりを".to_owned()), Some("Asa no hikari o".to_owned()))]
        );
    }

    #[test]
    fn a_file_that_is_not_openlyrics_is_refused_and_not_taken_for_a_song() {
        let dir = TempDir::new("not-openlyrics");
        // The right root in another namespace.
        let elsewhere = dir.write("Elsewhere.xml", "<song xmlns=\"http://example.com/song\"><lyrics/></song>");
        assert_eq!(
            refused(&elsewhere),
            "Elsewhere.xml could not be read (the file is damaged or isn't an OpenLyrics song file)."
        );
        assert!(!is_openlyrics(&elsewhere) && !super::super::is_importable(&elsewhere));
        // Another root in the namespace, and a web feed.
        let other_root = dir.write("Other.xml", &xml("").replace("<song ", "<songs "));
        assert!(refused(&other_root).contains("isn't an OpenLyrics song file"));
        assert!(!is_openlyrics(&other_root));
        let feed = dir.write("Feed.xml", "<?xml version=\"1.0\"?><rss><channel/></rss>");
        assert!(refused(&feed).starts_with("Feed.xml could not be read ("));
        // Dropped on the window, none is a song: as any other XML today; an OpenLyrics file is.
        assert_eq!(crate::file_drop::kind_of(&elsewhere), crate::file_drop::Kind::Other);
        let song = dir.write("Grace.xml", &xml(&format!("<lyrics>{}</lyrics>", verse("v1", "en", GRACE))));
        assert_eq!(crate::file_drop::kind_of(&song), crate::file_drop::Kind::Song);
        assert!(super::super::is_importable(&song));
        // The reason, in every language, and the English for the log.
        let spanish = with_language(Language::Spanish, || import(&elsewhere, SongTextMode::PairLanguages)).unwrap_err();
        assert_eq!(
            spanish,
            "No se pudo leer Elsewhere.xml (el archivo está dañado o no es un archivo de canción OpenLyrics)."
        );
        assert_eq!(
            english_of(&spanish),
            "Elsewhere.xml could not be read (the file is damaged or isn't an OpenLyrics song file)."
        );
        for language in [Language::German, Language::Russian, Language::Ukrainian] {
            let said = with_language(language, || import(&elsewhere, SongTextMode::PairLanguages)).unwrap_err();
            assert!(said.contains("OpenLyrics") && !said.contains('{'), "{language:?}: {said}");
            assert_eq!(
                english_of(&said),
                "Elsewhere.xml could not be read (the file is damaged or isn't an OpenLyrics song file).",
                "{language:?}"
            );
        }
    }

    #[test]
    fn malformed_xml_is_refused_with_the_notice() {
        let dir = TempDir::new("malformed");
        let not_a_song = "could not be read (the file is damaged or isn't an OpenLyrics song file).";
        // Cut short part way through.
        let cut: String = xml(&format!("<lyrics>{}</lyrics>", verse("v1", "en", GRACE))).chars().take(90).collect();
        let cut = dir.write("Cut.xml", &cut);
        assert_eq!(refused(&cut), format!("Cut.xml {not_a_song}"));
        assert!(!is_openlyrics(&cut));
        // Unclosed, a document type in it (no entity is ever expanded), not XML at all, empty.
        for (name, text) in [
            ("Unclosed.xml", xml("<lyrics><verse name=\"v1\"><lines>Words")),
            (
                "Type.xml",
                format!(
                    "<!DOCTYPE song [<!ENTITY words \"Amazing grace\">]>\n{}",
                    xml(&format!("<lyrics>{}</lyrics>", verse("v1", "en", "&words;")))
                ),
            ),
            ("Plain.xml", "Amazing grace, how sweet the sound".to_owned()),
            ("Empty.xml", String::new()),
        ] {
            let file = dir.write(name, &text);
            assert_eq!(refused(&file), format!("{name} {not_a_song}"), "{name}");
            // Told from its first part: one that begins as a song is taken for one.
            assert_eq!(is_openlyrics(&file), name == "Unclosed.xml", "{name}");
        }
        // Asked for as a song by the import's own way in too, as File › Import Songs and
        // `sp song import` do.
        let said =
            with_language(Language::English, || super::super::import_file(&dir.0.join("Unclosed.xml"))).unwrap_err();
        assert_eq!(said, format!("Unclosed.xml {not_a_song}"));
        // With no words in it, it says that, as other song files do.
        let no_words = dir.write(
            "NoWords.xml",
            &xml("<properties><titles><title>Grace</title></titles></properties><lyrics><verse name=\"v1\"><lines>  </lines></verse></lyrics>"),
        );
        assert_eq!(refused(&no_words), "NoWords.xml has no words in it.");
        assert!(is_openlyrics(&no_words), "it is an OpenLyrics song file, with nothing in it");
    }

    #[test]
    fn a_song_is_told_from_its_first_part_and_a_flood_of_namespaces_is_refused_unread() {
        let dir = TempDir::new("first-part");
        let not_a_song = "could not be read (the file is damaged or isn't an OpenLyrics song file).";
        // Words past the first part, in Cyrillic, the part ending inside a letter: a song.
        let long = |lead: &str| {
            xml(&format!("<lyrics>{}</lyrics>", verse("v1", "ru", &format!("{lead}{}", "Благодать ".repeat(2_000)))))
        };
        let text = [long(""), long("a")].into_iter().find(|text| !text.is_char_boundary(FIRST_READ)).unwrap();
        let song = dir.write("Long.xml", &text);
        assert!(is_openlyrics(&song));
        assert!(imported(&song).is_ok());
        // Damaged past its first part: a song by what it begins as, and its import says so.
        let damaged = dir.write("Damaged.xml", &xml(&format!("<lyrics>{}</lyrics>", "<<".repeat(10_000))));
        assert!(is_openlyrics(&damaged));
        assert_eq!(refused(&damaged), format!("Damaged.xml {not_a_song}"));
        // Thousands of namespaces in scope, and an element declaring one more for each: the XML
        // reader would copy them all for each. Refused before it reads a thing.
        let declared = |count: usize| -> String { (0..count).map(|n| format!(" xmlns:a{n}=\"urn:a{n}\"")).collect() };
        let copied = "<x xmlns:b=\"urn:b\"/>".repeat(1_000);
        let flood = xml(&format!("<lyrics{}>{copied}</lyrics>", declared(1_000)));
        assert_eq!(parse(&flood).err(), Some(Refused::NotASong));
        let flood = dir.write("Flood.xml", &flood);
        assert!(is_openlyrics(&flood), "it begins as a song");
        assert_eq!(refused(&flood), format!("Flood.xml {not_a_song}"));
        // Too many on the root itself, or a root that doesn't end in the first part: no song.
        let root = |attributes: &str| xml("<lyrics/>").replacen("<song ", &format!("<song{attributes} "), 1);
        let crowded = dir.write("Crowded.xml", &root(&declared(MOST_NAMESPACES)));
        assert!(!is_openlyrics(&crowded));
        let endless: String = (0..2_000).map(|n| format!(" a{n}=\"{n}\"")).collect();
        let endless = dir.write("Endless.xml", &root(&endless));
        assert!(!is_openlyrics(&endless));
        // A root that closes itself, after a comment, with `>` in a comment and in quotes.
        let quoted = dir.write(
            "Quoted.xml",
            &format!(
                "<?xml version=\"1.0\"?>\n<!-- made > by hand -->\n<song xmlns=\"{NAMESPACE}\" createdIn=\"a > b\"/>"
            ),
        );
        assert!(is_openlyrics(&quoted));
    }

    /// `count` attributes on one element, each with a name of its own as short as it can be
    /// (` a=""` … ` z=""`, ` aa=""` …): a letter, then the rest of its number in letters and
    /// figures, so no two are alike.
    fn crowded_attributes(count: usize) -> String {
        const FIRST: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
        const REST: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789";
        let mut out = String::with_capacity(count * 8);
        for at in 0..count {
            out.push(' ');
            out.push(char::from(FIRST[at % FIRST.len()]));
            let mut rest = at / FIRST.len();
            while rest > 0 {
                rest -= 1;
                out.push(char::from(REST[rest % REST.len()]));
                rest /= REST.len();
            }
            out.push_str("=\"\"");
        }
        out
    }

    #[test]
    fn an_element_crowded_with_attributes_is_refused_unread_and_at_once() {
        let dir = TempDir::new("crowded");
        let not_a_song = "could not be read (the file is damaged or isn't an OpenLyrics song file).";
        // Half a million attributes on one element, in a file no larger than a song file may be:
        // the XML reader would compare each with every one before it, for minutes. Refused
        // before it reads a thing, at once.
        let flood = xml(&format!("<properties{}/>", crowded_attributes(500_000)));
        assert!(flood.len() as u64 <= LARGEST_SONG_FILE, "{} bytes", flood.len());
        let began = std::time::Instant::now();
        assert_eq!(parse(&flood).err(), Some(Refused::NotASong));
        let took = began.elapsed();
        assert!(took < std::time::Duration::from_secs(2), "refused, but after {took:?}");
        let file = dir.write("Crowded.xml", &flood);
        assert!(is_openlyrics(&file), "it begins as a song");
        assert_eq!(refused(&file), format!("Crowded.xml {not_a_song}"), "as a damaged song file is");
        // As many as a file may have, all on one element, are read; one more is refused.
        let wrapper = xml("<properties/>").matches('=').count();
        let crowded = |count: usize| xml(&format!("<properties{}/>", crowded_attributes(count)));
        assert!(parse(&crowded(MOST_ATTRIBUTES - wrapper)).is_ok());
        assert_eq!(parse(&crowded(MOST_ATTRIBUTES - wrapper + 1)).err(), Some(Refused::NotASong));
    }

    #[test]
    fn a_song_with_a_chord_over_every_word_in_two_languages_still_imports() {
        let dir = TempDir::new("chords");
        // As full of attributes as the OpenLyrics project's own example songs are at their
        // fullest (452): a chord over every word of eight verses, each in two languages.
        let chorded = |words: &str| {
            words
                .split("<br/>")
                .map(|line| {
                    line.split(' ').map(|word| format!("<chord name=\"G\"/>{word}")).collect::<Vec<_>>().join(" ")
                })
                .collect::<Vec<_>>()
                .join("<br/>")
        };
        let verses: String = (1..=8)
            .map(|n| {
                let name = format!("v{n}");
                format!("{}{}", verse(&name, "en", &chorded(GRACE)), verse(&name, "de", &chorded(GNADE)))
            })
            .collect();
        let text =
            xml(&format!("<properties><titles><title>Grace</title></titles></properties><lyrics>{verses}</lyrics>"));
        let attributes = text.matches('=').count();
        assert!((440..MOST_ATTRIBUTES).contains(&attributes), "{attributes}");
        let file = dir.write("Chords.xml", &text);
        let read = imported(&file).expect("imported");
        assert_eq!(read.song.groups.len(), 8, "a group for each verse, its two languages paired");
        assert_eq!(
            slides(&read.song)[0],
            ("Verse 1".to_owned(), Some(GRACE.replace("<br/>", "\n")), Some(GNADE.replace("<br/>", "\n")))
        );
    }

    #[test]
    fn a_file_too_large_is_refused_as_other_files_are() {
        let dir = TempDir::new("too-large");
        let mut big = format!("<!--{}", " ".repeat(LARGEST_SONG_FILE as usize + 16));
        big.push_str("-->");
        big.push_str(&xml(&format!("<lyrics>{}</lyrics>", verse("v1", "en", GRACE))));
        let file = dir.write("Big.xml", &big);
        assert_eq!(refused(&file), "Big.xml is too large to be a song.");
        assert!(!is_openlyrics(&file), "too large to be looked into");
    }

    #[test]
    fn a_folder_with_an_openlyrics_song_and_a_chordpro_song_imports_both() {
        let dir = TempDir::new("folder");
        dir.write(
            "Grace.xml",
            &xml(&format!(
                "<properties><titles><title>Amazing Grace</title></titles></properties><lyrics>{}</lyrics>",
                verse("v1", "en", GRACE)
            )),
        );
        dir.write("River.cho", "{title: River Song}\n{start_of_verse}\nDown by the [C]river\n{eov}\n");
        dir.write("Notes.xml", "<?xml version=\"1.0\"?><rss><channel/></rss>");
        dir.write("Cut.xml", "<song");
        dir.write("Read me.md", "Just a note about the songs");
        let files = super::super::files_to_import(std::slice::from_ref(&dir.0));
        let names: Vec<&str> = files.iter().map(|(path, _)| path.file_name().unwrap().to_str().unwrap()).collect();
        assert_eq!(names, ["Grace.xml", "River.cho"], "the songs in it, in name order; other XML is no song, as today");
        let library = dir.0.file_name().unwrap().to_str().unwrap();
        assert!(files.iter().all(|(_, named)| named.as_deref() == Some(library)), "a library named after the folder");
        let (songs, problems) =
            with_language(Language::English, || super::super::load_songs(std::slice::from_ref(&dir.0)));
        assert!(problems.is_empty(), "{problems:?}");
        let titles: Vec<&str> = songs.iter().map(|loaded| loaded.song.title.as_str()).collect();
        assert_eq!(titles, ["Amazing Grace", "River Song"]);
        assert_eq!(songs[0].song.groups[0].name, "Verse 1");
        assert_eq!(songs[1].song.groups[0].name, "Verse 1", "the ChordPro song's verse");
        // `sp song import` of the file alone, as `import_file` reads it.
        let file = dir.0.join("Grace.xml");
        let song = with_language(Language::English, || super::super::import_file(&file)).unwrap();
        assert_eq!((song.title.as_str(), song.slide_count()), ("Amazing Grace", 1));
    }

    #[test]
    fn the_import_window_offers_openlyrics_song_files() {
        // Among the song files, so the Import files window (and first-start setup's) offers them.
        assert!(super::super::song_file_endings().contains(&ENDING), "among the song files, so the window offers them");
        for name in ["Song.XML", "song.xml", "Song.Xml"] {
            assert!(has_extension(Path::new(name), ENDING), "{name}");
        }
        // The notice that says what songs come from names them too.
        let dir = TempDir::new("kinds");
        let other = dir.write("Notes.bin", "not a song");
        let kind = with_language(Language::English, || super::super::import_other(&other, SongTextMode::PairLanguages))
            .unwrap_err();
        assert!(kind.contains("OpenLyrics files (.xml)"), "{kind}");
    }

    #[test]
    fn the_verse_order_names_the_main_languages_verse_and_the_paired_song_plays_it() {
        let dir = TempDir::new("order-paired");
        let file = dir.write(
            "Both.xml",
            &xml(&format!(
                "<properties><verseOrder>v1 v2 c</verseOrder></properties>\n\
                 <lyrics>{}{}{}{}{}{}</lyrics>",
                verse("v1", "de", "Eins"),
                verse("v1", "en", "One"),
                verse("v2", "en", "Two"),
                verse("v2", "de", "Zwei"),
                verse("c", "en", "Sing"),
                verse("c", "de", "Singt")
            )),
        );
        let read = imported(&file).unwrap();
        let names: Vec<&str> = read.song.groups.iter().map(|group| group.name.as_str()).collect();
        assert_eq!(
            names,
            ["Verse 1", "Verse 2", "Chorus"],
            "paired: the main language is the first verse's, German here"
        );
        assert_eq!(slides(&read.song)[0], ("Verse 1".to_owned(), Some("Eins".to_owned()), Some("One".to_owned())));
        assert_eq!(sung(&read.song), ["Verse 1", "Verse 2", "Chorus"]);
        // As written, every verse a group, and the order still plays the main language's.
        let written = read.as_written.unwrap();
        let names: Vec<&str> = written.groups.iter().map(|group| group.name.as_str()).collect();
        assert_eq!(names, ["Verse 1", "Verse 1", "Verse 2", "Verse 2", "Chorus", "Chorus"]);
        let order = written.active_arrangement().unwrap();
        let words: Vec<&str> = order
            .groups
            .iter()
            .map(|id| {
                written.groups.iter().find(|group| group.id == *id).unwrap().slides[0]
                    .text_for(&Role::primary())
                    .unwrap()
            })
            .collect();
        assert_eq!(words, ["Eins", "Zwei", "Singt"]);
    }
}
