//! Which slides the last row can't read, once a screen has its room's measures: from the size their
//! words really come to on it ([`sp_render::measure_words`]).
//!
//! A box is judged by most of its letters, so one small word costs nothing. References, linked text
//! and small print along the bottom of a slide aren't what a room reads along with, and pictures
//! of words (a PDF's pages) can't be measured: nothing is said of either.

use std::collections::BTreeSet;

use sp_model::{Object, ObjectKind, Role, SLIDE_HEIGHT, Scaling, Slide, Theme};
use sp_render::{Fonts, MeasuredWords, SHRINK_STEP};

use super::{Deck, DeckUse, TooSmall};
use crate::passage_split::{SplitBy, small_letter};

/// A text box that begins below this, and is for no words of a song's, is small print: a
/// presentation's footer, or where a picture is from.
const SMALL_PRINT: f32 = SLIDE_HEIGHT * 0.9;

/// What the last row asks of a deck's slides.
pub struct Asked<'a> {
    /// The least height of small letters, in slide units.
    letters: f32,
    /// What a Bible passage is split by.
    split_by: Option<&'a SplitBy>,
}

impl Asked<'_> {
    /// `None` while no screen has measures, and for what isn't a song, a presentation or a passage
    /// in its usual look.
    pub fn of(deck: &DeckUse) -> Option<Asked<'_>> {
        if deck.screen.is_some() {
            return None;
        }
        match &deck.deck {
            Deck::Song(_) => Some(Asked { letters: deck.last_row?, split_by: None }),
            Deck::Passage(passage) => {
                let by = passage.splitting_by.as_ref()?;
                Some(Asked { letters: by.letters?, split_by: Some(by) })
            }
            Deck::Prop(_) | Deck::Message { .. } => None,
        }
    }
}

/// What was found of a deck.
#[derive(Default)]
pub struct Hard {
    /// The slides that are hard to read, for what is on them.
    pub slides: Vec<usize>,
    /// Some of those have words with a size of their own.
    pub own_size: bool,
    /// What the theme itself has too small.
    pub in_theme: BTreeSet<TooSmall>,
}

impl Hard {
    /// Measures the slide at `at` as it is drawn.
    pub fn look_at(&mut self, fonts: &mut Fonts, asked: &Asked, slide: &Slide, theme: &Theme, at: usize) {
        // Words that fit at the size needed may be drawn up to a step smaller.
        let enough = asked.letters * SHRINK_STEP;
        let (mut hard, mut own_size, mut verse) = (false, false, false);
        sp_render::measure_words(fonts, slide, theme, &mut |fonts, words| {
            if !is_read_along(words.object) || !is_too_small(fonts, &words, enough) {
                return false;
            }
            let full = words.look.size * small_letter(fonts, words.look);
            if asked.split_by.is_some() {
                if full < enough {
                    self.in_theme.insert(TooSmall::Bible);
                }
                verse = true;
                return false;
            }
            let own = has_own_size(words.object);
            let grows = matches!(words.look.scaling, Scaling::TextUp | Scaling::TextUpOrDown);
            if full < enough && !own && !grows {
                let second = words.object.role == Some(Role::translation());
                self.in_theme.insert(if second { TooSmall::SecondLanguage } else { TooSmall::Words });
            } else {
                (hard, own_size) = (true, own_size || own);
            }
            false
        });
        if hard {
            self.slides.push(at);
            self.own_size |= own_size;
        }
        // A passage was cut for the last row already. Words of it that are small all the same are
        // a verse no cut helps, and what stands in its way is the template's box.
        if verse
            && !self.in_theme.contains(&TooSmall::Bible)
            && asked.split_by.is_some_and(|by| !by.suits_the_last_row(fonts, slide))
        {
            self.in_theme.insert(TooSmall::Bible);
        }
    }
}

/// Whether an object's words are for the room to read along with.
fn is_read_along(object: &Object) -> bool {
    let reference =
        [Role::reference(), Role::translation_reference()].iter().any(|role| object.role.as_ref() == Some(role));
    let small_print = object.role.is_none() && object.frame.is_some_and(|frame| frame.y >= SMALL_PRINT);
    !object.is_linked_text() && !reference && !small_print
}

/// Whether words of it have a size of their own in place of the theme's.
fn has_own_size(object: &Object) -> bool {
    let ObjectKind::Text { style, spans, .. } = &object.kind else { return false };
    style.size.is_some() || spans.iter().any(|span| span.style.size.is_some())
}

/// Whether most of a box's letters are drawn lower than `enough`.
fn is_too_small(fonts: &mut Fonts, words: &MeasuredWords, enough: f32) -> bool {
    let ObjectKind::Text { text, spans, .. } = &words.object.kind else { return false };
    let shrunk = words.size / words.look.size.max(1.0);
    let letters = |from: usize, long: usize| text.chars().skip(from).take(long).filter(|c| !c.is_whitespace()).count();
    let all = letters(0, usize::MAX);
    let (mut small, mut in_spans) = (0, 0);
    for span in spans {
        let mut look = words.look.clone();
        look.font_family = span.style.font_family.clone().unwrap_or(look.font_family);
        look.weight = span.style.weight.unwrap_or(look.weight);
        look.italic = span.style.italic.unwrap_or(look.italic);
        let count = letters(span.start, span.end.saturating_sub(span.start));
        in_spans += count;
        if span.style.size.unwrap_or(look.size) * shrunk * small_letter(fonts, &look) < enough {
            small += count;
        }
    }
    if words.size * small_letter(fonts, words.look) < enough {
        small += all.saturating_sub(in_spans);
    }
    small * 2 > all
}
