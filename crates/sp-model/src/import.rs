//! Songs from text written elsewhere: lyric files downloaded from a song service, ChordPro
//! files, songs typed in a word processor, words pasted in. Whatever the source, the words are
//! turned into SoftPresenter's own song text (see [`crate::parse_song_text`]) and read from
//! that, so an imported song's slides are made exactly as a hand-written one's are.
//!
//! What is understood:
//! - SoftPresenter's own song text (`[Verse 1]` headers, `--` before a translation): read as it
//!   is, slide for slide.
//! - Plain text whose sections start with a line of their own naming them ("Verse 1", "Chorus",
//!   "Bridge", "Pre-Chorus", "Tag"…, or in Russian and Ukrainian "Куплет 1", "Припев",
//!   "Приспів"…), with or without a colon, in any case. That takes in songs written the way
//!   SoftProjector keeps them: its names for the parts ("Strophe", "Sbor", "Вставка", "Слайд",
//!   "Окончание"…, numbered as "Припев 1.2" too), and a part named with `&` before it
//!   ("&Куплет", "&Припев") as more slides of the verse or chorus before, as a SoftProjector
//!   songbook is read.
//! - Plain text can pair successive Latin and Cyrillic runs as main words and translation.
//!   The first script is the main one. Both scripts must make up at least a fifth of the lines,
//!   with at least three switches from main to translation within sections.
//! - Identical named sections in plain text share one group and get an "As sung" arrangement
//!   in the written order. Otherwise a song can get "Chorus after each verse", chosen when
//!   it changes the order (`chorus_after.rs`).
//! - Lyric files as song services give them: the title on the first line, the sections, and a
//!   footer with the song's catalogue number, its writers and its copyright line, which go into
//!   the song's details. A church's own licence number in a footer is never kept.
//! - ChordPro: `{title: …}`, `{artist: …}`, `{copyright: …}` and `{ccli: …}`; sections from
//!   `{start_of_chorus}`, `{start_of_verse: Verse 2}`, `{start_of_bridge}` and section-naming
//!   `{comment: …}` lines; chords in square brackets are taken out of the words.
//!
//! Slides break at blank lines, and a stretch of more than four lines without one is shared out
//! into slides of about equal length (eight lines make two slides of four).

use std::collections::{HashMap, HashSet};

use crate::song_text::{group_header, parse_song_text_with_headers};
use crate::{Arrangement, Copyright, Part, Presentation, Uuid, parse_song_text, part_of};

/// The most lines a slide gets when a section's lines run on without a blank line.
pub const MOST_LINES: usize = 4;

/// One line of a song being imported.
#[derive(Clone, Debug, PartialEq)]
enum Line {
    /// The start of a section, by its name.
    Section(String),
    /// The start of more of the section before of that name's kind ("&Куплет"), by the name.
    More(String),
    Words(String),
    Blank,
}

/// How to read plain text whose Latin and Cyrillic lines look like paired lyrics.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SongTextMode {
    #[default]
    PairLanguages,
    AsWritten,
    /// The layout used before language pairing and section merging, for duplicate checks.
    Legacy,
}

/// Reads a song and reports whether its lyrics were paired. Uses `title` when the file gives
/// none, decodes references in the title and lyrics, and chooses the arrangement implied by its sections.
pub fn import_song_text(title: &str, text: &str, mode: SongTextMode) -> (Presentation, bool) {
    let (mut song, paired) = read_song_text(title, text, mode);
    song.decode_lyric_references();
    if song.arrangement.is_none() {
        song.follow_parts_as_text(crate::CHORUS_AFTER_EACH_VERSE);
    }
    (song, paired)
}

fn read_song_text(title: &str, text: &str, mode: SongTextMode) -> (Presentation, bool) {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n").replace('\r', "\n");
    if is_chordpro(&text) {
        return (from_chordpro(title, &text), false);
    }
    if is_song_text(&text, mode) {
        return (parse_song_text(title, &text), false);
    }
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    // The footer, from the line with the song's catalogue number to the end.
    let footer_at = lines.iter().position(|line| is_footer_start(line)).unwrap_or(lines.len());
    let (body, footer) = lines.split_at(footer_at);
    // A title: the first line, when the next line with words names a section. Without sections
    // there is no telling a title from a first line of words, so nothing is taken.
    let filled: Vec<usize> = (0..body.len()).filter(|&at| !body[at].trim().is_empty()).collect();
    let given_title = match filled.as_slice() {
        [first, second, ..]
            if section_name(body[*first]).is_none()
                && section_name(body[*second]).is_some()
                && (mode == SongTextMode::Legacy || !is_repeat_mark(body[*first].trim())) =>
        {
            Some((*first, body[*first].trim().to_owned()))
        }
        _ => None,
    };
    let start = given_title.as_ref().map_or(0, |(at, _)| at + 1);
    let marked = body[start..].iter().map(|line| {
        let more = line.trim().strip_prefix('&').and_then(section_name);
        match (more, section_name(line)) {
            (Some(name), _) => Line::More(name),
            (None, Some(name)) => Line::Section(name),
            (None, None) if line.trim().is_empty() => Line::Blank,
            (None, None) => Line::Words(line.trim().to_owned()),
        }
    });
    let sections = with_more_gathered(marked);
    let scripts = match mode {
        SongTextMode::PairLanguages => paired_scripts(&sections),
        SongTextMode::AsWritten | SongTextMode::Legacy => None,
    };
    let title = given_title.as_ref().map_or(title, |(_, t)| t.as_str());
    let mut song = parse_song_text(title, "");
    let mut order = Vec::new();
    let mut seen = HashMap::<_, std::ops::Range<usize>>::new();
    for (index, (name, lines)) in sections.iter().enumerate() {
        let words: Vec<_> = lines
            .iter()
            .filter_map(|line| match line {
                Line::Words(words) => Some(words.split_whitespace().collect::<Vec<_>>()),
                _ => None,
            })
            .collect();
        if words.is_empty() {
            continue;
        }
        let key = name.as_ref().filter(|_| mode != SongTextMode::Legacy).map(|name| (name, words));
        if let Some(previous) = key.as_ref().and_then(|key| seen.get(key)) {
            order.extend(previous.clone());
            continue;
        }
        let mut out = name.as_ref().map_or_else(String::new, |name| format!("[{name}]\n"));
        if let Some((main, scripts)) = &scripts {
            write_paired(&mut out, lines, &scripts[index], *main);
        } else {
            out.push_str(&to_song_text(lines.iter().cloned()));
        }
        let start = song.groups.len();
        song.groups.extend(
            parse_song_text_with_headers(title, &out, |line| {
                if mode != SongTextMode::Legacy && is_repeat_mark(line) { None } else { group_header(line) }
            })
            .groups,
        );
        let groups = start..song.groups.len();
        order.extend(groups.clone());
        if let Some(key) = key {
            seen.insert(key, groups);
        }
    }
    if order.len() > song.groups.len() {
        let id = Uuid::new_v4();
        song.arrangements.push(Arrangement {
            id,
            name: crate::AS_SUNG.to_owned(),
            groups: order.into_iter().map(|at| song.groups[at].id).collect(),
            auto: false,
        });
        song.arrangement = Some(id);
    }
    song.copyright = footer_details(footer);
    (song, scripts.is_some())
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    Cyrillic,
}

pub(crate) fn is_repeat_mark(word: &str) -> bool {
    let word = word.trim_matches(['(', ')', '[', ']', '{', '}']);
    let marker = ['x', 'X', 'х', 'Х', '×'];
    let digits = word.strip_prefix(marker).or_else(|| word.strip_suffix(marker));
    digits.is_some_and(|n| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()))
}

pub(crate) fn is_chord(word: &str) -> bool {
    fn root(word: &str) -> Option<&str> {
        let rest = word.strip_prefix(['A', 'B', 'C', 'D', 'E', 'F', 'G'])?;
        Some(rest.strip_prefix(['#', 'b', '♯', '♭']).unwrap_or(rest))
    }

    let (name, bass) = word.split_once('/').map_or((word, true), |(name, bass)| (name, root(bass) == Some("")));
    let Some(mut suffix) = root(name) else { return false };
    const QUALITIES: [&str; 14] = ["maj", "min", "dim", "aug", "sus", "add", "m", "M", "+", "-", "°", "ø", "#", "b"];
    // Qualities can be combined, as in Am7, C7sus4 or Gadd9.
    while !suffix.is_empty() {
        let rest = suffix.trim_start_matches(|c: char| c.is_ascii_digit());
        if rest.len() != suffix.len() {
            suffix = rest;
        } else if let Some(rest) = QUALITIES.iter().find_map(|quality| suffix.strip_prefix(*quality)) {
            suffix = rest;
        } else {
            return false;
        }
    }
    bass
}

// A repeat mark can be a line of its own or the last word of a lyric line.
fn without_repeat_mark(line: &str) -> &str {
    let line = line.trim();
    if line.split_whitespace().next_back().is_some_and(is_repeat_mark) {
        line.rsplit_once(char::is_whitespace).map_or("", |(lyrics, _)| lyrics.trim_end())
    } else {
        line
    }
}

fn line_script(lyrics: &str) -> Option<Script> {
    if lyrics.split_whitespace().all(is_chord) {
        return None;
    }
    let (mut latin, mut cyrillic) = (0, 0);
    for c in lyrics.chars().filter(|c| c.is_alphabetic()) {
        match c {
            'A'..='Z'
            | 'a'..='z'
            | '\u{00c0}'..='\u{02e4}'
            | '\u{1d00}'..='\u{1dbf}'
            | '\u{1e00}'..='\u{1eff}'
            | '\u{2c60}'..='\u{2c7f}'
            | '\u{a720}'..='\u{a7ff}'
            | '\u{ab30}'..='\u{ab6f}'
            | '\u{ff21}'..='\u{ff5a}'
            | '\u{10780}'..='\u{107bf}'
            | '\u{1df00}'..='\u{1dfff}' => latin += 1,
            '\u{0400}'..='\u{052f}' | '\u{1c80}'..='\u{1c8f}' | '\u{a640}'..='\u{a69f}' | '\u{1e030}'..='\u{1e08f}' => {
                cyrillic += 1
            }
            _ => {}
        }
    }
    match latin.cmp(&cyrillic) {
        std::cmp::Ordering::Greater => Some(Script::Latin),
        std::cmp::Ordering::Less => Some(Script::Cyrillic),
        std::cmp::Ordering::Equal => None,
    }
}

fn paired_scripts(sections: &[Section]) -> Option<(Script, Vec<Vec<Script>>)> {
    let scripts: Vec<Vec<_>> = sections
        .iter()
        .map(|(_, lines)| {
            lines
                .iter()
                .filter_map(|line| match line {
                    Line::Words(words) => {
                        let words = without_repeat_mark(words);
                        Some((words, line_script(words)))
                    }
                    _ => None,
                })
                .collect()
        })
        .collect();
    let main = scripts.iter().flatten().find_map(|&(_, script)| script)?;
    let mut seen = HashSet::new();
    let (mut main_lines, mut other_lines, mut switches) = (0_usize, 0_usize, 0);
    for section in &scripts {
        let mut last = None;
        for &(words, script) in section {
            let Some(script) = script else { continue };
            if !seen.insert(words) {
                continue;
            }
            if script == main {
                main_lines += 1;
            } else {
                other_lines += 1;
                switches += usize::from(last == Some(main));
            }
            last = Some(script);
        }
    }
    let minimum = (main_lines + other_lines).div_ceil(5);
    if switches < 3 || main_lines.min(other_lines) < minimum {
        return None;
    }
    // Lines without a script stay with the words around them, without voting for a language.
    let mut previous = main;
    let resolved = scripts
        .into_iter()
        .map(|section| {
            section
                .into_iter()
                .map(|(_, script)| {
                    previous = script.unwrap_or(previous);
                    previous
                })
                .collect()
        })
        .collect();
    Some((main, resolved))
}

/// Which lines of a song's sections are a translation, when Latin and Cyrillic lines pair as they
/// do in plain text (see [`import_song_text`]): for each section, whether each of its lines is.
/// `None` when they don't.
pub(crate) fn translated_lines(sections: &[Vec<&str>]) -> Option<Vec<Vec<bool>>> {
    let sections: Vec<Section> = sections
        .iter()
        .map(|lines| (None, lines.iter().map(|line| Line::Words((*line).to_owned())).collect()))
        .collect();
    let (main, scripts) = paired_scripts(&sections)?;
    Some(scripts.into_iter().map(|lines| lines.into_iter().map(|script| script != main).collect()).collect())
}

fn write_paired(out: &mut String, lines: &[Line], scripts: &[Script], main: Script) {
    let mut scripts = scripts.iter().copied();
    let mut runs: Vec<(Script, Vec<String>)> = Vec::new();
    let mut last = None;
    for line in lines {
        match line {
            Line::Words(words) => {
                let script = scripts.next().expect("a script for each lyric line");
                if last != Some(script) {
                    runs.push((script, Vec::new()));
                }
                runs.last_mut().expect("a run for the line").1.push(words.clone());
                last = Some(script);
            }
            _ => last = None,
        }
    }
    let mut runs = runs.iter().peekable();
    while let Some((script, words)) = runs.next() {
        if *script != main {
            write_pair(out, &[], words);
        } else {
            let translation = runs.next_if(|(script, _)| *script != main).map_or(&[][..], |(_, words)| words);
            write_pair(out, words, translation);
        }
    }
}

fn write_pair(out: &mut String, main: &[String], translation: &[String]) {
    let slides = main.len().max(translation.len()).div_ceil(MOST_LINES);
    for (words, translation) in split_into(main, slides).into_iter().zip(split_into(translation, slides)) {
        write_slide(out, words, translation);
    }
}

fn write_slide(out: &mut String, main: &[String], translation: &[String]) {
    for line in main {
        out.push_str(line);
        out.push('\n');
    }
    if !translation.is_empty() {
        out.push_str("--\n");
        for line in translation {
            out.push_str(line);
            out.push('\n');
        }
    }
    out.push('\n');
}

/// True when the text is already SoftPresenter's own song text.
fn is_song_text(text: &str, mode: SongTextMode) -> bool {
    text.lines().map(str::trim).any(|line| {
        line == "--"
            || (line.len() > 2
                && line.starts_with('[')
                && line.ends_with(']')
                && !line[1..].contains('[')
                && (mode == SongTextMode::Legacy || !is_repeat_mark(line)))
    })
}

/// The section a line names, tidied ("CHORUS:" gives "Chorus", "припев 1.2" "Припев 1.2"), or
/// `None` for a line of words.
pub fn section_name(line: &str) -> Option<String> {
    const NAMES: [&str; 37] = [
        "verse",
        "chorus",
        "pre-chorus",
        "prechorus",
        "pre chorus",
        "bridge",
        "tag",
        "intro",
        "outro",
        "ending",
        "interlude",
        "refrain",
        "coda",
        "instrumental",
        "vamp",
        "turnaround",
        "misc",
        "куплет",
        "припев",
        "приспів",
        "предприпев",
        "пре-припев",
        "бридж",
        "брідж",
        "передприспів",
        "мост",
        "міст",
        "вступ",
        "вступление",
        "кода",
        "окончание",
        "концовка",
        "закінчення",
        "кінцівка",
        "проигрыш",
        "програш",
        "тег",
    ];
    // SoftProjector's names for a song's parts (those its own lists have, in the languages it
    // has), and the names in Spanish, the app's other language. Some are words a line of a
    // song could be, so they name a section only alone or with a number ("Dia 2", not "Diana"
    // or "Dia de").
    const NUMBERED: [&str; 31] = [
        "strophe",
        "verš",
        "sbor",
        "refrén",
        "slide",
        "слайд",
        "dia",
        "snímek",
        "insert",
        "вставка",
        "einfügung",
        "vložka",
        "einleitung",
        "úvod",
        "ende",
        "závěr",
        "konec",
        "estrofa",
        "coro",
        "estribillo",
        "precoro",
        "puente",
        // German's own, beside SoftProjector's Strophe, Einleitung and Ende.
        "vers",
        "brücke",
        "vorrefrain",
        "pre-refrain",
        "vorspiel",
        "zwischenspiel",
        "nachspiel",
        "schluss",
        "schluß",
    ];
    let trimmed = line.trim().trim_end_matches(':').trim();
    if trimmed.is_empty() || trimmed.chars().count() > 24 {
        return None;
    }
    let lower = trimmed.to_lowercase();
    // A name, then perhaps a number or a letter ("Verse 2", "Chorus 1b", "Куплет 3", "Припев
    // 1.2"), and never more letters of a word ("Verses", "Diana").
    let named = |names: &'static [&'static str]| {
        names.iter().copied().filter(|name| lower.starts_with(name)).max_by_key(|name| name.len())
    };
    let (name, numbered) = match (named(&NAMES), named(&NUMBERED)) {
        (Some(a), Some(b)) if b.len() > a.len() => (b, true),
        (Some(a), _) => (a, false),
        (None, Some(b)) => (b, true),
        (None, None) => return None,
    };
    let after = &lower[name.len()..];
    if after.chars().next().is_some_and(char::is_alphabetic) {
        return None;
    }
    let rest = after.trim();
    if !(rest.chars().count() <= 5 && rest.chars().all(|c| c.is_alphanumeric() || c == '.')) {
        return None;
    }
    if numbered && rest.chars().next().is_some_and(|c| !c.is_ascii_digit()) {
        return None;
    }
    // As people write it: each word capitalised.
    let word = |word: &str| {
        let mut chars = word.chars();
        chars
            .next()
            .map_or_else(String::new, |first| first.to_uppercase().chain(chars.flat_map(char::to_lowercase)).collect())
    };
    Some(trimmed.split_whitespace().map(word).collect::<Vec<_>>().join(" "))
}

/// The line a lyric file's footer starts at: the song's catalogue number.
fn is_footer_start(line: &str) -> bool {
    let lower = line.trim().to_lowercase();
    lower.starts_with("ccli song #") || lower.starts_with("ccli song number") || lower.starts_with("ccli song no")
}

/// True for a line that holds a church's licence number or a service's terms of use, which
/// are about the church, not the song, and are never kept.
fn is_licence_line(lower: &str) -> bool {
    lower.starts_with("ccli licen") || lower.contains("terms of use") || lower.starts_with("for use solely")
}

/// The song's details from a lyric file's footer: its catalogue number, its writers and its
/// copyright line ("© 2019 A Publisher" gives the year and the publisher).
fn footer_details(footer: &[&str]) -> Copyright {
    let mut details = Copyright::default();
    for line in footer.iter().map(|line| line.trim()).filter(|line| !line.is_empty()) {
        if is_footer_start(line) {
            details.ccli_song = line.chars().filter(char::is_ascii_digit).collect();
        } else if is_licence_line(&line.to_lowercase()) {
            continue;
        } else if let Some(rest) = copyright_text(line) {
            (details.year, details.publisher) = year_and_owner(rest);
        } else if details.author.is_empty() {
            details.author = line.to_owned();
        }
    }
    details
}

/// The text after a copyright mark, for a copyright line.
fn copyright_text(line: &str) -> Option<&str> {
    line.strip_prefix('©')
        .or_else(|| line.strip_prefix("(c)"))
        .or_else(|| line.strip_prefix("(C)"))
        .or_else(|| line.strip_prefix("Copyright"))
        .map(str::trim)
}

/// A copyright line ("© 2019 A Publisher", or the same without the mark) as its year and its
/// publisher; the year is empty when the line doesn't give one first.
pub fn year_and_publisher(line: &str) -> (String, String) {
    let line = line.trim();
    year_and_owner(copyright_text(line).unwrap_or(line))
}

/// "2019 A Publisher" as its year and owner; the year is empty when the line doesn't start
/// with one.
fn year_and_owner(text: &str) -> (String, String) {
    let text = text.trim();
    let year = text.split_whitespace().next().filter(|w| w.len() == 4 && w.chars().all(|c| c.is_ascii_digit()));
    match year {
        Some(year) => (year.to_owned(), text[year.len()..].trim().to_owned()),
        None => (String::new(), text.to_owned()),
    }
}

type Section = (Option<String>, Vec<Line>);

/// Lines with each part named with `&` put with the part it is more of, after a slide break:
/// more of a verse goes on in the last verse before it, more of a chorus in the last chorus, as
/// a SoftProjector songbook is read. With none before (or more of a part of another kind), it
/// is a part of its own, by the name without the `&`.
fn with_more_gathered(lines: impl Iterator<Item = Line>) -> Vec<Section> {
    // The parts: each one's name (none for words before the first) and its lines.
    let mut parts: Vec<Section> = Vec::new();
    let mut into: Option<usize> = None;
    for line in lines {
        match line {
            Line::Section(name) => {
                parts.push((Some(name), Vec::new()));
                into = Some(parts.len() - 1);
            }
            Line::More(name) => {
                let kind = part_of(&name);
                let before = matches!(kind, Part::Verse | Part::Chorus)
                    .then(|| parts.iter().rposition(|(have, _)| have.as_deref().map(part_of) == Some(kind)))
                    .flatten();
                match before {
                    Some(at) => {
                        parts[at].1.push(Line::Blank);
                        into = Some(at);
                    }
                    None => {
                        parts.push((Some(name), Vec::new()));
                        into = Some(parts.len() - 1);
                    }
                }
            }
            line => match into {
                Some(at) => parts[at].1.push(line),
                None => {
                    parts.push((None, vec![line]));
                    into = Some(parts.len() - 1);
                }
            },
        }
    }
    parts
}

/// Writes marked lines as SoftPresenter's own song text: a `[Name]` line for each section,
/// slides at blank lines, and long stretches shared out into slides.
fn to_song_text(lines: impl Iterator<Item = Line>) -> String {
    let mut out = String::new();
    let mut stretch: Vec<String> = Vec::new();
    let flush = |stretch: &mut Vec<String>, out: &mut String| {
        for slide in share_out(stretch, MOST_LINES) {
            out.push_str(&slide.join("\n"));
            out.push_str("\n\n");
        }
        stretch.clear();
    };
    for line in lines {
        match line {
            Line::Section(name) | Line::More(name) => {
                flush(&mut stretch, &mut out);
                out.push_str(&format!("[{name}]\n"));
            }
            Line::Blank => flush(&mut stretch, &mut out),
            // A line of its own that is only "--" would start a translation; keep it as words.
            Line::Words(words) if words == "--" => stretch.push("—".to_owned()),
            Line::Words(words) => stretch.push(words),
        }
    }
    flush(&mut stretch, &mut out);
    out
}

/// A stretch of lines as slides of at most `most` lines (at least one), as equal as they can be:
/// with four, nine lines make slides of three, three and three.
pub fn share_out(lines: &[String], most: usize) -> Vec<&[String]> {
    if lines.is_empty() {
        return Vec::new();
    }
    split_into(lines, lines.len().div_ceil(most.max(1)))
}

fn split_into(lines: &[String], slides: usize) -> Vec<&[String]> {
    let (base, extra) = (lines.len() / slides, lines.len() % slides);
    let mut out = Vec::new();
    let mut at = 0;
    for n in 0..slides {
        let take = base + usize::from(n < extra);
        out.push(&lines[at..at + take]);
        at += take;
    }
    out
}

/// True for ChordPro text: a line that is a ChordPro directive SoftPresenter knows.
fn is_chordpro(text: &str) -> bool {
    text.lines().map(str::trim).any(|line| {
        line.starts_with('{') && line.ends_with('}') && {
            let name = directive(line).0;
            matches!(
                name.as_str(),
                "title" | "t" | "soc" | "start_of_chorus" | "sov" | "start_of_verse" | "sob" | "start_of_bridge"
            )
        }
    })
}

/// A ChordPro directive line as its name, in lower case, and its value.
fn directive(line: &str) -> (String, &str) {
    let inner = line.trim().trim_start_matches('{').trim_end_matches('}').trim();
    match inner.split_once([':', ' ']) {
        Some((name, value)) => (name.trim().to_lowercase(), value.trim()),
        None => (inner.to_lowercase(), ""),
    }
}

/// A ChordPro song.
fn from_chordpro(fallback: &str, text: &str) -> Presentation {
    let mut title = None;
    let mut details = Copyright::default();
    let mut lines = Vec::new();
    let mut skipping = false;
    let mut verses = 0;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('#') {
            continue;
        }
        if line.starts_with('{') && line.ends_with('}') {
            let (name, value) = directive(line);
            match name.as_str() {
                "title" | "t" => title = Some(value.to_owned()).filter(|v| !v.is_empty()),
                "artist" | "composer" | "lyricist" | "subtitle" | "st" if details.author.is_empty() => {
                    details.author = value.to_owned();
                }
                "copyright" => (details.year, details.publisher) = year_and_publisher(value),
                "ccli" => details.ccli_song = value.chars().filter(char::is_ascii_digit).collect(),
                "soc" | "start_of_chorus" => lines.push(Line::Section(label(value, "Chorus"))),
                "sob" | "start_of_bridge" => lines.push(Line::Section(label(value, "Bridge"))),
                "sov" | "start_of_verse" => {
                    verses += 1;
                    lines.push(Line::Section(label(value, &format!("Verse {verses}"))));
                }
                "c" | "comment" | "ci" | "comment_italic" | "cb" | "comment_box" => {
                    if let Some(section) = section_name(value) {
                        lines.push(Line::Section(section));
                    }
                }
                // Chord diagrams and tablature have no words to show.
                "sot" | "start_of_tab" | "start_of_grid" | "sog" => skipping = true,
                "eot" | "end_of_tab" | "end_of_grid" | "eog" => skipping = false,
                "eoc" | "end_of_chorus" | "eov" | "end_of_verse" | "eob" | "end_of_bridge" => lines.push(Line::Blank),
                _ => {}
            }
            continue;
        }
        if skipping {
            continue;
        }
        let words = without_chords(line);
        if words.is_empty() {
            lines.push(Line::Blank);
        } else if let Some(section) = section_name(&words) {
            lines.push(Line::Section(section));
        } else {
            lines.push(Line::Words(words));
        }
    }
    let mut song = parse_song_text(title.as_deref().unwrap_or(fallback), &to_song_text(lines.into_iter()));
    song.copyright = details;
    song
}

/// A section's own label from a ChordPro directive, or the usual name when it has none.
fn label(value: &str, usual: &str) -> String {
    let value = value.trim().trim_start_matches("label=").trim_matches('"').trim();
    if value.is_empty() { usual.to_owned() } else { value.to_owned() }
}

/// A line of ChordPro words without the chords in square brackets, and without the spaces
/// left where a chord stood alone.
pub fn without_chords(line: &str) -> String {
    let mut out = String::new();
    let mut in_chord = false;
    for c in line.chars() {
        match c {
            '[' => in_chord = true,
            ']' if in_chord => in_chord = false,
            _ if !in_chord => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Text from a file's bytes, whatever encoding it was saved in: UTF-8 (with or without a byte
/// order mark), UTF-16 with a byte order mark, or else one of the two older Windows encodings:
/// Windows-1251 for Russian and Ukrainian, Windows-1252 for Western European languages.
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    let utf16 = |little: bool, rest: &[u8]| {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| if little { u16::from_le_bytes(pair) } else { u16::from_be_bytes(pair) })
            .collect();
        String::from_utf16_lossy(&units)
    };
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(true, rest);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(false, rest);
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_owned();
    }
    // In Cyrillic text nearly every letter is a byte above 0xBF (or Ё, ё and the Ukrainian
    // letters below it); in Western European text those are the occasional accented letter
    // among plain ones.
    let cyrillic =
        |b: u8| b >= 0xC0 || matches!(b, 0xA5 | 0xA8 | 0xAA | 0xAF | 0xB2 | 0xB3 | 0xB4 | 0xB8 | 0xBA | 0xBF);
    let high = bytes.iter().filter(|&&b| cyrillic(b)).count();
    let plain = bytes.iter().filter(|b| b.is_ascii_alphabetic()).count();
    if high > plain {
        bytes.iter().map(|&b| windows_1251(b)).collect()
    } else {
        bytes.iter().map(|&b| windows_1252(b)).collect()
    }
}

/// One byte of Windows-1251 as the character it stands for.
pub(crate) fn windows_1251(byte: u8) -> char {
    const HIGH: [char; 64] = [
        'Ђ', 'Ѓ', '‚', 'ѓ', '„', '…', '†', '‡', '€', '‰', 'Љ', '‹', 'Њ', 'Ќ', 'Ћ', 'Џ', 'ђ', '‘', '’', '“', '”', '•',
        '–', '—', '\u{fffd}', '™', 'љ', '›', 'њ', 'ќ', 'ћ', 'џ', '\u{a0}', 'Ў', 'ў', 'Ј', '¤', 'Ґ', '¦', '§', 'Ё', '©',
        'Є', '«', '¬', '\u{ad}', '®', 'Ї', '°', '±', 'І', 'і', 'ґ', 'µ', '¶', '·', 'ё', '№', 'є', '»', 'ј', 'Ѕ', 'ѕ',
        'ї',
    ];
    match byte {
        0x00..=0x7F => char::from(byte),
        0x80..=0xBF => HIGH[usize::from(byte - 0x80)],
        // А (U+0410) to я (U+044F), in order.
        _ => char::from_u32(0x0410 + u32::from(byte - 0xC0)).unwrap_or('\u{fffd}'),
    }
}

/// One byte of Windows-1252 as the character it stands for.
pub(crate) fn windows_1252(byte: u8) -> char {
    const MIDDLE: [char; 32] = [
        '€', '\u{fffd}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{fffd}', 'Ž', '\u{fffd}',
        '\u{fffd}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{fffd}', 'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9F => MIDDLE[usize::from(byte - 0x80)],
        // Everything else is the same as Unicode's first 256 characters.
        _ => char::from(byte),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn import(title: &str, text: &str) -> Presentation {
        import_song_text(title, text, SongTextMode::PairLanguages).0
    }

    fn lyrics(song: &Presentation) -> Vec<(Option<&str>, Option<&str>)> {
        song.groups
            .iter()
            .flat_map(|group| &group.slides)
            .map(|slide| (slide.text_for(&crate::Role::primary()), slide.text_for(&crate::Role::translation())))
            .collect()
    }

    #[test]
    fn plain_text_pairs_each_layout_in_both_script_orders() {
        for (latin, cyrillic) in [
            (
                ["Light over the hill", "Wind at the door", "Stars in the sky"],
                ["Свет над холмом", "Ветер у двери", "Звёзды в небе"],
            ),
            (
                ["The evening settles", "The candle is lit", "The kettle sings"],
                ["Вечір настає", "Свічка горить", "Чайник співає"],
            ),
        ] {
            for (main, translation) in [(latin, cyrillic), (cyrillic, latin)] {
                for (multiline, gap, between) in [(true, "\n\n", "\n\n"), (true, "\n", "\n\n"), (false, "\n", "\n")] {
                    let expand = |line: &str| if multiline { format!("{line}\n{line}") } else { line.to_owned() };
                    let expected: Vec<_> = main
                        .into_iter()
                        .zip(translation)
                        .map(|(main, translation)| (expand(main), expand(translation)))
                        .collect();
                    let pairs: Vec<_> =
                        expected.iter().map(|(main, translation)| format!("{main}{gap}{translation}")).collect();
                    let text = format!("Verse 1\n{}", pairs.join(between));
                    let (song, paired) = import_song_text("T", &text, SongTextMode::PairLanguages);
                    assert!(paired, "{text}");
                    let expected: Vec<_> = expected
                        .iter()
                        .map(|(main, translation)| (Some(main.as_str()), Some(translation.as_str())))
                        .collect();
                    assert_eq!(lyrics(&song), expected, "{text}");
                }
            }
        }
    }

    #[test]
    fn script_majority_keeps_lookalikes_and_repeat_marks() {
        let main = "А light on Тhe hills";
        let translation = "Mы видим cвeт нa хoлмах";
        let text = format!(
            "Verse 1\n{main} x2\nАb\n{translation} x2\nx2\n—\nA lamp at the window\nЛампа в окне\nA breeze by the gate\nВетер у ворот"
        );
        let (song, paired) = import_song_text("T", &text, SongTextMode::PairLanguages);
        assert!(paired);
        assert_eq!(
            lyrics(&song),
            [
                (Some("А light on Тhe hills x2\nАb"), Some("Mы видим cвeт нa хoлмах x2\nx2\n—")),
                (Some("A lamp at the window"), Some("Лампа в окне")),
                (Some("A breeze by the gate"), Some("Ветер у ворот"))
            ]
        );
    }

    #[test]
    fn chords_repeats_and_a_repeated_word_do_not_make_a_second_language() {
        for mark in ["x2", "2x", "х2", "2х", "(x2)", "[2x]", "{х2}", "[х2]"] {
            assert!(line_script(without_repeat_mark(mark)).is_none(), "{mark}");
            assert!(matches!(line_script(without_repeat_mark(&format!("Я {mark}"))), Some(Script::Cyrillic)), "{mark}");
        }
        for suffixes in [
            ["(x2)", "[2x]", "х2"],
            ["Hallelujah"; 3],
            ["Hallelujah x2", "Hallelujah (2x)", "Hallelujah [х2]"],
            ["Am  G  C", "Dm7  E7  Am", "F♯m  D/F#  Cmaj7"],
        ] {
            let [first, second, third] = suffixes;
            let text = format!("Куплет 1\nНа холме\n{first}\nКуплет 2\nУ двери\n{second}\nКуплет 3\nНа реке\n{third}");
            let (song, paired) = import_song_text("T", &text, SongTextMode::PairLanguages);
            assert!(!paired, "{text}");
            let expected = [format!("На холме\n{first}"), format!("У двери\n{second}"), format!("На реке\n{third}")];
            assert_eq!(lyrics(&song), expected.each_ref().map(|words| (Some(words.as_str()), None)));
        }
    }

    #[test]
    fn plain_text_requires_both_line_share_and_switches_within_sections() {
        for text in [
            "Verse 1\nThe wind is rising\nThe rain is falling\nВетер над полем\nA lamp is burning",
            "Verse 1\nWind on the hill\nВетер над холмом\nVerse 2\nLight in the valley\nСвет в долине\nVerse 3\nRain on the road\nA song for the road\nПесня в дороге\nA house on the hill\nA lamp in the house\nA chair by the door\nA bed by the wall\nA window in the wall\nA cloud in the sky\nA bird in the cloud\nA tree by the door\nA leaf on the tree",
            "Verse 1\nWind on the hill\nVerse 2\nВетер над холмом\nVerse 3\nLight in the valley\nVerse 4\nСвет в долине\nVerse 5\nRain on the road\nVerse 6\nДождь на дороге",
        ] {
            let (song, paired) = import_song_text("T", text, SongTextMode::PairLanguages);
            let (written, written_paired) = import_song_text("T", text, SongTextMode::AsWritten);
            assert!(!paired && !written_paired, "{text}");
            assert_eq!(slides(&song), slides(&written));
            assert!(lyrics(&song).iter().all(|(main, translation)| main.is_some() && translation.is_none()));
        }
    }

    #[test]
    fn long_runs_share_the_translation_and_sections_keep_unpaired_runs() {
        let text = "Verse 1\nA light\nA road\nA hill\nA river\nA tree\nThe sea\n\nСвет\nДорога\nХолм\nРека\nДерево\nМоре\n\nA new day\nНовый день\nVerse 2\nУтро\n\nThe sky\n\nThe clouds\nОблака";
        let (song, paired) = import_song_text("T", text, SongTextMode::PairLanguages);
        assert!(paired);
        assert_eq!(
            lyrics(&song),
            [
                (Some("A light\nA road\nA hill"), Some("Свет\nДорога\nХолм")),
                (Some("A river\nA tree\nThe sea"), Some("Река\nДерево\nМоре")),
                (Some("A new day"), Some("Новый день")),
                (None, Some("Утро")),
                (Some("The sky"), None),
                (Some("The clouds"), Some("Облака")),
            ]
        );
    }

    #[test]
    fn a_longer_translation_shares_both_languages_across_slides() {
        let text = "Verse 1\nA light\nA road\nA hill\nA river\nСвет\nДорога\nХолм\nРека\nДерево\n\nThe sun\nСолнце\n\nThe moon\nЛуна";
        let (song, paired) = import_song_text("T", text, SongTextMode::PairLanguages);
        assert!(paired);
        assert_eq!(
            lyrics(&song),
            [
                (Some("A light\nA road"), Some("Свет\nДорога\nХолм")),
                (Some("A hill\nA river"), Some("Река\nДерево")),
                (Some("The sun"), Some("Солнце")),
                (Some("The moon"), Some("Луна")),
            ]
        );
    }

    #[test]
    fn identical_sections_share_a_group_in_the_written_order() {
        let text = "Verse 1\nOne\nChorus\nSing  along  \nVerse 2\nTwo\nChorus\nSing along";
        for mode in [SongTextMode::PairLanguages, SongTextMode::AsWritten] {
            let (song, paired) = import_song_text("T", text, mode);
            assert!(!paired);
            assert_eq!(parts(&song), [("Verse 1", 1), ("Chorus", 1), ("Verse 2", 1)]);
            assert_eq!(song.arrangements.len(), 1);
            let order = song.active_arrangement().unwrap();
            assert_eq!(order.name, crate::AS_SUNG);
            assert!(!order.auto);
            let ids: Vec<_> = song.groups.iter().map(|group| group.id).collect();
            assert_eq!(order.groups, [ids[0], ids[1], ids[2], ids[1]]);
        }
    }

    #[test]
    fn explicit_song_formats_keep_their_layout_even_with_three_script_switches() {
        let body = "A little rain\nМалий дощ\nA little wind\nМалий вітер\nA little light\nМале світло";
        for (text, expected) in [
            (
                format!("{{title: T}}\n{body}"),
                parse_song_text(
                    "T",
                    "A little rain\nМалий дощ\nA little wind\n\nМалий вітер\nA little light\nМале світло",
                ),
            ),
            (format!("[Verse 1]\n{body}"), parse_song_text("T", &format!("[Verse 1]\n{body}"))),
        ] {
            for mode in [SongTextMode::PairLanguages, SongTextMode::AsWritten] {
                let (song, paired) = import_song_text("T", &text, mode);
                assert!(!paired, "{text}");
                assert_eq!(slides(&song), slides(&expected), "{text}");
            }
        }
    }

    fn slides(song: &Presentation) -> Vec<(String, Vec<String>)> {
        song.groups
            .iter()
            .flat_map(|group| {
                group.slides.iter().map(move |slide| {
                    (group.name.clone(), slide.texts().into_iter().map(|(_, text)| text).collect::<Vec<_>>())
                })
            })
            .collect()
    }

    #[test]
    fn songs_in_softpresenters_own_text_read_exactly_as_before() {
        for text in [
            crate::to_song_text(&parse_song_text(
                "x",
                "[Verse 1]\nOne line\nTwo line\n--\nОдна строка\n\n[Chorus]\nSing\n",
            )),
            "[Verse 1]\nA\nB\nC\nD\nE\nF\n".to_owned(),
            "Only words\n--\nТолько слова\n".to_owned(),
            include_str!("../../../samples/sample-song.txt").to_owned(),
        ] {
            assert_eq!(slides(&import("T", &text)), slides(&parse_song_text("T", &text)), "{text}");
            assert_eq!(import("T", &text).title, "T");
        }
    }

    #[test]
    fn a_lyric_file_gives_its_title_sections_slides_and_details_but_never_the_church_licence() {
        // Written for this test, in the shape such files have.
        let text = "Lantern Song\r\n\r\nVerse 1\r\nA light along the shore\r\nA road we walked before\r\nA song upon the wind\r\nA home to come back in\r\nThe night is nearly done\r\nThe morning has begun\r\n\r\nChorus\r\nShine on, shine on\r\nUntil the dark is gone\r\n\r\nCCLI Song # 1234567\r\nAnna Writer | Ben Writer\r\n© 2021 Harbour Music\r\nFor use solely with the SongSelect® Terms of Use. All rights reserved. www.ccli.com\r\nCCLI License # 7654321\r\n";
        let song = import("file name", text);
        assert_eq!(song.title, "Lantern Song");
        let got = slides(&song);
        assert_eq!(got.len(), 3, "six lines share out as three and three; the chorus is one slide");
        assert_eq!(got[0].0, "Verse 1");
        assert_eq!(got[0].1[0].lines().count(), 3);
        assert_eq!(got[2].0, "Chorus");
        assert_eq!(song.copyright.ccli_song, "1234567");
        assert_eq!(song.copyright.author, "Anna Writer | Ben Writer");
        assert_eq!((song.copyright.year.as_str(), song.copyright.publisher.as_str()), ("2021", "Harbour Music"));
        assert!(!format!("{song:?}").contains("7654321"), "the church's licence number is not kept");
    }

    #[test]
    fn plain_text_with_section_lines_in_russian_and_without_a_title() {
        let text = "Куплет 1:\nСвет над рекой\nПесня над тобой\n\nПРИПЕВ\nДомой, домой\n";
        let song = import("Река", text);
        assert_eq!(song.title, "Река", "no title line: the given one");
        let got = slides(&song);
        assert_eq!((got[0].0.as_str(), got[1].0.as_str()), ("Куплет 1", "Припев"));
    }

    /// The groups' names and how many slides each has.
    fn parts(song: &Presentation) -> Vec<(&str, usize)> {
        song.groups.iter().map(|group| (group.name.as_str(), group.slides.len())).collect()
    }

    /// The names of the groups the chosen arrangement plays, in its order.
    fn sung(song: &Presentation) -> Vec<&str> {
        let arrangement = song.active_arrangement().expect("an arrangement is chosen");
        assert!(arrangement.auto, "made to follow the song's parts");
        assert_eq!(arrangement.name, crate::CHORUS_AFTER_EACH_VERSE);
        arrangement
            .groups
            .iter()
            .map(|id| song.groups.iter().find(|group| group.id == *id).map_or("?", |g| g.name.as_str()))
            .collect()
    }

    #[test]
    fn a_song_written_as_softprojector_keeps_them_in_russian_comes_in_named_and_sung_as_it_sings_it() {
        // Written for this test, in the shape SoftProjector keeps a song.
        let text = "Куплет 1\nСвет над рекой\nПесня над тобой\n\nПрипев\nДомой, домой\n\n&Припев\nСкоро домой\n\n\
            Куплет 2\nВечер настал\n\n&Куплет 2\nИ день прошёл\n\nВставка\nТихо\n\nприпев 1.2\nДомой опять\n\n\
            Куплет 3:\nНочь пришла\n\nОКОНЧАНИЕ\nАминь\n";
        let song = import("Река", text);
        assert_eq!(song.title, "Река");
        assert_eq!(
            parts(&song),
            [
                ("Куплет 1", 1),
                ("Припев", 2),
                ("Куплет 2", 2),
                ("Вставка", 1),
                ("Припев 1.2", 1),
                ("Куплет 3", 1),
                ("Окончание", 1)
            ],
            "each & part is more slides of the one before"
        );
        // Coloured as the songbook import colours them: every verse alike, every chorus alike.
        for group in &song.groups {
            assert_eq!(group.color, crate::group_color(&group.name), "{}", group.name);
        }
        assert_eq!(song.groups[0].color, crate::group_color("Verse"));
        assert_eq!(song.groups[4].color, crate::group_color("Chorus"));
        assert_eq!(
            sung(&song),
            [
                "Куплет 1",
                "Припев",
                "Куплет 2",
                "Припев",
                "Вставка",
                "Припев 1.2",
                "Куплет 3",
                "Припев 1.2",
                "Окончание"
            ]
        );
    }

    #[test]
    fn a_song_written_as_softprojector_keeps_them_in_ukrainian_too() {
        let text = "Приспів\nРадій, радій\n\nКуплет 1\nСонце встає\nнад полем\n\nКуплет 2\nВечір настав\n\n\
            Приспів 2\nСпівай, співай\n\nКуплет 3\nНіч прийшла\n\nЗакінчення\nАмінь\n";
        let song = import("Поле", text);
        let names: Vec<&str> = song.groups.iter().map(|group| group.name.as_str()).collect();
        assert_eq!(names, ["Приспів", "Куплет 1", "Куплет 2", "Приспів 2", "Куплет 3", "Закінчення"]);
        assert_eq!(
            sung(&song),
            ["Приспів", "Куплет 1", "Приспів", "Куплет 2", "Приспів 2", "Куплет 3", "Приспів 2", "Закінчення"]
        );
    }

    #[test]
    fn a_song_with_its_chorus_written_after_every_verse_is_sung_as_written() {
        let song = import("T", "Verse 1\nOne\n\nChorus\nSing\n\nVerse 2\nTwo\n\nChorus\nSing\nAlong\n");
        assert_eq!(parts(&song), [("Verse 1", 1), ("Chorus", 1), ("Verse 2", 1), ("Chorus", 1)]);
        assert!(song.arrangements.is_empty());
        assert_eq!(song.arrangement, None);
        let song = import("T", "[Verse 1]\nOne\n\n[Chorus]\nSing\n\n[Verse 2]\nTwo\n");
        assert_eq!(sung(&song), ["Verse 1", "Chorus", "Verse 2", "Chorus"], "SoftPresenter's own text too");
    }

    #[test]
    fn softprojectors_names_for_parts_start_sections_in_any_case_with_a_colon_or_not() {
        for (line, name) in [
            ("Strophe 1", "Strophe 1"),
            ("VERŠ 2:", "Verš 2"),
            ("sbor", "Sbor"),
            ("Refrén 1.2", "Refrén 1.2"),
            ("Refrain", "Refrain"),
            ("Приспів 1.2:", "Приспів 1.2"),
            ("Verse 1.", "Verse 1."),
            ("Slide 2", "Slide 2"),
            ("Слайд", "Слайд"),
            ("Dia 3", "Dia 3"),
            ("Snímek", "Snímek"),
            ("Insert", "Insert"),
            ("вставка 2", "Вставка 2"),
            ("Einfügung", "Einfügung"),
            ("Vložka", "Vložka"),
            ("Intro", "Intro"),
            ("Вступление:", "Вступление"),
            ("Einleitung", "Einleitung"),
            ("Úvod", "Úvod"),
            ("Ending", "Ending"),
            ("Окончание", "Окончание"),
            ("Закінчення", "Закінчення"),
            ("Ende", "Ende"),
            ("Závěr", "Závěr"),
            ("Coro 2", "Coro 2"),
            ("Estrofa 1", "Estrofa 1"),
            ("Vers 2", "Vers 2"),
            ("BRÜCKE:", "Brücke"),
            ("Vorrefrain", "Vorrefrain"),
            ("Pre-Refrain", "Pre-refrain"),
            ("Vorspiel", "Vorspiel"),
            ("Zwischenspiel 1", "Zwischenspiel 1"),
            ("Nachspiel", "Nachspiel"),
            ("Schluss", "Schluss"),
        ] {
            assert_eq!(section_name(line).as_deref(), Some(name), "{line}");
        }
        // Words of a song that only start like a name are words.
        for line in [
            "Diana",
            "Dia de fiesta",
            "Ende gut",
            "Verses",
            "Insert coin",
            "Coronation",
            "Sborník",
            "Versöhnung",
            "Vers für Vers",
            "Schlussendlich",
            "Brücken bauen",
        ] {
            assert_eq!(section_name(line), None, "{line}");
        }
    }

    #[test]
    fn words_with_no_sections_keep_their_first_line_and_break_at_blank_lines() {
        let song = import("Words", "Hold on\n\nthree\nfour\n");
        assert_eq!(song.title, "Words", "a first line on its own isn't taken for a title without sections");
        assert_eq!(slides(&song).len(), 2);
        assert_eq!(slides(&import("W", "a\nb\nc\nd\ne\nf\ng\nh\n")).len(), 2, "eight lines make two slides");
    }

    #[test]
    fn chordpro_gives_title_sections_and_words_without_chords() {
        let text = "# made for this test\n{title: River Song}\n{artist: Anna Writer}\n{key: G}\n\n{comment: Verse 1}\n[G]Down by the [C]river\nWe [D]sing  [G]\n\n{start_of_chorus}\nFlow on, [Em]flow on\n{end_of_chorus}\n\n{sot}\ne|---0---|\n{eot}\n{start_of_verse: Verse 2}\nUp on the hill\n{end_of_verse}\n";
        let song = import("file", text);
        assert_eq!(song.title, "River Song");
        assert_eq!(song.copyright.author, "Anna Writer");
        let got = slides(&song);
        assert_eq!(got[0], ("Verse 1".to_owned(), vec!["Down by the river\nWe sing".to_owned()]));
        assert_eq!(got[1], ("Chorus".to_owned(), vec!["Flow on, flow on".to_owned()]));
        assert_eq!(got[2].0, "Verse 2");
        assert_eq!(got.len(), 3, "tablature has no words to show");
    }

    #[test]
    fn long_stretches_share_out_evenly() {
        let lines: Vec<String> = (1..=9).map(|n| n.to_string()).collect();
        let sizes = |n: usize| share_out(&lines[..n], MOST_LINES).iter().map(|s| s.len()).collect::<Vec<_>>();
        assert_eq!(sizes(9), vec![3, 3, 3]);
        assert_eq!(sizes(5), vec![3, 2]);
        assert_eq!(sizes(4), vec![4]);
        // Another most: six lines a slide keep eight lines as two of four.
        assert_eq!(share_out(&lines[..8], 6).iter().map(|s| s.len()).collect::<Vec<_>>(), vec![4, 4]);
        assert_eq!(share_out(&lines[..3], 0).len(), 3, "a slide has at least one line");
    }

    #[test]
    fn text_is_read_in_utf8_utf16_or_the_older_windows_encodings() {
        assert_eq!(decode_text("Свет".as_bytes()), "Свет");
        assert_eq!(decode_text(&[0xEF, 0xBB, 0xBF, b'h', b'i']), "hi");
        assert_eq!(decode_text(&[0xFF, 0xFE, b'h', 0, b'i', 0]), "hi");
        // "Свет над" and "Ёё" in Windows-1251.
        assert_eq!(decode_text(&[0xD1, 0xE2, 0xE5, 0xF2, b' ', 0xED, 0xE0, 0xE4]), "Свет над");
        assert_eq!(decode_text(&[0xA8, 0xB8]), "Ёё");
        // "Café crème “hi”" in Windows-1252.
        assert_eq!(decode_text(b"Caf\xe9 cr\xe8me \x93hi\x94"), "Café crème “hi”");
    }
}
