//! The words in a WMF: bytes, in the letters of the Windows and the font they were written with.

use crate::import::{windows_1251, windows_1252};

/// The words these bytes are in a font of this character set and name; `None` where they can't be told.
pub(super) fn read(bytes: &[u8], charset: u8, face: &str) -> Option<String> {
    let each = |of: fn(u8) -> char| Some(bytes.iter().map(|byte| of(*byte)).collect());
    match charset {
        // (As on Windows, whatever the font says besides.)
        1 | 2 if face.eq_ignore_ascii_case("symbol") => bytes.iter().map(|byte| symbol(*byte)).collect(),
        // (Pictures for letters, which not every computer has.)
        2 => None,
        0 => each(windows_1252),
        204 => each(windows_1251),
        // (1 is what the computer that wrote it had: beyond the plain letters, nobody can say which.)
        _ if bytes.is_ascii() => each(char::from),
        _ => None,
    }
}

/// A letter of the typeface Symbol: Greek, and signs of mathematics.
fn symbol(byte: u8) -> Option<char> {
    const CAPITALS: &str = "ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ";
    const SMALL: &str = "αβχδεφγηιϕκλμνοπθρστυϖωξψζ";
    Some(match byte {
        b'A'..=b'Z' => CAPITALS.chars().nth(usize::from(byte - b'A'))?,
        b'a'..=b'z' => SMALL.chars().nth(usize::from(byte - b'a'))?,
        b'"' => '∀',
        b'$' => '∃',
        b'\'' => '∋',
        b'*' => '∗',
        b'-' => '−',
        b' '..=b'?' | b'[' | b']' | b'_' | b'{'..=b'}' => char::from(byte),
        b'\\' => '∴',
        b'^' => '⊥',
        b'~' => '∼',
        0xA3 => '≤',
        0xA5 => '∞',
        0xAC => '←',
        0xAE => '→',
        0xB0 => '°',
        0xB1 => '±',
        0xB3 => '≥',
        0xB4 => '×',
        0xB7 => '•',
        0xB8 => '÷',
        0xB9 => '≠',
        0xBB => '≈',
        0xD6 => '√',
        0xDE => '⇒',
        0xE5 => '∑',
        0xF2 => '∫',
        _ => return None,
    })
}
