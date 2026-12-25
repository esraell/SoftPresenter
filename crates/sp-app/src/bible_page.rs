//! The Bible view's own parts: the left column (the books, chapters and verses to click, or the
//! passages that were on screen) and the page that reads the passage's chapter.
//!
//! Nothing here puts anything on screen but a click on a verse on the page that has a slide (any
//! verse of the chapter, with a slide a verse; the passage, made into one slide), as a click on
//! the slide does, and a verse double-clicked in the left column, which goes on screen as Enter
//! puts a verse picked on. A book, chapter or verse clicked once in the left column, or a verse on
//! the page with no slide, is looked up and its first verse picked, for Enter.

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Align2, Color32, FontId, Galley, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use sp_bible::{Bible, Range, VerseRef};
use sp_engine::{Command, Show, SlideRef};

use crate::bible::list_row_id;
use crate::home::{BiblePage, BibleSide, BookPicker, HomeState};
use crate::i18n::{t, tf, tk, tn};
use crate::icons::Icon;
use crate::quick_help::Hint;
use crate::studio::{
    BUTTON, BUTTON_HOVER, CARD, Column, Flat, HOVER, LEFT_WIDTH, ROW_HOVER, SELECTED, TALLY, TEXT, TEXT_DIM,
    TEXT_FAINT, cap, column_frame, column_outer, column_panel, even_switch, fixed, fixed_semibold, flat_button,
    round_corners, semibold,
};

/// What a click among the books, chapters and verses asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// A book, by its place: its first chapter.
    Book(usize),
    /// A chapter of the book open.
    Chapter(u16),
    /// A verse of the chapter open: that verse alone, or with Shift the passage from the verse
    /// clicked before; a double-click puts the verse on screen (see [`choose`]).
    Verse { verse: u16, shift: bool, double: bool },
}

/// Looks up what was chosen, numbered as the page is read (the keypad, the lists and the page
/// number chapters and verses as the page's Bible does; see `BiblePage::page_bible`). When a
/// passage was made, returns the slide to pick for Enter (the passage's first verse) and whether
/// it is to go on screen now, as Enter would put it on: only for a verse double-clicked.
///
/// A book or chapter is the whole chapter; a verse is that verse alone (its slides its chapter's,
/// with a slide a verse, so Space goes on to the next verse; see `bible::page_deck`). A verse
/// double-clicked is looked up exactly as one click looks it up, then shown as Enter shows the
/// verse picked: one click and Enter, whatever the numberings or the Options, named as one click
/// names it (the title, History and Add), and with one click's message when there is no such
/// verse. A double-click counts only as the second click on the same verse (the one a Shift-click
/// would run from): the keys may have moved under the pointer between the two clicks (the column
/// still scrolling), so a double-click whose first click picked another verse, or none, only
/// picks this one. Nothing goes on screen here: the caller picks the slide, and asks the app for
/// Enter (`HomeState::enter_after`) when it is to go on.
pub fn choose(page: &mut BiblePage, choice: Choice, live: Option<usize>) -> Option<(usize, bool)> {
    let lead = page.lead().and_then(|lead| page.shelf.get(lead).ok())?;
    let book = match choice {
        Choice::Book(book) => book,
        _ => page.list_book,
    };
    let bible = page.page_bible_for(book).unwrap_or_else(|| lead.clone());
    let mut show_it = false;
    let reference = match choice {
        Choice::Book(book) => {
            page.list_book = book;
            page.list_chapter = 1;
            page.list_from = None;
            format!("{} 1", bible.book_name(book))
        }
        Choice::Chapter(chapter) => {
            page.list_chapter = chapter;
            page.list_from = None;
            format!("{} {chapter}", bible.book_name(page.list_book))
        }
        Choice::Verse { verse, shift, double } => {
            let (book, chapter) = (page.list_book, page.list_chapter);
            let place = |verse| VerseRef { book, chapter, verse };
            show_it = double && page.list_from == Some(verse);
            let shift = shift && !double;
            let from = page.list_from.filter(|_| shift);
            if !shift {
                page.list_from = Some(verse);
            }
            match from {
                Some(from) => bible.label(place(from.min(verse)), place(from.max(verse))),
                None => bible.label(place(verse), place(verse)),
            }
        }
    };
    // A search's verses listed give way to the passage.
    page.found.clear();
    page.open_read(reference, &bible, live);
    page.pending.as_ref()?;
    Some((page.passage_slides().start, show_it))
}

/// The passage now shown, as the first translation reads it.
fn shown_range(page: &mut BiblePage) -> Option<(Arc<Bible>, Range)> {
    let bible = page.lead().and_then(|lead| page.shelf.get(lead).ok())?;
    let range = sp_bible::parse_reference_in(&page.shown, &bible.info.language).ok()?;
    Some((bible, range))
}

/// Whether the passage shown is what a click on this verse of the chapter open looks up. Told in
/// the first translation's numbers: a verse of its own may be two as the page is read.
fn shows_only(page: &mut BiblePage, verse: u16, reader: &Bible) -> bool {
    let Some((lead, shown)) = shown_range(page) else { return false };
    let here = VerseRef { book: page.list_book, chapter: page.list_chapter, verse };
    crate::bible::renumber(Range { start: here, end: here }, reader, &*lead) == shown
}

/// The passage now shown, numbered as the page is read (the keypad, the lists and the page).
fn shown_in_page(page: &mut BiblePage) -> Option<Range> {
    let (lead, range) = shown_range(page)?;
    let reader = page.page_bible_for(range.start.book)?;
    Some(crate::bible::renumber(range, &*lead, &*reader))
}

/// The Bible view's left column, in place of the playlist: Books | History and Hide at its top,
/// then the books, chapters and verses, or the passages that were on screen.
pub fn left_column(ui: &mut egui::Ui, show: &Show, state: &mut HomeState) {
    let frame = column_frame(Column::Left).inner_margin(egui::Margin { left: 10, right: 10, top: 12, bottom: 12 });
    let panel = egui::Panel::left("bible books")
        .resizable(false)
        .show_separator_line(false)
        .exact_size(column_outer(LEFT_WIDTH))
        .frame(frame);
    let live = show.live().map(|at| at.presentation);
    let shown = panel.show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let width = ui.available_width();
        let (bar, _) = ui.allocate_exact_size(vec2(width, 30.2), Sense::hover());
        // Hide is as wide as its words need in the language set, never narrower than in English.
        let hide_words = t("biblepage.hide", "Hide");
        let hide_font = FontId::proportional(11.5);
        let hide_width = crate::studio::flat_button_width(ui, &[hide_words], &hide_font, 8.5).max(43.7);
        let track = Rect::from_min_max(bar.min, pos2(bar.max.x - hide_width - 6.0, bar.max.y));
        let side = match state.bible.side {
            BibleSide::Books => 0,
            BibleSide::History => 1,
        };
        let hints = [
            t("biblepage.side.books.hint", "The books, chapters and verses"),
            t("biblepage.side.history.hint", "The passages that were on screen, newest first"),
        ];
        match even_switch(
            ui,
            "bible side",
            track,
            &[t("biblepage.side.books", "Books"), t("biblepage.side.history", "History")],
            &hints,
            Some(side),
            FontId::proportional(12.0),
        ) {
            Some(0) => state.bible.side = BibleSide::Books,
            Some(_) => state.bible.side = BibleSide::History,
            None => {}
        }
        let hide = Rect::from_min_size(pos2(bar.max.x - hide_width, bar.center().y - 12.0), vec2(hide_width, 24.0));
        if flat_button(ui, hide, list_row_id("hide"), hide_words, hide_font, Flat::Plain, true)
            .hint(t("biblepage.hide.hint", "Put the books away; Books, beside the reference, brings them back"))
            .clicked()
        {
            state.bible.lists_open = false;
        }
        // Set to a double-click (Settings › Keys), the verse a click picked goes on screen with
        // the next click on it, however long after.
        let two_clicks = state.slide_click() == crate::key_table::SlideClick::Double;
        let clicked = state.clicked_pick(show).filter(|_| two_clicks).map(|at| at.slide);
        let side = state.bible.side;
        let picked = match side {
            BibleSide::Books => books(ui, &mut state.bible, live, clicked),
            BibleSide::History => history(ui, &mut state.bible, live).map(|slide| (slide, false)),
        };
        // A verse double-clicked is picked and goes on screen as Enter puts a verse picked on: the
        // app presses Enter for it once the passage is in the show.
        if let Some((slide, show_it)) = picked
            && state.pick_made_verse(show, slide)
        {
            // (A book's, a chapter's or a kept passage's first verse wasn't itself clicked.)
            state.set_pick_clicked(side == BibleSide::Books && state.bible.list_from.is_some());
            state.enter_after |= show_it;
        }
    });
    round_corners(ui, column_panel(shown.response.rect, Column::Left));
}

/// The Books side: the heading, then the book, chapter and verse lists. Returns the slide to
/// pick when something was looked up, and whether to put it on screen (see [`choose`]). `clicked`
/// is the slide of the verse picked by a click, when a second click on it puts it on screen.
fn books(
    ui: &mut egui::Ui,
    page: &mut BiblePage,
    live: Option<usize>,
    clicked: Option<usize>,
) -> Option<(usize, bool)> {
    let width = ui.available_width();
    let (head, _) = ui.allocate_exact_size(vec2(width, 35.0), Sense::hover());
    cap(ui, pos2(head.min.x + 8.0, head.min.y + 16.4), Align2::LEFT_CENTER, t("biblepage.book", "Book"), TEXT_DIM);
    // Keypad | Lists, at the right of the heading, where it stays whichever is chosen.
    let at = pos2(head.max.x - 60.0, head.min.y + 16.4 - 12.0);
    let chosen = match page.books {
        BookPicker::Keypad => 0,
        BookPicker::Lists => 1,
    };
    let hints = [
        t("biblepage.books_as.keypad.hint", "Every book as a key, then the chapters and verses"),
        t("biblepage.books_as.lists.hint", "Books, chapters and verses as lists"),
    ];
    match crate::studio::icon_switch(ui, "bible books as", at, &[Icon::Grid, Icon::Rows], &hints, Some(chosen)).1 {
        Some(0) => page.books = BookPicker::Keypad,
        Some(_) => page.books = BookPicker::Lists,
        None => {}
    }
    if chosen != usize::from(page.books == BookPicker::Lists) {
        // Opened on what is chosen.
        page.list_scroll = true;
    }
    let Some(bible) = page.lead().and_then(|lead| page.shelf.get(lead).ok()) else {
        ui.add(
            egui::Label::new(
                egui::RichText::new(t("biblepage.no_bible", "Choose a Bible for the first translation."))
                    .color(TEXT_DIM),
            )
            .wrap(),
        );
        return None;
    };
    // Chapters and verses numbered as the page is read; the books the first translation lacks
    // dimmed.
    let numbers = Numbers {
        lead: bible.clone(),
        reader: page.page_bible_for(page.list_book).unwrap_or_else(|| bible.clone()),
        shown: shown_in_page(page),
    };
    let choice = match page.books {
        BookPicker::Keypad => keypad(ui, page, &numbers),
        BookPicker::Lists => lists(ui, page, &numbers),
    };
    let choice = match choice? {
        // The second click on the verse picked, too slow for the toolkit's double-click: it is
        // the passage shown, alone, and its slide the one picked.
        Choice::Verse { verse, shift: false, double: false } => {
            let again = clicked == Some(page.passage_slides().start) && shows_only(page, verse, &numbers.reader);
            Choice::Verse { verse, shift: false, double: again }
        }
        choice => choice,
    };
    choose(page, choice, live)
}

/// What the keypad and the lists number by: the first translation (which books it has), the
/// page's Bible (its chapters and verses, the page's one numbering), and the passage shown in
/// that numbering.
struct Numbers {
    lead: Arc<Bible>,
    reader: Arc<Bible>,
    shown: Option<Range>,
}

/// How tall a row of the lists is, and the room between rows.
const ROW: f32 = 28.0;
const ROW_GAP: f32 = 1.0;
/// How wide the chapter and verse lists are, and the room between the lists.
const NUMBERS: f32 = 46.0;
const LIST_GAP: f32 = 4.0;

/// What a row of the lists shows, and how.
#[derive(Clone, Copy)]
struct Row<'a> {
    text: &'a str,
    /// The one open (a book or chapter), or part of the passage shown (a verse).
    chosen: bool,
    /// The Bible has it; one it lacks is dimmed.
    has: bool,
    /// A number, set in the middle in the fixed-width face on a well.
    number: bool,
}

/// Draws one row of the lists in `rect` and returns its response: a book's name on the panel,
/// a number on a well; the chosen one a well with a faint inner ring and heavier words.
fn list_row(ui: &egui::Ui, id: egui::Id, rect: Rect, row: Row) -> egui::Response {
    let response = ui.interact(rect, id, Sense::click());
    let hovered = response.hovered();
    let painter = ui.painter();
    let fill = match (row.chosen, row.number, hovered) {
        (true, _, _) => Some(CARD),
        (false, true, true) => Some(HOVER),
        (false, true, false) => Some(CARD),
        (false, false, true) => Some(ROW_HOVER),
        (false, false, false) => None,
    };
    if let Some(fill) = fill {
        painter.rect_filled(rect, 7.0, fill);
    }
    if row.chosen {
        painter.rect_stroke(rect, 7.0, Stroke::new(1.0, SELECTED), StrokeKind::Inside);
    }
    let ink = if row.chosen || hovered {
        TEXT
    } else if row.has {
        TEXT_DIM
    } else {
        TEXT_FAINT
    };
    if row.number {
        let font = if row.chosen { fixed_semibold(13.0) } else { fixed(13.0) };
        painter.text(rect.center(), Align2::CENTER_CENTER, row.text, font, ink);
    } else {
        // A name too long for the row ends in an ellipsis (its tooltip has it whole).
        let font = if row.chosen { semibold(13.0) } else { FontId::proportional(13.0) };
        let galley = one_line(ui, row.text, font, ink, rect.width() - 16.0);
        painter.galley(pos2(rect.min.x + 8.0, rect.center().y - galley.size().y / 2.0), galley, ink);
    }
    response
}

/// Words on one line no wider than `width`, ending in an ellipsis when they are longer.
fn one_line(ui: &egui::Ui, text: &str, font: FontId, ink: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, ink));
    job.wrap = egui::text::TextWrapping {
        max_width: width.max(0.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('\u{2026}'),
    };
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

/// How many words before the words searched for a line starts at, when it can't start at the
/// verse's first word and has the room.
const LEAD_WORDS: usize = 2;

/// Where a line of `words` starts so that what was found at `found` (a byte in `words`) is on
/// it: at the word `lead` words before the one found, which may be the verse's first (0).
fn excerpt_start(words: &str, found: usize, lead: usize) -> usize {
    let mut starts = Vec::new();
    let mut gap = true;
    for (at, c) in words.char_indices().take_while(|(at, _)| *at <= found) {
        if gap && !c.is_whitespace() {
            starts.push(at);
        }
        gap = c.is_whitespace();
    }
    starts.len().checked_sub(1 + lead).map_or(0, |at| starts[at])
}

/// A verse found by its words, on one line no wider than `width`: the words searched for
/// (`matched`: where they stand in `words`, in order) in `lit`, a little lighter than the rest in
/// `ink`, so the eye finds them. A verse longer than the line ends in an ellipsis; one whose
/// first words searched for would be cut off that way starts instead, after an ellipsis, a word
/// or two before them (at them, in a line too short for more). Returns the line and where in
/// `words` it starts.
pub(crate) fn found_line(
    ui: &egui::Ui,
    words: &str,
    matched: &[std::ops::Range<usize>],
    font: FontId,
    (ink, lit): (Color32, Color32),
    width: f32,
) -> (Arc<Galley>, usize) {
    // Only places that are whole letters of these words, in order: anything else is left unlit.
    let mut places: Vec<std::ops::Range<usize>> = Vec::new();
    for place in matched {
        let whole = place.start < place.end
            && place.end <= words.len()
            && words.is_char_boundary(place.start)
            && words.is_char_boundary(place.end);
        if whole && places.last().is_none_or(|last| last.end <= place.start) {
            places.push(place.clone());
        }
    }
    let lay_out = |from: usize| {
        let mut job = LayoutJob::default();
        let (plain, bright) = (TextFormat::simple(font.clone(), ink), TextFormat::simple(font.clone(), lit));
        if from > 0 {
            job.append("\u{2026}", 0.0, plain.clone());
        }
        let mut at = from;
        for place in places.iter().filter(|place| place.end > from) {
            let start = place.start.max(at);
            if at < start {
                job.append(&words[at..start], 0.0, plain.clone());
            }
            job.append(&words[start..place.end], 0.0, bright.clone());
            at = place.end;
        }
        if at < words.len() || job.sections.is_empty() {
            job.append(&words[at..], 0.0, plain);
        }
        job.wrap = egui::text::TextWrapping {
            max_width: width.max(0.0),
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('\u{2026}'),
        };
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    };
    let whole = lay_out(0);
    let Some(first) = places.first() else { return (whole, 0) };
    // Whether a line that starts at `from` has the first words searched for whole: all of it is
    // drawn, or as many letters before the ellipsis that ends it as there are up to their end
    // (after the ellipsis it starts with, when it has one).
    let has_them = |line: &Galley, from: usize| {
        let drawn = line.rows.first().map_or(0, |row| row.glyphs.len()).saturating_sub(1);
        !line.elided || usize::from(from > 0) + words[from..first.end].chars().count() <= drawn
    };
    if has_them(&whole, 0) {
        return (whole, 0);
    }
    // With fewer words before them while they don't fit; at the least, from their own word.
    let mut least = None;
    for lead in (0..=LEAD_WORDS).rev() {
        let from = excerpt_start(words, first.start, lead);
        if from == 0 {
            continue;
        }
        let line = lay_out(from);
        if has_them(&line, from) {
            return (line, from);
        }
        least = Some((line, from));
    }
    least.unwrap_or((whole, 0))
}

/// A small heading in the lists: "Old Testament", "Ch". 11 points, the smallest the design
/// sets words in.
fn list_heading(ui: &egui::Ui, at: egui::Pos2, anchor: Align2, text: &str) {
    crate::studio::paint_spaced(ui, at, anchor, &text.to_uppercase(), fixed_semibold(11.0), TEXT_FAINT, 0.8);
}

/// The book, chapter and verse lists, side by side and each scrolling on its own, opened on
/// what is chosen: the books named in full in the operator's language under the testaments,
/// the chapters and verses as the page's Bible numbers them. Returns what was clicked.
fn lists(ui: &mut egui::Ui, page: &mut BiblePage, numbers: &Numbers) -> Option<Choice> {
    let names = page.names_language();
    let (bible, shown) = (numbers.reader.as_ref(), numbers.shown);
    let scroll = std::mem::take(&mut page.list_scroll);
    let shift = ui.input(|input| input.modifiers.shift);
    let area = ui.available_rect_before_wrap();
    let books_width = area.width() - 2.0 * NUMBERS - 2.0 * LIST_GAP;
    let column = |left: f32, width: f32| Rect::from_min_max(pos2(left, area.min.y), pos2(left + width, area.max.y));
    let book_column = column(area.min.x, books_width);
    let chapter_column = column(book_column.max.x + LIST_GAP, NUMBERS);
    let verse_column = column(chapter_column.max.x + LIST_GAP, NUMBERS);
    let mut clicked = None;
    let new_testament = sp_bible::BOOKS.iter().position(|book| book.code == "MAT").unwrap_or(39);
    let (open_book, open_chapter) = (page.list_book, page.list_chapter);

    // Books: every one, the ones this Bible lacks dimmed.
    in_column(ui, "bible book list", book_column, |ui| {
        let width = ui.available_width();
        for book in 0..sp_bible::BOOKS.len() {
            if book == 0 || book == new_testament {
                let room = if book == 0 { 18.0 } else { 28.0 };
                let heading = ui.allocate_space(vec2(width, room)).1;
                // The testament's name, or its short form where the column is too narrow for it.
                let (key, english) = if book == 0 {
                    tk("biblepage.lists.old", "Old Testament")
                } else {
                    tk("biblepage.lists.new", "New Testament")
                };
                let words = crate::studio::within(ui, key, english, fixed_semibold(11.0), 0.8, width - 10.0, true);
                list_heading(ui, pos2(heading.min.x + 8.0, heading.max.y - 4.0), Align2::LEFT_BOTTOM, &words);
            }
            let rect = ui.allocate_space(vec2(width, ROW)).1;
            ui.add_space(ROW_GAP);
            let chosen = open_book == book;
            if chosen && scroll {
                ui.scroll_to_rect_animation(rect, Some(Align::Center), egui::style::ScrollAnimation::none());
            }
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let name = sp_bible::book_name(book, &names);
            let row = Row { text: name, chosen, has: numbers.lead.chapter_count(book) > 0, number: false };
            // Its whole name where the row cuts it short (heavier when chosen, so measured so).
            let wide = ui.fonts_mut(|fonts| fonts.layout_no_wrap(name.to_owned(), semibold(13.0), TEXT)).size().x;
            let cut = (wide > rect.width() - 16.0).then_some(name);
            let book_hint = t("quickhelp.bible.book", "Open this book\u{2019}s chapters.");
            if list_row(ui, list_row_id(("book", book)), rect, row).full_name_and_hint(book_hint, cut).clicked() {
                clicked = Some(Choice::Book(book));
            }
        }
    });
    // Chapters of the book open.
    let chapters = bible.chapter_count(open_book);
    numbers_column(ui, "bible chapter list", chapter_column, t("biblepage.lists.chapter", "Ch"), |ui, width| {
        for chapter in 1..=chapters {
            let rect = ui.allocate_space(vec2(width, ROW)).1;
            ui.add_space(ROW_GAP);
            let chosen = open_chapter == chapter;
            if chosen && scroll {
                ui.scroll_to_rect_animation(rect, Some(Align::Center), egui::style::ScrollAnimation::none());
            }
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let row = Row { text: &chapter.to_string(), chosen, has: true, number: true };
            let chapter_hint = t("quickhelp.bible.chapter", "Open this chapter.");
            if list_row(ui, list_row_id(("chapter", chapter)), rect, row).hint(chapter_hint).clicked() {
                clicked = Some(Choice::Chapter(chapter));
            }
        }
    });
    // Verses of the chapter open: Shift-click takes the passage from the verse clicked before,
    // a double-click puts the verse on screen.
    let verses =
        if open_chapter == 0 || open_chapter > chapters { 0 } else { bible.last_verse(open_book, open_chapter) };
    numbers_column(ui, "bible verse list", verse_column, t("biblepage.lists.verse", "Verse"), |ui, width| {
        for verse in 1..=verses {
            let rect = ui.allocate_space(vec2(width, ROW)).1;
            ui.add_space(ROW_GAP);
            let here = (open_book, open_chapter, verse);
            let chosen = shown.is_some_and(|range| {
                (range.start.book, range.start.chapter, range.start.verse) <= here
                    && here <= (range.end.book, range.end.chapter, range.end.verse)
            });
            if chosen && scroll {
                ui.scroll_to_rect_animation(rect, Some(Align::Center), egui::style::ScrollAnimation::none());
            }
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let row = Row { text: &verse.to_string(), chosen, has: true, number: true };
            let response = list_row(ui, list_row_id(("verse", verse)), rect, row).hint(t(
                "biblepage.lists.verse.hint",
                "Click to pick. Double-click to put it on screen. Shift-click another for a passage.",
            ));
            if response.double_clicked() {
                clicked = Some(Choice::Verse { verse, shift: false, double: true });
            } else if response.clicked() {
                clicked = Some(Choice::Verse { verse, shift, double: false });
            }
        }
    });
    ui.allocate_rect(area, Sense::hover());
    clicked
}

/// A book's key on the keypad, in the operator's language: in English its code with the first
/// letter capital (`Gen`, `1sa`, `Joh`); in Russian, Ukrainian, German or Spanish the first short form
/// the reference reader knows that has two letters or more, fits four places and begins like a
/// word of the book's name (`Быт`, `1Цар`, `Мф`, `Нав`, `1Mo`, `Offb`), else the first that fits,
/// else the first short form cut to four places, else the name's start.
pub fn book_key(book: usize, language: &str) -> String {
    let entry = &sp_bible::BOOKS[book.min(sp_bible::BOOKS.len() - 1)];
    let (name, shorts) = match language {
        "ru" => (entry.russian, entry.russian_short),
        "uk" => (entry.ukrainian, entry.ukrainian_short),
        "de" => (entry.german, entry.german_short),
        "es" => (entry.spanish, entry.spanish_short),
        _ => {
            let mut code = entry.code.chars();
            return code.next().into_iter().chain(code.flat_map(char::to_lowercase)).collect();
        }
    };
    let capital = |short: &str| -> String {
        let mut seen = false;
        short
            .chars()
            .flat_map(|c| {
                let first = !seen && c.is_alphabetic();
                seen |= first;
                if first { c.to_uppercase().collect::<Vec<_>>() } else { vec![c] }
            })
            .collect()
    };
    let letters = |short: &str| short.chars().filter(|c| c.is_alphabetic()).count();
    let fits = |short: &str| letters(short) >= 2 && short.chars().count() <= 4;
    // The words of the name that say which book it is: not "От", "К", "Від" or "До".
    let joins = ["от", "к", "від", "до"];
    let initials: Vec<char> = name
        .split_whitespace()
        .filter(|word| !joins.contains(&word.to_lowercase().as_str()))
        .filter_map(|word| word.chars().find(|c| c.is_alphabetic()))
        .flat_map(char::to_lowercase)
        .collect();
    let begins_a_word = |short: &str| short.chars().find(|c| c.is_alphabetic()).is_some_and(|c| initials.contains(&c));
    let fitting = || shorts.iter().copied().filter(|short| fits(short));
    if let Some(short) = fitting().find(|short| begins_a_word(short)).or_else(|| fitting().next()) {
        return capital(short);
    }
    if let Some(short) = shorts.first() {
        return capital(&short.chars().take(4).collect::<String>());
    }
    if name.chars().count() <= 4 && !name.contains(' ') {
        return name.to_owned();
    }
    let digits: String = name.chars().take_while(char::is_ascii_digit).collect();
    let word = name.split_whitespace().rfind(|word| !joins.contains(&word.to_lowercase().as_str())).unwrap_or(name);
    format!("{digits}{}", word.chars().take(4 - digits.chars().count().min(3)).collect::<String>())
}

/// How many keys stand in a row of the keypad, how tall a key is, and the room between keys.
const KEYS_ACROSS: usize = 6;
const KEY_HEIGHT: f32 = 30.0;
const KEY_GAP: f32 = 4.0;

/// How a key of the keypad is drawn: the button grey with its words in ink when the Bible has
/// what it stands for, darker with faint words when not; the one chosen in the lighter grey of
/// every choice that is on, with its faint inner edge.
fn key(ui: &egui::Ui, id: egui::Id, rect: Rect, text: &str, has: bool, chosen: bool) -> egui::Response {
    let response = ui.interact(rect, id, Sense::click());
    let painter = ui.painter();
    let down = response.is_pointer_button_down_on();
    // Pressed, it gives a little, as a flat key does.
    let face = if down { rect.shrink(0.6) } else { rect };
    if chosen {
        crate::studio::paint_flat(painter, face, 6.0, Flat::On, response.hovered());
    } else {
        let fill = match (has, response.hovered()) {
            (true, true) => BUTTON_HOVER,
            (true, false) => BUTTON,
            (false, true) => BUTTON,
            (false, false) => ROW_HOVER,
        };
        painter.rect_filled(face, 6.0, fill);
    }
    let ink = if has || response.hovered() { TEXT } else { TEXT_FAINT };
    painter.text(face.center(), Align2::CENTER_CENTER, text, fixed_semibold(11.0), ink);
    response
}

/// A block of keys, six to a row, `count` of them at the next free place; `each(index, rect)`
/// draws the one at `index` when it is in view. The key at `bring` is scrolled into view, in
/// view or not.
fn key_grid(ui: &mut egui::Ui, count: usize, bring: Option<usize>, mut each: impl FnMut(&mut egui::Ui, usize, Rect)) {
    let width = ui.available_width();
    let wide = (width - KEY_GAP * (KEYS_ACROSS - 1) as f32) / KEYS_ACROSS as f32;
    let rows = count.div_ceil(KEYS_ACROSS);
    let height = rows as f32 * KEY_HEIGHT + rows.saturating_sub(1) as f32 * KEY_GAP;
    let block = ui.allocate_space(vec2(width, height)).1;
    for index in 0..count {
        let (row, column) = (index / KEYS_ACROSS, index % KEYS_ACROSS);
        let corner = block.min + vec2(column as f32 * (wide + KEY_GAP), row as f32 * (KEY_HEIGHT + KEY_GAP));
        let rect = Rect::from_min_size(corner, vec2(wide, KEY_HEIGHT));
        if bring == Some(index) {
            ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
        }
        if ui.is_rect_visible(rect) {
            each(ui, index, rect);
        }
    }
}

/// The keypad: every book as a key (the Old Testament, a little room, the New), then the
/// chapters of the book open, then the verses of the chapter open, all one click away. Books
/// are named in the operator's language; chapters and verses are numbered as the page's Bible
/// numbers them, so the key lit agrees with the title. Returns what was clicked.
fn keypad(ui: &mut egui::Ui, page: &mut BiblePage, numbers: &Numbers) -> Option<Choice> {
    let names = page.names_language();
    let (bible, shown) = (numbers.reader.as_ref(), numbers.shown);
    let scroll = std::mem::take(&mut page.list_scroll);
    let shift = ui.input(|input| input.modifiers.shift);
    let (open_book, open_chapter) = (page.list_book, page.list_chapter);
    let new_testament = sp_bible::BOOKS.iter().position(|book| book.code == "MAT").unwrap_or(39);
    let mut clicked = None;
    egui::ScrollArea::vertical().id_salt("bible keypad").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        egui::Frame::new().inner_margin(egui::Margin { left: 8, right: 8, top: 0, bottom: 14 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let keys = book_keys(&names);
            for (testament, books) in [(0, 0..new_testament), (1, new_testament..sp_bible::BOOKS.len())] {
                if testament == 1 {
                    ui.add_space(KEY_GAP + 5.0 + KEY_GAP);
                }
                let first = books.start;
                key_grid(ui, books.len(), None, |ui, at, rect| {
                    let book = first + at;
                    let name = sp_bible::book_name(book, &names);
                    let response = key(
                        ui,
                        list_row_id(("book", book)),
                        rect,
                        &keys[book],
                        numbers.lead.chapter_count(book) > 0,
                        book == open_book,
                    );
                    // A key shows the book's short name: its whole name always shows.
                    let book_hint = t("quickhelp.bible.book", "Open this book\u{2019}s chapters.");
                    if response.full_name_and_hint(book_hint, Some(name)).clicked() {
                        clicked = Some(Choice::Book(book));
                    }
                });
            }
            // The chapters of the book open.
            let chapters = bible.chapter_count(open_book);
            let open_name = sp_bible::book_name(open_book, &names);
            section_heading(ui, &tf("biblepage.keypad.chapter", "{book} \u{b7} chapter", &[("book", open_name)]), None);
            // Opened on the chapter chosen.
            let bring = (scroll && open_chapter > 0).then(|| usize::from(open_chapter) - 1);
            key_grid(ui, usize::from(chapters), bring, |ui, at, rect| {
                let chapter = at as u16 + 1;
                let chosen = chapter == open_chapter;
                if key(ui, list_row_id(("chapter", chapter)), rect, &chapter.to_string(), true, chosen)
                    .hint(t("quickhelp.bible.chapter", "Open this chapter."))
                    .clicked()
                {
                    clicked = Some(Choice::Chapter(chapter));
                }
            });
            // The verses of the chapter open: Shift takes the passage from the verse clicked
            // before; a double-click puts the verse on screen.
            let verses = if open_chapter == 0 || open_chapter > chapters {
                0
            } else {
                bible.last_verse(open_book, open_chapter)
            };
            section_heading(
                ui,
                t("biblepage.keypad.verse", "Verse"),
                Some(tk("biblepage.keypad.passage", " \u{b7} \u{21e7} for a passage")),
            );
            key_grid(ui, usize::from(verses), None, |ui, at, rect| {
                let verse = at as u16 + 1;
                let here = (open_book, open_chapter, verse);
                let chosen = shown.is_some_and(|range| {
                    (range.start.book, range.start.chapter, range.start.verse) <= here
                        && here <= (range.end.book, range.end.chapter, range.end.verse)
                });
                let response = key(ui, list_row_id(("verse", verse)), rect, &verse.to_string(), true, chosen)
                    .hint(t("biblepage.keypad.verse.hint", "Click to pick. Double-click to put it on screen."));
                if response.double_clicked() {
                    clicked = Some(Choice::Verse { verse, shift: false, double: true });
                } else if response.clicked() {
                    clicked = Some(Choice::Verse { verse, shift, double: false });
                }
            });
        });
    });
    clicked
}

/// A section's heading in the keypad, in small capitals with room above it: "Psalms ·
/// chapter", and a fainter note after it (its key and English), in its short form when the
/// usual words don't fit after the heading.
fn section_heading(ui: &mut egui::Ui, text: &str, note: Option<(&'static str, &'static str)>) {
    let width = ui.available_width();
    ui.add_space(14.0);
    let (row, _) = ui.allocate_exact_size(vec2(width, 23.5), Sense::hover());
    let said = cap(ui, pos2(row.min.x, row.min.y + 7.75), Align2::LEFT_CENTER, text, TEXT_DIM);
    if let Some((key, english)) = note {
        let clip = Rect::from_min_max(pos2(said.max.x, row.min.y), row.max);
        let note = crate::studio::within(ui, key, english, fixed_semibold(11.5), 0.2, clip.width(), true);
        let galley = crate::studio::spaced(ui, &note, fixed_semibold(11.5), TEXT_FAINT, 0.2);
        ui.painter().with_clip_rect(clip).galley(
            pos2(said.max.x, said.center().y - galley.size().y / 2.0),
            galley,
            TEXT_FAINT,
        );
    }
}

/// Every book's key in a language, worked out once for each language.
fn book_keys(language: &str) -> &'static [String] {
    static KEYS: std::sync::OnceLock<[Vec<String>; 5]> = std::sync::OnceLock::new();
    let all = KEYS.get_or_init(|| {
        ["en", "ru", "uk", "de", "es"]
            .map(|language| (0..sp_bible::BOOKS.len()).map(|book| book_key(book, language)).collect())
    });
    match language {
        "ru" => &all[1],
        "uk" => &all[2],
        "de" => &all[3],
        "es" => &all[4],
        _ => &all[0],
    }
}

/// One of the lists: a column of its own that scrolls.
fn in_column(ui: &mut egui::Ui, id: &str, rect: Rect, add: impl FnOnce(&mut egui::Ui)) {
    let mut column = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(Align::Min)));
    column.set_clip_rect(rect.intersect(ui.clip_rect()));
    egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, false]).max_height(rect.height()).show(
        &mut column,
        |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.set_width(rect.width());
            add(ui);
            ui.add_space(8.0);
        },
    );
}

/// The chapter or verse list: its heading kept over it, the numbers scrolling under.
fn numbers_column(ui: &mut egui::Ui, id: &str, rect: Rect, heading: &str, add: impl FnOnce(&mut egui::Ui, f32)) {
    list_heading(ui, pos2(rect.center().x, rect.min.y + 14.0), Align2::CENTER_BOTTOM, heading);
    let below = Rect::from_min_max(pos2(rect.min.x, rect.min.y + 18.0), rect.max);
    in_column(ui, id, below, |ui| {
        let width = ui.available_width();
        add(ui, width);
    });
}

/// The History side: the passages that were on screen, newest first, each named in the
/// operator's language; a click looks one up again, as the page makes any passage. Returns the
/// slide to pick (its first verse) when one was looked up.
fn history(ui: &mut egui::Ui, page: &mut BiblePage, live: Option<usize>) -> Option<usize> {
    ui.add_space(14.0);
    if page.history.is_empty() {
        ui.add(
            egui::Label::new(
                egui::RichText::new(t(
                    "biblepage.history.empty",
                    "Passages that were on screen are listed here, newest first.",
                ))
                .size(13.0)
                .color(TEXT_DIM),
            )
            .wrap(),
        );
        return None;
    }
    // Only Bibles read already: reading one here would hold the window. A row that needs another
    // shows its passage as it was kept until that has been read on a thread of its own.
    let (places, _) = page.in_use();
    let in_use: Vec<Arc<Bible>> =
        places.iter().filter_map(|at| page.shelf.read_so_far(*at)?.as_ref().ok().cloned()).collect();
    let in_use: Vec<&Bible> = in_use.iter().map(|bible| bible.as_ref()).collect();
    let mut to_read: Vec<usize> = places.into_iter().filter(|at| page.shelf.read_so_far(*at).is_none()).collect();
    let all_read = to_read.is_empty();
    let language = page.names_language();
    let today = jiff::ZonedDateTime::now().date();
    let mut chosen = None;
    let mut clear = false;
    egui::ScrollArea::vertical().id_salt("bible history").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let width = ui.available_width();
        for (at, entry) in page.history.iter().enumerate() {
            let rect = ui.allocate_space(vec2(width, 34.0)).1;
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let response = ui.interact(rect, egui::Id::unique(("bible history row", at)), Sense::click());
            if response.hovered() {
                ui.painter().rect_filled(rect, 7.0, ROW_HOVER);
            }
            let when = ui.painter().text(
                pos2(rect.max.x - 10.0, rect.center().y),
                Align2::RIGHT_CENTER,
                crate::home::history_when(&entry.at, today),
                fixed(11.0),
                TEXT_FAINT,
            );
            // Named in the operator's language and its numbering, from what it was counted in.
            // Its own Bible may no longer be in use.
            let kept_in = entry.kept_in();
            let own_at = kept_in.as_ref().and_then(|kept_in| page.shelf.position(kept_in.bible.as_deref()?));
            let own = own_at.map(|at| page.shelf.read_so_far(at));
            if let (Some(at), Some(None)) = (own_at, own) {
                to_read.push(at);
            }
            let name = match in_use.first() {
                Some(lead) if all_read && !matches!(own, Some(None)) => {
                    let own = own.flatten().and_then(|own| own.as_ref().ok());
                    let counted = kept_in
                        .as_ref()
                        .map_or((*lead).into(), |kept_in| kept_in.among(&entry.passage, own.map(Arc::as_ref), &in_use));
                    crate::bible::named_in(&entry.passage, counted, &language, &in_use, true)
                }
                _ => entry.passage.clone(),
            };
            let ink = if response.hovered() { TEXT } else { TEXT_DIM };
            let galley = one_line(ui, &name, FontId::proportional(13.5), ink, when.min.x - 8.0 - rect.min.x - 10.0);
            ui.painter().galley(pos2(rect.min.x + 10.0, rect.center().y - galley.size().y / 2.0), galley, ink);
            if response.clicked() {
                chosen = Some((entry.passage.clone(), kept_in));
            }
        }
        ui.add_space(10.0);
        let rect = ui.allocate_space(vec2(width, 30.0)).1;
        let clear_words = t("biblepage.history.clear", "Clear history");
        let wide = crate::studio::flat_button_width(ui, &[clear_words], &FontId::proportional(12.5), 13.0);
        let button = Rect::from_min_size(rect.min, vec2(wide, 30.0));
        if flat_button(
            ui,
            button,
            egui::Id::unique("bible history clear"),
            clear_words,
            FontId::proportional(12.5),
            Flat::Plain,
            true,
        )
        .clicked()
        {
            clear = true;
        }
    });
    if clear {
        page.history.clear();
        page.history_changed = true;
    }
    page.read_soon(&to_read);
    let (passage, kept_in) = chosen?;
    // Kept as it was on screen, in its numbering; the field says it in the operator's language.
    page.found.clear();
    page.open_kept(passage, kept_in, live);
    page.pending.is_some().then(|| page.passage_slides().start)
}

/// One verse of the chapter on the page: its words, where it stands and how tall it is. Its
/// text is laid out again when it is drawn, through the toolkit's own cache: a laid-out text
/// points into the font atlas, which the toolkit may clear between frames.
struct Line {
    /// The verse as the page's Bible numbers it (its number at the left), and as the first
    /// translation numbers it (its slide, and whether it is on screen).
    verse: VerseRef,
    lead: VerseRef,
    words: String,
    /// The same verse in the second Bible read, under it, with its own reference when that
    /// Bible numbers it otherwise ("Псалом 22:1" under Psalm 23:1), and how tall the first
    /// Bible's words are, so the second's can be put under them.
    under: Option<String>,
    under_note: Option<String>,
    words_height: f32,
    top: f32,
    height: f32,
    /// Its slides, when those made for the passage have it: usually one, several when it is too
    /// long for one, and one it shares with other verses when the passage isn't a slide a verse.
    slide: Option<std::ops::Range<usize>>,
    /// Part of the passage asked for: lit.
    asked: bool,
}

impl Line {
    /// Whether that slide has this verse, or a part of it.
    fn has(&self, slide: usize) -> bool {
        self.slide.as_ref().is_some_and(|slides| slides.contains(&slide))
    }
}

/// What the page was laid out from, so it is laid out again only when one of them changes.
#[derive(Clone, Debug, Default, PartialEq)]
struct Made {
    shown: String,
    deck: String,
    verses: Vec<(VerseRef, usize)>,
    choices: String,
    bibles: (usize, Option<usize>),
    width: i32,
    /// The display's scale: the text is measured again on a display of another density.
    pixels_per_point: i32,
}

/// The page's chapter laid out once for the passage, the Bibles read and the width, so a long
/// chapter costs nothing to draw again: only the verses in view are painted.
#[derive(Default)]
pub struct PageCache {
    made: Option<Made>,
    lines: Vec<Line>,
    height: f32,
    /// The chapter, as the first translation numbers it.
    chapter: Option<(usize, u16)>,
    /// How many slides were made for the passage, as the page worked them out: a slide index is
    /// put on screen only while the place holds that many.
    slides: usize,
    /// Every verse of the chapter has a slide (made a slide a verse).
    every_verse: bool,
}

/// A verse as the page shows it, for a test: its number, its words, and the second Bible's own
/// reference for it.
#[cfg(test)]
pub type PageRow = (u16, String, Option<String>);

#[cfg(test)]
impl PageCache {
    /// The verses lit as the passage, and those with a slide, as last laid out.
    pub fn verses(&self) -> (Vec<u16>, Vec<u16>) {
        let lit = self.lines.iter().filter(|line| line.asked).map(|line| line.verse.verse).collect();
        let with_slides = self.lines.iter().filter(|line| line.slide.is_some()).map(|line| line.verse.verse).collect();
        (lit, with_slides)
    }

    /// The chapter laid out (as the page numbers it), and each verse's number, words, and the
    /// second Bible's own reference for it when it numbers it otherwise.
    pub fn rows(&self) -> (Option<(usize, u16)>, Vec<PageRow>) {
        let rows = self.lines.iter().map(|line| (line.verse.verse, line.words.clone(), line.under_note.clone()));
        (self.chapter, rows.collect())
    }
}

impl std::fmt::Debug for PageCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PageCache").field("made", &self.made).field("lines", &self.lines.len()).finish()
    }
}

/// The room round a verse on the page, and the column its number takes.
const PAD_X: f32 = 12.0;
const PAD_Y: f32 = 9.0;
const NUMBER_COLUMN: f32 = 30.0;
const NUMBER_GAP: f32 = 8.0;

/// The Bibles the page reads, by their places on the shelf: the one in the operator's language
/// first, then the first other Bible in use, if any.
pub fn page_bibles(page: &BiblePage) -> Option<(usize, Option<usize>)> {
    let (places, languages) = page.in_use();
    let language = page.names_language();
    let first = languages.iter().position(|have| *have == language).unwrap_or(0);
    let reader = *places.get(first)?;
    let second = places.iter().copied().find(|place| *place != reader);
    Some((reader, second))
}

/// Lays the chapter out for the page, when what it depends on has changed.
fn lay_out(ui: &egui::Ui, page: &mut BiblePage, width: f32) {
    let Some(bibles) = page_bibles(page) else {
        page.page.made = None;
        page.page.lines.clear();
        return;
    };
    let pixels_per_point = (ui.ctx().pixels_per_point() * 100.0).round() as i32;
    let held = page.held[page.showing].clone();
    let made = Made {
        shown: page.shown.clone(),
        deck: held.deck.clone(),
        verses: held.verses.clone(),
        choices: page.choices(),
        bibles,
        width: width.round() as i32,
        pixels_per_point,
    };
    if page.page.made.as_ref() == Some(&made) {
        return;
    }
    let break_on = page.options.break_on_new_verse;
    let mut lines = Vec::new();
    let mut chapter = None;
    let mut slides = 0;
    let mut top = 0.0;
    if let (Some((lead, range)), Ok(reader)) = (shown_range(page), page.shelf.get(bibles.0)) {
        let second = bibles.1.and_then(|at| page.shelf.get(at).ok());
        // The chapter, numbered as the page's Bible numbers it (the first Bible's, when the
        // page's Bible lacks it).
        let there = crate::bible::renumber(range, &*lead, &*reader);
        let (book, number) = (there.start.book, there.start.chapter);
        let whole = Range {
            start: VerseRef { book, chapter: number, verse: 1 },
            end: VerseRef { book, chapter: number, verse: sp_bible::LAST },
        };
        let (numbered_by, whole) = if reader.verses(whole).is_empty() {
            let (book, number) = (range.start.book, range.start.chapter);
            let start = VerseRef { book, chapter: number, verse: 1 };
            (lead.clone(), Range { start, end: VerseRef { verse: sp_bible::LAST, ..start } })
        } else {
            (reader.clone(), whole)
        };
        chapter = Some((whole.start.book, whole.start.chapter));
        // The verses the slides were made from (the chapter's round the passage, or the
        // passage's own: see `bible::page_deck`) and where each one's slides are among them.
        let held = Some(&held).filter(|held| held.passage == page.shown && !held.verses.is_empty());
        let places = held.map_or(&[][..], |held| held.verses.as_slice());
        slides = held.map_or(0, |held| held.count);
        let text_width = page_text_width(width);
        let number = ui.fonts_mut(|fonts| fonts.layout_no_wrap("0".to_owned(), fixed_semibold(12.0), TEXT)).size().y;
        for (verse, words) in numbered_by.verses(whole) {
            let words = words.to_owned();
            let at_lead = sp_bible::convert(verse, &*numbered_by, &*lead);
            // The second Bible's words, with its own reference when it numbers the verse
            // otherwise.
            let (under, under_note) = second
                .as_ref()
                .and_then(|second| {
                    let there = sp_bible::convert(verse, &*numbered_by, &**second);
                    // Where two verses meet one (the Synodal's two title verses and the King
                    // James's first), it goes under the one that is its own counterpart, once.
                    if sp_bible::convert(there, &**second, &*numbered_by) != verse {
                        return None;
                    }
                    let words = second.verse(there)?.to_owned();
                    let language = crate::bible_language::language_of(&second.info.language);
                    let note = ((there.chapter, there.verse) != (verse.chapter, verse.verse))
                        .then(|| sp_bible::reading_label(&language, there, there));
                    Some((Some(words), note))
                })
                .unwrap_or((None, None));
            let words_height = page_text(ui, &words, false, text_width, None).size().y;
            let under_height = under
                .as_ref()
                .map_or(0.0, |under| 3.0 + page_text(ui, under, true, text_width, under_note.as_deref()).size().y);
            let height = 2.0 * PAD_Y + (words_height + under_height).max(number + 7.0);
            // Its slides: up to the first of the next verse that begins on another slide.
            let slide = places.iter().find(|(place, _)| *place == at_lead).map(|(_, first)| {
                let next = places.iter().map(|(_, slide)| *slide).find(|slide| slide > first);
                *first..next.unwrap_or(slides)
            });
            let asked = range.start <= at_lead && at_lead <= range.end;
            lines.push(Line {
                verse,
                lead: at_lead,
                words,
                under,
                under_note,
                words_height,
                top,
                height,
                slide,
                asked,
            });
            top += height;
        }
    }
    let every_verse = break_on && !lines.is_empty() && lines.iter().all(|line| line.slide.is_some());
    page.page = PageCache { made: Some(made), lines, height: top, chapter, slides, every_verse };
}

/// How wide a verse's words are on a page `width` wide.
fn page_text_width(width: f32) -> f32 {
    (width - 2.0 * PAD_X - NUMBER_COLUMN - NUMBER_GAP).max(80.0)
}

/// A verse's words laid out in the book face, wrapped to `width`: the first Bible's large, the
/// second's (`under`) smaller, after its own reference in small faint figures when it has one
/// (`note`). Through the toolkit's cache, so a verse in view costs a lookup.
fn page_text(ui: &egui::Ui, text: &str, under: bool, width: f32, note: Option<&str>) -> Arc<Galley> {
    let (size, line) = if under { (15.0, 22.5) } else { (19.0, 28.5) };
    let mut job = LayoutJob::default();
    if let Some(note) = note {
        let format =
            TextFormat { font_id: fixed(11.0), color: TEXT_FAINT, line_height: Some(line), ..TextFormat::default() };
        job.append(&format!("{note}  "), 0.0, format);
    }
    job.append(
        text,
        0.0,
        TextFormat {
            font_id: crate::studio::reading(size),
            color: Color32::PLACEHOLDER,
            line_height: Some(line),
            ..TextFormat::default()
        },
    );
    job.wrap.max_width = width;
    ui.fonts_mut(|fonts| fonts.layout_job(job))
}

/// The words at the foot of the page when every verse of the chapter has a slide; set to a
/// double-click (`double`, Settings › Keys), that a verse takes two clicks.
fn page_note(double: bool) -> &'static str {
    if double {
        return t(
            "biblepage.note.page.double",
            "Click a verse to pick it; click it again to put it on screen. Space and the arrows go on through the chapter.",
        );
    }
    t("biblepage.note.page", "Click a verse to put it on screen. Space and the arrows go on through the chapter.")
}

/// The words at the foot of the page when not every verse of the chapter has a slide; set to a
/// double-click (`double`), that the passage takes two clicks.
fn passage_note(double: bool) -> &'static str {
    if double {
        return t(
            "biblepage.note.passage.double",
            "Click the passage to pick it; click it again to put it on screen. A verse outside it is looked up instead.",
        );
    }
    t("biblepage.note.passage", "Click the passage to put it on screen; a verse outside it is looked up instead.")
}

/// The page: the passage's chapter to read, a verse to a row with the same verse in the second
/// Bible under it, the passage's verses brighter. The verse on screen is tinted orange, the one
/// picked for Enter has a well and a ring. A click on a verse with a slide (any verse of the
/// chapter, with a slide a verse; the passage, made into one slide) puts that slide on screen,
/// as a click on the slide does (set to a double-click, the first click picks it and the second
/// puts it on); a click on a verse with none looks it up, with Shift the
/// passage from the verse clicked before, and picks it. Only the verses in view are drawn.
pub fn page_view(ui: &mut egui::Ui, show: &Show, state: &mut HomeState, commands: &mut Vec<Command>) {
    let live = show.live().map(|at| at.presentation);
    let width = ui.available_width();
    lay_out(ui, &mut state.bible, width);
    let slot = state.bible.slots.map(|slots| slots[state.bible.showing]);
    // The slides are there to put on screen only once the show holds those made for the
    // passage, as the page worked them out (so an index can never put up another verse).
    let slides = state.bible.page.slides;
    let deck = &state.bible.held[state.bible.showing].deck;
    let held = slot.filter(|slot| {
        show.presentations().get(*slot).is_some_and(|passage| {
            passage.title == *deck && passage.slide_count() > 0 && passage.slide_count() == slides
        })
    });
    let picked = state.pick(show).filter(|at| Some(at.presentation) == held).map(|at| at.slide);
    let on_screen = live_range(show, &mut state.bible);
    let chapter = state.bible.page.chapter;
    let mut clicked: Option<(VerseRef, Option<usize>)> = None;
    let shift = ui.input(|input| input.modifiers.shift);
    let follow_pick = state.pick_scroll > 0;
    let live_seen = show.live();
    let follow_live = live_seen != state.bible.page_live_seen;
    state.bible.page_live_seen = live_seen;
    let note_height = 72.0;
    let double_mode = state.slide_click() == crate::key_table::SlideClick::Double;
    let mut area = egui::ScrollArea::vertical()
        .id_salt("bible page")
        .min_scrolled_height(0.0)
        .animated(false)
        .auto_shrink([false, false]);
    let lines = &state.bible.page.lines;
    let centre = state.bible.search_centre;
    let height = ui.available_height();
    let total = state.bible.page.height + note_height;
    let search_jump = centre.filter(|centre| centre.shown_in != Some(crate::home::BibleView::Page));
    let target_slide = picked.or(search_jump.map(|centre| centre.slide));
    let target_verse = search_jump.filter(|centre| target_slide == Some(centre.slide)).and_then(|centre| centre.verse);
    let target = if search_jump.is_some() || (follow_pick && (centre.is_none() || picked.is_some())) {
        lines
            .iter()
            .find(|line| target_verse == Some(line.lead))
            .or_else(|| lines.iter().find(|line| target_slide.is_some_and(|slide| line.has(slide))))
            .or_else(|| lines.iter().find(|line| line.asked))
    } else {
        None
    };
    let followed = target.is_some();
    if let Some(line) = target {
        // Only by scrolling: near the top or the end the page stops there, and no space is added.
        let offset = (line.top + line.height / 2.0 - height / 2.0).clamp(0.0, (total - height).max(0.0));
        area = crate::studio::scroll_at(ui, ui.make_persistent_id(egui::IdSalt::new("bible page")), area, offset);
        if let Some(centre) = search_jump {
            state.bible.search_centre =
                Some(crate::home::BibleSearchCentre { shown_in: Some(crate::home::BibleView::Page), ..centre });
        }
    }
    area.show_viewport(ui, |ui, viewport| {
        let cache = &state.bible.page;
        ui.set_height(total);
        let origin = ui.max_rect().min;
        let painter = ui.painter().clone();
        // The first verse in view, found by halving: rows differ in height.
        let first = cache.lines.partition_point(|line| line.top + line.height < viewport.min.y);
        let row_rect = |line: &Line| Rect::from_min_size(origin + vec2(0.0, line.top), vec2(width, line.height));
        for line in &cache.lines[first..] {
            if line.top > viewport.max.y {
                break;
            }
            let rect = row_rect(line);
            let response = ui.interact(rect, egui::Id::unique(("bible page verse", line.verse.verse)), Sense::click());
            let in_passage = line.asked;
            let is_live = on_screen.is_some_and(|range| range.start <= line.lead && line.lead <= range.end);
            let is_picked = picked.is_some_and(|picked| line.has(picked));
            if is_live {
                painter.rect_filled(rect, 10.0, TALLY.gamma_multiply(0.2));
            } else if is_picked {
                painter.rect_filled(rect, 10.0, CARD);
            } else if response.hovered() {
                painter.rect_filled(rect, 10.0, ROW_HOVER);
            }
            // (Set to a double-click, on the orange too: a click may pick the verse on screen while
            // its words are hidden, or the first slide of a long verse whose second is up.)
            if is_picked && (double_mode || !is_live) {
                painter.rect_stroke(rect, 10.0, Stroke::new(1.5, TEXT_DIM), StrokeKind::Inside);
            }
            let bright = in_passage || is_live || is_picked || response.hovered();
            let (number_ink, words_ink, under_ink) = match (is_live, bright) {
                (true, _) => (TALLY, TEXT, TEXT_DIM),
                (false, true) => (TEXT, TEXT, TEXT_DIM),
                (false, false) => (TEXT_FAINT, TEXT_DIM, TEXT_FAINT),
            };
            let left = rect.min.x + PAD_X;
            painter.text(
                pos2(left, rect.min.y + PAD_Y + 7.0),
                Align2::LEFT_TOP,
                line.verse.verse,
                fixed_semibold(12.0),
                number_ink,
            );
            let text_left = left + NUMBER_COLUMN + NUMBER_GAP;
            let text_width = page_text_width(width);
            painter.galley(
                pos2(text_left, rect.min.y + PAD_Y),
                page_text(ui, &line.words, false, text_width, None),
                words_ink,
            );
            if let Some(under) = &line.under {
                let y = rect.min.y + PAD_Y + line.words_height + 3.0;
                let note = line.under_note.as_deref();
                painter.galley(pos2(text_left, y), page_text(ui, under, true, text_width, note), under_ink);
            }
            if response.clicked() {
                clicked = Some((line.verse, line.slide.as_ref().map(|slides| slides.start)));
            }
        }
        // A verse just put on screen is also kept in sight.
        if !followed
            && follow_live
            && let Some(range) = on_screen
            && let Some(rect) =
                cache.lines.iter().find(|line| range.start <= line.lead && line.lead <= range.end).map(row_rect)
            && !ui.clip_rect().contains_rect(rect)
        {
            ui.scroll_to_rect_animation(rect, None, egui::style::ScrollAnimation::none());
        }
        if !cache.lines.is_empty() {
            let note = Rect::from_min_size(origin + vec2(PAD_X, cache.height + 18.0), vec2(width - 2.0 * PAD_X, 40.0));
            let words = if cache.every_verse { page_note(double_mode) } else { passage_note(double_mode) };
            let galley = ui.fonts_mut(|fonts| {
                fonts.layout(words.to_owned(), FontId::proportional(13.0), TEXT_FAINT, note.width())
            });
            painter.galley(note.min, galley, TEXT_FAINT);
        }
    });
    if followed {
        state.pick_scroll = 0;
    } else if follow_pick {
        state.pick_scroll -= 1;
        ui.ctx().request_repaint();
    }
    let Some((verse, slide)) = clicked else { return };
    state.bible.verse_clicked();
    match (slide, held) {
        // A verse with a slide: its slide on screen, as a click on the slide does. The passage
        // stays as it is. Set to a double-click (Settings › Keys), the first click picks its
        // slide, for Enter or a second click, which puts it on.
        (Some(slide), Some(slot)) => {
            let here = SlideRef { presentation: slot, slide };
            let does = state.verse_click_does(show, here);
            state.picked = None;
            match does {
                crate::key_table::ClickDoes::Show => commands.push(Command::GoTo(here)),
                crate::key_table::ClickDoes::Pick => {
                    state.set_pick(show, here, true);
                    state.set_pick_clicked(true);
                    // It is in view: the page stays where it is.
                    state.pick_scroll = 0;
                }
                crate::key_table::ClickDoes::Nothing => {}
            }
        }
        // A verse with none: looked up, and picked for Enter.
        _ => {
            if let Some((book, number)) = chapter {
                // Another chapter: the verse a Shift-click runs from was of the one before.
                if (book, number) != (state.bible.list_book, state.bible.list_chapter) {
                    state.bible.list_from = None;
                }
                (state.bible.list_book, state.bible.list_chapter) = (book, number);
            }
            let choice = Choice::Verse { verse: verse.verse, shift, double: false };
            if let Some((slide, _)) = choose(&mut state.bible, choice, live)
                && state.pick_made_verse(show, slide)
            {
                state.set_pick_clicked(true);
            }
        }
    }
}

/// The verses on screen, as the first translation numbers them, when what is on screen is a
/// Bible passage: read from the name of its slide (each Bible slide is named by its verses,
/// with the Bible's short name after them in brackets when Options asks for it).
fn live_range(show: &Show, page: &mut BiblePage) -> Option<Range> {
    let live = show.live()?;
    page.places().contains(&live.presentation).then_some(())?;
    let (group, _) = show.presentations().get(live.presentation)?.slide(live.slide)?;
    let lead = page.lead().and_then(|lead| page.shelf.get(lead).ok())?;
    sp_bible::parse_reference_in(verses_named(&group.name), &lead.info.language).ok()
}

/// The verses a Bible slide's name gives: "John 3:16 (KJV)" is John 3:16.
fn verses_named(name: &str) -> &str {
    match name.strip_suffix(')').and_then(|name| name.rsplit_once(" (")) {
        Some((verses, _)) => verses,
        None => name,
    }
}

/// The title over the page or the slides: the passage asked for, in the operator's language,
/// whole chapters by their numbers alone ("John 3", "Psalm 23", "Psalms 23–24"), and the short
/// names of the Bibles read.
pub fn title(page: &mut BiblePage) -> Option<(String, String)> {
    let (lead, range) = shown_range(page)?;
    // Judged and numbered as the operator's language numbers (see `bible::numbering_of`).
    let counted = page.page_bible_for(range.start.book).unwrap_or_else(|| lead.clone());
    let range = crate::bible::renumber(range, &*lead, &*counted);
    let whole = range.start.verse == 1
        && range.start.book == range.end.book
        && range.end.verse >= counted.last_verse(range.end.book, range.end.chapter);
    let (book, from, to) = (range.start.book, range.start.chapter, range.end.chapter);
    let words = match (whole, from == to) {
        (true, true) => format!("{} {from}", sp_bible::reading_book_name(book, &page.names_language(), true)),
        (true, false) => {
            format!("{} {from}\u{2013}{to}", sp_bible::reading_book_name(book, &page.names_language(), false))
        }
        (false, _) => page.reading.clone(),
    };
    let (reader, second) = page_bibles(page)?;
    let short = |at: usize| page.shelf.bibles.get(at).map_or(String::new(), |bible| bible.short.clone());
    let pill = match second {
        Some(second) => format!("{} + {}", short(reader), short(second)),
        None => short(reader),
    };
    Some((words, pill))
}

/// Draws the title line: the words large, then the pill of the Bibles read.
pub fn paint_title(ui: &mut egui::Ui, words: &str, pill: &str) {
    let width = ui.available_width();
    let (row, _) = ui.allocate_exact_size(vec2(width, 55.0), Sense::hover());
    let middle = row.min.y + 10.0 + 17.5;
    let galley = crate::studio::spaced(ui, words, semibold(26.0), TEXT, -0.8);
    let title = Align2::LEFT_CENTER.anchor_size(pos2(row.min.x, middle), galley.size());
    ui.painter().with_clip_rect(row).galley(title.min, galley, TEXT);
    if !pill.is_empty() {
        let galley = crate::studio::spaced(ui, &pill.to_uppercase(), fixed_semibold(11.0), TEXT_DIM, 0.7);
        let pill_rect =
            Rect::from_min_size(pos2(title.max.x + 12.0, middle - 10.5), vec2(galley.size().x + 18.0, 21.0));
        ui.painter().rect_filled(pill_rect, 10.5, CARD);
        ui.painter().galley(pos2(pill_rect.min.x + 9.0, middle - galley.size().y / 2.0), galley, TEXT_DIM);
    }
}

/// How tall the line over the verses found is: how many there are, and Close.
pub(crate) const FOUND_HEAD: f32 = 30.0;
/// How far in from the left of its line the count of the verses found starts.
pub(crate) const FOUND_PAD: f32 = PAD_X;

/// The line over the verses found, in `head`: how many there are, then Close, as wide as its
/// word needs and never narrower than in English. Returns whether Close was clicked.
pub(crate) fn found_head(ui: &egui::Ui, head: Rect, count: usize) -> bool {
    let words = tn("biblepage.found.verses", count as u64, "{n} verse", "{n} verses", &[]);
    let font = FontId::proportional(11.5);
    let close_words = t("biblepage.found.close", "Close");
    let close_width = crate::studio::flat_button_width(ui, &[close_words], &font, 10.0).max(52.0);
    let said = cap(ui, pos2(head.min.x + PAD_X, head.center().y), Align2::LEFT_CENTER, &words, TEXT_DIM);
    let close = Rect::from_min_size(pos2(said.max.x + 12.0, head.center().y - 12.0), vec2(close_width, 24.0));
    flat_button(ui, close, egui::Id::unique("bible found close"), close_words, font, Flat::Plain, true)
        .hint(t("biblepage.found.close.hint", "Back to the passage"))
        .clicked()
}

/// How a verse found is named over its words: with its Bible after it when the verses found are
/// from more than one.
pub(crate) fn found_name(page: &crate::home::BiblePage, found: &crate::bible::FoundVerse) -> String {
    let mixed = page.found.iter().any(|other| other.bible != page.found[0].bible);
    if mixed { format!("{} \u{b7} {}", found.reference, found.bible) } else { found.reference.clone() }
}

/// Verses found by words (typed in the reference field, or by `sp bible search`), in place of
/// the page: each opens as its verse with a click (picked for Enter), or as its whole chapter
/// with the verse picked. The words searched for are a little lighter than the rest of their
/// verse ([`found_line`]). Nothing goes on screen. Under Slides the verses are slides instead
/// (`home::slides::found_grid`).
pub fn found_list(ui: &mut egui::Ui, show: &Show, state: &mut HomeState) {
    let mut picked: Option<Option<(usize, bool)>> = None;
    let count = state.bible.found.len();
    let width = ui.available_width();
    // Whole chapter is as wide as its words need, never narrower than in English.
    let button_font = FontId::proportional(11.5);
    let chapter_words = t("biblepage.found.chapter", "Whole chapter");
    let chapter_width = crate::studio::flat_button_width(ui, &[chapter_words], &button_font, 10.0).max(104.0);
    egui::ScrollArea::vertical().id_salt("bible found").auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 4.0);
        let (head, _) = ui.allocate_exact_size(vec2(width, FOUND_HEAD), Sense::hover());
        if found_head(ui, head, count) {
            picked = Some(None);
        }
        for (at, found) in state.bible.found.iter().enumerate() {
            let reference = found_name(&state.bible, found);
            let (row, response) = ui.allocate_exact_size(vec2(width, 48.0), Sense::click());
            let chapter_button = Rect::from_min_size(
                pos2(row.max.x - PAD_X - chapter_width, row.center().y - 12.0),
                vec2(chapter_width, 24.0),
            );
            if response.hovered() {
                ui.painter().rect_filled(row, 10.0, ROW_HOVER);
            }
            let left = row.min.x + PAD_X;
            ui.painter().with_clip_rect(row).text(
                pos2(left, row.min.y + 15.0),
                Align2::LEFT_CENTER,
                &reference,
                fixed_semibold(12.0),
                TEXT,
            );
            let clip = Rect::from_min_max(pos2(left, row.min.y), pos2(chapter_button.min.x - 10.0, row.max.y));
            // With words to pick out, they are the lighter ones, under the pointer too (the row
            // says it is under it); a verse with none lightens whole under the pointer, as before.
            let ink = if response.hovered() && found.matched.is_empty() { TEXT } else { TEXT_DIM };
            let font = crate::studio::reading(15.0);
            let (words, _) = found_line(ui, &found.words, &found.matched, font, (ink, TEXT), clip.width());
            ui.painter().galley(pos2(left, row.min.y + 34.0 - words.size().y / 2.0), words, ink);
            let chapter = flat_button(
                ui,
                chapter_button,
                egui::Id::unique(("bible found chapter", at)),
                chapter_words,
                button_font.clone(),
                Flat::Plain,
                true,
            )
            .hint(t("biblepage.found.chapter.hint", "Open its chapter, with this verse picked"));
            if chapter.clicked() {
                picked = Some(Some((at, true)));
            } else if response.hint(t("biblepage.found.verse.hint", "Open this verse, picked for Enter")).clicked() {
                picked = Some(Some((at, false)));
            }
        }
    });
    found_picked(show, state, picked);
}

/// Does what was clicked among the verses found: Close (`Some(None)`) puts the list away; a
/// verse by its place opens as the verse alone, its first verse picked for Enter, or (`true`)
/// as its whole chapter with the verse picked in it. Nothing goes on screen.
pub(crate) fn found_picked(show: &Show, state: &mut HomeState, picked: Option<Option<(usize, bool)>>) {
    let live = show.live().map(|at| at.presentation);
    match picked {
        Some(None) => state.bible.found.clear(),
        Some(Some((at, chapter))) => {
            if let Some(found) = state.bible.found.get(at).cloned() {
                state.bible.open_found(&found, chapter, live);
                let lead = state.bible.lead().and_then(|lead| state.bible.shelf.get(lead).ok());
                let verse = lead
                    .as_ref()
                    .and_then(|lead| Some(sp_bible::parse_reference_in(&found.kept, &lead.info.language).ok()?.start));
                // The verse alone is the passage, its first verse picked; its whole chapter, the
                // verse picked in it.
                let slide = match (chapter, &lead, verse) {
                    (true, Some(_), Some(verse)) if state.bible.options.break_on_new_verse => {
                        state.bible.first_slide_of(verse).unwrap_or(0)
                    }
                    _ => state.bible.passage_slides().start,
                };
                if state.pick_made_verse(show, slide) {
                    state.bible.centre_search(slide, verse);
                }
            }
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A passage kept in a Bible no longer in use shows as it was kept until that Bible has been
    /// read on a thread of its own; then as the operator reads it.
    #[test]
    fn opening_the_history_reads_no_bible_on_the_windows_thread() {
        let ctx = crate::studio::tests::styled();
        let mut page = BiblePage { slots: Some([0, 1]), ..BiblePage::default() };
        page.rows.truncate(1);
        page.rows[0].bible = page.shelf.position("syn");
        let kept_in = crate::bible::KeptIn { numbering: sp_bible::Numbering::English, bible: Some("web".to_owned()) };
        let at = jiff::civil::date(2026, 11, 19).at(9, 0, 0, 0);
        page.note_shown("Romans 14:24", Some(kept_in), at);
        let drawn = |page: &mut BiblePage| {
            let output = ctx.run_ui(egui::RawInput::default(), |ui| {
                history(ui, page, None);
            });
            let text = |shape: &egui::epaint::ClippedShape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            };
            let words: Vec<String> = output.shapes.iter().filter_map(text).collect();
            output.drop_without_applying_deltas();
            words
        };
        let read = |page: &BiblePage| -> Vec<String> {
            let read = |at: &usize| page.shelf.read_so_far(*at).is_some();
            (0..page.shelf.bibles.len()).filter(read).map(|at| page.shelf.bibles[at].id.clone()).collect()
        };
        let wait = |page: &mut BiblePage| {
            let began = std::time::Instant::now();
            while page.read_ahead.is_some() && began.elapsed() < std::time::Duration::from_secs(30) {
                page.keep_read_ahead();
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        // The Bible in use is being read, as when the app starts.
        page.read_ahead();
        let words = drawn(&mut page);
        assert!(words.contains(&"Romans 14:24".to_owned()), "{words:?}");
        assert_eq!(read(&page), Vec::<String>::new(), "none read by the drawing");
        // The other is read after it: neither is lost.
        wait(&mut page);
        assert_eq!(read(&page), ["web", "syn"]);
        let words = drawn(&mut page);
        assert!(words.contains(&"К Римлянам 14:24".to_owned()), "{words:?}");
        assert!(page.read_ahead.is_none(), "nothing more to read");
    }

    #[test]
    fn a_double_click_puts_a_verse_on_only_when_its_first_click_picked_that_verse() {
        let mut page = BiblePage { slots: Some([2, 3]), ..BiblePage::default() };
        page.list_book = sp_bible::BOOKS.iter().position(|book| book.code == "JOH").unwrap();
        page.list_chapter = 3;
        let double = |verse| Choice::Verse { verse, shift: false, double: true };
        // The first click on verse 5, the second on verse 17 (the keys moved under the pointer
        // between them): verse 17 is picked alone, as one click picks it, and nothing goes on.
        page.list_from = Some(5);
        assert_eq!(choose(&mut page, double(17), None), Some((16, false)));
        assert_eq!(page.shown, "От Иоанна 3:17");
        assert_eq!(page.list_from, Some(17), "it is where a Shift-click runs from now");
        // Both clicks on verse 5: looked up as one click looks it up (the verse alone, its slides
        // its chapter's), and to go on screen.
        page.list_from = Some(5);
        assert_eq!(choose(&mut page, double(5), None), Some((4, true)));
        assert_eq!(page.shown, "От Иоанна 3:5");
        // No verse clicked first (both clicks seen in one slow frame, or a Shift-click before
        // it): picked, and nothing goes on.
        page.list_from = None;
        assert_eq!(choose(&mut page, double(5), None), Some((4, false)));
        assert_eq!(page.shown, "От Иоанна 3:5");
        // One slide for the whole passage: the same rule, the verse alone either way.
        page.options.break_on_new_verse = false;
        page.list_from = Some(5);
        assert_eq!(choose(&mut page, double(9), None), Some((0, false)));
        assert_eq!(choose(&mut page, double(9), None), Some((0, true)));
        assert_eq!(page.shown, "От Иоанна 3:9");
    }

    #[test]
    fn a_second_slow_click_is_known_by_the_first_translations_numbers() {
        // The King James Version's numbers, the Synodal first: its 2 Corinthians 13:12 is two
        // verses here, and the King James 1 Samuel 20:42 is two there.
        let mut page = BiblePage { slots: Some([2, 3]), ..BiblePage::default() };
        for (code, chapter, verse, shown) in
            [("2CO", 13, 12, " 13:12"), ("PSA", 13, 5, " 12:6"), ("1SA", 20, 42, " 20:42-43"), ("JOH", 3, 16, " 3:16")]
        {
            page.list_book = sp_bible::BOOKS.iter().position(|book| book.code == code).unwrap();
            page.list_chapter = chapter;
            let reader = page.page_bible_for(page.list_book).unwrap();
            assert_eq!(reader.info.id, "kjv");
            choose(&mut page, Choice::Verse { verse, shift: false, double: false }, None);
            assert!(page.shown.ends_with(shown), "{}", page.shown);
            assert!(shows_only(&mut page, verse, &reader), "{code} {chapter}:{verse}");
            assert!(!shows_only(&mut page, verse - 1, &reader), "{code} {chapter}:{verse}");
        }
        // More than the verse clicked isn't it alone.
        choose(&mut page, Choice::Verse { verse: 17, shift: true, double: false }, None);
        assert!(page.shown.ends_with(" 3:16-17"), "{}", page.shown);
        let reader = page.page_bible_for(page.list_book).unwrap();
        assert!(!shows_only(&mut page, 16, &reader) && !shows_only(&mut page, 17, &reader));
    }

    #[test]
    fn a_double_click_looks_a_verse_up_as_one_click_does_whatever_the_numberings() {
        // An English computer: the keypad and the lists count as the King James Version does, and
        // the Synodal, first, numbers the slides. Each verse, clicked once and double-clicked (its
        // first click on the same verse), makes the same passage, picks the same slide and says
        // the same; the double-click asks for Enter only when one click made something.
        let made = |code: &str, chapter: u16, verse: u16, double: bool| {
            let mut page = BiblePage { slots: Some([2, 3]), ..BiblePage::default() };
            page.list_book = sp_bible::BOOKS.iter().position(|book| book.code == code).unwrap();
            page.list_chapter = chapter;
            page.list_from = Some(verse);
            let chosen = choose(&mut page, Choice::Verse { verse, shift: false, double }, None);
            let title = page.pending.as_ref().map(|(_, passage)| (passage.title.clone(), passage.slide_count()));
            (chosen, page.shown.clone(), page.message.clone(), title)
        };
        for (code, chapter, verse) in [("JOH", 3, 5), ("PSA", 51, 5), ("ROM", 16, 25), ("2CO", 13, 14), ("ACT", 19, 41)]
        {
            let (once, twice) = (made(code, chapter, verse, false), made(code, chapter, verse, true));
            assert_eq!(
                (twice.0.map(|(slide, _)| slide), &twice.1, &twice.2, &twice.3),
                (once.0.map(|(slide, _)| slide), &once.1, &once.2, &once.3),
                "{code} {chapter}:{verse}"
            );
            assert_eq!(once.0.map(|(_, show)| show), once.0.map(|_| false), "one click puts nothing on");
            assert_eq!(twice.0.map(|(_, show)| show), once.0.map(|_| true), "{code} {chapter}:{verse}");
        }
        // Romans 16:25, at the end of chapter 14 in the Synodal: that verse alone, never its
        // chapter 16 with verse 1 picked (as opening the chapter did).
        let (chosen, shown, _, _) = made("ROM", 16, 25, true);
        assert!(chosen.is_some() && !shown.contains("16:1-"), "{shown}");
        // After its first click the lists stay on chapter 16 with the verse clicked, so the
        // second click of a double-click there counts.
        let mut page = BiblePage { slots: Some([2, 3]), ..BiblePage::default() };
        page.list_book = sp_bible::BOOKS.iter().position(|book| book.code == "ROM").unwrap();
        page.list_chapter = 16;
        choose(&mut page, Choice::Verse { verse: 25, shift: false, double: false }, None);
        assert_eq!((page.list_chapter, page.list_from), (16, Some(25)), "shown {}", page.shown);
        // 2 Corinthians 13:14 is the Synodal's 13:13, and Acts 19:41 the end of its 19:40.
        for (code, chapter, verse, there) in [("2CO", 13, 14, " 13:13"), ("ACT", 19, 41, " 19:40")] {
            let (chosen, shown, message, _) = made(code, chapter, verse, true);
            assert!(chosen.is_some() && message.is_none(), "{code} {chapter}:{verse}: {message:?}");
            assert!(shown.ends_with(there), "{shown}");
        }
    }

    /// Draws a found verse's line `width` wide and says what of it is lit, where in its words
    /// the line starts, and the line as laid out.
    fn line_of(words: &str, matched: &[std::ops::Range<usize>], width: f32) -> (Vec<String>, usize, Arc<Galley>) {
        let ctx = egui::Context::default();
        let (ink, lit) = (TEXT_DIM, TEXT);
        let mut drawn = None;
        let output = ctx.run_ui(egui::RawInput::default(), |ui| {
            drawn = Some(found_line(ui, words, matched, FontId::proportional(15.0), (ink, lit), width));
        });
        output.drop_without_applying_deltas();
        let (galley, from) = drawn.expect("drawn");
        let lit_pieces = galley
            .job
            .sections
            .iter()
            .filter(|section| section.format.color == lit)
            .map(|section| galley.job.text[section.byte_range.start.0..section.byte_range.end.0].to_owned())
            .collect();
        (lit_pieces, from, galley)
    }

    /// Where `piece` first stands in `words`.
    fn place_of(words: &str, piece: &str) -> std::ops::Range<usize> {
        let at = words.find(piece).expect("there");
        at..at + piece.len()
    }

    /// The remote page writes the books' names and keys itself, and sends a name back to be read
    /// as a reference: they are the app's own, and each is read as its book.
    #[test]
    fn the_remote_page_names_the_books_as_this_page_does() {
        let page = include_str!("remote/page/app.js");
        let quoted = |line: &str| -> Vec<String> {
            let list = line.split_once('[').unwrap().1.split_once(']').unwrap().0;
            list.split(", ").map(|name| name.trim_matches('\'').to_owned()).collect()
        };
        for language in ["ru", "uk", "de", "es"] {
            let (_, after) = page.split_once(&format!("\n  {language}: {{ names: ")).expect(language);
            let mut lines = after.lines();
            let (names, keys) = (quoted(lines.next().unwrap()), quoted(lines.next().unwrap()));
            assert_eq!((names.len(), keys.len()), (sp_bible::BOOKS.len(), sp_bible::BOOKS.len()), "{language}");
            for (at, (name, key)) in names.iter().zip(&keys).enumerate() {
                let book = &sp_bible::BOOKS[at];
                let ours = match language {
                    "ru" => book.russian,
                    "uk" => book.ukrainian,
                    "de" => book.german,
                    _ => book.spanish,
                };
                assert_eq!((name.as_str(), key), (ours, &book_key(at, language)), "{language}");
                let read = sp_bible::parse_reference_in(&format!("{name} 1"), language).unwrap();
                assert_eq!(read.start.book, at, "{name} in {language}");
            }
        }
        // English: the page's own list, whose Psalm is one.
        let (_, after) = page.split_once("\nconst BOOKS = [").unwrap();
        let books = after.split_once("]]").unwrap().0;
        for (at, entry) in books.split("[").skip(1).enumerate() {
            let name = entry.split('\'').nth(3).unwrap();
            let read = sp_bible::parse_reference_in(&format!("{name} 1"), "en").unwrap();
            assert_eq!(read.start.book, at, "{name}");
        }
    }

    #[test]
    fn the_words_searched_for_are_lit_in_a_found_verses_line() {
        let words = "At first, the lamp was lit, and then the room";
        // What was found is lit, the rest is not; the line is the verse from its start.
        let (lit, from, galley) = line_of(words, &[place_of(words, "first, the"), place_of(words, "room")], 2000.0);
        assert_eq!((lit, from), (vec!["first, the".to_owned(), "room".to_owned()], 0));
        assert_eq!(galley.job.text, words);
        assert!(!galley.elided);
        // Russian with ё and a stress mark, Spanish with an accent: lit as written.
        for (words, piece) in
            [("Ещё светит свет", "Ещё"), ("Свет благода\u{301}ти", "благода\u{301}"), ("La canción", "canción")]
        {
            assert_eq!(line_of(words, &[place_of(words, piece)], 2000.0).0, [piece], "{words}");
        }
        // Nothing found in the words quoted: one ink, the verse from its start.
        let (lit, from, galley) = line_of(words, &[], 2000.0);
        assert!(lit.is_empty() && from == 0 && galley.job.sections.len() == 1);
        // A place that is no whole letters of these words, or out of order, is left unlit, and
        // nothing breaks.
        let (lit, _, _) = line_of("Ещё свет", &[1..3, 0..6, 2..4, 7..400], 2000.0);
        assert_eq!(lit, ["Ещё"]);
    }

    #[test]
    fn a_line_too_short_for_its_verse_starts_near_the_words_searched_for() {
        let words = "The lamp was lit at first light, and the room was bright, and nobody in the house was asleep \
                     when the morning came over the hills";
        let found = place_of(words, "the morning came");
        // Wide enough: the whole verse.
        let (lit, from, galley) = line_of(words, std::slice::from_ref(&found), 4000.0);
        assert_eq!((lit, from, galley.elided), (vec!["the morning came".to_owned()], 0, false));
        // Too narrow for the verse, and the words found are past its end: the line starts two
        // words before them, after an ellipsis, with them lit and whole on it.
        let (lit, from, galley) = line_of(words, std::slice::from_ref(&found), 320.0);
        assert_eq!(lit, ["the morning came"]);
        assert_eq!(&words[from..found.start], "asleep when ");
        assert!(galley.job.text.starts_with("\u{2026}asleep when the morning came"), "{}", galley.job.text);
        assert_eq!(galley.rows.len(), 1);
        assert!(galley.rect.width() <= 320.5, "{}", galley.rect.width());
        let drawn = galley.rows[0].glyphs.len();
        assert!(drawn > "\u{2026}asleep when the morning came".chars().count(), "{drawn} letters drawn");
        // Found near the start: the verse from its start, cut at its end.
        let early = place_of(words, "lamp");
        let (lit, from, galley) = line_of(words, std::slice::from_ref(&early), 320.0);
        assert_eq!((lit, from, galley.elided), (vec!["lamp".to_owned()], 0, true));
        // The same in Russian, whose letters are two bytes each.
        let words = "Свет ещё не погас в доме, и никто в нём не спал, когда над холмами взошло утро нового дня";
        let found = place_of(words, "взошло утро");
        let (lit, from, galley) = line_of(words, std::slice::from_ref(&found), 300.0);
        assert_eq!(lit, ["взошло утро"]);
        assert_eq!(&words[from..found.start], "над холмами ");
        assert!(galley.job.text.starts_with("\u{2026}над холмами взошло утро"));
        // Where a line starts: two words before the one found, or the verse's first.
        // In a line too short for two words before them and the words found: fewer, so that
        // they are whole on it; at the least it starts at them.
        let words = "The lamp was lit at first light, and nobody in the house was asleep when the morning came";
        let found = place_of(words, "the morning came");
        let (lit, from, galley) = line_of(words, std::slice::from_ref(&found), 150.0);
        assert_eq!(lit, ["the morning came"]);
        assert!(["when ", ""].contains(&&words[from..found.start]), "{}", &words[from..]);
        assert!(!galley.elided, "{}", galley.job.text);
        let (_, from, galley) = line_of(words, std::slice::from_ref(&found), 60.0);
        assert_eq!((from, galley.rows.len()), (found.start, 1), "{}", galley.job.text);
        // Where a line starts: so many words before the one found, or the verse's first.
        assert_eq!(excerpt_start("one two three four", 8, 2), 0);
        assert_eq!(excerpt_start("one two three four", 14, 2), 4);
        assert_eq!(excerpt_start("one two three four", 16, 2), 4, "inside a word: that word");
        assert_eq!(excerpt_start("one two three four", 16, 1), 8);
        assert_eq!(excerpt_start("one two three four", 16, 0), 14);
        assert_eq!(excerpt_start("one", 0, 2), 0);
    }

    #[test]
    fn a_bible_slides_name_gives_its_verses_with_or_without_the_bibles_name() {
        assert_eq!(verses_named("John 3:16 (KJV)"), "John 3:16");
        assert_eq!(verses_named("От Иоанна 3:16-18 (SYN)"), "От Иоанна 3:16-18");
        assert_eq!(verses_named("John 3:16"), "John 3:16");
        // With the translation's name on the slides, the slide on screen still reads as its verse.
        let mut shelf = crate::bible::Shelf::shipped();
        let kjv = shelf.get(shelf.position("kjv").unwrap()).unwrap();
        let rows = [crate::bible::RowChoice {
            bible: kjv,
            verse: Some(sp_model::Role::primary()),
            reference: Some(sp_model::Role::reference()),
        }];
        let options = crate::bible::BibleOptions { display_translation: true, ..Default::default() };
        let passage = crate::bible::build_passage(
            "John 3:16-17",
            &rows,
            &options,
            None,
            &mut crate::passage_split::Asking::nothing(),
        )
        .unwrap();
        let (group, _) = passage.slide(1).unwrap();
        assert_eq!(group.name, "John 3:17 (KJV)");
        let range = sp_bible::parse_reference_in(verses_named(&group.name), "en").unwrap();
        assert_eq!((range.start.chapter, range.start.verse, range.end.verse), (3, 17, 17));
    }
}
