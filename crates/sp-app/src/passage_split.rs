//! Splits a Bible passage into slides its words fit on, as they are drawn there.
//!
//! Whether words fit is said by [`sp_render::words_overflow`], the one rule, asked with the main
//! theme's Bible template and with the words no smaller than the last row can read them, or where
//! no screen's room has been measured, than [`READABLE`] of their size there ([`SplitBy`]).
//! Verses are kept whole while they fit; a verse that doesn't fit alone is cut at the end of a
//! sentence, else at a comma or the like, else between two words, and into as many parts in every
//! translation, so they stay side by side. Where the last row asks for words too large for any cut
//! to help, a verse is cut for the largest that one does ([`cut_lower`]).
//!
//! Setting words takes too long for the window's thread, so a thread of its own measures, with
//! fonts of its own, and what it found is kept until what they are split by changes. Opening a passage
//! waits for it a moment ([`Splits::opening`]); a passage it is late for is made as if it all
//! fitted, and split when the answer has come (`BiblePage::split_again`).

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use sp_model::{BoxStyle, Scaling, Slide, Theme};
use sp_render::Fonts;

use crate::bible::Making;
use crate::repaints::WakeLoop;

/// The smallest a passage's words are made to fit their box before it is split, as a share of
/// the size the template gives them, while nothing says how large the last row needs them.
pub const READABLE: f32 = 0.7;

/// How high SoftPresenter Sans' small letters are, as a share of the size: taken for a font whose
/// own can't be measured.
const SMALL_LETTER: f32 = 0.432;

/// How many steps lead from the size the last row needs down to [`READABLE`].
const STEPS: u8 = 8;

/// The most slides one verse is cut into.
const MOST_PARTS: usize = 12;

/// How long opening a passage waits for its split.
const PATIENCE: Duration = Duration::from_millis(80);

/// How long a command that names a slide by its number waits: counted in slides made without the
/// split, the number would mean another verse.
const PATIENCE_COUNTED: Duration = Duration::from_millis(500);

/// How long the Bible template has to stay as it is before passages are split by it: dragging one
/// of its boxes changes it many times a second.
const REST: Duration = Duration::from_millis(300);

/// How many splits are kept at once.
const KEPT: usize = 256;

/// Verses that share a group of slides: usually one slide, or several when they are one verse cut
/// into parts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// Its verses, by their places among the passage's.
    pub verses: Range<usize>,
    /// Where each translation's words are cut (byte places in them), a row to a translation, as
    /// many in each.
    pub cuts: Vec<Vec<usize>>,
}

impl Piece {
    pub fn whole(verses: Range<usize>) -> Piece {
        Piece { verses, cuts: Vec::new() }
    }

    /// How many slides it makes.
    pub fn slides(&self) -> usize {
        self.cuts.first().map_or(1, |cuts| cuts.len() + 1)
    }
}

/// Splits a run of verses into pieces that fit. `fits` says whether a piece's slide does, asked
/// with a piece of one slide or, for a verse cut into parts, one part of it at a time, and at
/// which of the `floors` (how small words may get, the largest first). `words` are a verse's
/// words in each translation.
pub fn split(
    verses: Range<usize>,
    words: &dyn Fn(usize) -> Vec<String>,
    floors: usize,
    fits: &mut dyn FnMut(&Piece, usize, usize) -> bool,
) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut from = verses.start;
    while from < verses.end {
        let mut piece = Piece::whole(from..from + 1);
        if fits(&piece, 0, 0) {
            while piece.verses.end < verses.end {
                let longer = Piece::whole(from..piece.verses.end + 1);
                if !fits(&longer, 0, 0) {
                    break;
                }
                piece = longer;
            }
        } else {
            let words = words(from);
            let cuts = cut_verse(from, &words, &mut |piece, part| fits(piece, part, 0));
            piece.cuts = cuts.or_else(|| cut_lower(from, &words, floors, fits)).unwrap_or_default();
        }
        from = piece.verses.end;
        pieces.push(piece);
    }
    pieces
}

/// Where a verse no cut helps at the first floor is cut, at the largest of the others it fits at
/// (no cuts where it fits whole). `None` when it fits at none.
fn cut_lower(
    verse: usize,
    words: &[String],
    floors: usize,
    fits: &mut dyn FnMut(&Piece, usize, usize) -> bool,
) -> Option<Vec<Vec<usize>>> {
    let mut at = |floor: usize| {
        if fits(&Piece::whole(verse..verse + 1), 0, floor) {
            return Some(Vec::new());
        }
        cut_verse(verse, words, &mut |piece, part| fits(piece, part, floor))
    };
    let mut lowest = floors.checked_sub(1).filter(|last| *last > 0)?;
    let mut found = at(lowest)?;
    // What fits at one fits at those below it: halved, as each floor is many slides to measure.
    let mut too_large = 0;
    while lowest - too_large > 1 {
        let middle = usize::midpoint(lowest, too_large);
        match at(middle) {
            Some(cuts) => (lowest, found) = (middle, cuts),
            None => too_large = middle,
        }
    }
    Some(found)
}

/// Where a verse too long for a slide is cut: the fewest parts that all fit, at the best places
/// that many can be cut at. `None` when no cut makes it fit: it stays whole.
fn cut_verse(verse: usize, words: &[String], fits: &mut dyn FnMut(&Piece, usize) -> bool) -> Option<Vec<Vec<usize>>> {
    let breaks: Vec<Vec<(usize, Break)>> = words.iter().map(|words| breaks(words)).collect();
    for parts in 2..=MOST_PARTS {
        let mut tried: Option<Vec<Vec<usize>>> = None;
        for least in [Break::Sentence, Break::Clause, Break::Word] {
            let cuts: Vec<Option<Vec<usize>>> =
                (words.iter().zip(&breaks)).map(|(words, breaks)| cut_evenly(words, breaks, parts, least)).collect();
            // Too few words for so many parts are too few for more, in every translation.
            if cuts.iter().all(Option::is_none) {
                return None;
            }
            // A translation with too few (a verse it joins to the one before) says them all on the
            // first part.
            let cuts: Vec<Vec<usize>> = (cuts.into_iter().zip(words))
                .map(|(cuts, words)| cuts.unwrap_or_else(|| vec![words.len(); parts - 1]))
                .collect();
            if tried.as_ref() == Some(&cuts) {
                continue;
            }
            let piece = Piece { verses: verse..verse + 1, cuts };
            if (0..parts).all(|part| fits(&piece, part)) {
                return Some(piece.cuts);
            }
            tried = Some(piece.cuts);
        }
    }
    None
}

/// How good a place to cut words at is, the best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Break {
    Sentence,
    Clause,
    Word,
}

/// Every place words can be cut at, where the next word begins: never inside a word, nor after a
/// verse's number, nor before a dash.
fn breaks(words: &str) -> Vec<(usize, Break)> {
    let mut found = Vec::new();
    // What the words before end with, any closing quotes and brackets passed over, and whether a
    // space came since.
    let (mut before, mut last, mut space) = (None::<char>, None::<char>, false);
    for (at, c) in words.char_indices() {
        // A no-break space, and the thin one after a verse's number, hold what they join.
        if c.is_whitespace() && !matches!(c, '\u{a0}' | '\u{202f}' | '\u{2009}') {
            space = true;
            continue;
        }
        let dash = matches!(c, '—' | '–');
        // A comma or a full stop isn't put at the start of a part.
        let unspaced = last.is_some_and(|last| written_unspaced(last) && written_unspaced(c))
            && !closes(c)
            && after(c) == Break::Word;
        if let Some(before) = before
            && !dash
            && (space || unspaced)
        {
            found.push((at, after(before)));
        }
        space = false;
        last = Some(c);
        if !closes(c) || before.is_none() {
            before = Some(c);
        }
    }
    found
}

/// What a place after this character is.
fn after(c: char) -> Break {
    match c {
        '.' | '!' | '?' | '…' | '。' | '！' | '？' => Break::Sentence,
        ',' | ';' | ':' | '—' | '–' | '、' | '，' | '；' | '：' => Break::Clause,
        _ => Break::Word,
    }
}

/// Closing quotes and brackets, which belong to the words before them.
fn closes(c: char) -> bool {
    matches!(c, '"' | '\'' | '”' | '’' | '»' | ')' | ']' | '」' | '』' | '）' | '》')
}

/// Letters written with no spaces between words (Chinese and Japanese), which lines too are
/// broken between.
fn written_unspaced(c: char) -> bool {
    matches!(c, '\u{3001}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff01}'..='\u{ff1f}')
}

/// Cuts words into so many parts of about the same length, at places no worse than `least`, or
/// the next worse when there are too few of them. `None` with too few places of any kind, as in a
/// translation without the verse.
fn cut_evenly(words: &str, breaks: &[(usize, Break)], parts: usize, least: Break) -> Option<Vec<usize>> {
    let places = [Break::Sentence, Break::Clause, Break::Word]
        .into_iter()
        .filter(|kind| *kind >= least)
        .map(|kind| breaks.iter().filter(|(_, is)| *is <= kind).map(|(at, _)| *at).collect::<Vec<usize>>())
        .find(|places| places.len() >= parts - 1)?;
    let mut cuts = Vec::with_capacity(parts - 1);
    let mut from = 0;
    for part in 1..parts {
        // One is left for each cut still to come.
        let open = &places[from..places.len() - (parts - 1 - part)];
        let aim = words.len() * part / parts;
        let (nearest, at) = open.iter().enumerate().min_by_key(|(_, at)| at.abs_diff(aim))?;
        cuts.push(*at);
        from += nearest + 1;
    }
    Some(cuts)
}

/// The words of one part of a piece: `words` cut at `cuts`.
pub fn part_of<'a>(words: &'a str, cuts: &[usize], part: usize) -> &'a str {
    let from = part.checked_sub(1).and_then(|before| cuts.get(before)).copied().unwrap_or(0);
    let to = cuts.get(part).copied().unwrap_or(words.len());
    words.get(from..to).unwrap_or(words).trim()
}

/// What passages are split by.
#[derive(Clone)]
pub struct SplitBy {
    /// The theme Bible slides are drawn with.
    pub theme: Arc<Theme>,
    /// How high small letters must be for the last row to read them, in slide units
    /// (`screens::letters_needed`).
    pub letters: Option<f32>,
}

impl SplitBy {
    /// Whether a slide made with this has its words as large as the last row needs them. One that
    /// hasn't holds a verse no cut helps, for the box is too low or too narrow for such words.
    ///
    /// Known gap: a passage is split by the theme's usual Bible template, and only that one's boxes
    /// are measured. A slide shown in a version of the theme, whose box may be lower, is taken to suit.
    pub fn suits_the_last_row(&self, fonts: &mut Fonts, slide: &Slide) -> bool {
        self.floors(fonts).first().is_none_or(|largest| !sp_render::words_overflow(fonts, slide, largest))
    }

    /// Whether passages are split alike by both: the Bible templates are the same, and the last
    /// row's letters.
    fn is_alike(&self, other: &SplitBy) -> bool {
        self.letters == other.letters && splits_alike(&self.theme, &other.theme)
    }

    /// The themes a split measures with, one for each floor: the first with the Bible template's
    /// words as large as the last row needs them, and where that is above [`READABLE`], others in
    /// steps down to it.
    fn floors(&self, fonts: &mut Fonts) -> Vec<Theme> {
        let usual = |style: &BoxStyle| within(style, style.size.max(1.0) * READABLE);
        let Some(letters) = self.letters else { return vec![measured(&self.theme, &mut |_, style| usual(style))] };
        // With none marked for Bible slides, each is drawn with the one that suits what is on it.
        let bible = self.theme.templates.iter().position(|template| template.bible);
        let mut floors: Vec<Theme> = (0..=STEPS)
            .map(|step| {
                let down = f32::from(step) / f32::from(STEPS);
                measured(&self.theme, &mut |template, style| {
                    let usual = usual(style);
                    if bible.is_some_and(|bible| bible != template) {
                        return usual;
                    }
                    let needed = within(style, letters / small_letter(fonts, style));
                    if needed > usual { needed * (1.0 - down) + usual * down } else { needed }
                })
            })
            .collect();
        floors.dedup();
        floors
    }
}

/// How high the small letters of a box's font are, as a share of the size.
pub fn small_letter(fonts: &mut Fonts, style: &BoxStyle) -> f32 {
    static SAID: std::sync::Once = std::sync::Once::new();
    sp_render::small_letter(fonts, style).unwrap_or_else(|| {
        SAID.call_once(|| {
            let font = &style.font_family;
            let line = format!("The small letters of {font} can't be measured: taken to be as SoftPresenter Sans' are");
            crate::applog::event("bible", &line);
        });
        SMALL_LETTER
    })
}

/// A size kept between the smallest and the full size the template gives a box.
fn within(style: &BoxStyle, size: f32) -> f32 {
    size.max(style.min_size).min(style.size.max(1.0))
}

/// The theme as a split measures with it: words that shrink to fit are set once, at the smallest
/// size they may come to, so `words_overflow` says whether they fit at that size or a larger one.
/// `least` says that size for a box of the template at a place, kept [`within`] what the template
/// gives it. Words that keep their size, or scroll, are as they are.
fn measured(theme: &Theme, least: &mut dyn FnMut(usize, &BoxStyle) -> f32) -> Theme {
    let mut theme = theme.clone();
    for (at, template) in theme.templates.iter_mut().enumerate() {
        for style in &mut template.boxes {
            if matches!(style.scaling, Scaling::TextDown | Scaling::TextUpOrDown) {
                let least = within(style, least(at, style));
                let share = least / style.size.max(1.0);
                style.size = least;
                style.min_size = least;
                style.letter_spacing *= share;
                style.paragraph_spacing *= share;
                style.scaling = Scaling::None;
            }
        }
    }
    theme
}

/// How [`Piece`]s of a passage are found, with the themes of [`SplitBy::floors`].
fn split_making(making: &Making, floors: &[Theme], fonts: &mut Fonts) -> Vec<Piece> {
    making.split(floors.len(), &mut |slide: &Slide, floor: usize| {
        !sp_render::words_overflow(fonts, slide, &floors[floor])
    })
}

/// The thread's answer, or the question: which passage, made how.
type Key = String;

struct Job {
    key: Key,
    look: u64,
    making: Making,
    by: SplitBy,
}

struct Answer {
    key: Key,
    look: u64,
    pieces: Vec<Piece>,
    /// Whether they are other slides than those of a passage that all fits.
    splits: bool,
    /// How long it took to measure.
    took: Duration,
}

/// The thread that measures, and the two ends of what goes to and fro.
struct Measurer {
    jobs: Sender<Job>,
    answers: Receiver<Answer>,
    /// The look now: jobs of an older one are passed over.
    look: Arc<AtomicU64>,
}

impl Measurer {
    fn start(wake: WakeLoop) -> Option<Measurer> {
        let (jobs, asked) = channel::<Job>();
        let (answer, answers) = channel();
        let look = Arc::new(AtomicU64::new(0));
        let now = look.clone();
        let started = std::thread::Builder::new().name("passages".to_owned()).spawn(move || {
            // Finding the computer's fonts takes a moment: done before the first passage asks.
            let mut fonts = Fonts::new();
            let mut floors: Option<(u64, Vec<Theme>)> = None;
            for job in asked {
                if now.load(Ordering::Relaxed) != job.look {
                    continue;
                }
                let began = Instant::now();
                if floors.as_ref().is_none_or(|(look, _)| *look != job.look) {
                    floors = Some((job.look, job.by.floors(&mut fonts)));
                }
                let Some((_, ready)) = &floors else { continue };
                let pieces = split_making(&job.making, ready, &mut fonts);
                let splits = pieces != job.making.unsplit();
                let found = Answer { key: job.key, look: job.look, pieces, splits, took: began.elapsed() };
                if answer.send(found).is_err() {
                    break;
                }
                wake.wake();
            }
        });
        match started {
            Ok(_) => Some(Measurer { jobs, answers, look }),
            Err(error) => {
                crate::applog::problem("bible", &format!("Long passages aren't split: {error}"));
                None
            }
        }
    }
}

/// The splits found for what passages are split by at the moment, and the thread that finds them.
/// With no theme given yet, nothing is split.
#[derive(Default)]
pub struct Splits {
    by: Option<SplitBy>,
    /// What is to take its place once it has rested, and when it last changed.
    changing: Option<(SplitBy, Instant)>,
    /// Counts the changes of it.
    look: u64,
    /// Counts the answers that split a passage and came too late for whoever asked.
    late: u64,
    /// Counts those that came too late only for pictures in the window (`for_pictures`).
    pictured: u64,
    known: HashMap<Key, Arc<Vec<Piece>>>,
    asked: HashSet<Key>,
    /// Of those asked for, the ones only pictures in the window wait for.
    only_pictures: HashSet<Key>,
    measurer: Option<Measurer>,
    wake: WakeLoop,
    #[cfg(test)]
    pub held_back: bool,
}

impl std::fmt::Debug for Splits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Splits").field("look", &self.look).field("late", &self.late).finish_non_exhaustive()
    }
}

/// How a split is waited for.
#[derive(Clone, Copy)]
enum Wait {
    Moment(Duration),
    /// Not at all, for a picture in the window.
    Picture,
}

/// Where a passage's split comes from.
enum Source<'a> {
    /// Nothing is split.
    Nowhere,
    /// The thread that measures, waited for so long.
    Thread(&'a mut Splits, Wait),
    /// Measured here and now, on a thread that isn't the window's, while `go_on` says so.
    Here { fonts: &'a mut Fonts, floors: Vec<Theme>, go_on: Option<&'a mut dyn FnMut() -> bool> },
}

/// Asks for a passage's split, waiting as long as whoever asks may.
pub struct Asking<'a> {
    from: Source<'a>,
    /// A split asked for wasn't there in time, so the passage was made as if it all fitted.
    pub missed: bool,
}

impl<'a> Asking<'a> {
    /// Splits nothing.
    pub fn nothing() -> Asking<'a> {
        Asking { from: Source::Nowhere, missed: false }
    }

    /// Measures with these fonts, for a thread that has its own: not for the window's.
    #[cfg(test)]
    pub fn measuring(fonts: &'a mut Fonts, theme: &Theme) -> Asking<'a> {
        let by = SplitBy { theme: Arc::new(theme.clone()), letters: None };
        let floors = by.floors(fonts);
        Asking { from: Source::Here { fonts, floors, go_on: None }, missed: false }
    }

    /// Measures with these fonts, for a thread that has its own: not for the window's. `go_on` is
    /// asked before each slide is measured; once it says no, the rest is taken to fit, so that it
    /// ends at once, and what is made then isn't to be used.
    pub fn measuring_while(fonts: &'a mut Fonts, by: &SplitBy, go_on: &'a mut dyn FnMut() -> bool) -> Asking<'a> {
        let floors = by.floors(fonts);
        Asking { from: Source::Here { fonts, floors, go_on: Some(go_on) }, missed: false }
    }

    pub fn pieces(&mut self, making: &Making) -> Option<Arc<Vec<Piece>>> {
        let found = match &mut self.from {
            Source::Nowhere => return None,
            Source::Thread(splits, _) if splits.by.is_none() => return None,
            Source::Thread(splits, wait) => match splits.pieces(making, *wait) {
                // With nobody to measure nothing is split, and there is nothing to wait for.
                None if splits.measurer.is_none() => return None,
                found => found,
            },
            Source::Here { fonts, floors, go_on } => {
                Some(Arc::new(making.split(floors.len(), &mut |slide: &Slide, floor: usize| {
                    go_on.as_mut().is_some_and(|go_on| !go_on())
                        || !sp_render::words_overflow(fonts, slide, &floors[floor])
                })))
            }
        };
        self.missed |= found.is_none();
        found
    }
}

impl Splits {
    /// As the app starts, with the theme Bible slides are drawn with. `window` is drawn again
    /// when an answer has come.
    pub fn starting(theme: &Arc<Theme>, window: &egui::Context) -> Splits {
        let mut splits = Splits { wake: crate::repaints::waker(window), ..Splits::default() };
        splits.set_theme(theme);
        splits
    }

    /// Bible slides are drawn with this theme now. Passages are split by it once it has rested
    /// ([`Self::rested`]).
    pub fn theme_changed(&mut self, theme: &Arc<Theme>, now: Instant) {
        let letters = self.latest().and_then(|by| by.letters);
        self.change(SplitBy { theme: theme.clone(), letters }, now);
    }

    /// The last row needs small letters this high now ([`SplitBy::letters`]): as with a theme,
    /// once that has rested.
    pub fn letters_changed(&mut self, letters: Option<f32>, now: Instant) {
        if let Some(theme) = self.latest().map(|by| by.theme.clone()) {
            self.change(SplitBy { theme, letters }, now);
        }
    }

    /// The same at once.
    pub fn set_letters(&mut self, letters: Option<f32>) {
        self.letters_changed(letters, Instant::now());
        self.take_change();
    }

    /// What passages are split by, or are to be once it has rested.
    fn latest(&self) -> Option<&SplitBy> {
        self.changing.as_ref().map(|(to, _)| to).or(self.by.as_ref())
    }

    fn change(&mut self, by: SplitBy, now: Instant) {
        if self.by.as_ref().is_some_and(|had| had.is_alike(&by)) {
            self.changing = None;
        } else if !self.changing.as_ref().is_some_and(|(to, _)| to.is_alike(&by)) {
            self.changing = Some((by, now));
        }
    }

    fn take_change(&mut self) {
        if let Some((by, _)) = self.changing.take() {
            self.set(by);
        }
    }

    /// Splits by what was changed to, if it has rested; else when that will be.
    pub fn rested(&mut self, now: Instant) -> Option<Instant> {
        let due = self.changing.as_ref().map(|(_, since)| *since + REST)?;
        if due > now {
            return Some(due);
        }
        self.take_change();
        None
    }

    /// The theme passages are split by from now on.
    pub fn set_theme(&mut self, theme: &Arc<Theme>) {
        let letters = self.latest().and_then(|by| by.letters);
        self.set(SplitBy { theme: theme.clone(), letters });
    }

    /// Splits are found again only when what decides them has changed.
    fn set(&mut self, by: SplitBy) {
        if self.by.as_ref().is_some_and(|had| had.is_alike(&by)) {
            return;
        }
        self.by = Some(by);
        self.look += 1;
        self.known.clear();
        self.asked.clear();
        self.only_pictures.clear();
        if self.measurer.is_none() {
            self.measurer = Measurer::start(self.wake.clone());
        }
        if let Some(measurer) = &self.measurer {
            measurer.look.store(self.look, Ordering::Relaxed);
        }
    }

    /// What a thread of its own is to split passages by, to make the slides they come to here:
    /// what was changed to, if it hasn't rested yet. `None` when nothing is split.
    pub fn splitting_by(&self) -> Option<SplitBy> {
        self.measurer.as_ref()?;
        self.latest().cloned()
    }

    /// The theme passages are split by, once there is one.
    #[cfg(test)]
    pub fn theme(&self) -> Option<Arc<Theme>> {
        self.by.as_ref().map(|by| by.theme.clone())
    }

    /// For opening a passage: its split is waited for a moment.
    pub fn opening(&mut self) -> Asking<'_> {
        Asking { from: Source::Thread(self, Wait::Moment(PATIENCE)), missed: false }
    }

    /// For a slide asked for by its number.
    pub fn counted(&mut self) -> Asking<'_> {
        Asking { from: Source::Thread(self, Wait::Moment(PATIENCE_COUNTED)), missed: false }
    }

    /// For the passages in the show's places, made again once a frame: no wait.
    pub fn in_passing(&mut self) -> Asking<'_> {
        Asking { from: Source::Thread(self, Wait::Moment(Duration::ZERO)), missed: false }
    }

    /// For pictures in the window (a playlist's passages, the verses a search found): no wait, and
    /// their coming late is nothing to a page or `sp` (`state`), only to `state_for_pictures`.
    pub fn for_pictures(&mut self) -> Asking<'_> {
        Asking { from: Source::Thread(self, Wait::Picture), missed: false }
    }

    /// What the splits known are of, to notice when a passage made before would be made another
    /// way now: the look, and how many answers that split one came late for somebody who counts
    /// slides.
    pub fn state(&self) -> (u64, u64) {
        (self.look, self.late)
    }

    /// The same for what the window draws, which also waits for what only it asked for.
    pub fn state_for_pictures(&self) -> (u64, u64) {
        (self.look, self.late + self.pictured)
    }

    /// Goes up when what passages are split by changes, to know what was made before.
    pub fn look(&self) -> u64 {
        self.look
    }

    /// Takes in the answers that have come: as a drawing begins (`HomeState::take_answers`), and
    /// before the passages in the show's places are split again.
    pub fn take_in(&mut self) {
        #[cfg(test)]
        if self.held_back {
            return;
        }
        while let Some(measurer) = &self.measurer {
            match measurer.answers.try_recv() {
                Ok(answer) => {
                    if let Some((key, splits)) = self.keep(answer) {
                        self.came_late(&key, splits);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => self.measurer_gone(),
            }
        }
    }

    /// Counts an answer that came late. One that splits nothing changes no slide: whoever went on
    /// without it has the slides it would have made.
    fn came_late(&mut self, key: &Key, splits: bool) {
        let pictured = self.only_pictures.remove(key);
        match (splits, pictured) {
            (false, _) => {}
            (true, true) => self.pictured += 1,
            (true, false) => self.late += 1,
        }
    }

    /// The thread that measures has ended, which only a fault in it does. What it found is kept;
    /// other passages aren't split until another template has a new one started.
    fn measurer_gone(&mut self) {
        crate::applog::problem("bible", "Long passages aren't split any more: the thread that measures them ended");
        self.measurer = None;
        self.asked.clear();
        self.only_pictures.clear();
    }

    /// Keeps an answer, if it is of the look of the moment, and says which it is and whether it
    /// splits the passage.
    fn keep(&mut self, answer: Answer) -> Option<(Key, bool)> {
        if answer.look != self.look {
            return None;
        }
        if answer.took > PATIENCE {
            let took = answer.took.as_millis();
            crate::applog::event("bible", &format!("Splitting a long passage took {took} ms"));
        }
        self.asked.remove(&answer.key);
        if self.known.len() >= KEPT {
            self.known.clear();
        }
        self.known.insert(answer.key.clone(), Arc::new(answer.pieces));
        Some((answer.key, answer.splits))
    }

    fn pieces(&mut self, making: &Making, wait: Wait) -> Option<Arc<Vec<Piece>>> {
        let by = self.by.clone()?;
        let key = making.key();
        if let Some(known) = self.known.get(&key) {
            return Some(known.clone());
        }
        let measurer = self.measurer.as_ref()?;
        // Asked for before, by somebody who went on without it.
        let again = !self.asked.insert(key.clone());
        if !again {
            let job = Job { key: key.clone(), look: self.look, making: making.clone(), by };
            if measurer.jobs.send(job).is_err() {
                self.measurer_gone();
                return None;
            }
        }
        let wait = match wait {
            Wait::Picture => {
                if !again {
                    self.only_pictures.insert(key);
                }
                return None;
            }
            Wait::Moment(wait) => wait,
        };
        #[cfg(test)]
        if self.held_back {
            self.only_pictures.remove(&key);
            return None;
        }
        let until = Instant::now() + wait;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            let answer = match self.measurer.as_ref()?.answers.recv_timeout(left) {
                Ok(answer) => answer,
                Err(RecvTimeoutError::Timeout) => {
                    // More than a picture goes without it now.
                    self.only_pictures.remove(&key);
                    return None;
                }
                Err(RecvTimeoutError::Disconnected) => {
                    self.measurer_gone();
                    return None;
                }
            };
            let Some((found, splits)) = self.keep(answer) else { continue };
            // Late for another who had given up waiting, or for one who asked for this before.
            if found != key || again {
                self.came_late(&found, splits);
            }
            if found == key {
                return self.known.get(&key).cloned();
            }
        }
    }
}

/// Whether passages are split alike by both themes: their Bible templates are the same.
fn splits_alike(one: &Arc<Theme>, other: &Arc<Theme>) -> bool {
    Arc::ptr_eq(one, other)
        || one.templates.get(one.bible_template_index()) == other.templates.get(other.bible_template_index())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bible::{BibleOptions, ReferenceStyle, RowChoice, Shelf, build_passage};
    use crate::home::{BiblePage, HomeState, SlidesOf};
    use sp_engine::{Command, Show, SlideRef};
    use sp_model::{BIBLE_TEMPLATE, Presentation, Role};

    /// Splits verses whose slides hold at most so many characters of each translation.
    fn split_at(verses: &[&[&str]], most: usize) -> Vec<Vec<Vec<String>>> {
        split_at_floors(verses, &[most])
    }

    /// The same with so many at each floor.
    fn split_at_floors(verses: &[&[&str]], most: &[usize]) -> Vec<Vec<Vec<String>>> {
        let words = |verse: usize| verses[verse].iter().map(|words| (*words).to_owned()).collect::<Vec<_>>();
        let shown = |piece: &Piece, part: usize| -> Vec<String> {
            let count = verses[0].len();
            (0..count)
                .map(|row| {
                    let whole =
                        verses[piece.verses.clone()].iter().map(|verse| verse[row]).collect::<Vec<_>>().join(" ");
                    let cuts = piece.cuts.get(row).map_or(&[][..], Vec::as_slice);
                    part_of(&whole, cuts, part).to_owned()
                })
                .collect()
        };
        let mut fits = |piece: &Piece, part: usize, floor: usize| {
            shown(piece, part).iter().all(|words| words.chars().count() <= most[floor])
        };
        let pieces = split(0..verses.len(), &words, most.len(), &mut fits);
        pieces.iter().map(|piece| (0..piece.slides()).map(|part| shown(piece, part)).collect()).collect()
    }

    #[test]
    fn whole_verses_share_a_slide_while_they_fit() {
        let verses: &[&[&str]] = &[&["One two."], &["Three four."], &["Five six seven."]];
        let words = |pieces: Vec<Vec<Vec<String>>>| -> Vec<String> {
            pieces.into_iter().flatten().map(|rows| rows.join("|")).collect()
        };
        assert_eq!(words(split_at(verses, 100)), ["One two. Three four. Five six seven."]);
        assert_eq!(words(split_at(verses, 20)), ["One two. Three four.", "Five six seven."]);
        assert_eq!(words(split_at(verses, 15)), ["One two.", "Three four.", "Five six seven."]);
    }

    #[test]
    fn a_verse_too_long_is_cut_at_a_sentence_else_a_comma_else_between_words() {
        let one = |words: &str, most| -> Vec<String> {
            split_at(&[&[words]], most).into_iter().flatten().map(|rows| rows.join("|")).collect()
        };
        assert_eq!(
            one("He said, \u{201c}Come in.\u{201d} They came, and sat down.", 26),
            ["He said, \u{201c}Come in.\u{201d}", "They came, and sat down."],
            "after the closing quote, not at the comma nearer the middle"
        );
        assert_eq!(one("Abide in me, and I in you as the branch", 28), ["Abide in me,", "and I in you as the branch"]);
        assert_eq!(one("a branch cannot bear fruit", 17), ["a branch cannot", "bear fruit"]);
        // A dash stays with the words before it, and a verse's number with those after it.
        assert_eq!(one("the Word \u{2014} was God", 11), ["the Word \u{2014}", "was God"]);
        assert_eq!(one("\u{b9}\u{2076}\u{2009}For God", 6), ["\u{b9}\u{2076}\u{2009}For", "God"]);
        // Written with no spaces between words: at its own full stop, else between two letters.
        assert_eq!(one("太初有道。道與神同在", 6), ["太初有道。", "道與神同在"]);
    }

    #[test]
    fn a_word_is_never_cut_and_a_verse_no_cut_helps_stays_whole() {
        let one = |words: &str, most| split_at(&[&[words]], most);
        for most in 9..60 {
            let words = "And the light shineth in darkness; and the darkness comprehended it not. (John)";
            let parts: Vec<String> = one(words, most).into_iter().flatten().flatten().collect();
            assert_eq!(parts.join(" "), words, "{most}: nothing lost, nothing cut");
        }
        // Too small a box for its longest word: one slide, not one for each word.
        assert_eq!(one("In the beginning was", 5).concat().len(), 1);
        assert_eq!(one("Amen", 2).concat().len(), 1);
        assert!(split_at(&[], 5).is_empty());
    }

    #[test]
    fn a_verse_no_cut_helps_is_cut_at_the_largest_lower_floor_one_does() {
        let verse: &[&[&str]] = &[&["In the beginning was the Word"]];
        for most in [[3, 5, 8, 9, 14], [3, 9, 12, 20, 28], [3, 4, 5, 6, 9]] {
            let works = most.into_iter().find(|most| *most >= "beginning".len()).unwrap();
            let slides = split_at_floors(verse, &most).concat();
            assert_eq!(slides, split_at(verse, works).concat(), "{most:?}");
            assert!(slides.len() >= split_at(verse, most[4]).concat().len());
        }
        // It fits whole at a lower one, and at none.
        assert_eq!(split_at_floors(&[&["Amen"]], &[2, 3, 4]).concat(), [["Amen"]]);
        assert_eq!(split_at_floors(verse, &[3, 5, 8]).concat(), [["In the beginning was the Word"]]);
        // The others are still held to the first.
        let verses: &[&[&str]] = &[&["One two."], &["Threescore"], &["Four."], &["Six."]];
        assert_eq!(split_at_floors(verses, &[8, 20]).len(), 4);
    }

    #[test]
    fn translations_are_cut_into_as_many_parts_each() {
        let pieces = split_at(&[&["Short words here", "Ein sehr viel l\u{e4}ngerer Satz, der nicht passt"]], 24);
        let [verse] = pieces.as_slice() else { panic!("one verse: {pieces:?}") };
        assert_eq!(verse.len(), 2);
        assert!(verse.iter().all(|rows| rows.iter().all(|words| !words.is_empty())), "{verse:?}");
        // A translation without the verse holds nothing up.
        let pieces = split_at(&[&["One two three four", ""]], 10);
        assert_eq!(pieces.concat().len(), 2);
    }

    fn rows(ids: &[&str]) -> Vec<RowChoice> {
        let mut shelf = Shelf::shipped();
        let boxes = [Role::primary(), Role::translation()];
        let references = [Role::reference(), Role::translation_reference()];
        (ids.iter().enumerate())
            .map(|(at, id)| RowChoice {
                bible: shelf.get(shelf.position(id).unwrap()).unwrap(),
                verse: Some(boxes[at].clone()),
                reference: Some(references[at].clone()),
            })
            .collect()
    }

    /// The words of one translation on every slide, in order.
    fn words(deck: &Presentation, role: &Role) -> String {
        deck.slides().filter_map(|(_, slide)| slide.text_for(role)).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn a_long_passages_slides_all_fit_and_lose_no_word_in_either_language() {
        let theme = Theme::builtin();
        let mut fonts = Fonts::bundled_only();
        let rows = rows(&["kjv", "syn"]);
        for one_verse in [true, false] {
            for reference in [ReferenceStyle::VerseReferences, ReferenceStyle::PassageLast] {
                let options = BibleOptions {
                    break_on_new_verse: one_verse,
                    show_verse_numbers: true,
                    reference,
                    ..BibleOptions::default()
                };
                let template = Some(BIBLE_TEMPLATE);
                let whole = build_passage("Esther 8:7-10", &rows, &options, template, &mut Asking::nothing()).unwrap();
                let mut asking = Asking::measuring(&mut fonts, &theme);
                let split = build_passage("Esther 8:7-10", &rows, &options, template, &mut asking).unwrap();
                assert!(split.slide_count() > whole.slide_count(), "verse 9 alone is too long for one slide");
                assert_eq!(split.title, whole.title);
                for role in [Role::primary(), Role::translation()] {
                    assert_eq!(words(&split, &role), words(&whole, &role), "{one_verse} {role:?}");
                }
                for (group, slide) in split.slides() {
                    assert!(!sp_render::words_overflow(&mut fonts, slide, &theme), "{}", group.name);
                    let both = [Role::primary(), Role::translation()].map(|role| slide.text_for(&role).is_some());
                    assert_eq!(both, [true; 2], "{}: side by side", group.name);
                    if reference == ReferenceStyle::VerseReferences {
                        let said = slide.text_for(&Role::reference());
                        assert_eq!(said, Some(group.name.as_str()), "each says its own verses");
                    }
                }
                let names: Vec<&str> = split.groups.iter().map(|group| group.name.as_str()).collect();
                if one_verse {
                    assert_eq!(names, ["Esther 8:7", "Esther 8:8", "Esther 8:9", "Esther 8:10"]);
                }
                assert!(names.contains(&"Esther 8:9"), "a verse too long has its slides to itself: {names:?}");
            }
        }
    }

    /// Told to stop, it measures nothing more, and the passage is made without its split.
    #[test]
    fn measuring_ends_as_soon_as_it_is_told_to() {
        let by = SplitBy { theme: Arc::new(Theme::builtin()), letters: None };
        let (mut fonts, rows) = (Fonts::bundled_only(), rows(&["kjv"]));
        let options = BibleOptions { break_on_new_verse: false, ..BibleOptions::default() };
        let mut slides = |goes_on: usize| {
            let mut asked = 0;
            let mut go_on = || {
                asked += 1;
                asked <= goes_on
            };
            let mut asking = Asking::measuring_while(&mut fonts, &by, &mut go_on);
            let made = build_passage("Psalm 119:1-24", &rows, &options, Some(BIBLE_TEMPLATE), &mut asking).unwrap();
            made.slide_count()
        };
        assert_eq!(slides(0), 1);
        assert!(slides(usize::MAX) > 2);
    }

    /// Slides without words, in groups with these names and so many in each.
    fn deck(parts: &[(&str, usize)]) -> Presentation {
        let group = |(name, count): &(&str, usize)| sp_model::Group {
            id: sp_model::Uuid::new_v4(),
            name: (*name).to_owned(),
            color: sp_model::Rgba::WHITE,
            slides: (0..*count).map(|_| Slide::new(Vec::new())).collect(),
        };
        Presentation { groups: parts.iter().map(group).collect(), ..crate::parse_song_text("", "") }
    }

    /// The Bible page with a show to put its passages in, its Bible slides measured.
    fn page() -> (Show, HomeState) {
        let show = Show::new((0..4).map(|_| Arc::new(deck(&[]))).collect());
        let bible = BiblePage {
            slots: Some([0, 1]),
            command_slots: Some([2, 3]),
            template: Some(BIBLE_TEMPLATE),
            ..BiblePage::default()
        };
        let mut state = HomeState { bible, bible_open: true, ..HomeState::default() };
        state.bible.splits.set_theme(&Arc::new(Theme::builtin()));
        (show, state)
    }

    fn open(show: &mut Show, state: &mut HomeState, reference: &str) -> usize {
        state.bible.lookup = reference.to_owned();
        state.bible.look_up(show.live().map(|at| at.presentation));
        let (slot, passage) = state.bible.pending.take().expect("made");
        let asked = state.bible.asked_slides(slot);
        crate::place_passage(show, &mut state.bible, slot, passage, asked);
        slot
    }

    /// Waits for the splits asked for to come, and puts them in.
    fn arrive(show: &mut Show, state: &mut HomeState) -> bool {
        state.bible.splits.held_back = false;
        let began = Instant::now();
        while began.elapsed() < Duration::from_secs(60) {
            if !crate::split_passages_again(show, state).is_empty() {
                return true;
            }
            if state.bible.splits.asked.is_empty() {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the split never came");
    }

    /// Opens a passage until its split is known, however slow the computer.
    fn open_split(show: &mut Show, state: &mut HomeState, reference: &str) -> usize {
        let slot = open(show, state, reference);
        while !state.bible.splits.asked.is_empty() {
            arrive(show, state);
        }
        slot
    }

    fn live(show: &Show) -> (String, sp_model::Uuid, String) {
        let at = show.live().expect("on screen");
        let (group, slide) = show.presentations()[at.presentation].slide(at.slide).expect("a slide");
        (group.name.clone(), slide.id, slide.text_for(&Role::translation()).unwrap_or_default().to_owned())
    }

    fn slides_of(show: &Show, slot: usize, name: &str) -> usize {
        show.presentations()[slot].groups.iter().find(|group| group.name == name).map_or(0, |group| group.slides.len())
    }

    #[test]
    fn a_split_that_comes_late_moves_nothing_on_a_screen_and_next_goes_on_from_it() {
        for next_between in [false, true] {
            let (mut show, mut state) = page();
            state.bible.splits.held_back = true;
            let slot = open(&mut show, &mut state, "Esther 8:9");
            assert_eq!(
                slides_of(&show, slot, "\u{415}\u{441}\u{444}\u{438}\u{440}\u{44c} 8:9"),
                1,
                "opened as if it fitted"
            );
            let first = state.bible.passage_slides().start;
            show.apply(Command::GoTo(SlideRef { presentation: slot, slide: first }));
            if next_between {
                show.apply(Command::Next);
            }
            let before = live(&show);
            let told = state.bible.splits.state();
            assert!(arrive(&mut show, &mut state), "split once the answer came");
            // What a page or `sp` counted before is told apart from what it would count now
            // (`remote_playlist`, `change_token`).
            assert_ne!(state.bible.splits.state(), told);
            assert_eq!(live(&show), before, "the same slide, the same words");
            let on = if next_between { "8:10" } else { "8:9" };
            assert!(before.0.ends_with(on), "{}", before.0);
            let after = if next_between { "8:11" } else { "8:10" };
            // Verse 9 stays whole while it is on the screen, and is split when it isn't.
            let nine = slides_of(&show, slot, "\u{415}\u{441}\u{444}\u{438}\u{440}\u{44c} 8:9");
            assert_eq!(nine > 1, next_between);
            let held = &state.bible.held[state.bible.showing];
            assert_eq!(held.count, show.presentations()[slot].slide_count());
            show.apply(Command::Next);
            assert!(live(&show).0.ends_with(after), "{} after {}", live(&show).0, before.0);
            if !next_between {
                assert!(arrive_now(&mut show, &mut state), "off the screen, verse 9 is split");
                assert!(slides_of(&show, slot, "\u{415}\u{441}\u{444}\u{438}\u{440}\u{44c} 8:9") > 1);
                assert!(live(&show).0.ends_with("8:10"));
                show.apply(Command::Previous);
                assert!(live(&show).0.ends_with("8:9"), "back into its last part");
            }
        }
    }

    fn arrive_now(show: &mut Show, state: &mut HomeState) -> bool {
        !crate::split_passages_again(show, state).is_empty()
    }

    #[test]
    fn a_pick_stays_on_its_verse_when_the_verses_before_it_are_split() {
        let (mut show, mut state) = page();
        state.bible.splits.held_back = true;
        let slot = open(&mut show, &mut state, "Esther 8:10");
        let at = SlideRef { presentation: slot, slide: state.bible.passage_slides().start };
        state.set_pick(&show, at, true);
        assert!(arrive(&mut show, &mut state));
        let picked = state.pick(&show).expect("still picked");
        assert!(picked.slide > at.slide, "verse 9 takes several slides now");
        let (group, _) = show.presentations()[slot].slide(picked.slide).unwrap();
        assert!(group.name.ends_with("8:10"), "{}", group.name);
        assert_eq!(state.bible.passage_slides().start, picked.slide);
    }

    #[test]
    fn a_whole_passage_on_a_screen_is_split_only_once_it_is_off_it() {
        let (mut show, mut state) = page();
        state.bible.options.break_on_new_verse = false;
        state.bible.splits.held_back = true;
        let slot = open(&mut show, &mut state, "Esther 8:7-10");
        assert_eq!(show.presentations()[slot].slide_count(), 1);
        show.apply(Command::GoTo(SlideRef { presentation: slot, slide: 0 }));
        let before = live(&show);
        assert!(!arrive(&mut show, &mut state), "the slide on the screen stays");
        assert_eq!((live(&show), show.presentations()[slot].slide_count()), (before.clone(), 1));
        // Nor when it was cleared: Show Again brings back the slide it was.
        show.apply(Command::ClearAll);
        assert!(!arrive_now(&mut show, &mut state));
        show.apply(Command::ShowAgain);
        assert_eq!(live(&show), before);
        // Another passage on the screen instead.
        let other = open(&mut show, &mut state, "John 11:35");
        assert_ne!(other, slot);
        show.apply(Command::GoTo(SlideRef { presentation: other, slide: 0 }));
        while !state.bible.splits.asked.is_empty() {
            arrive(&mut show, &mut state);
        }
        arrive_now(&mut show, &mut state);
        assert!(show.presentations()[slot].slide_count() > 1);
    }

    #[test]
    fn words_that_only_shrink_are_split_at_the_smallest_size_they_are_let() {
        let theme = Theme::builtin();
        let mut fonts = Fonts::bundled_only();
        let rows = rows(&["kjv", "syn"]);
        let options = BibleOptions::default();
        let mut slides = |readable: f32| {
            let floors = vec![measured(&theme, &mut |_, style| style.size * readable)];
            let mut asking = Asking { from: Source::Here { fonts: &mut fonts, floors, go_on: None }, missed: false };
            let deck = build_passage("Esther 8:7-10", &rows, &options, Some(BIBLE_TEMPLATE), &mut asking).unwrap();
            deck.slide_count()
        };
        // At their full size, at the share kept to, and only when they would spill.
        let counts = [1.0, READABLE, 0.0].map(&mut slides);
        assert!(counts.is_sorted_by(|a, b| a >= b), "{counts:?}");
        assert!(counts[0] > counts[2], "{counts:?}");
        assert!(counts[2] >= 4, "a slide for each verse at least: {counts:?}");
    }

    /// The letters a 75-inch TV asks for with the last row so many metres away.
    fn tv(distance: f32) -> Option<f32> {
        let picture = sp_model::PictureSize::Diagonal(75.0 * 0.0254);
        let whole = sp_model::Placing::Whole;
        sp_model::LastRow { picture, distance }.letter_height((1920, 1080), whole)
    }

    fn by(letters: Option<f32>) -> SplitBy {
        SplitBy { theme: Arc::new(Theme::builtin()), letters }
    }

    #[test]
    fn with_no_last_row_words_shrink_to_the_share_they_always_did() {
        let mut fonts = Fonts::bundled_only();
        // As it was before a screen could have measures.
        let mut before = Theme::builtin();
        for style in before.templates.iter_mut().flat_map(|template| &mut template.boxes) {
            if matches!(style.scaling, Scaling::TextDown | Scaling::TextUpOrDown) {
                let size = style.size.max(1.0);
                let least = (size * 0.7).max(style.min_size).min(size);
                style.letter_spacing *= least / size;
                style.paragraph_spacing *= least / size;
                (style.size, style.min_size, style.scaling) = (least, least, Scaling::None);
            }
        }
        assert_eq!(by(None).floors(&mut fonts), std::slice::from_ref(&before));
        // And so the slides are the same.
        let rows = rows(&["kjv", "syn"]);
        for one_verse in [true, false] {
            let options = BibleOptions { break_on_new_verse: one_verse, ..BibleOptions::default() };
            let mut slides = |floors: Vec<Theme>| -> Vec<(String, Vec<Option<String>>)> {
                let from = Source::Here { fonts: &mut fonts, floors, go_on: None };
                let mut asking = Asking { from, missed: false };
                let deck = build_passage("Esther 8:7-12", &rows, &options, Some(BIBLE_TEMPLATE), &mut asking).unwrap();
                let roles = [Role::primary(), Role::translation(), Role::reference()];
                let said = |slide: &Slide| roles.iter().map(|role| slide.text_for(role).map(str::to_owned)).collect();
                deck.slides().map(|(group, slide)| (group.name.clone(), said(slide))).collect()
            };
            let then = slides(vec![before.clone()]);
            assert!(then.len() > 6 || !one_verse, "verse 9 is cut");
            let floors = by(None).floors(&mut Fonts::bundled_only());
            assert_eq!(slides(floors), then);
        }
    }

    /// A word too wide for a narrow box, and a box too low for one line, at the size the last row
    /// needs: smaller words then, but never smaller or fewer slides than with no measures.
    #[test]
    fn a_box_too_small_for_what_the_last_row_needs_still_has_its_verses_cut() {
        let mut fonts = Fonts::bundled_only();
        let rows = rows(&["kjv"]);
        let options = BibleOptions::default();
        // At 120 the last row's 105 is "lasciviousness," 699 wide, or a line 131 high.
        for (w, h) in [(680.0, 320.0), (1680.0, 125.0)] {
            let mut theme = Theme::builtin();
            let at = theme.bible_template_index();
            for style in theme.templates[at].boxes.iter_mut().filter(|style| style.role == Role::primary()) {
                (style.rect.w, style.rect.h) = (w, h);
                (style.size, style.min_size, style.weight) = (120.0, 20.0, 700);
            }
            let theme = Arc::new(theme);
            let mut slides = |letters| {
                let by = SplitBy { theme: theme.clone(), letters };
                let mut go_on = || true;
                let mut asking = Asking::measuring_while(&mut fonts, &by, &mut go_on);
                build_passage("Galatians 5:19", &rows, &options, Some(BIBLE_TEMPLATE), &mut asking).unwrap()
            };
            let (usual, far) = (slides(None), slides(tv(15.0)));
            assert!(usual.slide_count() > 1, "{w} x {h}");
            assert!(far.slide_count() >= usual.slide_count(), "{w} x {h}: {}", far.slide_count());
            let larger = measured(&theme, &mut |_, style| style.size * 0.8);
            for (_, slide) in far.slides() {
                let words = slide.text_for(&Role::primary());
                assert!(!sp_render::words_overflow(&mut fonts, slide, &larger), "{w} x {h}: {words:?}");
            }
        }
    }

    /// Only Bible slides are measured for the last row.
    #[test]
    fn the_other_templates_keep_their_share_whatever_the_last_row_needs() {
        let mut fonts = Fonts::bundled_only();
        let (usual, far) = (by(None).floors(&mut fonts), by(tv(15.0)).floors(&mut fonts));
        let bible = usual[0].bible_template_index();
        for (at, template) in usual[0].templates.iter().enumerate() {
            assert_eq!(far[0].templates[at] == *template, at != bible, "{}", template.name);
        }
        assert_eq!(far.last(), usual.last(), "the last floor is the usual one");
        assert_eq!(by(tv(0.5)).floors(&mut fonts).len(), 1, "a floor below the usual has no others");
    }

    #[test]
    fn words_shrink_no_further_than_the_last_row_can_read_them() {
        let theme = Theme::builtin();
        let at = theme.bible_template_index();
        let full = &theme.templates[at].boxes;
        let mut fonts = Fonts::bundled_only();
        let mut sizes = |letters| -> Vec<f32> {
            by(letters).floors(&mut fonts)[0].templates[at].boxes.iter().map(|style| style.size).collect()
        };
        // The plan's hall, and the same TV in a smaller one: 70.1 and 42.1 by hand.
        for (distance, hand) in [(10.0, 70.1_f32), (6.0, 42.1)] {
            for (size, full) in sizes(tv(distance)).iter().zip(full) {
                let expected = hand.max(full.min_size).min(full.size);
                assert!((size - expected).abs() < 1.0, "{distance} m: {size}, not {expected}");
            }
        }
        let bounds = |of: fn(&BoxStyle) -> f32| full.iter().map(of).collect::<Vec<_>>();
        assert_eq!(sizes(tv(100.0)), bounds(|style| style.size), "never above the template's own");
        assert_eq!(sizes(tv(0.5)), bounds(|style| style.min_size), "nor under its smallest");
    }

    /// With no template marked for Bible slides, a passage in one language and one in two are drawn
    /// with different ones.
    #[test]
    fn a_theme_without_a_bible_template_is_measured_whichever_a_passage_is_drawn_with() {
        let mut fonts = Fonts::bundled_only();
        let mut theme = Theme::builtin();
        for template in &mut theme.templates {
            template.bible = false;
        }
        let theme = Arc::new(theme);
        let (rows, options) = (rows(&["kjv"]), BibleOptions::default());
        let mut slides = |letters| {
            let by = SplitBy { theme: theme.clone(), letters };
            let mut go_on = || true;
            let mut asking = Asking::measuring_while(&mut fonts, &by, &mut go_on);
            build_passage("Esther 8:7-10", &rows, &options, Some(BIBLE_TEMPLATE), &mut asking).unwrap()
        };
        let (usual, far) = (slides(None), slides(tv(15.0)));
        let drawn = far.slides().next().and_then(|(_, slide)| theme.template_for(slide)).expect("a template");
        assert_ne!(drawn.id, theme.templates[theme.bible_template_index()].id, "not the one for two languages");
        assert!(far.slide_count() > usual.slide_count(), "{} {}", far.slide_count(), usual.slide_count());
    }

    #[test]
    fn a_last_row_further_away_splits_again_round_the_slide_on_screen() {
        let (mut show, mut state) = page();
        let slot = open_split(&mut show, &mut state, "Esther 8:10");
        show.apply(Command::GoTo(SlideRef { presentation: slot, slide: state.bible.passage_slides().start }));
        let (before, count) = (live(&show), show.presentations()[slot].slide_count());
        let now = Instant::now();
        state.bible.splits.letters_changed(None, now);
        assert_eq!(state.bible.splits.rested(now), None, "nothing set, nothing to do");
        state.bible.splits.letters_changed(tv(100.0), now);
        assert_eq!(state.bible.splits.rested(now), Some(now + REST), "as with a template");
        // Asked every time round: that alone doesn't put it off.
        state.bible.splits.letters_changed(tv(100.0), now + REST / 2);
        assert_eq!(state.bible.splits.rested(now + REST), None);
        assert!(arrive_now(&mut show, &mut state) || arrive(&mut show, &mut state));
        assert!(show.presentations()[slot].slide_count() > count, "larger words take more slides");
        assert_eq!(live(&show), before);
        show.apply(Command::Next);
        assert!(live(&show).0.ends_with("8:11"), "{}", live(&show).0);
        // A theme changed meanwhile keeps the last row's letters.
        state.bible.splits.theme_changed(&Arc::new(Theme::builtin_bible()), now);
        assert_eq!(state.bible.splits.splitting_by().expect("split").letters, tv(100.0));
    }

    #[test]
    fn a_change_of_the_template_splits_again_round_the_slide_on_screen() {
        let (mut show, mut state) = page();
        let slot = open_split(&mut show, &mut state, "Esther 8:10");
        let slide = state.bible.passage_slides().start;
        show.apply(Command::GoTo(SlideRef { presentation: slot, slide }));
        let (before, count) = (live(&show), show.presentations()[slot].slide_count());
        let mut theme = Theme::builtin();
        // The same template again changes nothing.
        state.bible.splits.set_theme(&Arc::new(theme.clone()));
        assert!(!arrive_now(&mut show, &mut state));
        let at = theme.bible_template_index();
        for style in &mut theme.templates[at].boxes {
            style.size *= 1.6;
        }
        state.bible.splits.set_theme(&Arc::new(theme));
        assert!(arrive_now(&mut show, &mut state) || arrive(&mut show, &mut state));
        assert!(show.presentations()[slot].slide_count() > count, "larger words take more slides");
        assert_eq!(live(&show), before);
        show.apply(Command::Next);
        assert!(live(&show).0.ends_with("8:11"), "{}", live(&show).0);
    }

    /// The answer that everything fits is late for a passage cut for larger words: nobody who counts slides is
    /// told of such an answer, and the passage is made whole all the same.
    #[test]
    fn a_passage_that_fits_the_new_template_is_whole_again_however_late_that_is_known() {
        let (mut show, mut state) = page();
        let slot = open_split(&mut show, &mut state, "Esther 8:9");
        let nine = "\u{415}\u{441}\u{444}\u{438}\u{440}\u{44c} 8:9";
        assert!(slides_of(&show, slot, nine) > 1, "cut as the template is");
        let mut theme = Theme::builtin();
        let at = theme.bible_template_index();
        for style in &mut theme.templates[at].boxes {
            style.size *= 0.3;
        }
        state.bible.splits.held_back = true;
        state.bible.splits.set_theme(&Arc::new(theme));
        let told = state.bible.splits.state();
        for _ in 0..3 {
            assert!(!arrive_now(&mut show, &mut state), "left as it is until its split is known");
        }
        assert!(arrive(&mut show, &mut state), "made again once it is");
        assert_eq!(slides_of(&show, slot, nine), 1);
        assert_eq!(state.bible.splits.state(), told, "an answer that splits nothing");
        assert!(!arrive_now(&mut show, &mut state), "once");
    }

    #[test]
    fn a_verse_of_several_slides_is_gone_to_at_its_first_and_back_into_its_last() {
        let (mut show, mut state) = page();
        open_split(&mut show, &mut state, "Esther 8:9");
        // The page and a command.
        let first = state.bible.passage_slides();
        assert!(first.len() > 1, "{first:?}");
        let (at, deck) = state.bible.passage_for_a_command("Esther 8:9", &[]).unwrap().expect("a place");
        assert_eq!((at.slide, state.bible.command_held[0].slides.clone()), (first.start, first.clone()));
        let (group, _) = deck.slide(at.slide).unwrap();
        assert_eq!(group.slides[0].id, deck.slide(at.slide).unwrap().1.id, "its first part");
        crate::place_passage(&mut show, &mut state.bible, at.presentation, deck, None);
        show.apply(Command::GoTo(SlideRef { slide: first.end, ..at }));
        assert!(live(&show).0.ends_with("8:10"));
        show.apply(Command::Previous);
        assert_eq!(show.live().unwrap().slide, first.end - 1, "verse 9's last part");
        // A playlist's passage, as 1.0.1 kept it.
        let kept = r#"{"lookup":"Esther 8:9-10","numbering":"english","rows":[
            {"bible":"kjv","verse":"primary","reference":"reference"}],
            "show_verse_numbers":false,"break_on_new_verse":true,"display_translation":false,"reference_style":"verse"}"#;
        let saved: crate::service::SavedPassage = serde_json::from_str(kept).expect("as it was kept");
        state.bible.open_saved(&saved, None, SlidesOf::Passage);
        let (_, passage) = state.bible.pending.take().expect("made");
        let (group, slide) = passage.slide(0).unwrap();
        assert_eq!((group.name.as_str(), slide.id), ("Esther 8:9", group.slides[0].id));
        assert_eq!(passage.groups.last().unwrap().name, "Esther 8:10");
    }

    #[test]
    fn next_after_a_clear_goes_on_from_the_verse_cleared_however_it_is_split_now() {
        // Cleared on a slide for each verse, then made again with numbers and split.
        for verse in [9, 10] {
            let (mut show, mut state) = page();
            state.bible.splits.held_back = true;
            let slot = open(&mut show, &mut state, "Esther 8:9-10");
            let slides = state.bible.passage_slides();
            assert_eq!(slides.len(), 2, "a slide a verse");
            show.apply(Command::GoTo(SlideRef { presentation: slot, slide: slides.start + verse - 9 }));
            show.apply(Command::ClearAll);
            state.bible.splits.held_back = false;
            state.bible.options.show_verse_numbers = true;
            let many = show.presentations()[slot].slide_count();
            assert_eq!(open_split(&mut show, &mut state, "Esther 8:9-10"), slot, "the same place");
            assert!(show.presentations()[slot].slide_count() > many, "split now");
            show.apply(Command::Next);
            let after = live(&show).0;
            assert!(after.ends_with(&format!("8:{}", verse + 1)), "verse {verse} cleared, then {after}");
        }
        // Cleared part way through a verse, then with the other translation first, which names and
        // numbers the slides: no part is skipped, and no other verse comes.
        let (mut show, mut state) = page();
        let slot = open_split(&mut show, &mut state, "Esther 8:9-10");
        let slides = state.bible.passage_slides();
        show.apply(Command::GoTo(SlideRef { presentation: slot, slide: slides.start }));
        show.apply(Command::ClearAll);
        let first = state.bible.rows[0].bible;
        state.bible.rows[0].bible = state.bible.rows[1].bible;
        state.bible.rows[1].bible = first;
        assert_eq!(open_split(&mut show, &mut state, "Esther 8:9-10"), slot);
        let title = &show.presentations()[slot].title;
        assert!(title.starts_with("Esther 8:"), "named by the King James Version: {title}");
        let now = state.bible.passage_slides();
        show.apply(Command::Next);
        let on = show.live().expect("on screen").slide;
        assert!(on == now.start || on == now.start + 1, "the verse's next part, or it again: {on} of {now:?}");
        assert_eq!(live(&show).0, "Esther 8:9");
        // Another verse of the chapter lets go of it.
        show.apply(Command::ClearAll);
        open_split(&mut show, &mut state, "Esther 8:3");
        assert!(show.cursor().is_none_or(|at| at.presentation != slot));
    }

    #[test]
    fn a_verse_the_other_translation_has_no_words_for_is_still_cut() {
        let long = "One two three, four five six. Seven eight nine, ten eleven.";
        for short in ["-", "", "No, none"] {
            let pieces = split_at(&[&[long, short]], 30).concat();
            assert!(pieces.len() > 1, "{short:?}");
            assert_eq!(pieces.iter().map(|rows| rows[0].clone()).collect::<Vec<_>>().join(" "), long);
            let said = pieces.iter().map(|rows| rows[1].clone()).collect::<Vec<_>>().join(" ");
            assert_eq!(said.trim(), short, "said once");
        }
    }

    #[test]
    fn a_split_only_pictures_waited_for_changes_nothing_for_who_counts_slides() {
        let (_, mut state) = page();
        let bible = &mut state.bible;
        let counted = bible.splits.state();
        assert!(bible.found_slide("Esther 8:9").is_some());
        let before = bible.splits.state_for_pictures();
        let began = Instant::now();
        while bible.splits.state_for_pictures() == before {
            assert!(began.elapsed() < Duration::from_secs(60), "the split never came");
            std::thread::sleep(Duration::from_millis(5));
            bible.splits.take_in();
        }
        assert_eq!(bible.splits.state(), counted, "a page's slides are what they were");
    }

    /// A passage as a playlist keeps it.
    fn saved(state: &mut HomeState, reference: &str) -> crate::service::SavedPassage {
        state.bible.passage_typed(reference).expect("a passage").1
    }

    /// Takes in the answers to everything asked for.
    fn answered(bible: &mut BiblePage) {
        let began = Instant::now();
        bible.splits.held_back = false;
        while !bible.splits.asked.is_empty() {
            assert!(began.elapsed() < Duration::from_secs(60), "the split never came");
            std::thread::sleep(Duration::from_millis(5));
            bible.splits.take_in();
        }
    }

    #[test]
    fn a_tap_on_a_passage_is_refused_only_once_the_passage_is_split_another_way() {
        use crate::showstate::hub::{Expect, Expectation, Hub};
        let (_, mut state) = page();
        let (short, long) = (saved(&mut state, "John 11:35"), saved(&mut state, "Esther 8:9"));
        answered(&mut state.bible);
        // As the app publishes them, together (`remote_parts`).
        let mut hub = Hub::new("now".to_owned());
        let publish = |hub: &mut Hub, live_item: Option<usize>, bible: &BiblePage| {
            let passages = crate::remote::state::passages_part(bible).to_string();
            hub.publish([
                ("playlist", serde_json::json!({"live_item": live_item}).to_string()),
                ("passages", passages),
            ]);
        };
        publish(&mut hub, Some(1), &state.bible);
        // What the page had as each of these taps was made.
        let had = Expect { version: hub.version(), epoch: Some("now".to_owned()), parts: vec!["passages".to_owned()] };
        // A song is up: verse 1 is tapped and, before the page hears that it is on screen, verse 2.
        // Then Clear and at once a verse, and another item put up by somebody else just before.
        for live_item in [Some(2), None, Some(3)] {
            publish(&mut hub, live_item, &state.bible);
            assert_eq!(hub.check(&had), Expectation::Holds, "{live_item:?}");
        }
        // A passage that all fits, whose split came late: its slides are what they were.
        let look = Arc::new({
            let mut theme = Theme::builtin();
            let at = theme.bible_template_index();
            theme.templates[at].boxes[0].size += 1.0;
            theme
        });
        state.bible.splits.set_theme(&look);
        publish(&mut hub, None, &state.bible);
        assert_eq!(hub.check(&had), Expectation::Moved(vec!["passages".to_owned()]), "another template");
        let had = Expect { version: hub.version(), ..had };
        for (passage, splits) in [(&short, false), (&long, true)] {
            state.bible.splits.held_back = true;
            assert!(state.bible.item_made(passage, true).expect("made").1, "its split isn't known");
            answered(&mut state.bible);
            publish(&mut hub, None, &state.bible);
            let now = hub.check(&had);
            assert_eq!(now != Expectation::Holds, splits, "{}: {now:?}", passage.lookup);
        }
        // Another copy of a Bible has other words.
        let had = Expect { version: hub.version(), ..had };
        state.bible.shelf.puts += 1;
        publish(&mut hub, None, &state.bible);
        assert_ne!(hub.check(&had), Expectation::Holds);
    }

    #[test]
    fn with_nobody_to_measure_passages_are_whole_and_never_refused() {
        let (mut show, mut state) = page();
        let nine = saved(&mut state, "Esther 8:9");
        answered(&mut state.bible);
        let (split, missed) = state.bible.item_made(&nine, true).expect("made");
        assert!(!missed && split.slides.slide_count() > 1);
        // The thread's ends dropped, as when it panicked.
        let ((jobs, _), (_, answers)) = (channel(), channel());
        state.bible.splits.measurer = Some(Measurer { jobs, answers, look: Arc::default() });
        let again = state.bible.item_made(&nine, true).expect("made");
        assert_eq!(again.0.slides.slide_count(), split.slides.slide_count(), "what was found is kept");
        state.bible.splits.known.clear();
        for _ in 0..2 {
            let (made, missed) = state.bible.item_made(&nine, true).expect("made");
            assert_eq!((made.slides.slide_count(), missed), (1, false), "whole");
        }
        let shown = crate::item_slide_for_a_command(&mut show, &mut state, &nine, "Esther 8:9", 1);
        assert_eq!(shown.map(|at| at.slide), Ok(0));
        // Noticed without a passage asked for, too.
        let ((jobs, _), (_, answers)) = (channel(), channel());
        state.bible.splits.measurer = Some(Measurer { jobs, answers, look: Arc::default() });
        state.bible.splits.take_in();
        assert!(state.bible.splits.measurer.is_none());
    }

    /// `slides item N`, which a page counts a passage's slides by (`read_item`).
    #[test]
    fn a_passages_slides_are_read_only_as_they_are_split() {
        let (_, mut state) = page();
        let passage = saved(&mut state, "Esther 8:9-10");
        answered(&mut state.bible);
        state.bible.splits.known.clear();
        state.bible.splits.held_back = true;
        let refused = state.bible.passage_of(&passage);
        assert!(refused.as_ref().is_err_and(|why| why.contains("ry again")), "{refused:?}");
        answered(&mut state.bible);
        let read = state.bible.passage_of(&passage).expect("split now");
        assert!(read.slide_count() > 2, "verse 9 takes several");
        let shown = state.bible.item_made(&passage, true).expect("made").0;
        assert_eq!(read.slide_count(), shown.slides.slide_count(), "counted as a tap on one is");
    }

    #[test]
    fn a_slide_whose_split_isnt_known_in_time_says_to_try_again() {
        let (mut show, mut state) = page();
        let nine = saved(&mut state, "Esther 8:9");
        answered(&mut state.bible);
        state.bible.splits.known.clear();
        state.bible.splits.held_back = true;
        let refused = crate::item_slide_for_a_command(&mut show, &mut state, &nine, "Esther 8:9", 1);
        assert!(refused.as_ref().is_err_and(|why| why.contains("ry again")), "{refused:?}");
        answered(&mut state.bible);
        assert!(crate::item_slide_for_a_command(&mut show, &mut state, &nine, "Esther 8:9", 1).is_ok());
    }

    #[test]
    fn a_template_being_dragged_splits_passages_once_it_rests() {
        let (_, mut state) = page();
        let splits = &mut state.bible.splits;
        let (told, began) = (splits.state(), Instant::now());
        let mut theme = Theme::builtin();
        let at = theme.bible_template_index();
        let first = theme.templates[at].boxes[0].size;
        let mut now = began;
        for step in 1..60_u8 {
            now = began + Duration::from_millis(16) * u32::from(step);
            theme.templates[at].boxes[0].size = first + f32::from(step);
            splits.theme_changed(&Arc::new(theme.clone()), now);
            assert_eq!(splits.rested(now), Some(now + REST));
            assert_eq!(splits.state(), told, "while it is dragged");
        }
        // Another theme's change, or none, doesn't hold it up.
        splits.theme_changed(&Arc::new(theme.clone()), now + REST / 2);
        assert_eq!(splits.rested(now + REST), None);
        assert_eq!(splits.state().0, told.0 + 1, "once");
        assert_eq!(splits.rested(now + REST * 2), None);
        assert_eq!(splits.state().0, told.0 + 1);
        // Dragged away and back: nothing to do.
        theme.templates[at].boxes[0].size += 9.0;
        let there = splits.theme().expect("given");
        splits.theme_changed(&Arc::new(theme), now);
        splits.theme_changed(&there, now);
        assert_eq!(splits.rested(now + REST), None);
        assert_eq!(splits.state().0, told.0 + 1);
    }

    #[test]
    fn a_slide_counted_in_the_old_split_is_the_same_verse_in_the_new() {
        let (old, new) = (deck(&[("8:9", 1), ("8:10", 1)]), deck(&[("8:9", 3), ("8:10", 1)]));
        assert_eq!([0, 1].map(|at| crate::bible::same_place(&old, at, &new)), [0, 3]);
        assert_eq!([0, 2, 3].map(|at| crate::bible::same_place(&new, at, &old)), [0, 0, 1]);
        // As many slides, but another verse is the long one.
        let (nine, ten) = (deck(&[("8:9", 2), ("8:10", 1)]), deck(&[("8:9", 1), ("8:10", 2)]));
        assert_eq!([0, 1, 2].map(|at| crate::bible::same_place(&nine, at, &ten)), [0, 0, 1]);
        // Verses together on a slide: the one with the first of them.
        let two = deck(&[("Esther 8:7-9", 1), ("Esther 8:10-11", 1), ("Esther 8:12-13", 1)]);
        let one = deck(&[("Esther 8:7", 1), ("Esther 8:8-10", 1), ("Esther 8:11-13", 1)]);
        assert_eq!([0, 1, 2].map(|at| crate::bible::same_place(&two, at, &one)), [0, 1, 2]);
    }

    /// How long opening a long chapter in two languages takes, and how often its split comes too
    /// late for the moment opening waits. Prints the figures. Run by hand:
    /// `cargo test -p sp-app long_chapter_time -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn long_chapter_time() {
        for reference in ["Psalm 119", "Psalm 119:105", "Esther 8", "John 3", "John 3:16"] {
            let (mut opened, mut late, mut slides) = (Vec::new(), 0, 0);
            let (mut show, mut state) = page();
            // The fonts found, and the Bibles read, as they are soon after the app starts.
            open_split(&mut show, &mut state, "Jude 1");
            let mut theme = Theme::builtin();
            for round in 0..20_u8 {
                // Another look each time, so nothing is known from before.
                let at = theme.bible_template_index();
                theme.templates[at].boxes[0].size = 96.0 + f32::from(round) / 100.0;
                state.bible.splits.set_theme(&Arc::new(theme.clone()));
                let began = Instant::now();
                let slot = open(&mut show, &mut state, reference);
                opened.push(began.elapsed());
                late += usize::from(!state.bible.splits.asked.is_empty());
                while !state.bible.splits.asked.is_empty() {
                    arrive(&mut show, &mut state);
                }
                slides = show.presentations()[slot].slide_count();
            }
            opened.sort();
            // The measuring alone, however long.
            let rows = rows(&["kjv", "syn"]);
            let mut fonts = Fonts::new();
            let options = BibleOptions::default();
            build_passage("John 1", &rows, &options, Some(BIBLE_TEMPLATE), &mut Asking::measuring(&mut fonts, &theme))
                .unwrap();
            let began = Instant::now();
            let mut asking = Asking::measuring(&mut fonts, &theme);
            build_passage(reference, &rows, &options, Some(BIBLE_TEMPLATE), &mut asking).unwrap();
            println!(
                "{reference}: {slides} slides; opened in {:?} (middle), {:?} (worst); late {late} of 20; measuring takes {:?}",
                opened[10],
                opened[19],
                began.elapsed()
            );
        }
    }
}
