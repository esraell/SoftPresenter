//! Naming things by their ids, and several things at once.
//!
//! Everything a command names that the app keeps an id for (a song, a playlist's item, a slide,
//! a picture or video of the media bin, a theme, a template, a screen, a stage layout, a
//! message, a prop, a timer, a macro…) can be named by it, as the replies give it (`id`, an
//! item's `uid`): `#` and the id or its first characters (at least [`ID_START`]), or the whole id
//! alone. A start that fits several is refused as `ambiguous`, with each that fits in
//! `data.candidates`; one that fits none is looked for as a name, so a thing whose name starts
//! with `#` is still found.
//!
//! Some commands take several things in one call ([`picks`]): numbers, ranges of numbers (`2-4`)
//! and ids, separated by commas or spaces (`1,3,5`, `2-4 7`, `#3f2a #9c1d`). Words that aren't
//! all of those are one name, as before ("Holy, Holy, Holy" is a song). The things are found
//! before anything changes ([`resolve`]): the first that names nothing, or several, refuses the
//! lot, naming it, so a batch is done whole or not at all.

use serde_json::{Value, json};
use sp_model::Uuid;

use crate::commands::codes::Code;

/// The fewest characters of an id that name it, after `#`.
pub const ID_START: usize = 4;

/// How words name a thing by its id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdTyped {
    /// The whole id, with or without `#`.
    Whole(Uuid),
    /// `#` and the id's first characters, in lower case.
    Start(String),
}

impl IdTyped {
    /// Whether this names the thing with that id.
    pub fn fits(&self, id: &Uuid) -> bool {
        match self {
            IdTyped::Whole(whole) => whole == id,
            IdTyped::Start(start) => id.to_string().starts_with(start.as_str()),
        }
    }
}

/// The id the words name a thing by, when they name one by its id: `#` and at least
/// [`ID_START`] of its characters (hexadecimal digits and dashes, as an id is written), or the
/// whole id with or without `#`.
pub fn id_typed(typed: &str) -> Option<IdTyped> {
    let typed = typed.trim();
    if let Some(start) = typed.strip_prefix('#') {
        let start = start.trim().to_lowercase();
        if let Ok(id) = Uuid::parse_str(&start) {
            return Some(IdTyped::Whole(id));
        }
        let written = start.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
        return (written && start.chars().filter(char::is_ascii_hexdigit).count() >= ID_START)
            .then_some(IdTyped::Start(start));
    }
    Uuid::parse_str(typed).ok().map(IdTyped::Whole)
}

/// The places among `ids` that the words name by id; `None` when the words aren't an id.
pub fn matching(ids: &[Uuid], typed: &str) -> Option<Vec<usize>> {
    let id = id_typed(typed)?;
    Some((0..ids.len()).filter(|at| id.fits(&ids[*at])).collect())
}

/// An id as the lines of words show it: its first 8 characters.
pub fn short(id: &Uuid) -> String {
    id.to_string().chars().take(8).collect()
}

/// A thing found by what was typed: by its id (see the module's words), else as
/// [`crate::control::find`] finds it, by its name (in part) or its number. `ids` are the things'
/// ids, in the order of `names`. Several that fit are refused as `ambiguous`, each with its id.
pub fn find(kind: &str, names: &[String], ids: &[Uuid], typed: &str) -> Result<usize, String> {
    if let Some(fits) = matching(ids, typed) {
        match fits.as_slice() {
            [one] => return Ok(*one),
            [] => {}
            many => return Err(several(kind, names, ids, many, typed)),
        }
    }
    let found = crate::control::find(kind, names, typed);
    if found.is_err() {
        crate::control::note_candidate_ids(|number| ids.get(number.checked_sub(1)?).map(ToString::to_string));
    }
    found
}

/// The refusal of an id's start that fits several: `ambiguous`, each with its id, name and number.
fn several(kind: &str, names: &[String], ids: &[Uuid], many: &[usize], typed: &str) -> String {
    let param = kind.replace(' ', "_");
    let listed: Vec<String> = many
        .iter()
        .map(|at| format!("{} (#{}, {})", names.get(*at).map_or("", String::as_str), short(&ids[*at]), at + 1))
        .collect();
    let text = format!(
        "Several {kind}s have an id that starts with {}: {}. Give more of the id.",
        typed.trim(),
        listed.join(", ")
    );
    let candidates: Vec<Value> = many
        .iter()
        .map(|at| json!({"id": ids[*at].to_string(), "name": names.get(*at), "kind": param, "number": at + 1}))
        .collect();
    crate::control::note_refusal(&text, Code::Ambiguous, json!({"param": param, "candidates": candidates}));
    text
}

/// One piece of a list of things named at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    /// A number, from 1, as the lists show them.
    Number(usize),
    /// Numbers from the first to the last, both in.
    Range(usize, usize),
    /// An id, as typed.
    Id(String),
}

impl Pick {
    /// The piece as it was typed, for a refusal that names it.
    pub fn words(&self) -> String {
        match self {
            Pick::Number(number) => number.to_string(),
            Pick::Range(first, last) => format!("{first}-{last}"),
            Pick::Id(typed) => typed.clone(),
        }
    }
}

/// Several things named at once, when every piece of the words is a number, a range of numbers
/// (`2-4`) or an id, pieces separated by commas or spaces; `None` for words that aren't (a name,
/// which names one thing as before). One number alone is a list of one.
pub fn picks(words: &[String]) -> Option<Vec<Pick>> {
    let pieces: Vec<&str> = words
        .iter()
        .flat_map(|word| word.split(|c: char| c == ',' || c.is_whitespace()))
        .filter(|piece| !piece.is_empty())
        .collect();
    if pieces.is_empty() {
        return None;
    }
    pieces.into_iter().map(pick).collect()
}

fn pick(piece: &str) -> Option<Pick> {
    if id_typed(piece).is_some() {
        return Some(Pick::Id(piece.to_owned()));
    }
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    if digits(piece) {
        return piece.parse().ok().map(Pick::Number);
    }
    let (first, last) = piece.split_once('-')?;
    if !digits(first) || !digits(last) {
        return None;
    }
    Some(Pick::Range(first.parse().ok()?, last.parse().ok()?))
}

/// Whether the words name several things at once (more than one piece, or a range), rather
/// than one: what a command that takes one thing at a time refuses.
pub fn names_several(picks: &[Pick]) -> bool {
    picks.len() > 1 || matches!(picks, [Pick::Range(first, last)] if first != last)
}

/// The places (from 0, in order, each once) of the things `picks` name among things with these
/// names and ids, checked whole before anything changes: the first piece that names nothing (a
/// number past the last, an id no thing has) is refused as `not_found`, and an id's start that
/// fits several as `ambiguous`, naming the piece; then nothing is done.
pub fn resolve(kind: &str, names: &[String], ids: &[Uuid], picks: &[Pick]) -> Result<Vec<usize>, String> {
    let count = names.len().max(ids.len());
    let param = kind.replace(' ', "_");
    let missing = |text: String, pick: &Pick| {
        crate::control::note_refusal(&text, Code::NotFound, json!({"param": param, "given": pick.words()}));
        Err(text)
    };
    let mut places = Vec::new();
    for pick in picks {
        match pick {
            Pick::Number(number) => {
                if !(1..=count).contains(number) {
                    return missing(format!("There is no {kind} {number}."), pick);
                }
                places.push(number - 1);
            }
            Pick::Range(first, last) => {
                if first > last {
                    let text = format!("A range of {kind}s goes up: {last}-{first}, not {first}-{last}.");
                    crate::control::note_refusal(&text, Code::Usage, json!({"param": param}));
                    return Err(text);
                }
                if *first == 0 || *last > count {
                    return missing(format!("There is no {kind} {first}-{last}: they go from 1 to {count}."), pick);
                }
                places.extend(first - 1..*last);
            }
            Pick::Id(typed) => match matching(ids, typed).unwrap_or_default().as_slice() {
                [one] => places.push(*one),
                [] => return missing(format!("No {kind} has the id {}.", typed.trim()), pick),
                many => return Err(several(kind, names, ids, many, typed)),
            },
        }
    }
    places.sort_unstable();
    places.dedup();
    Ok(places)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(count: usize) -> Vec<Uuid> {
        (0..count).map(|_| Uuid::new_v4()).collect()
    }

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    fn words(list: &[&str]) -> Vec<String> {
        names(list)
    }

    /// An id of our own, so its start is known.
    fn id(text: &str) -> Uuid {
        Uuid::parse_str(text).expect("an id")
    }

    #[test]
    fn an_id_is_hash_and_its_start_or_the_whole_id() {
        let whole = id("3f2a1b2c-0000-4000-8000-000000000001");
        assert_eq!(id_typed("#3f2a"), Some(IdTyped::Start("3f2a".to_owned())));
        assert_eq!(id_typed(" #3F2A1B "), Some(IdTyped::Start("3f2a1b".to_owned())));
        assert_eq!(id_typed(&whole.to_string()), Some(IdTyped::Whole(whole)));
        assert_eq!(id_typed(&format!("#{whole}")), Some(IdTyped::Whole(whole)));
        // Too short, not as an id is written, or no `#`: not an id, so a name.
        assert_eq!(id_typed("#3f2"), None);
        assert_eq!(id_typed("#1 Hit"), None);
        assert_eq!(id_typed("#gold"), None);
        assert_eq!(id_typed("3f2a"), None);
        assert_eq!(id_typed("12"), None);
        assert!(IdTyped::Start("3f2a".to_owned()).fits(&whole));
        assert!(!IdTyped::Start("3f2b".to_owned()).fits(&whole));
    }

    #[test]
    fn a_thing_is_found_by_its_id_its_start_its_name_or_its_number() {
        let list = names(&["River Song", "Morning Song", "Evening"]);
        let ids = vec![
            id("3f2a1b2c-0000-4000-8000-000000000001"),
            id("3f2a9999-0000-4000-8000-000000000002"),
            id("9c1d0000-0000-4000-8000-000000000003"),
        ];
        assert_eq!(find("song", &list, &ids, "#9c1d"), Ok(2));
        assert_eq!(find("song", &list, &ids, "#3f2a1b"), Ok(0));
        assert_eq!(find("song", &list, &ids, &ids[1].to_string()), Ok(1));
        assert_eq!(find("song", &list, &ids, "evening"), Ok(2));
        assert_eq!(find("song", &list, &ids, "2"), Ok(1));
        // A start that fits two is refused, each named by its id.
        crate::control::refusal_of(String::new(), "");
        let two = find("song", &list, &ids, "#3f2a").unwrap_err();
        assert!(two.contains("River Song (#3f2a1b2c, 1)") && two.contains("Morning Song (#3f2a9999, 2)"), "{two}");
        let reply = crate::control::refusal_of(two, "song");
        assert_eq!(reply.code.as_deref(), Some("ambiguous"));
        assert_eq!(reply.data["candidates"][1]["id"], ids[1].to_string());
        assert_eq!(reply.data["candidates"][0]["name"], "River Song");
    }

    #[test]
    fn an_id_no_thing_has_is_looked_for_as_a_name() {
        let list = names(&["#beef", "Bread"]);
        let ids = ids(2);
        // Unless an id starts so (one in 65536), `#beef` is the thing named so.
        if !ids.iter().any(|id| id.to_string().starts_with("beef")) {
            assert_eq!(find("song", &list, &ids, "#beef"), Ok(0));
        }
        let gone = find("song", &list, &ids, &Uuid::new_v4().to_string()).unwrap_err();
        let reply = crate::control::refusal_of(gone, "song");
        assert_eq!(reply.code.as_deref(), Some("not_found"), "{}", reply.text);
    }

    #[test]
    fn several_are_numbers_ranges_and_ids_by_commas_or_spaces() {
        assert_eq!(picks(&words(&["1,3,5"])), Some(vec![Pick::Number(1), Pick::Number(3), Pick::Number(5)]));
        assert_eq!(picks(&words(&["2-4"])), Some(vec![Pick::Range(2, 4)]));
        assert_eq!(
            picks(&words(&["#3f2a", "#9c1d,7"])),
            Some(vec![Pick::Id("#3f2a".to_owned()), Pick::Id("#9c1d".to_owned()), Pick::Number(7)])
        );
        assert_eq!(picks(&words(&["1, 3"])), Some(vec![Pick::Number(1), Pick::Number(3)]));
        assert_eq!(picks(&words(&["2"])), Some(vec![Pick::Number(2)]));
        // A name, even one with commas, numbers or a dash, is one thing.
        assert_eq!(picks(&words(&["Holy,", "Holy,", "Holy"])), None);
        assert_eq!(picks(&words(&["IMG", "1-2.jpg"])), None);
        assert_eq!(picks(&words(&["Psalm", "23"])), None);
        assert_eq!(picks(&words(&["-3"])), None);
        assert_eq!(picks(&words(&[])), None);
        assert!(!names_several(&[Pick::Number(2)]));
        assert!(names_several(&[Pick::Range(2, 3)]));
        assert!(names_several(&[Pick::Number(2), Pick::Number(4)]));
    }

    #[test]
    fn several_are_found_whole_or_not_at_all() {
        let list = names(&["A", "B", "C", "D", "E"]);
        let ids = ids(5);
        let start = format!("#{}", short(&ids[3]));
        let found = resolve("item", &list, &ids, &picks(&words(&["5,1-2", &start, "2"])).expect("picks"));
        assert_eq!(found, Ok(vec![0, 1, 3, 4]));
        // One that names nothing refuses the lot, naming it.
        for (typed, said) in [
            ("1,9", "There is no item 9."),
            ("4-7", "There is no item 4-7: they go from 1 to 5."),
            ("#ffff0000", "No item has the id #ffff0000."),
        ] {
            if typed.starts_with('#') && ids.iter().any(|id| id.to_string().starts_with("ffff0000")) {
                continue;
            }
            let problem = resolve("item", &list, &ids, &picks(&words(&[typed])).expect("picks")).unwrap_err();
            assert_eq!(problem, said);
            let reply = crate::control::refusal_of(format!("{problem} Sunday has 5 items."), "playlist");
            assert_eq!(reply.code.as_deref(), Some("not_found"), "{typed}");
            assert_eq!(reply.data["param"], "item");
            assert_eq!(reply.data["given"], typed.rsplit(',').next().unwrap_or_default());
        }
        let backwards = resolve("item", &list, &ids, &[Pick::Range(4, 2)]).unwrap_err();
        assert_eq!(crate::control::refusal_of(backwards, "playlist").code.as_deref(), Some("usage"));
    }
}
