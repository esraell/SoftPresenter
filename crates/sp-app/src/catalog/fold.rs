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

/// Where a title goes in A–Z order: a weight for each letter and digit, a space for each run of
/// anything else, and to break a tie the title in lower case. Latin letters before Cyrillic;
/// within an alphabet, its own order: Ё as Е (as Russian dictionaries put it), Ґ after Г, Є after
/// Е, І and then Ї after И (as Ukrainian's alphabet has them), Ñ after N, and a Latin letter with
/// an accent as the same letter without (á with a, ü with u, ß as ss).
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
    for c in plain.chars() {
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

    fn in_order(titles: &[&str]) -> Vec<String> {
        let mut sorted: Vec<&str> = titles.to_vec();
        sorted.sort_by_cached_key(|title| alphabet_key(title));
        sorted.into_iter().map(str::to_owned).collect()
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
