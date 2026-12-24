//! Songs kept one to a file as XML: a `song` element in no namespace, whose `lyrics` are lines of
//! text with marks at their starts. `[V1]`, `[C]`, `[B]`… on a line of its own begins a part, a
//! space begins a line of words, a full stop a line of chords and a semicolon a remark; `||` in
//! the words begins another slide and `|` another line. In a part whose mark ends in L (`[V1L]`)
//! every second line of words is in the other language. `presentation` is the order of singing
//! ("V1 C V2 C").
//!
//! All of it is from what is published for people who use or write such files: the format's page
//! and the guide of the program it comes from, and the manual of another program that keeps its
//! songs the same way (the semicolon, `|` and the L). No program's code was used.
//!
//! The file isn't trusted: its XML is read within limits ([`song_xml`]), and so are its slides and
//! its order. Every element is either read here or counted as left behind, and a line that begins
//! as none of those kinds is kept as words.

use std::collections::{HashMap, HashSet};

use roxmltree::Node;

use crate::carried::{CarriedSong, LeftKind};
use crate::reading::{
    MOST_IN_ORDER, MOST_SLIDES, PartNames, Tally, holds_something, one_line, short_name, song_xml, text_in,
};
use crate::{
    AS_SUNG, Arrangement, CHORUS_AFTER_EACH_VERSE, Group, NoWords, Object, Presentation, Reason, Role, Slide, Uuid,
    group_color, parse_song_text, section_name, year_and_publisher,
};

/// Whether the first part of a file begins such a song: its root is `song` with no namespace, and
/// `lyrics` of text follow. `false` when they don't begin in `head`, or begin with an element:
/// other programs' XML has a `song` of its own.
pub fn begins_as_marked_song(head: &str) -> bool {
    let mut rest = head.trim_start();
    // The declaration, remarks and instructions before the root.
    loop {
        let end = if rest.starts_with("<?") {
            rest.split_once("?>")
        } else if rest.starts_with("<!--") {
            rest.split_once("-->")
        } else {
            break;
        };
        let Some((_, after)) = end else { return false };
        rest = after.trim_start();
    }
    let Some((tag, inside)) = rest.strip_prefix("<song").and_then(|rest| rest.split_once('>')) else { return false };
    if tag.contains("xmlns") || !(tag.is_empty() || tag.starts_with(char::is_whitespace)) {
        return false;
    }
    let Some((_, lyrics)) = inside.split_once("<lyrics>") else { return false };
    let lyrics = lyrics.trim_start();
    !lyrics.starts_with('<') || lyrics.starts_with("</") || lyrics.starts_with("<![CDATA[")
}

/// Reads a song from its file's text. `key` names it in its library, `file_title` is its title
/// when the file gives none. An error is about the file: damaged, or not such a song.
pub fn read_marked_song(text: &str, key: &str, file_title: &str, names: PartNames) -> Result<CarriedSong, Reason> {
    let document = song_xml(text)?;
    let root = document.root_element();
    if root.tag_name().name() != "song" || root.tag_name().namespace().is_some() {
        return Err(Reason::DocumentDamaged);
    }
    let mut tally = Tally::default();
    let mut said = Said::default();
    for node in root.children() {
        if node.is_element() {
            read_element(node, &mut said, &mut tally)?;
        } else if node.is_text() && node.text().is_some_and(|text| !text.trim().is_empty()) {
            tally.add(LeftKind::Unknown, 1);
        }
    }
    let Some(lyrics) = said.lyrics.take() else { return Err(Reason::DocumentDamaged) };
    let mut title = one_line(&said.title);
    if title.is_empty() {
        title = one_line(file_title);
    }
    let texts = [&said.title, &said.author, &said.copyright, &lyrics];
    let made = if texts.iter().any(|text| text.contains(char::REPLACEMENT_CHARACTER)) {
        Err(NoWords::Letters)
    } else {
        song_of(&said, &title, &lyrics, names, &mut tally)
    };
    let (song, wordless) = match made {
        Ok((song, wordless)) => (Ok(song), wordless),
        Err(why) => (Err(why), Vec::new()),
    };
    Ok(CarriedSong {
        key: key.to_owned(),
        library: None,
        title,
        song,
        behind: Vec::new(),
        boxes: Vec::new(),
        wordless,
        left: tally.done(),
    })
}

/// What the file says of a song.
#[derive(Default)]
struct Said {
    title: String,
    author: String,
    copyright: String,
    ccli: String,
    order: String,
    lyrics: Option<String>,
}

fn read_element(node: Node, said: &mut Said, tally: &mut Tally) -> Result<(), Reason> {
    let name = node.tag_name().name();
    let text = text_in(node);
    let filled = !text.trim().is_empty();
    let into = match name {
        "title" => &mut said.title,
        "author" => &mut said.author,
        "copyright" => &mut said.copyright,
        "ccli" => &mut said.ccli,
        "presentation" => &mut said.order,
        "lyrics" => {
            // Lyrics made of elements are another program's.
            if node.children().any(|child| child.is_element()) {
                return Err(Reason::DocumentDamaged);
            }
            let lyrics = said.lyrics.get_or_insert_default();
            lyrics.push_str(&text);
            lyrics.push('\n');
            return Ok(());
        }
        "key" | "key_line" | "capo" => {
            tally.add(LeftKind::Chords, usize::from(filled));
            return Ok(());
        }
        "hymn_number" | "aka" | "theme" | "alttheme" | "user1" | "user2" | "user3" | "tempo" | "timesig" => {
            tally.add(LeftKind::Notes, usize::from(filled));
            return Ok(());
        }
        // Every song names a style; one with elements in it has a look of its own.
        "style" => {
            tally.add(LeftKind::Looks, usize::from(node.children().any(|child| child.is_element())));
            return Ok(());
        }
        _ => {
            if holds_something(node) {
                tally.named(LeftKind::Unknown, name);
            }
            return Ok(());
        }
    };
    if filled && into.is_empty() {
        *into = text;
    } else if filled {
        // The same element a second time.
        tally.named(LeftKind::Unknown, name);
    }
    Ok(())
}

/// Which part of a song a mark names.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Mark {
    /// Words before any mark, or under an empty one.
    None,
    /// One of the marks the format knows, with its number.
    Known(&'static str, Option<u32>),
    /// A mark of the person's own, in small letters.
    Own(String),
}

impl Mark {
    /// The mark between the brackets, or a name in the order, and whether its second lines are in
    /// the other language.
    fn of(inside: &str) -> (Mark, bool) {
        let lower = short_name(inside).to_lowercase();
        if let Some((kind, number)) = known(&lower) {
            return (Mark::Known(kind, number), false);
        }
        if let Some((kind, number)) = lower.strip_suffix('l').and_then(known) {
            return (Mark::Known(kind, number), true);
        }
        (if lower.is_empty() { Mark::None } else { Mark::Own(lower) }, false)
    }

    /// The mark this one means when no part has it as it is written: `C` and `C1` are one part,
    /// as `V` and `V1` are.
    fn meant(&self) -> Option<Mark> {
        match self {
            Mark::Known(kind, None) => Some(Mark::Known(kind, Some(1))),
            Mark::Known(kind, Some(1)) => Some(Mark::Known(kind, None)),
            _ => None,
        }
    }
}

/// A mark the format knows, in small letters: a letter, a number (a verse), or both.
fn known(lower: &str) -> Option<(&'static str, Option<u32>)> {
    const KINDS: [(char, &str); 5] =
        [('v', "verse"), ('c', "chorus"), ('b', "bridge"), ('p', "prechorus"), ('t', "tag")];
    let lettered = KINDS.iter().find_map(|(letter, kind)| Some((*kind, lower.strip_prefix(*letter)?)));
    let (kind, digits) = lettered.unwrap_or(("verse", lower));
    let digits = digits.trim_start();
    if digits.is_empty() {
        return lettered.map(|(kind, _)| (kind, None));
    }
    let number = digits.len() <= 3 && digits.bytes().all(|byte| byte.is_ascii_digit());
    Some((kind, Some(digits.parse().ok().filter(|_| number)?)))
}

/// A slide's lines, and those in the other language.
type Lines = (Vec<String>, Vec<String>);

/// A part of the words, as marked.
struct Part {
    mark: Mark,
    /// The mark as it is written.
    written: String,
    slides: Vec<Lines>,
    /// Every second line is in the other language.
    two_languages: bool,
    /// The slide the last line began on, when the next is that line in the other language.
    translates: Option<usize>,
}

impl Part {
    fn new(mark: Mark, written: &str, two_languages: bool) -> Part {
        Part { mark, written: short_name(written), slides: vec![Lines::default()], two_languages, translates: None }
    }

    /// Takes a line of words in, its slides parted at `||` and its lines at `|`.
    fn take(&mut self, line: &str) -> Result<(), NoWords> {
        let translates = self.translates.take();
        let start = translates.unwrap_or(self.slides.len() - 1);
        if self.two_languages && translates.is_none() {
            // (A line that only begins a slide has no other language.)
            self.translates = line.contains(|c: char| c != '|' && !c.is_whitespace()).then_some(start);
        }
        for (more, slide) in line.split("||").enumerate() {
            let at = start + more;
            if at == self.slides.len() {
                if at >= MOST_SLIDES {
                    return Err(NoWords::TooLong);
                }
                self.slides.push(Lines::default());
            }
            let (main, other) = &mut self.slides[at];
            let into = if translates.is_some() { other } else { main };
            into.extend(slide.split('|').map(one_line).filter(|words| !words.is_empty()));
        }
        Ok(())
    }
}

/// The parts of the lyrics, in the order they are written.
fn parts_of(lyrics: &str, tally: &mut Tally) -> Result<Vec<Part>, NoWords> {
    let mut parts: Vec<Part> = Vec::new();
    for line in lyrics.lines().filter(|line| !line.trim().is_empty()) {
        match line.chars().next() {
            Some('.') => {
                tally.add(LeftKind::Chords, 1);
                continue;
            }
            Some(';') => {
                tally.add(LeftKind::Notes, 1);
                continue;
            }
            _ => {}
        }
        // (A mark may have a space before it, but nothing after it.)
        let mark = line.trim().strip_prefix('[').and_then(|rest| rest.strip_suffix(']'));
        if let Some(inside) = mark.filter(|inside| !inside.contains(['[', ']'])) {
            if parts.len() >= MOST_SLIDES {
                return Err(NoWords::TooLong);
            }
            let (mark, two_languages) = Mark::of(inside);
            parts.push(Part::new(mark, inside, two_languages));
            continue;
        }
        if parts.is_empty() {
            parts.push(Part::new(Mark::None, "", false));
        }
        if let Some(part) = parts.last_mut() {
            part.take(line)?;
        }
    }
    Ok(parts)
}

/// The song, and the names of its parts that have no words.
fn song_of(
    said: &Said,
    title: &str,
    lyrics: &str,
    names: PartNames,
    tally: &mut Tally,
) -> Result<(Presentation, Vec<String>), NoWords> {
    let mut parts = parts_of(lyrics, tally)?;
    for part in &mut parts {
        part.slides.retain(|(main, other)| !main.is_empty() || !other.is_empty());
    }
    let slides: usize = parts.iter().map(|part| part.slides.len()).sum();
    if slides == 0 {
        return Err(NoWords::Empty);
    }
    if slides > MOST_SLIDES {
        return Err(NoWords::TooLong);
    }
    let name_of = |mark: &Mark, written: &str| match mark {
        Mark::None => String::new(),
        Mark::Known(kind, number) => names(kind, *number),
        Mark::Own(_) => section_name(written).unwrap_or_else(|| written.to_owned()),
    };
    let mut song = parse_song_text(title, "");
    let (year, publisher) = year_and_publisher(&one_line(&said.copyright));
    song.copyright.author = one_line(&said.author);
    song.copyright.year = year;
    song.copyright.publisher = publisher;
    song.copyright.ccli_song = said.ccli.chars().filter(char::is_ascii_digit).take(20).collect();

    // A part written again word for word, or its mark alone, is the same part sung again.
    let mut groups: HashMap<&Mark, Uuid> = HashMap::new();
    let mut same: HashMap<(&Mark, &[Lines]), Uuid> = HashMap::new();
    let mut written: Vec<Uuid> = Vec::new();
    let mut wordless: Vec<String> = Vec::new();
    for part in &parts {
        let before = if part.slides.is_empty() {
            groups.get(&part.mark)
        } else {
            same.get(&(&part.mark, part.slides.as_slice()))
        };
        if let Some(group) = before {
            written.push(*group);
            continue;
        }
        let name = name_of(&part.mark, &part.written);
        if part.slides.is_empty() {
            wordless.push(name);
            continue;
        }
        let slides = part.slides.iter().map(slide_of).collect();
        let group = Group { id: Uuid::new_v4(), color: group_color(&name), name, slides };
        written.push(group.id);
        groups.entry(&part.mark).or_insert(group.id);
        same.insert((&part.mark, part.slides.as_slice()), group.id);
        song.groups.push(group);
    }

    let mut order: Vec<Uuid> = Vec::new();
    let named: Vec<&str> =
        said.order.split(|c: char| c == ',' || c.is_whitespace()).filter(|name| !name.is_empty()).collect();
    let mut rest = &named[..named.len().min(MOST_IN_ORDER)];
    tally.add(LeftKind::Cut, named.len() - rest.len());
    while let Some(name) = rest.first() {
        // (A mark of the person's own may be a few words: the longest name a part has.)
        let own = (2..=rest.len().min(4)).rev().find_map(|words| {
            let mark = Mark::Own(short_name(&rest[..words].join(" ")).to_lowercase());
            Some((words, *groups.get(&mark)?))
        });
        if let Some((words, group)) = own {
            order.push(group);
            rest = &rest[words..];
            continue;
        }
        let (mark, _) = Mark::of(name);
        let meant = || mark.meant().and_then(|mark| groups.get(&mark));
        match groups.get(&mark).or_else(meant) {
            Some(group) => order.push(*group),
            None => wordless.push(name_of(&mark, &short_name(name))),
        }
        rest = &rest[1..];
    }
    let mut seen = HashSet::new();
    wordless.retain(|name| !name.is_empty() && seen.insert(name.clone()));
    if order.is_empty() && written.len() > song.groups.len() {
        order = written;
    }
    if !order.is_empty() {
        let as_sung = Arrangement { id: Uuid::new_v4(), name: AS_SUNG.to_owned(), groups: order, auto: false };
        song.arrangement = Some(as_sung.id);
        song.arrangements.push(as_sung);
    }
    song.decode_lyric_references();
    // As for words from a text file: without an order of its own, the chorus after each verse.
    song.follow_parts_as_text(CHORUS_AFTER_EACH_VERSE);
    Ok((song, wordless))
}

fn slide_of((main, other): &Lines) -> Slide {
    let mut boxes = Vec::new();
    if !main.is_empty() {
        boxes.push(Object::text(Role::primary(), main.join("\n")));
    }
    if !other.is_empty() {
        boxes.push(Object::text(Role::translation(), other.join("\n")));
    }
    Slide::new(boxes)
}

#[cfg(test)]
mod tests;
