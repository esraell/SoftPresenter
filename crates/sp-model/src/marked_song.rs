//! Songs kept one to a file as XML: a `song` element in no namespace, whose `lyrics` are lines of
//! text with marks at their starts. `[V1]`, `[C]`, `[B]`… on a line of its own begins a part, a
//! space begins a line of words, a full stop a line of chords and a semicolon a remark; `||` in
//! the words begins another slide and `|` another line. In a part whose mark ends in L (`[V1L]`)
//! every second line of words is in the other language. `presentation` is the order of singing
//! ("V1 C V2 C"). Under a mark without a number, lines that each begin with one are the verses of
//! those numbers, written together line by line.
//!
//! All of it is from what is published: the format's page and the guide of the program it comes
//! from, the manual of another program that keeps its songs the same way (the semicolon, `|`, the L
//! and the column break), and how public hymn books in this form are written (marks in small
//! letters, `C` and `C1` for one part, the numbered lines).
//!
//! The file isn't trusted: its XML is read within limits ([`song_xml`]), and so are its slides and
//! its order. Every element is either read here or counted as left behind, and a line that begins
//! as none of those kinds is kept as words.

use std::collections::{HashMap, HashSet};

use roxmltree::Node;

use crate::carried::{CarriedSong, LeftKind};
use crate::reading::{
    MOST_IN_ORDER, MOST_SLIDES, MOST_TEXT, PartNames, Tally, detail, holds_something, one_line, short_name, song_xml,
    text_in,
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
    let mut title = detail(&said.title, &mut tally);
    if title.is_empty() {
        title = detail(file_title, &mut tally);
    }
    let texts = [&said.title, &said.author, &said.copyright, &said.order, &lyrics];
    let made = if lyrics.len() > MOST_TEXT {
        Err(NoWords::TooLong)
    } else if texts.iter().any(|text| text.contains(char::REPLACEMENT_CHARACTER)) {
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
        "hymn_number" | "aka" | "theme" | "alttheme" | "user1" | "user2" | "user3" | "tempo" | "timesig"
        | "time_sig" => {
            tally.add(LeftKind::Notes, usize::from(filled));
            return Ok(());
        }
        // Songs have these with settings alone, which say nothing of the song itself.
        "style" | "backgrounds" | "linked_songs" => {
            if node.children().any(|child| child.is_element()) || filled {
                tally.named(LeftKind::Unknown, name);
            }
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

/// What a line has between its brackets, when it is a mark. (One may have a space before it, but
/// nothing after it.)
fn mark_in(line: &str) -> Option<&str> {
    let inside = line.trim().strip_prefix('[')?.strip_suffix(']')?;
    (!inside.contains(['[', ']'])).then_some(inside)
}

/// The verse a line of several written together is of, and its words.
fn numbered(line: &str) -> Option<(u32, &str)> {
    let number = line.chars().next()?.to_digit(10).filter(|number| *number > 0)?;
    let words = line.get(1..)?;
    (!words.starts_with(|c: char| c.is_ascii_digit())).then_some((number, words))
}

/// The parts of the lyrics, in the order they are written.
fn parts_of(lyrics: &str, tally: &mut Tally) -> Result<Vec<Part>, NoWords> {
    let mut parts: Vec<Part> = Vec::new();
    // Where the verses written together begin among the parts, their kind, and whether their second
    // lines are in the other language.
    let mut together: Option<(usize, &'static str, bool)> = None;
    let lines: Vec<&str> = lyrics.lines().filter(|line| !line.trim().is_empty()).collect();
    for (at, line) in lines.iter().copied().enumerate() {
        match line.chars().next() {
            Some('.') => {
                tally.add(LeftKind::Chords, 1);
                continue;
            }
            Some(';') => {
                tally.add(LeftKind::Notes, 1);
                continue;
            }
            // A break between columns on paper.
            _ if line.trim_start().starts_with("!--") => {
                tally.add(LeftKind::Looks, 1);
                continue;
            }
            _ => {}
        }
        if let Some(inside) = mark_in(line) {
            if parts.len() >= MOST_SLIDES {
                return Err(NoWords::TooLong);
            }
            let (mark, two_languages) = Mark::of(inside);
            let under = lines[at + 1..].iter().take_while(|line| mark_in(line).is_none());
            let mut words = under.filter(|line| !line.starts_with(['.', ';'])).peekable();
            let each_numbered = words.peek().is_some() && words.all(|line| numbered(line).is_some());
            together = match mark {
                Mark::Known(kind, None) if each_numbered => Some((parts.len(), kind, two_languages)),
                _ => {
                    parts.push(Part::new(mark, inside, two_languages));
                    None
                }
            };
            continue;
        }
        if let Some((first, kind, two_languages)) = together
            && let Some((number, words)) = numbered(line)
        {
            let mark = Mark::Known(kind, Some(number));
            let place = parts[first..].iter().position(|part| part.mark == mark).map(|place| first + place);
            let place = place.unwrap_or(parts.len());
            if place == parts.len() {
                parts.push(Part::new(mark, "", two_languages));
            }
            parts[place].take(words)?;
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
    let (year, publisher) = year_and_publisher(&detail(&said.copyright, tally));
    song.copyright.author = detail(&said.author, tally);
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

    // (Spaces part the names in files; the program's guide to its remote commands has commas.)
    let mut order: Vec<Uuid> = Vec::new();
    let named: Vec<&str> =
        said.order.split(|c: char| c == ',' || c.is_whitespace()).filter(|name| !name.is_empty()).collect();
    tally.add(LeftKind::Cut, named.len().saturating_sub(MOST_IN_ORDER));
    for name in named.into_iter().take(MOST_IN_ORDER) {
        let (mark, _) = Mark::of(name);
        let meant = || mark.meant().and_then(|mark| groups.get(&mark));
        match groups.get(&mark).or_else(meant) {
            Some(group) => order.push(*group),
            None => wordless.push(name_of(&mark, &short_name(name))),
        }
    }
    // An order names a part by its mark: of two parts with one mark and other words, it has the
    // first, and the other is in the song without being sung.
    if !order.is_empty() {
        for part in parts.iter().filter(|part| !part.slides.is_empty()) {
            let sung = groups.get(&part.mark);
            if same.get(&(&part.mark, part.slides.as_slice())) != sung {
                tally.named(LeftKind::Unknown, &name_of(&part.mark, &part.written));
            }
        }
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
