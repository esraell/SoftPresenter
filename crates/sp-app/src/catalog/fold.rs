//! Folding text for searching: what is typed and what is searched are made alike, so a search
//! ignores case, tells ё from е as nobody does, and is not thrown by punctuation, the stress
//! marks some Russian and Ukrainian texts carry, or the several apostrophes.
//!
//! [`fold`] is the catalog's, and makes its songs' keys, so what it gives never changes. The
//! library's search goes further ([`fold_for_search`]): Latin letters lose their accents too
//! (Jesús is found by jesus), and a letter written as a letter and its mark (as a Mac names
//! files) is the letter as typed. Putting songs in A–Z order follows the alphabets
//! ([`alphabet_key`]): Ё with Е, Ґ after Г, Є after Е, І and Ї after И, Ñ after N, and a Latin
//! letter with an accent with the same letter without.

use std::cmp::Ordering;

use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};

/// The text in lower case with ё written е, every run of anything but letters and digits made
/// one space, combining marks (stress marks) dropped, and no space at either end.
pub fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut gap = true;
    for c in text.chars() {
        // Combining marks (U+0300 to U+036F) sit on a letter: they are not words.
        if ('\u{300}'..='\u{36f}').contains(&c) {
            continue;
        }
        if c.is_alphanumeric() {
            for lower in c.to_lowercase() {
                out.push(if lower == 'ё' { 'е' } else { lower });
            }
            gap = false;
        } else if !gap {
            out.push(' ');
            gap = true;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Whether a letter is one of the Latin alphabet's (with or without a mark), whose marks a
/// search leaves out: Latin-1, Latin Extended-A and -B, and Latin Extended Additional.
fn latin(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, '\u{c0}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}')
}

/// A Latin letter with no mark to take off that is still written plainly (ß as ss, ø as o).
fn latin_plain(c: char) -> Option<&'static str> {
    Some(match c {
        'ß' => "ss",
        'ẞ' => "SS",
        'ø' => "o",
        'Ø' => "O",
        'ł' => "l",
        'Ł' => "L",
        'đ' => "d",
        'Đ' => "D",
        'æ' => "ae",
        'Æ' => "AE",
        'œ' => "oe",
        'Œ' => "OE",
        'ı' => "i",
        _ => return None,
    })
}

/// The text with every Latin letter's marks taken off (and ß written ss), and every other
/// letter's mark put back onto it (й, ї, ё as one letter each, however they were written).
fn latin_unmarked(text: &str) -> String {
    let apart = DecomposingNormalizerBorrowed::new_nfd().normalize(text);
    let mut out = String::with_capacity(apart.len());
    let mut after_latin = false;
    for c in apart.chars() {
        if ('\u{300}'..='\u{36f}').contains(&c) {
            if !after_latin {
                out.push(c);
            }
            continue;
        }
        after_latin = latin(c);
        match latin_plain(c) {
            Some(plain) => out.push_str(plain),
            None => out.push(c),
        }
    }
    ComposingNormalizerBorrowed::new_nfc().normalize(&out).into_owned()
}

/// The text as the library's search compares it: as [`fold`] does, with the Latin letters'
/// accents left out (Jesús as jesus, niño as nino, Straße as strasse) and the Cyrillic letters
/// of their own kept (й is not и, ї is not і), however they were written. Text of plain ASCII
/// is only [`fold`]ed.
pub fn fold_for_search(text: &str) -> String {
    // Most text (plain English, Cyrillic as typed) has no letter with a mark of its own and no
    // mark apart from its letter: folded as it is, with nothing put together or apart first.
    let marked = |c: char| matches!(c, '\u{c0}'..='\u{24f}' | '\u{1e00}'..='\u{1eff}' | '\u{300}'..='\u{36f}');
    if !text.chars().any(marked) {
        return fold(text);
    }
    fold(&latin_unmarked(text))
}

/// Where what is typed is found in `text`, as the search compares them ([`fold_for_search`]: case,
/// ё and е, accents, stress marks and punctuation make no difference): the places in `text`
/// itself, as byte ranges in order, none overlapping, each on whole letters with their marks. The
/// words typed together where `text` has them so; else each word typed wherever it stands, also
/// inside a longer word. Empty when nothing typed is there. For drawing what was found so the
/// eye finds it.
pub fn found_in(text: &str, typed: &str) -> Vec<std::ops::Range<usize>> {
    let (folded, wanted) = (fold_for_search(text), fold_for_search(typed));
    if wanted.is_empty() {
        return Vec::new();
    }
    let words: Vec<&str> = if folded.contains(&wanted) { vec![wanted.as_str()] } else { wanted.split(' ').collect() };
    // Where they are in the folded text, joined where two touch or overlap.
    let mut places: Vec<(usize, usize)> =
        words.iter().flat_map(|word| folded.match_indices(word).map(|(at, found)| (at, at + found.len()))).collect();
    places.sort_unstable();
    let mut joined: Vec<(usize, usize)> = Vec::new();
    for (start, end) in places {
        match joined.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => joined.push((start, end)),
        }
    }
    // Back in the text as written: a letter's place is where the text up to it folds as long as
    // the folded text up to its letter (folding only ever adds to what it has given so far).
    let cuts: Vec<usize> = text.char_indices().map(|(at, _)| at).chain([text.len()]).collect();
    let length_to = |cut: &usize| fold_for_search(&text[..*cut]).len();
    let mark = |c: char| ('\u{300}'..='\u{36f}').contains(&c);
    let mut found: Vec<std::ops::Range<usize>> = Vec::new();
    for (start, end) in joined {
        let from = cuts[cuts.partition_point(|cut| length_to(cut) <= start).saturating_sub(1)];
        let mut to = cuts[cuts.partition_point(|cut| length_to(cut) < end).min(cuts.len() - 1)];
        // A letter's marks go with it.
        to += text[to..].chars().take_while(|c| mark(*c)).map(char::len_utf8).sum::<usize>();
        let from = from.max(found.last().map_or(0, |last| last.end));
        // Only what folds to what was looked for is said to be found: in doubt, nothing.
        if from < to && fold_for_search(&text[from..to]).contains(&folded[start..end]) {
            found.push(from..to);
        }
    }
    found
}

/// Where a title goes in A–Z order: a weight for each letter and digit, a space for each run of
/// anything else, and to break a tie the title in lower case. A number goes by what it counts: 2
/// before 10, and 12a after 12. Latin letters before Cyrillic; within an alphabet, its own order:
/// Ё as Е (as Russian dictionaries put it), Ґ after Г, Є after Е, І and then Ї after И (as
/// Ukrainian's alphabet has them), Ñ after N, and a Latin letter with an accent as the same letter
/// without (á with a, ü with u, ß as ss).
pub fn alphabet_key(text: &str) -> (Vec<u32>, String) {
    let lower = ComposingNormalizerBorrowed::new_nfc().normalize(text).to_lowercase();
    let plain = latin_unmarked(&lower.replace('ñ', "\u{f8ff}"));
    // A letter's own place after the one it follows: weight × 4, and 1 or 2 more.
    let weight = |c: char| -> u32 {
        let (base, after) = match c {
            // ñ, kept apart from n above (U+F8FF is in no text) to come after it.
            '\u{f8ff}' => ('n', 1),
            'ё' => ('е', 0),
            'ґ' => ('г', 1),
            'є' => ('е', 1),
            'і' => ('и', 1),
            'ї' => ('и', 2),
            other => (other, 0),
        };
        (u32::from(base) << 2) + after
    };
    let mut weights = Vec::with_capacity(plain.len());
    let mut rest = plain.as_str();
    while let Some(c) = rest.chars().next() {
        let number = number_at_start(rest);
        if !number.is_empty() {
            // How many figures it has goes before them, so the longer number comes later: from
            // the weight of 0, and always below a letter's.
            let bare = number.trim_start_matches('0');
            weights.push(weight('0') + u32::try_from(bare.len()).unwrap_or(u32::MAX).min(LONGEST_NUMBER));
            weights.extend(bare.chars().map(weight));
            rest = &rest[number.len()..];
            continue;
        }
        rest = &rest[c.len_utf8()..];
        if ('\u{300}'..='\u{36f}').contains(&c) {
            continue;
        }
        // (The stand-in for ñ is no letter to Unicode: it is one here.)
        if c.is_alphanumeric() || c == '\u{f8ff}' {
            weights.push(weight(c));
        } else if weights.last().is_some_and(|last| *last != 0) {
            weights.push(0);
        }
    }
    if weights.last() == Some(&0) {
        weights.pop();
    }
    (weights, lower)
}

/// The figures of the longest number [`alphabet_key`] tells from a longer one.
const LONGEST_NUMBER: u32 = 190;

/// The figures `text` starts with.
fn number_at_start(text: &str) -> &str {
    &text[..text.bytes().take_while(u8::is_ascii_digit).count()]
}

/// Two titles by their letters as written, a number by what it counts, as in [`alphabet_key`]: 2
/// before 10, and 12a after 12. It makes nothing, for a search that compares thousands.
pub fn compare_titles(mut a: &str, mut b: &str) -> Ordering {
    loop {
        let (number, other) = (number_at_start(a), number_at_start(b));
        if !number.is_empty() && !other.is_empty() {
            let (n, m) = (number.trim_start_matches('0'), other.trim_start_matches('0'));
            let by_number = n.len().cmp(&m.len()).then_with(|| n.cmp(m));
            if by_number.is_ne() {
                return by_number;
            }
            (a, b) = (&a[number.len()..], &b[other.len()..]);
            continue;
        }
        let (mut after_a, mut after_b) = (a.chars(), b.chars());
        let (one, two) = (after_a.next(), after_b.next());
        if one != two || one.is_none() {
            return one.cmp(&two);
        }
        (a, b) = (after_a.as_str(), after_b.as_str());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_yo_stress_marks_and_punctuation_fold_away() {
        assert_eq!(fold("  Свет НАД рекой!  "), "свет над рекой");
        assert_eq!(fold("Всё, что ЕЩЁ"), fold("все что еще"));
        assert_eq!(fold("Благода\u{301}ть"), "благодать");
        assert_eq!(fold("Ім'я"), fold("Ім\u{2019}я"));
        assert_eq!(fold("Amazing Grace"), "amazing grace");
        assert_eq!(fold("..."), "");
    }

    /// The catalog's keys are made with `fold`: what it gives for a title with accents is as
    /// before, so no song of the catalog changes its key.
    #[test]
    fn the_catalogs_fold_is_as_before() {
        assert_eq!(fold("Jesús, mi Señor"), "jesús mi señor");
        assert_eq!(fold("Straße"), "straße");
    }

    #[test]
    fn a_search_finds_a_word_written_with_or_without_its_accents_or_yo() {
        let found = |text: &str, typed: &str| fold_for_search(text).contains(&fold_for_search(typed));
        // Spanish: accents and ñ, typed or not.
        assert!(found("Cristo, Jesús", "jesus"));
        assert!(found("Cristo, Jesús", "JESÚS"));
        assert!(found("El Niño Dios", "nino"));
        assert!(found("Canción de alabanza", "cancion"));
        // German: umlauts and ß.
        assert!(found("Großer Gott, wir loben dich", "grosser gott"));
        assert!(found("Lobe den Herren, o meine Seele", "lobe den herren o"));
        assert!(found("Wie schön leuchtet", "wie schon"));
        // Russian: ё as е, either way round.
        assert!(found("Ещё одна песня", "еще"));
        assert!(found("Еще одна песня", "ещё"));
        assert!(found("Всё во Христе", "все во"));
        // Stress marks are no letters.
        assert!(found("Благода\u{301}ть", "благодать"));
        // й and ї are letters of their own, however they were written.
        assert!(!found("Мои", "мой"));
        assert!(found("Мои\u{306} Бог", "мой бог"));
        assert!(found("Мой Бог", "мои\u{306}"));
        assert!(found("І\u{308}жак", "їжак"));
        assert!(found("Їжак", "і\u{308}жак"));
        assert!(!found("Їжак", "іжак"));
        // Ukrainian apostrophes.
        assert!(found("Ім'я Твоє", "ім\u{2019}я"));
        // Plain ASCII as before.
        assert_eq!(fold_for_search("Amazing Grace!"), "amazing grace");
        assert_eq!(fold_for_search("..."), "");
    }

    #[test]
    fn what_is_typed_is_found_where_the_text_as_written_has_it() {
        // What of the text is found, piece by piece.
        let found = |text: &'static str, typed: &str| -> Vec<&'static str> {
            let places = found_in(text, typed);
            assert!(places.windows(2).all(|pair| pair[0].end <= pair[1].start), "{places:?} in order, apart");
            places.into_iter().map(|place| &text[place]).collect()
        };
        // The words together, whatever the case and the punctuation between them.
        assert_eq!(found("At first, the lamp was lit.", "FIRST the"), ["first, the"]);
        assert_eq!(found("\u{201c}At first,\u{201d} he said", "at first"), ["At first"]);
        // Apart: each word wherever it stands, inside a longer word too; twice when it is there twice.
        assert_eq!(found("The lamp was lit at first, at last", "at lamp"), ["lamp", "at", "at"]);
        assert_eq!(found("In the morning", "in"), ["In", "in"]);
        // Words that touch or overlap are one place.
        assert_eq!(found("lamplight", "lamp light"), ["lamplight"]);
        // Russian: ё and е either way round, and a stress mark stays with its letter.
        assert_eq!(found("Ещё не вечер", "еще"), ["Ещё"]);
        assert_eq!(found("Еще не вечер", "ещё не"), ["Еще не"]);
        assert_eq!(found("Свет благода\u{301}ти", "благода"), ["благода\u{301}"]);
        // й written as и and its mark is the letter typed; и alone is not й.
        assert_eq!(found("Мои\u{306} свет", "мой"), ["Мои\u{306}"]);
        assert!(found("Мой свет", "мои").is_empty());
        // Ukrainian: either apostrophe.
        assert_eq!(found("Ім\u{2019}я Твоє", "ім'я"), ["Ім\u{2019}я"]);
        // Spanish and German: accents typed or not, written as one letter or as a letter and its mark.
        assert_eq!(found("La canción del niño", "cancion nino"), ["canción", "niño"]);
        assert_eq!(found("La cancio\u{301}n", "canción"), ["cancio\u{301}n"]);
        assert_eq!(found("Großer Fluss", "grosser"), ["Großer"]);
        assert_eq!(found("Wie schön das Licht", "schon das"), ["schön das"]);
        // Part of ß's two letters: the whole letter.
        assert_eq!(found("Die Straße", "stras"), ["Straß"]);
        // Nothing typed, nothing but punctuation, or words the text lacks: nothing.
        assert!(found("At first", "").is_empty());
        assert!(found("At first", "...").is_empty());
        assert!(found("At first", "lamp").is_empty());
        // Every place folds to what was looked for, whatever the text.
        for (text, typed) in [
            ("«Свет, — сказал он, — ещё светит»", "он еще"),
            ("1 Reyes 3:5 — «Pide lo que quieras»", "pide lo que"),
            ("Ґанок і їжак", "і"),
            ("a\u{301}\u{301}b", "ab"),
        ] {
            let wanted = fold_for_search(typed);
            for place in found_in(text, typed) {
                let here = fold_for_search(&text[place.clone()]);
                assert!(wanted.split(' ').any(|word| here.contains(word)) || here.contains(&wanted), "{text}: {here}");
            }
        }
    }

    fn in_order(titles: &[&str]) -> Vec<String> {
        let mut sorted: Vec<&str> = titles.to_vec();
        sorted.sort_by_cached_key(|title| alphabet_key(title));
        sorted.into_iter().map(str::to_owned).collect()
    }

    /// A songbook's songs by their numbers, those with none after them by their letters, in both
    /// orders alike.
    #[test]
    fn numbers_go_by_what_they_count() {
        let sorted = [
            "1. Zion",
            "2. Harbour",
            "007. Seven",
            "10. Anchor",
            "12. Wide sea",
            "12a. Calm",
            "13. Bell",
            "100. Dawn",
            "123456789012345678901234567890. Far",
            "Amazing Grace",
            "Psalm 23",
            "Psalm 100",
            "Свет",
        ];
        let mut titles = sorted;
        titles.sort_unstable();
        assert_ne!(titles, sorted, "as text, 10 comes before 2");
        assert_eq!(in_order(&titles), sorted);
        titles.sort_by(|a, b| compare_titles(a, b));
        assert_eq!(titles, sorted);
        assert_eq!(compare_titles("7. Seven", "007. Seven"), Ordering::Equal);
        assert_eq!(compare_titles("Psalm", "Psalm 1"), Ordering::Less);
    }

    #[test]
    fn russian_titles_go_in_the_alphabets_order_with_yo_as_ye() {
        assert_eq!(
            in_order(&["Яблоня", "Ехать", "Ёлка", "Жизнь", "Ель", "Агнец", "Эхо"]),
            ["Агнец", "Ёлка", "Ель", "Ехать", "Жизнь", "Эхо", "Яблоня"]
        );
        // The same word with ё and with е: side by side, е first.
        assert_eq!(in_order(&["Вся", "Всё", "Все", "Вот"]), ["Вот", "Все", "Всё", "Вся"]);
    }

    #[test]
    fn ukrainian_letters_go_where_its_alphabet_has_them() {
        assert_eq!(
            in_order(&["Ясно", "Йти", "Їжак", "Іній", "Ирій", "Жито", "Єдність", "Ехо", "Дім", "Ґанок", "Гора"]),
            ["Гора", "Ґанок", "Дім", "Ехо", "Єдність", "Жито", "Ирій", "Іній", "Їжак", "Йти", "Ясно"]
        );
    }

    #[test]
    fn spanish_and_german_letters_with_accents_go_with_their_letters_and_n_tilde_after_n() {
        assert_eq!(
            in_order(&["Zarza", "Oración", "Ñandú", "Nube", "Ángel", "Amor", "Éxodo", "Esperanza"]),
            ["Amor", "Ángel", "Esperanza", "Éxodo", "Nube", "Ñandú", "Oración", "Zarza"]
        );
        assert_eq!(
            in_order(&["Zion", "Über alles", "Unser Gott", "Straße", "Strom"]),
            ["Straße", "Strom", "Über alles", "Unser Gott", "Zion"]
        );
    }

    #[test]
    fn latin_comes_before_cyrillic_and_punctuation_and_case_are_no_letters() {
        assert_eq!(
            in_order(&[
                "Слава",
                "amazing grace",
                "\u{201c}Be Thou My Vision\u{201d}",
                "10,000 Reasons",
                "Amazing Love"
            ]),
            ["10,000 Reasons", "amazing grace", "Amazing Love", "\u{201c}Be Thou My Vision\u{201d}", "Слава"]
        );
    }
}
