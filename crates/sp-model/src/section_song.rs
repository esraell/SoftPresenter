//! Songs kept as sections with an empty line between them, each a slide, whose first line can name
//! its part ("Verse 1"): in a pack, a zip with an XML file for each song, or in a database
//! ([`crate::section_script`]). The order they are sung in names parts by their first letters and
//! number ("V1 C V2 C"). A translation is kept whole, its pieces standing for the sections in turn.
//!
//! The layout is from the program's public source (docs/licences/song-documents.md); none of its
//! code is here. The files aren't trusted: a pack is read by [`crate::bounded_zip`] within limits,
//! and its songs' XML within those of [`crate::reading`].

use std::collections::HashSet;

use crate::bounded_zip::{ZipLimits, ZipRefusal, for_each_entry, read_entry};
use crate::carried::{Carried, CarriedSong, LeftKind, MOST_CARRIED_SONGS};
use crate::import::{is_chord, is_repeat_mark};
use crate::reading::{
    MOST_SLIDES, PartNames, Tally, base_name, decode_xml, detail, holds_something, one_line, song_xml, text_in,
};
use crate::reason::Reason;
use crate::sung_parts::{Lines, SungPart, once_each, order_of, song_of_parts};
use crate::{Copyright, NoWords, section_name, year_and_publisher};

/// What a pack may hold: a song comes to a few kilobytes.
const PACK: ZipLimits = ZipLimits {
    file: 256 * 1024 * 1024,
    entry: 16 * 1024 * 1024,
    unpacked: 1024 * 1024 * 1024,
    entries: MOST_CARRIED_SONGS,
};

/// The kinds of part, as they are written and as the app has them. (The longer of two that begin
/// alike comes first.)
const KINDS: [(&str, &str); 9] = [
    ("verse", "verse"),
    ("chorus", "chorus"),
    ("pre-chorus", "prechorus"),
    ("pre chorus", "prechorus"),
    ("bridge", "bridge"),
    ("tag", "tag"),
    ("intro", "intro"),
    ("outro", "outro"),
    ("ending", "ending"),
];

/// A section's title line, if it has one apart from its words, and its lines.
pub(crate) type Section = (String, Vec<String>);

/// A song as it is kept, before it is made into one of the app's.
#[derive(Default)]
pub(crate) struct Kept {
    pub title: String,
    pub author: String,
    pub ccli: String,
    pub copyright: String,
    pub year: String,
    pub publisher: String,
    pub sequence: String,
    pub sections: Vec<Section>,
    /// The sections in other languages, by the language's name: the one shown first.
    pub translations: Vec<(String, Vec<Section>)>,
}

/// Reads every song of a pack (its bytes, whole), handing each to `each`, then what else is in it,
/// until `until` says to stop. A damaged song is handed over as one, and the next is read.
pub fn read_song_pack(
    pack: &[u8],
    names: PartNames,
    until: &dyn Fn() -> bool,
    each: &mut dyn FnMut(Carried),
) -> Result<(), ZipRefusal> {
    if pack.len() as u64 > PACK.file {
        return Err(ZipRefusal::UnpacksTooMuch);
    }
    // The zip as a whole: its list is sound and short, and no entries share their bytes.
    for_each_entry(pack, &PACK, |_| false, |_, _, _| Ok(()))?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(pack)).map_err(|_| ZipRefusal::Damaged)?;
    let mut left = Tally::default();
    let mut keys: HashSet<String> = HashSet::new();
    let mut room = PACK.unpacked;
    for at in 0..zip.len() {
        if until() {
            return Ok(());
        }
        let (name, is_folder) = {
            let entry = zip.by_index_raw(at).map_err(|_| ZipRefusal::Damaged)?;
            (crate::zip_entry_name(entry.name_raw()), entry.is_dir())
        };
        if is_folder {
            continue;
        }
        let file = base_name(&name);
        let Some(title) = file.len().checked_sub(4).and_then(|end| {
            let (title, ending) = file.split_at_checked(end)?;
            ending.eq_ignore_ascii_case(".xml").then_some(title)
        }) else {
            left.named(LeftKind::Unknown, file);
            continue;
        };
        if room == 0 {
            left.add(LeftKind::Cut, 1);
            continue;
        }
        let mut key: String = name.chars().take(300).collect();
        if !keys.insert(key.clone()) {
            // (Two of one name: a key names one song.)
            key = format!("{key} {at}");
        }
        let song = match read_entry(&mut zip, at, PACK.entry.min(room)) {
            Ok(xml) => {
                room -= xml.len() as u64;
                read_section_song(&xml, key, title, names, until)
            }
            Err(ZipRefusal::UnpacksTooMuch) => {
                // What it unpacks to was read as well, up to the limit.
                room = room.saturating_sub(PACK.entry);
                without_words(key, title, NoWords::TooLong)
            }
            Err(_) => without_words(key, title, NoWords::Damaged),
        };
        if until() {
            return Ok(());
        }
        each(Carried::Song(Box::new(song)));
    }
    if !until() {
        left.done().into_iter().for_each(|kind| each(Carried::Left(kind)));
    }
    Ok(())
}

fn without_words(key: String, title: &str, why: NoWords) -> CarriedSong {
    CarriedSong {
        key,
        library: None,
        title: one_line(title),
        song: Err(why),
        behind: Vec::new(),
        boxes: Vec::new(),
        wordless: Vec::new(),
        left: Vec::new(),
    }
}

/// One song of a pack. `title`: for one that has none.
fn read_section_song(xml: &[u8], key: String, title: &str, names: PartNames, until: &dyn Fn() -> bool) -> CarriedSong {
    let mut tally = Tally::default();
    match kept_in(&decode_xml(xml), &mut tally) {
        Ok(mut kept) => {
            if kept.title.trim().is_empty() {
                title.clone_into(&mut kept.title);
            }
            song_kept(kept, key, names, tally, until)
        }
        Err(Reason::DocumentTooLarge) => without_words(key, title, NoWords::TooLong),
        Err(_) => without_words(key, title, NoWords::Damaged),
    }
}

fn kept_in(xml: &str, tally: &mut Tally) -> Result<Kept, Reason> {
    let document = song_xml(xml.trim_start())?;
    let song = document.root_element();
    if song.tag_name().name() != "song" {
        return Err(Reason::DocumentDamaged);
    }
    let mut kept = Kept::default();
    for node in song.children().filter(roxmltree::Node::is_element) {
        let said = || one_line(&text_in(node));
        match node.tag_name().name() {
            "title" => kept.title = said(),
            "author" => kept.author = said(),
            "ccli" => kept.ccli = said(),
            "copyright" => kept.copyright = said(),
            "year" => kept.year = said(),
            "publisher" => kept.publisher = said(),
            "sequence" => kept.sequence = said(),
            "key" | "capo" => tally.add(LeftKind::Chords, usize::from(!said().is_empty())),
            "notes" => tally.add(LeftKind::Notes, usize::from(!said().is_empty())),
            // Whether it replaces the song it came from: nothing to bring.
            "updateInDB" => {}
            "lyrics" => kept.sections.extend(sections_in(node, tally)?),
            "translation" => {
                let [name, words] = named_words(node, "name", "tlyrics", tally);
                if !words.trim().is_empty() {
                    kept.translations.insert(0, (one_line(&name), sections_of(&words)));
                }
            }
            "translationoptions" => {
                // Each language's name, then its words.
                let mut name = String::new();
                for inside in node.children().filter(roxmltree::Node::is_element) {
                    match inside.tag_name().name() {
                        "lang" | "name" => name = one_line(&text_in(inside)),
                        "lyrics" | "tlyrics" => {
                            // One text, or sections as the song's own are.
                            let is_text = inside.children().all(|child| !child.is_element());
                            let sections =
                                if is_text { sections_of(&text_in(inside)) } else { sections_in(inside, tally)? };
                            kept.translations.push((std::mem::take(&mut name), sections));
                        }
                        other => tally.named(LeftKind::Unknown, other),
                    }
                }
            }
            name if holds_something(node) => tally.named(LeftKind::Unknown, name),
            _ => {}
        }
    }
    let themed = song.descendants().any(|node| node.has_tag_name("theme") && !text_in(node).trim().is_empty());
    tally.add(LeftKind::Looks, usize::from(themed));
    Ok(kept)
}

/// The sections an element has inside.
fn sections_in(lyrics: roxmltree::Node, tally: &mut Tally) -> Result<Vec<Section>, Reason> {
    let mut sections = Vec::new();
    for section in lyrics.children().filter(roxmltree::Node::is_element) {
        if section.tag_name().name() != "section" {
            tally.named(LeftKind::Unknown, section.tag_name().name());
            continue;
        }
        if sections.len() > MOST_SLIDES {
            return Err(Reason::DocumentTooLarge);
        }
        let mut lines = Vec::new();
        for part in section.children().filter(roxmltree::Node::is_element) {
            match part.tag_name().name() {
                "lyrics" => lines.extend(text_in(part).lines().map(str::to_owned)),
                // Its look is counted once a song; the small lines are the song's title and author
                // again, for the foot of the slide.
                "theme" | "smalllines" => {}
                name => tally.named(LeftKind::Unknown, name),
            }
        }
        sections.push((one_line(section.attribute("title").unwrap_or_default()), lines));
    }
    Ok(sections)
}

fn named_words(node: roxmltree::Node, name: &str, words: &str, tally: &mut Tally) -> [String; 2] {
    let mut said = [String::new(), String::new()];
    for inside in node.children().filter(roxmltree::Node::is_element) {
        let inside_name = inside.tag_name().name();
        if inside_name == name {
            said[0] = text_in(inside);
        } else if inside_name == words {
            said[1] = text_in(inside);
        } else {
            tally.named(LeftKind::Unknown, inside_name);
        }
    }
    said
}

/// Words with an empty line between their sections, as those sections. At most one more than a
/// song has slides.
pub(crate) fn sections_of(words: &str) -> Vec<Section> {
    let mut sections = vec![(String::new(), Vec::new())];
    for line in words.lines() {
        if !line.trim().is_empty() {
            if let Some((_, lines)) = sections.last_mut() {
                lines.push(line.to_owned());
            }
        } else if sections.last().is_some_and(|(_, lines)| !lines.is_empty()) {
            if sections.len() > MOST_SLIDES {
                return sections;
            }
            sections.push((String::new(), Vec::new()));
        }
    }
    sections.retain(|(_, lines)| !lines.is_empty());
    sections
}

/// The song as the app has it. `tally`: what was counted of it so far. Once
/// `until` says to stop, what this gives isn't to be used.
pub(crate) fn song_kept(
    kept: Kept,
    key: String,
    names: PartNames,
    mut tally: Tally,
    until: &dyn Fn() -> bool,
) -> CarriedSong {
    let mut said = |text: &str| detail(text, &mut tally);
    let (mut year, mut publisher) = (said(&kept.year), said(&kept.publisher));
    let (author, mut title) = (said(&kept.author), said(&kept.title));
    // The copyright line has a year and an owner of its own: they stand where the song has none.
    let (line_year, line_owner) = year_and_publisher(&said(&kept.copyright));
    for (from_line, into) in [(line_year, &mut year), (line_owner, &mut publisher)] {
        if into.is_empty() {
            *into = from_line;
        } else if !from_line.is_empty() && from_line != *into {
            tally.add(LeftKind::Notes, 1);
        }
    }
    let copyright = Copyright {
        artist: String::new(),
        author,
        publisher,
        year,
        ccli_song: kept.ccli.chars().filter(char::is_ascii_digit).take(20).collect(),
    };
    let (parts, titles) = parts_of(&kept, names, &mut tally);
    let shorts: Vec<Option<String>> = titles.iter().map(|title| title.as_deref().map(short_of)).collect();
    if title.is_empty() {
        // As a song without one is listed: by its first line.
        let first = parts.iter().flat_map(|part| &part.slides).flat_map(|slide| &slide.main).next();
        title = first.map(|line| line.chars().take(100).collect()).unwrap_or_default();
    }
    let stands = |name: &str, part: usize| shorts[part].as_ref().is_some_and(|short| *short == name);
    let sequence = kept.sequence.to_lowercase();
    let (order, missing) = order_of(&sequence, parts.len(), stands, &mut tally);
    let (song, wordless) = match song_of_parts(&title, copyright, &parts, &order, until) {
        Ok((song, wordless)) => {
            let missing = missing.into_iter().map(str::to_uppercase).collect();
            (Ok(song), once_each([wordless, missing].concat()))
        }
        Err(why) => (Err(why), Vec::new()),
    };
    CarriedSong { key, library: None, title, song, behind: Vec::new(), boxes: Vec::new(), wordless, left: tally.done() }
}

/// A part's title as an order has it, in small letters: the first letter of each of its words
/// ("Verse 1": `v1`).
fn short_of(title: &str) -> String {
    title.split_whitespace().filter_map(|word| word.chars().next()).collect::<String>().to_lowercase()
}

/// The song's parts, and each one's title as it is written, if it has one.
fn parts_of(kept: &Kept, names: PartNames, tally: &mut Tally) -> (Vec<SungPart>, Vec<Option<String>>) {
    // (A version can be the song's own words again.)
    let mut translations = kept
        .translations
        .iter()
        .filter(|(_, sections)| sections.iter().any(|(_, lines)| !lines.is_empty()) && *sections != kept.sections);
    let second = translations.next();
    for (name, sections) in translations {
        // (The one shown is among the others again.)
        if second.is_none_or(|(shown, its)| shown != name || its != sections) {
            tally.named(LeftKind::Languages, name);
        }
    }
    let mut other = second.map(|(_, sections)| sections.as_slice()).unwrap_or_default().iter();
    let ordered = !kept.sequence.trim().is_empty();
    let mut parts: Vec<SungPart> = Vec::new();
    let mut titles: Vec<Option<String>> = Vec::new();
    for (apart, lines) in &kept.sections {
        // A line of words the program took for a title is one of the words again.
        let words: Vec<&String> = Some(apart)
            .filter(|apart| !apart.is_empty() && title_in(apart).is_none())
            .into_iter()
            .chain(lines)
            .collect();
        let title = title_in(apart).or_else(|| title_in(words.first()?));
        let main = slides_in(words.into_iter(), tally);
        // Not counted again: its chords, if any, are the same ones.
        let others = other.next().map(|(_, lines)| slides_in(lines.iter(), &mut Tally::default())).unwrap_or_default();
        let mut slides = vec![Lines::default(); main.len().max(others.len())];
        for (slide, main) in slides.iter_mut().zip(main) {
            slide.main = main;
        }
        for (slide, other) in slides.iter_mut().zip(others) {
            slide.other = other;
        }
        // A slide without a title goes on with the part before it; in an order it has no place.
        let goes_on = match &title {
            None => !ordered && !parts.is_empty(),
            Some(title) => {
                titles.last().is_some_and(|before| before.as_ref() == Some(title))
                    && parts.last().is_some_and(|part| part.slides != slides)
            }
        };
        if goes_on && let Some(part) = parts.last_mut() {
            part.slides.extend(slides);
            continue;
        }
        parts.push(SungPart { name: title.as_deref().map(|title| name_of(title, names)).unwrap_or_default(), slides });
        titles.push(title);
    }
    // More of the translation than there are sections.
    tally.add(LeftKind::Cut, other.count());
    (parts, titles)
}

/// The title a line gives its section, without the marks around it: one that says so at its end, or
/// the name of a part. `None` for words.
fn title_in(line: &str) -> Option<String> {
    let bare: String = line.chars().filter(|c| !"{}[]<>()".contains(*c)).collect();
    let bare = one_line(&bare);
    if let Some(title) = without_end(&bare, "//title") {
        return (!title.is_empty()).then(|| title.to_owned());
    }
    let lower = bare.to_lowercase();
    let kind = KINDS.iter().find_map(|(written, _)| lower.strip_prefix(written));
    let named = kind.or(lower.strip_prefix("coda")).or(lower.strip_prefix("interlude")).is_some_and(|rest| {
        !rest.starts_with(char::is_alphabetic) && rest.chars().filter(|c| c.is_alphabetic()).count() <= 1
    });
    (named || section_name(&bare).is_some()).then_some(bare)
}

/// A line without a mark at its end, in any case of letters.
fn without_end<'a>(line: &'a str, mark: &str) -> Option<&'a str> {
    let line = line.trim_end();
    let (words, end) = line.split_at_checked(line.len().checked_sub(mark.len())?)?;
    end.eq_ignore_ascii_case(mark).then(|| words.trim())
}

/// A part's name as the app shows it.
fn name_of(title: &str, names: PartNames) -> String {
    let title: String = title.chars().take(60).collect();
    let lower = title.to_lowercase();
    let known = KINDS.iter().find_map(|(written, kind)| Some((lower.strip_prefix(written)?.trim(), *kind)));
    match known {
        Some(("", kind)) => names(kind, None),
        Some((rest, kind)) if rest.parse::<u32>().is_ok() => names(kind, rest.parse().ok()),
        _ => section_name(&title).unwrap_or(title),
    }
}

/// The words of a section's lines, slide by slide, without its title and its chords, which are
/// counted. An empty line inside a section begins another slide.
fn slides_in<'a>(lines: impl Iterator<Item = &'a String>, tally: &mut Tally) -> Vec<Vec<String>> {
    let mut slides: Vec<Vec<String>> = vec![Vec::new()];
    for (at, line) in lines.enumerate() {
        if line.trim().is_empty() {
            slides.push(Vec::new());
            continue;
        }
        if without_end(line, "//chords").is_some() {
            tally.add(LeftKind::Chords, 1);
            continue;
        }
        let marked = without_end(line, "//lyrics");
        if marked.is_none() {
            // (The section's name isn't one of its words.)
            if (at == 0 && title_in(line).is_some()) || without_end(line, "//title").is_some() {
                continue;
            }
            if is_chords(line) {
                tally.add(LeftKind::Chords, 1);
                continue;
            }
        }
        // `<>` is a line left empty; `_` stretches a word under its chords.
        let line = one_line(&marked.unwrap_or(line).replace('_', ""));
        let Some(slide) = slides.last_mut() else { continue };
        if !(line.is_empty() || line == "<>") {
            slide.push(line);
        } else if !slide.is_empty() {
            slide.push(String::new());
        }
    }
    for slide in &mut slides {
        while slide.last().is_some_and(String::is_empty) {
            slide.pop();
        }
    }
    slides.retain(|slide| !slide.is_empty());
    slides
}

/// Whether a line is chords only, with how often they are played.
fn is_chords(line: &str) -> bool {
    let mut some = false;
    // (Some packs begin such a line with a full stop.)
    let line = line.trim_start().trim_start_matches('.');
    let all = line.split(|c: char| c.is_whitespace() || matches!(c, '-' | '(' | ')')).filter(|word| !word.is_empty());
    for word in all {
        if is_chord(word) {
            some = true;
        } else if !is_repeat_mark(word) {
            return false;
        }
    }
    some
}

#[cfg(any(test, feature = "test-documents"))]
#[doc(hidden)]
pub mod example;
#[cfg(test)]
mod tests;
