//! Making a song of its parts as another program's library keeps them: each part's name and slides,
//! and the order they are sung in. A part written again word for word, or its name alone, is the
//! same part sung again.

use std::collections::{HashMap, HashSet};

use crate::carried::LeftKind;
use crate::reading::{MOST_IN_ORDER, MOST_SLIDES, MOST_TEXT, Tally};
use crate::{
    AS_SUNG, Arrangement, Copyright, Group, NoWords, Object, Presentation, Role, Slide, Uuid, group_color,
    parse_song_text,
};

/// A slide's lines, and those in the other language.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct Lines {
    pub main: Vec<String>,
    pub other: Vec<String>,
}

impl Lines {
    fn is_empty(&self) -> bool {
        self.main.is_empty() && self.other.is_empty()
    }
}

/// A part of a song, as it is written.
#[derive(Debug, Default)]
pub(crate) struct SungPart {
    /// Its name as the app shows it; empty for none.
    pub name: String,
    pub slides: Vec<Lines>,
}

impl SungPart {
    pub fn has_words(&self) -> bool {
        self.slides.iter().any(|slide| !slide.is_empty())
    }
}

/// The parts that the names of an order stand for, by their places, and the names that stand for
/// none. A name can stand for several parts; `is` says whether it stands for the part at a place.
pub(crate) fn order_of<'a>(
    written: &'a str,
    parts: usize,
    is: impl Fn(&str, usize) -> bool,
    tally: &mut Tally,
) -> (Vec<usize>, Vec<&'a str>) {
    let mut order = Vec::new();
    let mut missing = Vec::new();
    let mut cut = 0;
    for name in written.split_whitespace() {
        if order.len() + missing.len() >= MOST_IN_ORDER {
            cut += 1;
            continue;
        }
        let before = order.len();
        order.extend((0..parts).filter(|part| is(name, *part)));
        if order.len() == before {
            missing.push(name);
        }
    }
    cut += order.len().saturating_sub(MOST_IN_ORDER);
    order.truncate(MOST_IN_ORDER);
    tally.add(LeftKind::Cut, cut);
    (order, missing)
}

/// The song, and the names of its parts that have no words. `order`: the parts sung, by their
/// places; empty for as they are written. `until` is asked at each part: once it says to stop, what
/// this gives is no song and isn't to be used.
pub(crate) fn song_of_parts(
    title: &str,
    copyright: Copyright,
    parts: &[SungPart],
    order: &[usize],
    until: &dyn Fn() -> bool,
) -> Result<(Presentation, Vec<String>), NoWords> {
    let lines = || parts.iter().flat_map(|part| &part.slides).flat_map(|slide| slide.main.iter().chain(&slide.other));
    let slides: usize = parts.iter().map(|part| part.slides.iter().filter(|slide| !slide.is_empty()).count()).sum();
    if slides == 0 {
        return Err(NoWords::Empty);
    }
    // (A line weighs one more than its letters, for its end.)
    if slides > MOST_SLIDES || lines().map(|line| line.len() + 1).sum::<usize>() > MOST_TEXT {
        return Err(NoWords::TooLong);
    }
    let broken = |text: &str| text.contains(char::REPLACEMENT_CHARACTER);
    let details = [&copyright.author, &copyright.year, &copyright.publisher];
    if broken(title) || details.into_iter().any(|detail| broken(detail)) || lines().any(|line| broken(line)) {
        return Err(NoWords::Letters);
    }
    let mut song = parse_song_text(title, "");
    song.copyright = copyright;
    // The group each part became; `None` for one without words.
    let mut groups: Vec<Option<Uuid>> = Vec::with_capacity(parts.len());
    let mut same: HashMap<(&str, &[Lines]), Uuid> = HashMap::new();
    let mut last_named: HashMap<&str, Uuid> = HashMap::new();
    let mut wordless: Vec<String> = Vec::new();
    for part in parts {
        if until() {
            return Err(NoWords::TooLong);
        }
        let name = part.name.as_str();
        if !part.has_words() {
            let before = last_named.get(name).filter(|_| !name.is_empty()).copied();
            if before.is_none() && !name.is_empty() {
                wordless.push(name.to_owned());
            }
            groups.push(before);
            continue;
        }
        let group = *same.entry((name, part.slides.as_slice())).or_insert_with(|| {
            let slides = part.slides.iter().filter(|slide| !slide.is_empty()).map(slide_of).collect();
            let group = Group { id: Uuid::new_v4(), color: group_color(name), name: name.to_owned(), slides };
            let id = group.id;
            song.groups.push(group);
            id
        });
        last_named.insert(name, group);
        groups.push(Some(group));
    }
    let mut sung: Vec<Uuid> = order.iter().filter_map(|part| *groups.get(*part)?).collect();
    if sung.is_empty() {
        sung = groups.into_iter().flatten().collect();
    }
    // Sung as the parts are written, it needs no order of its own.
    if !sung.iter().eq(song.groups.iter().map(|group| &group.id)) {
        let as_sung = Arrangement { id: Uuid::new_v4(), name: AS_SUNG.to_owned(), groups: sung, auto: false };
        song.arrangement = Some(as_sung.id);
        song.arrangements.push(as_sung);
    }
    song.decode_lyric_references();
    Ok((song, once_each(wordless)))
}

/// The names in their order, each once, without empty ones.
pub(crate) fn once_each(names: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    names.into_iter().filter(|name| !name.is_empty() && seen.insert(name.clone())).collect()
}

fn slide_of(lines: &Lines) -> Slide {
    let mut boxes = Vec::new();
    for (role, lines) in [(Role::primary(), &lines.main), (Role::translation(), &lines.other)] {
        if !lines.is_empty() {
            boxes.push(Object::text(role, lines.join("\n")));
        }
    }
    Slide::new(boxes)
}

/// A song as its tests look at it: each part's name with its slides, the lines of the other
/// language after a `/`, and the names in the order it is sung.
#[cfg(test)]
pub(crate) fn seen(song: &Presentation) -> (Vec<(String, Vec<String>)>, Vec<String>) {
    let words = |slide: &Slide| -> String {
        let boxes = slide.objects.iter().filter_map(|object| match &object.kind {
            crate::ObjectKind::Text { text, .. } => Some(text.replace('\n', "|")),
            _ => None,
        });
        boxes.collect::<Vec<_>>().join(" / ")
    };
    let groups = song.groups.iter().map(|group| (group.name.clone(), group.slides.iter().map(words).collect()));
    let name = |id: &Uuid| song.groups.iter().find(|group| group.id == *id).map(|group| group.name.clone());
    let order = song.active_arrangement().map(|order| order.groups.iter().filter_map(name).collect());
    (groups.collect(), order.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(name: &str, slides: &[&str]) -> SungPart {
        let slides = slides.iter().map(|words| Lines { main: vec![(*words).to_owned()], other: Vec::new() });
        SungPart { name: name.to_owned(), slides: slides.collect() }
    }

    #[test]
    fn a_part_again_by_its_name_alone_is_sung_again() {
        let parts = [part("Chorus", &["Hold us"]), part("Verse 1", &["Boats"]), part("Chorus", &[]), part("Tag", &[])];
        let (song, wordless) = song_of_parts("Harbour", Copyright::default(), &parts, &[], &|| false).unwrap();
        let (groups, order) = seen(&song);
        assert_eq!((groups.len(), order.as_slice()), (2, &["Chorus", "Verse 1", "Chorus"].map(str::to_owned)[..]));
        assert_eq!(wordless, ["Tag"]);
    }

    #[test]
    fn a_line_weighs_its_end_too_and_broken_letters_are_found_in_the_details() {
        let of = |parts: &[SungPart], author: &str| {
            let copyright = Copyright { author: author.to_owned(), ..Copyright::default() };
            song_of_parts("Harbour", copyright, parts, &[], &|| false).map(|_| ())
        };
        let lines = SungPart {
            name: String::new(),
            slides: vec![Lines { main: vec!["a".to_owned(); MOST_TEXT / 2 + 1], other: Vec::new() }],
        };
        assert_eq!(of(&[lines], ""), Err(NoWords::TooLong));
        assert_eq!(of(&[part("Verse 1", &["Boats"])], "Ann \u{fffd}"), Err(NoWords::Letters));
        assert_eq!(of(&[part("Verse 1", &["Boats"])], "Ann"), Ok(()));
    }

    #[test]
    fn an_order_has_an_end() {
        let mut tally = Tally::default();
        let written = "v x ".repeat(MOST_IN_ORDER);
        let (order, missing) = order_of(&written, 3, |name, _| name == "v", &mut tally);
        assert!(order.len() <= MOST_IN_ORDER && missing.len() <= MOST_IN_ORDER);
        assert_eq!(tally.done()[0].kind, LeftKind::Cut);
    }

    #[test]
    fn a_stop_is_asked_for_at_each_part() {
        let part = |words: &str| SungPart {
            name: String::new(),
            slides: vec![Lines { main: vec![words.to_owned()], other: Vec::new() }],
        };
        let parts = ["Boats", "Lamps", "Hills"].map(part);
        let asked = std::cell::Cell::new(0);
        let until = || {
            asked.set(asked.get() + 1);
            asked.get() == 2
        };
        assert!(song_of_parts("Harbour", Copyright::default(), &parts, &[], &until).is_err());
        assert_eq!(asked.get(), 2, "the third part is not begun");
    }
}
