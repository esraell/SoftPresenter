//! Which slides the last row can't read, once a screen has its room's measures: from the size their
//! words really come to on it ([`sp_render::measure_words`]).
//!
//! A box is judged by most of its letters, so one small word costs nothing. References, copyright
//! lines, linked text and small print along the bottom of a slide aren't what a room reads along
//! with, and pictures of words (a PDF's pages) can't be measured: nothing is said of either.

use std::collections::BTreeSet;

use sp_model::{Object, ObjectKind, Role, SLIDE_HEIGHT, Scaling, Slide, Theme};
use sp_render::{Fonts, MeasuredWords, SHRINK_STEP};

use super::{Cure, Deck, DeckUse, TooSmall};
use crate::passage_split::{SplitBy, small_letter};

/// A text box that is drawn below this is small print: a presentation's footer, or where a picture
/// is from.
const SMALL_PRINT: f32 = SLIDE_HEIGHT * 0.9;

/// What the last row asks of a deck's slides.
pub struct Asked<'a> {
    /// The least height of small letters, in slide units.
    letters: f32,
    /// What a Bible passage is split by.
    split_by: Option<&'a SplitBy>,
    /// The boxes the words are in that the room reads along with, by their roles.
    roles: Vec<Role>,
}

impl Asked<'_> {
    /// `None` while no screen has measures, and for what isn't a song, a presentation or a passage
    /// in its usual look.
    pub fn of(deck: &DeckUse) -> Option<Asked<'_>> {
        if deck.screen.is_some() {
            return None;
        }
        match &deck.deck {
            Deck::Song(_) => Some(Asked {
                letters: deck.last_row?,
                split_by: None,
                roles: vec![Role::primary(), Role::translation()],
            }),
            Deck::Passage(passage) => {
                let by = passage.splitting_by.as_ref()?;
                // A translation's verses may be in any box of the template, as those of a third Bible are.
                let roles = passage.rows.iter().filter_map(|(_, verse, _)| verse.clone()).collect();
                Some(Asked { letters: by.letters?, split_by: Some(by), roles })
            }
            Deck::Prop(_) | Deck::Message { .. } => None,
        }
    }

    /// Whether a box's words are for the room to read along with: a song's in either language, a
    /// passage's in each translation, and those of a text box that isn't along the bottom. Words a
    /// theme has another box for (a reference, a copyright line, an author) aren't, wherever it is.
    fn is_read_along(&self, words: &MeasuredWords) -> bool {
        if words.object.is_linked_text() {
            return false;
        }
        match &words.object.role {
            Some(role) => self.roles.contains(role),
            None => words.rect.y < SMALL_PRINT,
        }
    }
}

/// What was found of a deck.
#[derive(Default)]
pub struct Hard {
    /// The slides that are hard to read, for what is on them.
    pub slides: Vec<usize>,
    /// What helps them.
    pub cure: Option<Cure>,
    /// What the theme itself has too small.
    pub in_theme: BTreeSet<TooSmall>,
}

impl Hard {
    /// Measures the slide at `at` as it is drawn.
    pub fn look_at(&mut self, fonts: &mut Fonts, asked: &Asked, slide: &Slide, theme: &Theme, at: usize) {
        // Words that fit at the size needed may be drawn up to a step smaller.
        let enough = asked.letters * SHRINK_STEP;
        let (mut hard, mut verse) = (false, false);
        sp_render::measure_words(fonts, slide, theme, &mut |fonts, words| {
            if !asked.is_read_along(&words) {
                return false;
            }
            let Some(height) = letters_height(fonts, &words) else { return false };
            // At the size they have before they are made to fit.
            let full = height * words.look.size / words.size.max(1.0);
            let too_small_in_full = full < asked.letters && height < asked.letters;
            if asked.split_by.is_some() {
                if too_small_in_full {
                    self.in_theme.insert(TooSmall::Bible);
                }
                verse |= height < enough;
                return false;
            }
            let own = has_own_size(words.object);
            let grows = matches!(words.look.scaling, Scaling::TextUp | Scaling::TextUpOrDown);
            if too_small_in_full && !own && !grows {
                let second = words.object.role == Some(Role::translation());
                self.in_theme.insert(if second { TooSmall::SecondLanguage } else { TooSmall::Words });
            } else if height < enough {
                hard = true;
                // Whether there is room for them at the size needed, a long line on more than one row.
                let room = sp_render::words_fit_at(fonts, &words, words.size * asked.letters / height);
                let cure = match (own && too_small_in_full, room) {
                    (true, true) => Cure::LargerWords,
                    (true, false) => Cure::Any,
                    (false, true) => Cure::ShorterLines,
                    (false, false) if has_one_line(words.object) => Cure::FewerWords,
                    (false, false) => Cure::FewerLines,
                };
                self.cure = Some(self.cure.map_or(cure, |found| found.with(cure)));
            }
            false
        });
        if hard {
            self.slides.push(at);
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

/// Whether the words' size isn't the theme's to give: they have their own, or are in a text box
/// that is no box of the theme's.
fn has_own_size(object: &Object) -> bool {
    let ObjectKind::Text { style, spans, .. } = &object.kind else { return false };
    object.role.is_none() || style.size.is_some() || spans.iter().any(|span| span.style.size.is_some())
}

/// Whether the words are written as one line, however many rows it takes.
fn has_one_line(object: &Object) -> bool {
    let ObjectKind::Text { text, .. } = &object.kind else { return false };
    text.lines().filter(|line| !line.trim().is_empty()).count() < 2
}

/// How high the small letters are that more than half of a box's letters are no higher than, as they
/// are drawn. `None` with no letters.
fn letters_height(fonts: &mut Fonts, words: &MeasuredWords) -> Option<f32> {
    let ObjectKind::Text { text, spans, .. } = &words.object.kind else { return None };
    let shrunk = words.size / words.look.size.max(1.0);
    let letters = |from: usize, long: usize| text.chars().skip(from).take(long).filter(|c| !c.is_whitespace()).count();
    let all = letters(0, usize::MAX);
    let mut heights = Vec::with_capacity(spans.len() + 1);
    let mut in_spans = 0;
    for span in spans {
        let mut look = words.look.clone();
        look.font_family = span.style.font_family.clone().unwrap_or(look.font_family);
        look.weight = span.style.weight.unwrap_or(look.weight);
        look.italic = span.style.italic.unwrap_or(look.italic);
        let count = letters(span.start, span.end.saturating_sub(span.start));
        in_spans += count;
        heights.push((span.style.size.unwrap_or(look.size) * shrunk * small_letter(fonts, &look), count));
    }
    heights.push((words.size * small_letter(fonts, words.look), all.saturating_sub(in_spans)));
    heights.sort_by(|one, other| one.0.total_cmp(&other.0));
    let mut so_far = 0;
    heights.into_iter().find_map(|(height, count)| {
        so_far += count;
        (so_far * 2 > all).then_some(height)
    })
}
