//! Settings › Song files › Find songs on this computer, the page's first card, as the design
//! draws it (26 November): before a search, one line, Look for songs you already have, saying
//! where it looks, with Choose a Folder… and Find; looking, with Stop, the rows coming in as
//! they are found; a row for each songbook, library or folder of song files, ticked to import;
//! bringing them in; and what came in. Nothing comes in until the operator chooses. What the
//! card asks for is carried out by the app (`find_songs_cli`), and its search and dry run are
//! `find_songs`.

use std::sync::Arc;

use egui::{FontId, Pos2, Rect, Sense, Stroke, Vec2, pos2, vec2};

use super::parts::{self, Key, card, keys_line, note};
use crate::find_songs::{
    Ask, Card, Choosing, ChoosingRow, Is, Kind, Listed, Phase, Source, brought_words, folder_name, row_words,
};
use crate::i18n::{t, tf, tn};
use crate::playlists_in;
use crate::quick_help::Hint;
use crate::studio::{CARE, LINE, PANEL, TEXT, TEXT_DIM, TEXT_FAINT, fixed_semibold, semibold};
use unicode_segmentation::UnicodeSegmentation;

/// How many songbooks and libraries were found, as the card says it.
pub(crate) fn found_words(n: usize) -> String {
    tn("settings.find.found", n as u64, "{n} songbook or library found", "{n} songbooks and libraries found", &[])
}

/// The card, in the phase it is in.
pub fn find_card(ui: &mut egui::Ui, state: &mut Card) {
    let about = match state.phase {
        Phase::Before => t("settings.find.about", "Songbooks, libraries and song files").to_owned(),
        Phase::Searching => t("settings.find.about.looking", "Looking\u{2026}").to_owned(),
        Phase::Found if state.sources.is_empty() => t("settings.find.about.none", "Nothing found").to_owned(),
        Phase::Found => found_words(state.sources.len()),
        Phase::Importing => t("settings.find.about.bringing", "Bringing them in\u{2026}").to_owned(),
        Phase::Done => t("settings.find.about.done", "Done").to_owned(),
    };
    card(ui, t("settings.find.title", "Find songs on this computer"), &about, None, |ui| match state.phase {
        Phase::Before => before(ui, state),
        Phase::Searching => searching(ui, state),
        Phase::Found if state.sources.is_empty() => nothing_found(ui, state),
        Phase::Found => found(ui, state),
        Phase::Importing => importing(ui, state),
        Phase::Done => done(ui, state),
    });
}

/// Search Another Folder…, the folder window's key once a search has found nothing.
fn another_folder() -> &'static str {
    t("settings.find.another", "Search Another Folder\u{2026}")
}

/// Choose a Folder…, the folder window's key before a search.
fn choose_folder() -> &'static str {
    t("settings.find.choose_folder", "Choose a Folder\u{2026}")
}

/// How wide Find is at least, as the design draws its main key.
const FIND_WIDTH: f32 = 84.0;

fn find_again() -> &'static str {
    t("settings.find.again", "Find Again")
}

/// How many lines the sentence before a search keeps room for from the start, in every
/// language, so choosing a folder moves nothing (the owner: nothing changes size when clicked).
const SENTENCE_LINES: usize = 3;

/// A folder's name as long as an ordinary one gets, made the hardest to wrap: 28 letters of
/// Cyrillic (which takes more room than Latin) in one word, which a line can't break. The line's
/// keys go beside its words only where the sentence with a folder of this name fits in its three
/// lines there, so an ordinary name never has to be cut. Never shown.
const ORDINARY_NAME: &str = "песнимолодёжногохорагодовые2";

/// Whether the line's keys go beside its words, which have `room` there: where the sentence with
/// one folder of an ordinary name's length fits in its three lines. The window's width and the
/// language decide it, never the folders chosen, so nothing moves as they are.
fn keys_beside(ui: &egui::Ui, room: f32) -> bool {
    parts::note_lines(ui, &looks_in_named(&[ORDINARY_NAME.to_owned()], 0), room) <= SENTENCE_LINES
}

/// Before a search, one line (the owner, 26 November): Look for songs you already have, with
/// where it looks and that nothing comes in unasked in its sentence, and Choose a Folder… and
/// Find at its right, or under the sentence where the window is too narrow for an ordinary
/// folder's name beside them. The sentence keeps three lines' room, names the first two folders
/// added and counts the others, a name cut in its middle only where it would take more, with the
/// folders' whole paths under the pointer.
fn before(ui: &mut egui::Ui, state: &mut Card) {
    let label = t("settings.find.look", "Look for songs you already have");
    let keys = [Key::plain(choose_folder()), Key::main(t("settings.find.find", "Find")).at_least(FIND_WIDTH)];
    let width = ui.available_width();
    let beside = keys_beside(ui, parts::room_beside_keys(ui, width, &keys));
    let room = parts::keys_row_note_room(ui, width, &keys, beside);
    let sentence = looks_in_fitted(ui, &state.added, room, SENTENCE_LINES);
    let (clicked, words) =
        parts::keys_row_keeping(ui, "find before", label, (&sentence, SENTENCE_LINES), &keys, beside);
    if !state.added.is_empty() {
        ui.interact(words, ui.scope_id().with("find before folders"), Sense::hover())
            .full_name(added_paths(&state.added));
    }
    match clicked {
        Some(0) => state.asks.push(Ask::AnotherFolder),
        Some(_) => state.asks.push(Ask::Find),
        None => {}
    }
    last_import(ui, state);
}

/// The last import, whenever it was: a line with when and how many songs, Show Report and Undo
/// Import. The report open under it says how many of each thing, and names them where Show Names is
/// pressed. Nothing when there is no report.
fn last_import(ui: &mut egui::Ui, state: &mut Card) {
    let last = &mut state.last;
    let (Some(id), can_go) = (
        last.report.as_ref().map(|report| report.id),
        last.report.as_ref().is_some_and(crate::import_report::Report::can_go_back) && !last.going_back,
    ) else {
        return;
    };
    let (open, names) = (last.open, last.names);
    let Some((line, parts)) = last.words() else { return };
    let width = ui.available_width();
    let top = ui.cursor().min;
    ui.painter().hline(top.x..=top.x + width, top.y + 0.5, Stroke::new(1.0, LINE));
    ui.add_space(12.0);
    let show = if open {
        t("settings.import_report.hide", "Hide Report")
    } else {
        t("settings.import_report.show", "Show Report")
    };
    let keys = [
        Key::plain(show)
            .hint(t("quickhelp.find.report", "Shows what the import brought, what to look at and what stayed behind.")),
        Key::plain(t("settings.import_report.undo", "Undo Import")).enabled(can_go).hint(t(
            "quickhelp.find.undo_import",
            "Takes out what the import brought. A song changed or used since stays, and so do pictures and videos.",
        )),
    ];
    let mut listed = names;
    let clicked = keys_line(ui, "find last import", line, &keys);
    for (at, part) in parts.iter().enumerate().filter(|_| open) {
        let shown = names == Some(at);
        let key = (!part.names.is_empty()).then(|| {
            if shown {
                t("settings.import_report.hide_names", "Hide Names")
            } else {
                t("settings.import_report.show_names", "Show Names")
            }
        });
        if ui.push_id(("import report", at), |ui| progress_line(ui, &part.said, key)).inner {
            listed = (!shown).then_some(at);
        }
        if shown {
            let ink = if part.care { CARE } else { TEXT_FAINT };
            song_rows(
                ui,
                "import report names",
                LEFT_OUT_ROW,
                LEFT_OUT_ROWS * LEFT_OUT_ROW,
                part.names.len(),
                |ui, at| {
                    if let Some((title, note)) = part.names.get(at) {
                        SongRow { height: LEFT_OUT_ROW, indent: 0.0, over: false, title, note, ink, tick: None }
                            .show(ui);
                    }
                },
            );
            ui.add_space(12.0);
        }
    }
    last.names = listed;
    match clicked {
        Some(0) => last.open = !open,
        Some(_) => state.asks.push(Ask::TakeBack(id)),
        None => {}
    }
}

/// Every folder added, whole, one a line: the hover of the line's words.
fn added_paths(added: &[std::path::PathBuf]) -> String {
    added.iter().map(|folder| folder.display().to_string()).collect::<Vec<_>>().join("\n")
}

/// Where it looks, as the line's sentence says it: the usual places, then the first two folders
/// added with Choose a Folder…, by their own names, and how many more.
fn looks_in_words(added: &[std::path::PathBuf]) -> String {
    let named: Vec<String> = added.iter().take(2).map(|folder| folder_name(folder)).collect();
    looks_in_named(&named, added.len().saturating_sub(2))
}

/// The sentence, naming the folders `named` (the first two added, as they are to be said) and
/// counting `more` others.
fn looks_in_named(named: &[String], more: usize) -> String {
    match named {
        [] => t(
            "settings.find.looks_in",
            "Looks in Documents, Downloads, the Desktop and SoftProjector\u{2019}s folder. Nothing comes in until you choose.",
        )
        .to_owned(),
        [folder] => tf(
            "settings.find.looks_in_one",
            "Looks in Documents, Downloads, the Desktop, SoftProjector\u{2019}s folder and {folder}. Nothing comes in until you choose.",
            &[("folder", folder)],
        ),
        [first, second, ..] if more == 0 => tf(
            "settings.find.looks_in_two",
            "Looks in Documents, Downloads, the Desktop, SoftProjector\u{2019}s folder, {first} and {second}. Nothing comes in until you choose.",
            &[("first", first), ("second", second)],
        ),
        [first, second, ..] => tn(
            "settings.find.looks_in_many",
            more as u64,
            "Looks in Documents, Downloads, the Desktop, SoftProjector\u{2019}s folder, {first}, {second} and {n} more folder. Nothing comes in until you choose.",
            "Looks in Documents, Downloads, the Desktop, SoftProjector\u{2019}s folder, {first}, {second} and {n} more folders. Nothing comes in until you choose.",
            &[("first", first), ("second", second)],
        ),
    }
}

/// The sentence as the line shows it, in `kept` lines at most at `room` wide: the folders named
/// whole where that fits, else each cut in its middle to the most letters that fit ("Worship
/// so…Elm Street"), one letter and "…" at the least. Its end is never cut.
fn looks_in_fitted(ui: &egui::Ui, added: &[std::path::PathBuf], room: f32, kept: usize) -> String {
    let fits = |sentence: &str| parts::note_lines(ui, sentence, room) <= kept;
    let whole = looks_in_words(added);
    if fits(&whole) {
        return whole;
    }
    let named: Vec<String> = added.iter().take(2).map(|folder| folder_name(folder)).collect();
    let more = added.len().saturating_sub(2);
    let cut_to =
        |keep: usize| looks_in_named(&named.iter().map(|name| cut_middle(name, keep)).collect::<Vec<_>>(), more);
    let longest = named.iter().map(|name| name.graphemes(true).count()).max().unwrap_or(1);
    // The sentence grows with what each name keeps.
    cut_to(most_that_fits(longest, |keep| fits(&cut_to(keep))))
}

/// The most letters to keep, from 1 to under `longest`, for which `fits` holds: 1 if none does.
pub(crate) fn most_that_fits(longest: usize, fits: impl Fn(usize) -> bool) -> usize {
    let (mut fit, mut over) = (1, longest);
    while over.saturating_sub(fit) > 1 {
        let keep = (fit + over) / 2;
        if fits(keep) { fit = keep } else { over = keep }
    }
    fit
}

/// `name` in `keep` letters at most (as a reader counts them: a letter and its accent are one):
/// its start and its end, with "…" between them where it is longer, and no space beside it.
pub(crate) fn cut_middle(name: &str, keep: usize) -> String {
    let letters: Vec<&str> = name.graphemes(true).collect();
    if letters.len() <= keep {
        return name.to_owned();
    }
    let end = keep / 2;
    let start = letters[..keep - end].concat();
    let end = letters[letters.len() - end..].concat();
    format!("{}\u{2026}{}", start.trim_end(), end.trim_start())
}

/// Looking: where, how many found so far and Stop, and the rows found, coming in as they are.
fn searching(ui: &mut egui::Ui, state: &mut Card) {
    let place = state.looking.as_ref().map(|place| place.words()).unwrap_or_default();
    let mut words = tf("settings.find.looking", "Looking in {place}\u{2026}", &[("place", &place)]);
    if !state.sources.is_empty() {
        words = format!("{words} {}", found_words(state.sources.len()));
    }
    if progress_line(ui, &words, Some(t("settings.find.stop", "Stop"))) {
        state.asks.push(Ask::Stop);
    }
    rows(ui, state, None, false);
    // The rows and the place change as the search goes.
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
}

/// That the search ended before it had looked everywhere, when it did, and whether it had found
/// anything until then. The setup's Songs step says the same.
pub(crate) fn cut_short(state: &Card) -> Option<String> {
    let until = if state.sources.is_empty() {
        t("settings.find.none_so_far", "Nothing was found until then.")
    } else {
        t("settings.find.so_far", "This is what it found until then.")
    };
    state.ended.words().map(|cut| format!("{cut} {until}"))
}

/// Found nothing: the places it looked in (or that it stopped before it had looked
/// everywhere), Search Another Folder… and Find Again.
fn nothing_found(ui: &mut egui::Ui, state: &mut Card) {
    let places: Vec<String> = state.looked.iter().map(|place| place.words()).collect();
    let words = match cut_short(state) {
        Some(cut) => cut,
        None => tf(
            "settings.find.none",
            "No songbooks, libraries or song files were found in {places}.",
            &[("places", &places.join(", "))],
        ),
    };
    note(ui, &words);
    let keys = [
        Key::plain(another_folder()).hint(t("quickhelp.find.another", "Look for song files in another folder.")),
        Key::plain(find_again()).hint(t("quickhelp.find.again", "Look for song files again.")),
    ];
    match keys_line(ui, "find none", "", &keys) {
        Some(0) => state.asks.push(Ask::AnotherFolder),
        Some(_) => state.asks.push(Ask::Find),
        None => {}
    }
}

/// Ticks a source's row, or unticks it.
pub(crate) fn flip(state: &mut Card, at: usize) {
    let ticked = state.ticked.get(at).copied().unwrap_or(false);
    state.tick(at, !ticked);
}

/// What was found: that the search stopped before it had looked everywhere, when it did; a row
/// for each, ticked to import (one with nothing new, or that couldn't be read, dimmed and
/// unticked), what comes in of them, Find Again and Import.
fn found(ui: &mut egui::Ui, state: &mut Card) {
    if let Some(cut) = cut_short(state) {
        note(ui, &cut);
    }
    if state.choosing.is_some() {
        choose_songs(ui, state, CHOOSING_ROWS * SONG_ROW);
        ui.add_space(8.0);
    } else if let Some(at) = rows(ui, state, None, true) {
        flip(state, at);
    }
    // The key keeps its words, and so its width, whatever is ticked; the count is in the line
    // beside it, which keeps the room of its longest wording so nothing moves as rows are ticked.
    let lead = lead_words(state.new_ticked(), state.lists.len());
    // Room for the most it could say: every row ticked (a song in two rows counted twice here, so
    // never short of the digits the count can have).
    let all_lists = state.sources.iter().map(|source| source.playlists.len()).sum();
    let most = lead_words(state.sources.iter().map(Source::fresh).sum(), all_lists);
    let none = coming_words(0);
    let import = t("settings.find.import_new", "Import New Songs");
    let keys = [Key::plain(find_again()), Key::main(import).enabled(state.brings_any())];
    match foot(ui, &lead, &[&most, &none], &keys) {
        Some(0) => state.asks.push(Ask::Find),
        Some(_) => state.asks.push(Ask::Import),
        None => {}
    }
}

/// The line beside Import: what the songs and the playlists ticked bring in.
fn lead_words(new: usize, lists: usize) -> String {
    match (new, lists) {
        (_, 0) => coming_words(new),
        (0, _) => playlists_in::coming_words(lists),
        _ => format!("{} {}", coming_words(new), playlists_in::coming_words(lists)),
    }
}

/// The line beside Import, of the songs: how many new songs the rows ticked bring in, and how they come in;
/// with nothing ticked, to tick them.
fn coming_words(new: usize) -> String {
    if new == 0 {
        return t("settings.find.tick", "Tick what to bring in. Songs already here stay out.").to_owned();
    }
    tn(
        "settings.find.coming",
        new as u64,
        "{n} new song comes in, each songbook or library as a library of its own name. Songs already here stay out.",
        "{n} new songs come in, each songbook or library as a library of its own name. Songs already here stay out.",
        &[],
    )
}

/// Bringing them in: how many and how far, a thin bar, and the rows being brought in.
fn importing(ui: &mut egui::Ui, state: &mut Card) {
    let percent = (state.progress.clamp(0.0, 1.0) * 100.0).floor() as u64;
    let percent = tf("settings.size.percent", "{n}%", &[("n", &crate::i18n::count(percent))]);
    let words = tn(
        "settings.find.bringing",
        state.bringing as u64,
        "Bringing in {n} song\u{2026} {percent}",
        "Bringing in {n} songs\u{2026} {percent}",
        &[("percent", &percent)],
    );
    if progress_line(ui, &words, Some(t("settings.find.stop", "Stop"))) {
        state.asks.push(Ask::Stop);
    }
    let width = ui.available_width();
    let (bar, _) = ui.allocate_exact_size(vec2(width, 4.0), Sense::hover());
    ui.painter().rect_filled(bar, 2.0, PANEL);
    let filled = Rect::from_min_size(bar.min, vec2(width * state.progress.clamp(0.0, 1.0), 4.0));
    ui.painter().rect_filled(filled, 2.0, TEXT);
    ui.add_space(6.0);
    let chosen = state.chosen();
    rows(ui, state, Some(&chosen), false);
    ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
}

/// Done: how many came in, from which, and how many were left out; Find Again.
fn done(ui: &mut egui::Ui, state: &mut Card) {
    if let Some(brought) = &state.brought {
        let [before, came, after] = brought_words(brought);
        let width = ui.available_width();
        let mut job = egui::text::LayoutJob::default();
        let plain = egui::TextFormat {
            font_id: FontId::proportional(12.0),
            color: TEXT_DIM,
            line_height: Some(18.0),
            ..Default::default()
        };
        job.append(&before, 0.0, plain.clone());
        job.append(&came, 0.0, egui::TextFormat { font_id: semibold(12.0), color: TEXT, ..plain.clone() });
        job.append(&after, 0.0, plain);
        job.wrap.max_width = width.min(600.0);
        let galley = ui.ctx().fonts_mut(|fonts| fonts.layout_job(job));
        let (place, _) = ui.allocate_exact_size(vec2(width, galley.size().y), Sense::hover());
        ui.painter().galley(place.min, galley, TEXT_DIM);
        ui.add_space(12.0);
        left_out_rows(ui, &brought.out, LEFT_OUT_ROWS * LEFT_OUT_ROW);
    }
    let again = Key::plain(find_again()).hint(t("quickhelp.find.again", "Look for song files again."));
    if keys_line(ui, "find done", "", &[again]).is_some() {
        state.asks.push(Ask::Find);
    }
    last_import(ui, state);
}

/// How high a song's row is in the list to choose from, and how many show at once.
pub(crate) const SONG_ROW: f32 = 28.0;
const CHOOSING_ROWS: f32 = 11.0;
/// The same for the songs that couldn't come in, once an import has ended.
const LEFT_OUT_ROW: f32 = 22.0;
const LEFT_OUT_ROWS: f32 = 8.0;

/// The songs that couldn't come in, each with why, scrolling in `height` at most.
pub(crate) fn left_out_rows(ui: &mut egui::Ui, out: &[crate::find_songs::LeftOut], height: f32) {
    if out.is_empty() {
        return;
    }
    song_rows(ui, "find left out", LEFT_OUT_ROW, height, out.len(), |ui, at| {
        if let Some((title, why)) = out.get(at) {
            let note = crate::load::song_pair::no_words(*why);
            SongRow { height: LEFT_OUT_ROW, indent: 0.0, over: false, title, note, ink: CARE, tick: None }.show(ui);
        }
    });
    ui.add_space(12.0);
}

/// Rows of one height, only those in view drawn, scrolling in `height` at most.
pub(crate) fn song_rows(
    ui: &mut egui::Ui,
    salt: &str,
    row: f32,
    height: f32,
    count: usize,
    mut each: impl FnMut(&mut egui::Ui, usize),
) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::vertical().id_salt(salt).max_height(height).auto_shrink([false, true]).show_rows(
            ui,
            row,
            count,
            |ui, shown| shown.for_each(|at| each(ui, at)),
        );
    });
}

/// One song's row in a list: its title, `note` at its right in `ink`, and its tick box: whether it
/// is ticked and what a click on it does (none for a song that can't be ticked). Title and note are
/// cut short where they are too long, whole under the pointer.
struct SongRow<'a> {
    height: f32,
    /// How far in its title starts.
    indent: f32,
    /// It stands over others, for all of them: its title is heavier.
    over: bool,
    title: &'a str,
    note: &'a str,
    ink: egui::Color32,
    tick: Option<(bool, &'a str)>,
}

impl SongRow<'_> {
    /// True when it was clicked.
    fn show(self, ui: &mut egui::Ui) -> bool {
        let tick = self.tick;
        let sense = if tick.is_some() { Sense::click() } else { Sense::hover() };
        let (place, response) = ui.allocate_exact_size(vec2(ui.available_width(), self.height), sense);
        let whole = self.draw(ui, place);
        match tick {
            Some((_, hint)) => response.full_name_and_hint(hint, whole.as_deref()).clicked(),
            None => {
                response.full_name(whole.unwrap_or_default());
                false
            }
        }
    }

    /// Draws it in `place`. Its title and note, whole, when either was cut short.
    fn draw(self, ui: &egui::Ui, place: Rect) -> Option<String> {
        let SongRow { height: _, indent, over, title, note, ink, tick } = self;
        let width = place.width();
        // Room at the right for the list's scroll bar.
        let room = (width - indent - 14.0).max(1.0);
        let noted = parts::lines_at_most(ui, note, FontId::proportional(12.0), ink, (room * 0.62, 16.0), 1);
        let beside = if note.is_empty() { 0.0 } else { noted.size().x + 12.0 };
        let title_ink = if tick.is_none() && indent > 0.0 { TEXT_FAINT } else { TEXT };
        let named = parts::lines_at_most(
            ui,
            title,
            if over { semibold(12.5) } else { FontId::proportional(12.5) },
            title_ink,
            (room - beside, 18.0),
            1,
        );
        let cut = named.elided || noted.elided;
        let painter = ui.painter();
        if let Some((ticked, _)) = tick {
            let at =
                Rect::from_center_size(pos2(place.min.x + 9.0, place.center().y), Vec2::splat(crate::songbooks::TICK));
            crate::songbooks::paint_tick_box(painter, at, ticked, false, true);
        }
        painter.galley(pos2(place.min.x + indent, place.center().y - named.size().y / 2.0), named, title_ink);
        let at = pos2(place.min.x + indent + room - noted.size().x, place.center().y - noted.size().y / 2.0);
        painter.galley(at, noted, ink);
        cut.then(|| if note.is_empty() { title.to_owned() } else { format!("{title}\n{note}") })
    }
}

/// What was pressed on a [`song_to_look_at`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RowPress {
    Tick,
    Row,
}

/// How far in a song's title starts, past its tick box.
const PAST_THE_TICK: f32 = 30.0;

/// A song's row whose tick box and title are pressed apart: the box takes the song in or leaves it
/// out (`tick`: whether it is ticked, none where there is nothing to choose, and its hint), and the title
/// shows the song beside the list. The one `shown` there is on a lighter ground.
pub(crate) fn song_to_look_at(
    ui: &mut egui::Ui,
    (title, note, ink): (&str, &str, egui::Color32),
    tick: Option<(bool, &str)>,
    shown: bool,
    hint: &str,
) -> Option<RowPress> {
    let (place, row) = ui.allocate_exact_size(vec2(ui.available_width(), SONG_ROW), Sense::click());
    if shown || row.hovered() {
        let ground = if shown { crate::studio::HOVER } else { crate::studio::ROW_HOVER };
        ui.painter().rect_filled(Rect::from_min_max(pos2(place.min.x + 24.0, place.min.y), place.max), 6.0, ground);
    }
    let song = SongRow { height: SONG_ROW, indent: PAST_THE_TICK, over: false, title, note, ink, tick };
    let whole = song.draw(ui, place);
    let id = row.id.with("tick");
    let pressed = row.full_name_and_hint(hint, whole.as_deref()).clicked().then_some(RowPress::Row);
    let Some((_, hint)) = tick else { return pressed };
    let at = Rect::from_min_size(place.min, vec2(PAST_THE_TICK - 6.0, SONG_ROW));
    let ticked = ui.interact(at, id, Sense::click()).hint(hint).clicked();
    if ticked { Some(RowPress::Tick) } else { pressed }
}

/// Over a list to choose from: `name` and `said`, Untick All, Tick All (each with its hint) and
/// Done, then a field to look for a title, saying `search`. The key clicked, if any.
fn choosing_head(
    ui: &mut egui::Ui,
    (name, said): (&str, &str),
    (untick, tick): (&str, &str),
    (search, search_hint): (&str, &str),
    query: &mut String,
) -> Option<usize> {
    let title = parts::lines(ui, name, semibold(13.5), TEXT, ui.available_width(), 18.0);
    let (place, _) = ui.allocate_exact_size(vec2(ui.available_width(), title.size().y + 4.0), Sense::hover());
    ui.painter().galley(place.min, title, TEXT);
    let keys = [
        Key::plain(t("settings.find.untick_all", "Untick All")).hint(untick),
        Key::plain(t("settings.find.tick_all", "Tick All")).hint(tick),
        Key::main(t("settings.find.choose_done", "Done"))
            .hint(t("quickhelp.find.choose_done", "Goes back to everything that was found, keeping what is ticked.")),
    ];
    let clicked = keys_line(ui, "find choosing", said, &keys);
    let (field, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
    parts::field(ui, field, query, false, search).hint(search_hint);
    ui.add_space(8.0);
    clicked
}

/// The playlists of one source, to tick: as [`choose_songs`] lists its songs, each with the folders
/// it is in there, its day, how many items it has and how many of its songs aren't there.
fn choose_lists(ui: &mut egui::Ui, state: &mut Card, mut choosing: Choosing, height: f32) {
    let at = choosing.source;
    let Some(source) = state.sources.get(at) else { return };
    let ticked = state.lists.iter().filter(|(source, _)| *source == at).count();
    let clicked = choosing_head(
        ui,
        (&source.name, &playlists_in::ticked_words(ticked, source.playlists.len())),
        (
            t("quickhelp.find.untick_lists", "Leaves every playlist shown in the list out."),
            t("quickhelp.find.tick_lists", "Ticks every playlist shown in the list."),
        ),
        (
            t("settings.find.search_lists", "Search the playlists"),
            t("quickhelp.find.search_lists", "Shows only the playlists whose names or folders have these words."),
        ),
        &mut choosing.query,
    );
    let shown = choosing.lists_shown(&source.playlists);
    let mut change = match clicked {
        Some(key @ (0 | 1)) => Some((shown.to_vec(), key == 1)),
        _ => None,
    };
    if shown.is_empty() {
        note(ui, t("settings.find.none_match", "No title has these words."));
    }
    song_rows(ui, "find choosing playlists", SONG_ROW, height, shown.len(), |ui, row| {
        let Some((list, found)) = shown.get(row).and_then(|list| Some((*list, source.playlists.get(*list)?))) else {
            return;
        };
        let ticked = state.lists.contains(&(at, list));
        let (title, note) = (playlists_in::full_name(&found.list), playlists_in::note(found));
        let hint = t("quickhelp.find.list", "Brings the playlist in with its songs while it is ticked.");
        let ink = if found.missing > 0 { CARE } else { TEXT_FAINT };
        let tick = Some((ticked, hint));
        if (SongRow { height: SONG_ROW, indent: 30.0, over: false, title: &title, note: &note, ink, tick }).show(ui) {
            change = Some((vec![list], !ticked));
        }
    });
    if let Some((lists, ticked)) = change {
        state.tick_lists(at, &lists, ticked);
    }
    if clicked != Some(2) {
        state.choosing = Some(choosing);
    }
}

/// The songs of one source, to tick one by one: its name and how many of its new songs are ticked,
/// Untick All, Tick All (of the songs shown) and Done, a field to look for a title, and the
/// songs, scrolling in `height`: those that can't come first, with why. Done goes back to the rows.
pub(crate) fn choose_songs(ui: &mut egui::Ui, state: &mut Card, height: f32) {
    let Some(mut choosing) = state.choosing.take() else { return };
    if choosing.lists {
        return choose_lists(ui, state, choosing, height);
    }
    let Some(source) = state.sources.get(choosing.source) else { return };
    let all = source.fresh();
    let said = |n: usize| {
        tf(
            "settings.find.choosing",
            "{n} of {all} new songs ticked",
            &[("n", &crate::i18n::count(n as u64)), ("all", &crate::i18n::count(all as u64))],
        )
    };
    let clicked = choosing_head(
        ui,
        (&source.name, &said(state.songs_ticked(source))),
        (
            t("quickhelp.find.untick_all", "Leaves every song shown in the list out."),
            t("quickhelp.find.tick_all", "Ticks every new song shown in the list."),
        ),
        (
            t("settings.find.search_songs", "Search the titles"),
            t("quickhelp.find.search_songs", "Shows only the songs whose titles have these words."),
        ),
        &mut choosing.query,
    );
    let mut change: Option<(Vec<u64>, bool)> = None;
    let mut library: Option<(Arc<str>, bool)> = None;
    // Every song there is, so the libraries left out too.
    let every = clicked == Some(1) && choosing.query.trim().is_empty();
    let shown = state.choosing_rows(&mut choosing);
    if let Some(0 | 1) = clicked {
        let new = shown.iter().filter_map(|row| match row {
            ChoosingRow::Song(at) => match source.listed.get(*at)?.is {
                Is::New(song) => Some(song),
                _ => None,
            },
            ChoosingRow::Library { .. } => None,
        });
        change = Some((new.collect(), clicked == Some(1)));
    }
    if shown.is_empty() {
        note(ui, t("settings.find.none_match", "No title has these words."));
    }
    song_rows(ui, "find choosing songs", SONG_ROW, height, shown.len(), |ui, at| {
        let at = match shown.get(at) {
            Some(ChoosingRow::Song(at)) => *at,
            Some(ChoosingRow::Library { name, new, ticked }) => {
                let note = tf(
                    "settings.find.choosing",
                    "{n} of {all} new songs ticked",
                    &[("n", &crate::i18n::count(*ticked as u64)), ("all", &crate::i18n::count(*new as u64))],
                );
                let hint = t("quickhelp.find.library", "Brings this library\u{2019}s new songs in while it is ticked.");
                let tick = (*new > 0).then_some((*ticked > 0, hint));
                let row = SongRow {
                    height: SONG_ROW,
                    indent: 30.0,
                    over: true,
                    title: name,
                    note: &note,
                    ink: TEXT_FAINT,
                    tick,
                };
                if row.show(ui) {
                    library = Some((name.clone(), *ticked > 0));
                }
                return;
            }
            None => return,
        };
        let Some(Listed { title, is, .. }) = source.listed.get(at) else { return };
        let row = |note, ink, tick| SongRow { height: SONG_ROW, indent: 30.0, over: false, title, note, ink, tick };
        match *is {
            Is::New(song) => {
                let ticked = !state.without.contains(&song);
                let hint = t("quickhelp.find.song", "Brings the song in while it is ticked.");
                if row("", TEXT_FAINT, Some((ticked, hint))).show(ui) {
                    change = Some((vec![song], !ticked));
                }
            }
            Is::Here => {
                row(t("settings.find.song.here", "Already here"), TEXT_FAINT, None).show(ui);
            }
            Is::Twice(_) | Is::Left(_) => {
                row(t("settings.find.song.twice", "Found twice, comes in once"), TEXT_FAINT, None).show(ui);
            }
            Is::Out(why) => {
                row(crate::load::song_pair::no_words(why), CARE, None).show(ui);
            }
        }
    });
    if let Some((songs, ticked)) = change {
        state.tick_songs(&songs, ticked);
        if every {
            state.take_libraries_back(choosing.source);
        }
        // Songs ticked are to come in, so their source is ticked too.
        if ticked {
            state.tick(choosing.source, true);
        }
    }
    if let Some((library, out)) = library {
        state.leave_library(choosing.source, &library, out);
        if !out {
            state.tick(choosing.source, true);
        }
    }
    if clicked != Some(2) {
        state.choosing = Some(choosing);
    }
}

/// A line saying what is under way, at the left, with a key at its right when given. True
/// when the key was clicked.
pub(crate) fn progress_line(ui: &mut egui::Ui, words: &str, key: Option<&str>) -> bool {
    let width = ui.available_width();
    let key_size = key.map(|key| parts::key_size(ui, key));
    let room = width - key_size.map_or(0.0, |size| size.x + 12.0);
    let galley = parts::lines(ui, words, FontId::proportional(13.0), TEXT_DIM, room, 18.0);
    let height = galley.size().y.max(30.0);
    let (place, _) = ui.allocate_exact_size(vec2(width, height + 12.0), Sense::hover());
    let middle = place.min.y + 4.0 + height / 2.0;
    ui.painter().galley(pos2(place.min.x, middle - galley.size().y / 2.0), galley, TEXT_DIM);
    let clicked = match (key, key_size) {
        (Some(key), Some(size)) => {
            let rect = Rect::from_min_size(pos2(place.max.x - size.x, middle - size.y / 2.0), size);
            parts::key(ui, rect, ui.scope_id().with(("find progress", key)), key, false).clicked()
        }
        _ => false,
    };
    ui.add_space(4.0);
    clicked
}

/// The line under the rows: what an import does, at the left, and the keys at the right (under
/// it when both don't fit side by side). It keeps two lines' room, or the room of the longest of
/// `also` (its other wordings) where that is more, so it doesn't change height as it changes.
/// The key clicked, if any.
fn foot(ui: &mut egui::Ui, lead: &str, also: &[&str], keys: &[Key]) -> Option<usize> {
    // Quick Help: a key with no hint of its own says what the line beside it says.
    let keys: Vec<Key> = keys.iter().map(|key| if key.hint.is_some() { *key } else { key.hint(lead) }).collect();
    let keys = keys.as_slice();
    let width = ui.available_width();
    let top = ui.cursor().min;
    ui.painter().hline(top.x..=top.x + width, top.y + 0.5, Stroke::new(1.0, LINE));
    ui.add_space(12.0);
    let keys_wide = parts::keys_width(ui, keys);
    let room = width - keys_wide - 16.0;
    let beside = room >= 220.0;
    // The words wrap in the room the keys leave, as the design's note does; under them, in the
    // width a note takes.
    let wrap = if beside { room.min(360.0) } else { width.min(600.0) };
    let laid = |words: &str| parts::lines(ui, words, FontId::proportional(12.0), TEXT_FAINT, wrap, 18.0);
    let galley = laid(lead);
    let tallest = also.iter().map(|words| laid(words).size().y).fold(36.0_f32, f32::max);
    let height = galley.size().y.max(tallest);
    if beside {
        let (place, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        ui.painter().galley(pos2(place.min.x, place.center().y - galley.size().y / 2.0), galley, TEXT_FAINT);
        let mut inside = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(Rect::from_min_max(pos2(place.max.x - keys_wide, place.center().y - 15.0), place.max)),
        );
        let clicked = keys_line(&mut inside, "find foot", "", keys);
        ui.add_space(12.0);
        return clicked;
    }
    let (place, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.painter().galley(place.min, galley, TEXT_FAINT);
    ui.add_space(12.0);
    keys_line(ui, "find foot", "", keys)
}

/// The rows of the sources (`chosen`: only these, ticked), only those in view laid out: a search
/// may find thousands, and the page is drawn many times a second. A row out of view takes the
/// room it took when last laid out at this width, or the last row's until then (worked out when
/// it comes into view). `can_tick`: as for [`source_row`]. The row clicked, if any.
pub(crate) fn rows(ui: &mut egui::Ui, state: &mut Card, chosen: Option<&[usize]>, can_tick: bool) -> Option<usize> {
    let Card { sources, ticked, heights, without, lists, choosing, .. } = state;
    let width = ui.available_width();
    if heights.width != width {
        heights.width = width;
        heights.heights.iter_mut().for_each(|height| *height = None);
    }
    heights.heights.resize(sources.len(), None);
    if heights.typical <= 0.0 {
        heights.typical = 58.0;
    }
    let count = chosen.map_or(sources.len(), <[usize]>::len);
    let index = |k: usize| chosen.map_or(k, |chosen| chosen[k]);
    // Where each row starts, from the top of the list, and where the list ends.
    let mut tops = Vec::with_capacity(count + 1);
    let mut y = 0.0;
    for k in 0..count {
        tops.push(y);
        y += heights.heights.get(index(k)).copied().flatten().unwrap_or(heights.typical);
    }
    tops.push(y);
    let top = ui.cursor().min.y;
    let view = ui.clip_rect().translate(vec2(0.0, -top));
    let (first, end) = crate::studio::rows_in_view(&tops, view);
    ui.add_space(tops[first]);
    let mut clicked = None;
    let mut back = None;
    for k in first..end {
        let at = index(k);
        let Some(source) = sources.get(at) else { continue };
        let tick = chosen.is_some() || ticked.get(at).copied().unwrap_or(false);
        let before = ui.cursor().min.y;
        // How many of its new songs are ticked, said once some aren't.
        let left = if without.is_empty() { 0 } else { source.new.iter().filter(|song| without.contains(song)).count() };
        let lists_ticked = lists.iter().filter(|(source, _)| *source == at).count();
        // With every library in it left out, none of its songs are ticked either.
        let all_out = source.fresh() == 0 && !source.libraries.out.is_empty();
        let some = !all_out && left < source.fresh().max(1);
        match source_row(ui, at, source, tick && some, can_tick, (left, lists_ticked)) {
            Some(RowClick::Tick) => {
                if all_out {
                    back = Some(at);
                    ticked[at] = false;
                }
                // Every one of its songs was unticked by itself: the row ticks them all again.
                if left > 0 && left == source.fresh() {
                    source.new.iter().for_each(|song| {
                        without.remove(song);
                    });
                    ticked[at] = false;
                }
                clicked = Some(at);
            }
            Some(RowClick::Choose) => *choosing = Some(Choosing::of(at)),
            Some(RowClick::ChooseLists) => *choosing = Some(Choosing::lists_of(at)),
            None => {}
        }
        let height = ui.cursor().min.y - before;
        heights.heights[at] = Some(height);
        heights.typical = height;
    }
    ui.add_space(tops[count] - tops[end]);
    if let Some(at) = back {
        state.take_libraries_back(at);
    }
    clicked
}

/// The design's least room for a row's words beside its counts: past that, the counts go under
/// the words.
const COUNTS_SHARE: f32 = 0.45;

/// How many lines a row's reason for not being read takes at most; the whole of it is the row's
/// hover.
const WHY_LINES: usize = 2;

/// What was clicked of a source's row.
enum RowClick {
    /// The row, to tick or untick it.
    Tick,
    /// Choose Songs….
    Choose,
    /// Choose Playlists….
    ChooseLists,
}

/// A row for a source found: its tick box, its name, what and where it is and how many songs,
/// under them what the operator should know of it (in amber), and at its right how many are new
/// and already here (in the fixed-width face), or that everything is here. Why one couldn't be
/// read goes under its name instead, across the row, in amber, in two lines at most. One with
/// nothing new, or that couldn't be read, is dimmed and can't be ticked. `can_tick`: the rows can
/// be ticked now (once the search has ended). A source of several songs has a key under its words,
/// then, to choose among them, and beside it how many are ticked once some aren't (`left` of its
/// new songs are unticked); one with playlists has another key under that, to choose among those, and
/// how many are ticked. What was clicked, if anything.
fn source_row(
    ui: &mut egui::Ui,
    at: usize,
    source: &Source,
    ticked: bool,
    can_tick: bool,
    (left, lists_ticked): (usize, usize),
) -> Option<RowClick> {
    let width = ui.available_width();
    let usable = source.can_import();
    let clickable = can_tick && usable;
    let (name, line, right) = row_words(source);
    let name_ink = if usable { TEXT } else { TEXT_FAINT };
    let warn = source.why.is_some();
    let room = width - 30.0;
    // The counts at the right, in the fixed-width face; under the words when they don't fit
    // beside them. A reason for not being read is always under them, across the row.
    let counts_ink = if usable { TEXT } else { TEXT_FAINT };
    let right_galley: Arc<egui::Galley> = if warn {
        parts::lines_at_most(ui, &right, FontId::proportional(12.0), CARE, (room, 16.0), WHY_LINES)
    } else {
        parts::words(ui, &right, fixed_semibold(11.0), counts_ink, 0.44, f32::INFINITY)
    };
    let beside = !warn && right_galley.size().x <= room * COUNTS_SHARE;
    let text_room = if beside { room - right_galley.size().x - 12.0 } else { room };
    let name_galley = parts::lines(ui, &name, semibold(13.5), name_ink, text_room, 18.0);
    let line_galley = parts::lines(ui, &line, FontId::proportional(12.0), TEXT_DIM, text_room, 16.0);
    let caution_galley =
        source.notes().map(|caution| parts::lines(ui, &caution, FontId::proportional(12.0), CARE, text_room, 16.0));
    let caution_height = caution_galley.as_ref().map_or(0.0, |galley| 2.0 + galley.size().y);
    let words_height = name_galley.size().y + 2.0 + line_galley.size().y + caution_height;
    // Under the words: the design's 12 between them and a reason, 4 above counts.
    let under = if warn { 12.0 } else { 4.0 };
    let inner =
        if beside { words_height.max(right_galley.size().y) } else { words_height + under + right_galley.size().y };
    // Each key with what it does, its hint, and what is said beside it.
    let mut keys: Vec<(&str, RowClick, &str, String)> = Vec::new();
    if can_tick && source.can_choose() {
        let words = t("settings.find.choose_songs", "Choose Songs\u{2026}");
        let hint = t("quickhelp.find.choose_songs", "Shows its songs, to tick the ones to bring in.");
        let said = |ticked: usize| {
            tf(
                "settings.find.choosing",
                "{n} of {all} new songs ticked",
                &[("n", &crate::i18n::count(ticked as u64)), ("all", &crate::i18n::count(source.fresh() as u64))],
            )
        };
        let said = if left > 0 { said(source.fresh().saturating_sub(left)) } else { String::new() };
        keys.push((words, RowClick::Choose, hint, said));
    }
    if can_tick && !source.playlists.is_empty() {
        let words = t("settings.find.choose_lists", "Choose Playlists\u{2026}");
        let hint =
            t("quickhelp.find.choose_lists", "Shows its playlists, to tick the ones to bring in with their songs.");
        keys.push((
            words,
            RowClick::ChooseLists,
            hint,
            playlists_in::ticked_words(lists_ticked, source.playlists.len()),
        ));
    }
    let choose_height: f32 = keys.iter().map(|(words, ..)| parts::key_size(ui, words).y + 8.0).sum();
    let sense = if clickable { Sense::click() } else { Sense::hover() };
    let (place, response) = ui.allocate_exact_size(vec2(width, inner + choose_height + 22.0), sense);
    // A row that can't be ticked does nothing, and only says where it is.
    let hint = if clickable { t("quickhelp.find.source", "Brings its new songs in while it is ticked.") } else { "" };
    let response = response.full_name_and_hint(hint, Some(&hover_words(source)));
    let painter = ui.painter();
    painter.hline(place.x_range(), place.min.y + 0.5, Stroke::new(1.0, LINE));
    let top = place.min.y + 11.0 + if beside { (inner - words_height) / 2.0 } else { 0.0 };
    // The tick box (a place that couldn't be looked in has none): beside the name and the line
    // under it when a reason for not being read is under them, else in the row's middle.
    if source.kind != Kind::Place {
        let middle = if warn { top + words_height / 2.0 } else { place.min.y + 11.0 + inner / 2.0 };
        let tick = Rect::from_center_size(pos2(place.min.x + 9.0, middle), Vec2::splat(crate::songbooks::TICK));
        crate::songbooks::paint_tick_box(painter, tick, ticked && usable, !can_tick && usable, clickable);
    }
    let edge = place.min.x + 30.0;
    let name_height = name_galley.size().y;
    let line_height = line_galley.size().y;
    painter.galley(pos2(edge, top), name_galley, name_ink);
    painter.galley(pos2(edge, top + name_height + 2.0), line_galley, TEXT_DIM);
    if let Some(caution) = caution_galley {
        painter.galley(pos2(edge, top + name_height + 2.0 + line_height + 2.0), caution, CARE);
    }
    let right_at: Pos2 = if beside {
        pos2(place.max.x - right_galley.size().x, place.min.y + 11.0 + (inner - right_galley.size().y) / 2.0)
    } else {
        pos2(edge, top + words_height + under)
    };
    let right_ink = if warn { CARE } else { counts_ink };
    painter.galley(right_at, right_galley, right_ink);
    let mut key_top = place.min.y + 11.0 + inner + 8.0;
    for (nth, (words, click, hint, said)) in keys.into_iter().enumerate() {
        let key = Rect::from_min_size(pos2(edge, key_top), parts::key_size(ui, words));
        key_top = key.max.y + 8.0;
        if parts::key(ui, key, ui.scope_id().with(("find choose", at, nth)), words, false).hint(hint).clicked() {
            return Some(click);
        }
        if !said.is_empty() {
            let said = parts::words(ui, &said, FontId::proportional(12.0), TEXT_FAINT, 0.0, f32::INFINITY);
            let at = pos2(key.max.x + 10.0, key.center().y - said.size().y / 2.0);
            ui.painter().galley(at, said, TEXT_FAINT);
        }
    }
    (clickable && response.clicked()).then_some(RowClick::Tick)
}

/// A row's hover: where it is; for one that couldn't be read, the whole reason first, lead-in and
/// all, since the row shows two lines of it at most.
fn hover_words(source: &Source) -> String {
    let path = source.path.display().to_string();
    if source.why.is_some() { format!("{}\n{path}", row_words(source).2) } else { path }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::find_songs::{Brought, Ended, PlaceName, Read, Usual, Where};
    use crate::home::HomeState;
    use crate::home::settings::{Pane, settings_ui};
    use sp_engine::Show;

    fn source(name: &str, kind: Kind, (place, parts): (Usual, &[&str]), songs: usize, here: usize) -> Source {
        Source {
            name: name.to_owned(),
            kind,
            from: None,
            place: Where {
                place: PlaceName::Usual(place),
                parts: parts.iter().map(|part| (*part).to_owned()).collect(),
            },
            path: std::path::PathBuf::from(name),
            read: Read::Nothing,
            songs,
            here,
            by_name: 0,
            twice: 0,
            why: None,
            caution: None,
            said: Vec::new(),
            cloud: false,
            listed: Vec::new(),
            playlists: Vec::new(),
            left: Vec::new(),
            libraries: crate::find_songs::Libraries::default(),
            new: (0..songs.saturating_sub(here) as u64).map(|n| n + songs as u64 * 1000).collect(),
        }
    }

    /// The design's five rows: a songbook with a few here, a library, song files all new, song
    /// files all here, and a database that couldn't be read.
    fn sample() -> Vec<Source> {
        let broken = Source {
            why: Some(crate::load::Why::Reader(sp_model::Reason::RowLongerThanFile)),
            ..source("spData.sqlite", Kind::Songbook, (Usual::Downloads, &["old laptop"]), 0, 0)
        };
        // Copied while SoftProjector had it open.
        let open = t(
            "settings.find.caution.unsaved",
            "Copied while it was open in SoftProjector: its latest changes may be missing",
        )
        .to_owned();
        vec![
            Source {
                caution: Some(open),
                ..source("Zpěvník pro zkoušku", Kind::Songbook, (Usual::SoftProjector, &[]), 3301, 13)
            },
            source("Youth Songs", Kind::Library, (Usual::Documents, &["Worship"]), 214, 16),
            // Two of its songs are there twice over.
            Source {
                songs: 34,
                twice: 2,
                caution: Some(crate::i18n::tn(
                    "settings.find.caution.cloud",
                    2,
                    "{n} more song file here is only in the cloud, so it wasn\u{2019}t looked at",
                    "{n} more song files here are only in the cloud, so they weren\u{2019}t looked at",
                    &[],
                )),
                ..source("Christmas 2025", Kind::SongFiles, (Usual::Downloads, &[]), 32, 0)
            },
            source("Hymns", Kind::SongFiles, (Usual::Desktop, &[]), 48, 48),
            broken,
            // Only in the cloud, with nothing read; and a folder with two more song files there.
            Source { cloud: true, ..source("Hymnal.sps", Kind::Songbook, (Usual::Desktop, &[]), 0, 0) },
        ]
    }

    fn state_in(phase: Phase) -> HomeState {
        let mut state = HomeState { preferences_pane: Pane::SongFiles, ..HomeState::default() };
        let card = &mut state.find_songs;
        card.phase = phase;
        card.looked = Usual::ALL.iter().map(|usual| PlaceName::Usual(*usual)).collect();
        card.looking = Some(PlaceName::Usual(Usual::Downloads));
        if phase != Phase::Before {
            for source in sample() {
                card.add(source);
            }
        }
        card.bringing = card.new_ticked();
        card.progress = 0.4;
        if phase == Phase::Done {
            card.brought = Some(Brought {
                came: 3518,
                from: vec![("Zpěvník pro zkoušku".to_owned(), 3288), ("Youth Songs".to_owned(), 198)],
                left_out: 29,
                twice: 4,
                failed: false,
                ..Brought::default()
            });
        }
        state
    }

    fn click(state: &mut HomeState, words: &str) -> bool {
        let ctx = crate::studio::tests::styled();
        let show = Show::new(Vec::new());
        crate::home::settings::tests::click(&ctx, state, &show, words)
    }

    #[test]
    fn each_key_asks_for_what_it_says() {
        let mut state = state_in(Phase::Before);
        assert!(click(&mut state, "Find"));
        assert!(click(&mut state, "Choose a Folder\u{2026}"));
        assert_eq!(state.find_songs.asks, [Ask::Find, Ask::AnotherFolder]);
        let mut state = state_in(Phase::Searching);
        assert!(click(&mut state, "Stop"));
        assert_eq!(state.find_songs.asks, [Ask::Stop]);
        // While looking, the rows can't be ticked yet.
        assert!(click(&mut state, "Youth Songs"));
        assert!(state.find_songs.ticked[1]);
        let mut state = state_in(Phase::Found);
        state.find_songs.sources.clear();
        state.find_songs.ticked.clear();
        assert!(click(&mut state, "Find Again"));
        assert!(click(&mut state, "Search Another Folder\u{2026}"));
        assert_eq!(state.find_songs.asks, [Ask::Find, Ask::AnotherFolder]);
        let mut state = state_in(Phase::Found);
        let new = state.find_songs.new_ticked();
        assert_eq!(new, 3288 + 198 + 32, "the rows with something new start ticked");
        assert!(click(&mut state, "Import New Songs"));
        assert!(click(&mut state, "Find Again"));
        assert_eq!(state.find_songs.asks, [Ask::Import, Ask::Find]);
        let mut state = state_in(Phase::Done);
        assert!(click(&mut state, "Find Again"));
        assert_eq!(state.find_songs.asks, [Ask::Find]);
    }

    /// The last import's line has its report behind Show Report, the names behind Show Names, and
    /// Undo Import; nothing is there without a report, nor to undo once every song went.
    #[test]
    fn the_last_import_shows_its_report_and_asks_to_be_taken_back() {
        for phase in [Phase::Before, Phase::Done] {
            let mut state = state_in(phase);
            assert!(!click(&mut state, "Show Report"), "no report yet");
            let mut report = crate::import_report::tests::report();
            state.find_songs.last.set(Some(report.clone()));
            assert!(!click(&mut state, "Show Names"), "the names wait behind the report");
            assert!(click(&mut state, "Undo Import"));
            assert_eq!(state.find_songs.asks, [Ask::TakeBack(report.id)]);
            assert!(click(&mut state, "Show Report"));
            assert!(state.find_songs.last.open);
            assert!(click(&mut state, "Show Names"));
            assert_eq!(state.find_songs.last.names, Some(0), "the first count's");
            // Every song went.
            let ids: Vec<sp_model::Uuid> = report.songs.iter().map(|song| song.id).collect();
            report.taken_back(5, &ids, Vec::new());
            state.find_songs.last.set(Some(report));
            state.find_songs.asks.clear();
            click(&mut state, "Undo Import");
            assert!(state.find_songs.asks.is_empty(), "the key is off");
        }
    }

    /// A library of three new songs, one here, one twice and one that can't come.
    pub(crate) fn library() -> Source {
        let song = |title: &str, is| Listed { title: title.to_owned(), is, library: None };
        Source {
            twice: 1,
            listed: vec![
                song("Without Words", Is::Out(sp_model::NoWords::Missing)),
                song("Harbour Song", Is::New(5000)),
                song("Harbour Song", Is::Twice(5000)),
                song("Morning Light", Is::Here),
                song("River Song", Is::New(5001)),
                song("Zion Hill", Is::New(5002)),
            ],
            new: vec![5000, 5001, 5002],
            ..source("Worship Program", Kind::Database, (Usual::Documents, &["Worship Program"]), 5, 1)
        }
    }

    /// The same library with two playlists.
    pub(crate) fn library_with_playlists() -> Source {
        let list = |name: &str, new: Vec<u64>, missing| playlists_in::Found {
            list: Arc::new(sp_model::carried::CarriedPlaylist { name: name.to_owned(), ..Default::default() }),
            new,
            missing,
        };
        let playlists = vec![list("Sunday", vec![5001], 1), list("Evening", Vec::new(), 0)];
        Source { playlists, ..library() }
    }

    #[test]
    fn playlists_come_only_when_somebody_ticks_them() {
        let mut state = state_in(Phase::Before);
        state.find_songs.phase = Phase::Found;
        state.find_songs.add(library_with_playlists());
        state.find_songs.ticked[0] = false;
        assert!(!state.find_songs.brings_any());
        assert!(click(&mut state, "Choose Playlists\u{2026}"));
        assert!(state.find_songs.choosing.as_ref().is_some_and(|choosing| choosing.lists));
        assert!(click(&mut state, "Sunday"));
        assert_eq!((state.find_songs.lists.len(), state.find_songs.new_ticked()), (1, 1), "with its new song");
        assert!(click(&mut state, "Tick All"));
        assert_eq!(state.find_songs.lists.len(), 2);
        assert!(click(&mut state, "Untick All"));
        assert!(!state.find_songs.brings_any());
        assert!(click(&mut state, "Evening") && click(&mut state, "Done"));
        assert!(state.find_songs.choosing.is_none() && state.find_songs.brings_any());
        assert!(click(&mut state, "Import New Songs"));
        assert_eq!(state.find_songs.asks, [Ask::Import], "a playlist alone is enough");
    }

    /// The same songs in two libraries, Main and Youth.
    pub(crate) fn two_libraries() -> Source {
        let mut source = library_with_playlists();
        for (at, song) in source.listed.iter_mut().enumerate() {
            song.library = Some(if at < 4 { "Main" } else { "Youth" }.into());
        }
        source
    }

    #[test]
    fn a_whole_library_is_left_out_with_one_press() {
        let mut state = state_in(Phase::Before);
        state.find_songs.phase = Phase::Found;
        state.find_songs.add(two_libraries());
        assert!(click(&mut state, "Choose Songs\u{2026}"));
        assert!(click(&mut state, "Youth"));
        assert_eq!(state.find_songs.new_ticked(), 1);
        assert!(!click(&mut state, "River Song"), "its songs are put away");
        assert!(click(&mut state, "Youth"));
        assert_eq!(state.find_songs.new_ticked(), 3);
        // Tick All brings back what was left out.
        assert!(click(&mut state, "Youth") && click(&mut state, "Main"));
        assert_eq!(state.find_songs.new_ticked(), 0);
        assert!(click(&mut state, "Tick All"));
        assert_eq!(state.find_songs.new_ticked(), 3);
        // With both out, the source's own row brings them back.
        assert!(click(&mut state, "Youth") && click(&mut state, "Main") && click(&mut state, "Done"));
        assert!(!state.find_songs.brings_any());
        assert!(click(&mut state, "Worship Program"));
        assert_eq!((state.find_songs.new_ticked(), state.find_songs.chosen()), (3, vec![0]));
    }

    #[test]
    fn the_songs_of_a_library_are_chosen_one_by_one() {
        let mut state = state_in(Phase::Before);
        state.find_songs.phase = Phase::Found;
        state.find_songs.add(library());
        assert_eq!(state.find_songs.new_ticked(), 3);
        assert!(click(&mut state, "Choose Songs\u{2026}"));
        assert!(state.find_songs.choosing.is_some());
        assert!(click(&mut state, "River Song"));
        assert_eq!((state.find_songs.new_ticked(), state.find_songs.without.len()), (2, 1));
        assert!(click(&mut state, "River Song"));
        assert_eq!(state.find_songs.new_ticked(), 3);
        // One here already or that can't come has nothing to tick.
        assert!(click(&mut state, "Morning Light"));
        assert!(click(&mut state, "Without Words"));
        assert_eq!(state.find_songs.new_ticked(), 3);
        assert!(click(&mut state, "Untick All"));
        assert_eq!(state.find_songs.new_ticked(), 0);
        // Tick All ticks what the words looked for show.
        state.find_songs.choosing.as_mut().unwrap().query = "hill".to_owned();
        assert!(click(&mut state, "Tick All"));
        assert_eq!((state.find_songs.new_ticked(), state.find_songs.without.contains(&5002)), (1, false));
        assert!(click(&mut state, "Done"));
        assert!(state.find_songs.choosing.is_none());
        // Back at the rows, the source's own tick still takes it all out and in.
        assert!(click(&mut state, "Worship Program"));
        assert_eq!(state.find_songs.new_ticked(), 0);
        assert!(click(&mut state, "Worship Program"));
        assert_eq!(state.find_songs.new_ticked(), 1);
        // With none of its songs left, its tick brings them all back.
        state.find_songs.tick_songs(&[5000, 5001, 5002], false);
        assert!(click(&mut state, "Worship Program"));
        assert_eq!((state.find_songs.new_ticked(), state.find_songs.chosen()), (3, vec![0]));
    }

    #[test]
    fn an_import_can_be_stopped_and_names_the_songs_left_out_at_its_end() {
        let mut state = state_in(Phase::Importing);
        assert!(click(&mut state, "Stop"));
        assert_eq!(state.find_songs.asks, [Ask::Stop]);
        let mut state = state_in(Phase::Done);
        let out = (0..5000).map(|n| (format!("Song {n}"), sp_model::NoWords::Empty)).collect();
        state.find_songs.brought.as_mut().unwrap().out = out;
        assert!(click(&mut state, "Song 0"), "named, with why beside it");
        assert!(!click(&mut state, "Song 4000"), "only the rows in view are drawn");
    }

    #[test]
    fn a_tick_takes_its_songs_out_of_the_count_and_a_dimmed_row_cant_be_ticked() {
        let mut state = state_in(Phase::Found);
        assert!(click(&mut state, "Youth Songs"));
        assert!(!state.find_songs.ticked[1]);
        assert_eq!(state.find_songs.new_ticked(), 3288 + 32);
        // Everything here already, and couldn't be read: dimmed, unticked, never ticked.
        assert!(click(&mut state, "Hymns"));
        assert!(click(&mut state, "spData.sqlite"));
        assert_eq!(state.find_songs.ticked, [true, false, true, false, false, false]);
        for name in ["Zpěvník pro zkoušku", "Christmas 2025"] {
            assert!(click(&mut state, name));
        }
        assert_eq!(state.find_songs.new_ticked(), 0);
        // With nothing ticked, the key is greyed and asks nothing.
        assert!(click(&mut state, "Import New Songs"));
        assert!(state.find_songs.asks.is_empty());
    }

    #[test]
    fn each_state_says_what_the_design_says() {
        let ctx = crate::studio::tests::styled();
        let show = Show::new(Vec::new());
        for (phase, words) in [
            (
                Phase::Before,
                &[
                    "Find songs on this computer",
                    "SONGBOOKS, LIBRARIES AND SONG FILES",
                    "Look for songs you already have",
                    "Looks in Documents, Downloads, the Desktop and SoftProjector\u{2019}s folder. Nothing comes in until you choose.",
                    "Choose a Folder\u{2026}",
                    "Find",
                ][..],
            ),
            (Phase::Searching, &["Looking in Downloads\u{2026} 6 songbooks and libraries found", "LOOKING\u{2026}"]),
            (
                Phase::Found,
                &[
                    "6 SONGBOOKS AND LIBRARIES FOUND",
                    "In the cloud, not on this computer",
                    "Library \u{b7} from SoftProjector \u{b7} Desktop",
                    "3,288 new \u{b7} 13 already here",
                    "32 new \u{b7} 2 found twice",
                    "Song files \u{b7} Downloads \u{b7} 34\u{a0}songs",
                    "Everything here is already in your library",
                    "Couldn\u{2019}t be read: the file is cut short or damaged (a row is longer than the file)",
                    "Library \u{b7} from SoftProjector \u{b7} 3,301\u{a0}songs",
                    "Copied while it was open in SoftProjector: its latest changes may be missing",
                    "Library \u{b7} Documents \u{203a} Worship \u{b7} 214\u{a0}songs",
                    "Library \u{b7} from SoftProjector \u{b7} Downloads \u{203a} old laptop",
                    "3,518 new songs come in, each songbook or library as a library of its own name. Songs already here stay out.",
                ],
            ),
            (Phase::Importing, &["Bringing in 3,518 songs\u{2026} 40%", "BRINGING THEM IN\u{2026}"]),
            (Phase::Done, &["DONE", "Find Again"]),
        ] {
            let mut state = state_in(phase);
            let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, &mut state, &show));
            for words in words {
                assert!(crate::studio::tests::place_of(&drawn, words).is_some(), "{phase:?}: {words}");
            }
            drawn.drop_without_applying_deltas();
        }
        // Before a search, one line: no row of where it looks with its folders' pills, no note
        // under it, and the key to add a folder is Choose a Folder….
        let mut state = state_in(Phase::Before);
        let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, &mut state, &show));
        for gone in [
            "Where it looks",
            "Documents",
            "Downloads",
            "Desktop",
            "SoftProjector\u{2019}s folder",
            "Search Another Folder\u{2026}",
            "Nothing comes in until you choose. A song already in your library, word for word under the same title, is never brought in twice.",
        ] {
            assert!(crate::studio::tests::place_of(&drawn, gone).is_none(), "{gone} is still drawn");
        }
        drawn.drop_without_applying_deltas();
        // Found nothing names the places it looked in.
        let mut state = state_in(Phase::Found);
        state.find_songs.sources.clear();
        state.find_songs.ticked.clear();
        let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, &mut state, &show));
        let none = "No songbooks, libraries or song files were found in Documents, Downloads, Desktop, SoftProjector\u{2019}s folder.";
        assert!(crate::studio::tests::place_of(&drawn, none).is_some());
        drawn.drop_without_applying_deltas();
        // A search cut short says so, over what it found, or that it found nothing until then.
        let mut state = state_in(Phase::Found);
        state.find_songs.ended = Ended::TooLong;
        let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, &mut state, &show));
        let cut = "It stopped after 90 seconds, the longest it looks, before it had looked everywhere. This is what it found until then.";
        assert!(crate::studio::tests::place_of(&drawn, cut).is_some());
        drawn.drop_without_applying_deltas();
        state.find_songs.ended = Ended::Stopped;
        state.find_songs.sources.clear();
        state.find_songs.ticked.clear();
        let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, &mut state, &show));
        let cut = "It was stopped before it had looked everywhere. Nothing was found until then.";
        assert!(crate::studio::tests::place_of(&drawn, cut).is_some());
        assert!(crate::studio::tests::place_of(&drawn, none).is_none(), "it doesn't say it looked everywhere");
        drawn.drop_without_applying_deltas();
        // Done says what came in, the count in bold.
        let words = brought_words(state_in(Phase::Done).find_songs.brought.as_ref().unwrap()).concat();
        assert_eq!(
            words,
            "3,518 songs came in: Zpěvník pro zkoušku (3,288), Youth Songs (198). 29 already in your library were left out. 4 found in more than one place came in once."
        );
    }

    #[test]
    fn ticking_rows_moves_nothing_on_the_page() {
        // What the line beside Import says follows the ticks; the key keeps its words, and
        // nothing on the page moves or changes size, in the narrowest Settings window or a wide
        // one, in any language.
        use crate::i18n::Language;
        for language in Language::ALL {
            crate::i18n::with_language(language, || {
                for width in [820.0, 1280.0] {
                    let mut state = state_in(Phase::Found);
                    let ctx = crate::studio::tests::styled();
                    let show = Show::new(Vec::new());
                    let frame = |state: &mut HomeState| {
                        let mut drawn = Vec::new();
                        for _ in 0..2 {
                            let raw = egui::RawInput {
                                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 4000.0))),
                                ..egui::RawInput::default()
                            };
                            let output = ctx.run_ui(raw, |ui| settings_ui(ui, state, &show));
                            drawn = crate::home::settings::tests::words_drawn(&output);
                            output.drop_without_applying_deltas();
                        }
                        drawn
                    };
                    let all = frame(&mut state);
                    let import = t("settings.find.import_new", "Import New Songs");
                    assert!(all.iter().any(|(words, _)| words == import), "{language:?}: {import}");
                    // Some ticked, then none.
                    state.find_songs.ticked[0] = false;
                    let some = frame(&mut state);
                    state.find_songs.ticked.iter_mut().for_each(|tick| *tick = false);
                    let none = frame(&mut state);
                    let lines = [coming_words(3288 + 198 + 32), coming_words(198 + 32), coming_words(0)];
                    // All but the line and the ticks themselves (drawn as a mark).
                    let kept = |drawn: &Vec<(String, Rect)>| -> Vec<(String, Rect)> {
                        drawn
                            .iter()
                            .filter(|(words, _)| !lines.contains(words) && words != "\u{2713}")
                            .cloned()
                            .collect()
                    };
                    for (drawn, line) in [(&all, &lines[0]), (&some, &lines[1]), (&none, &lines[2])] {
                        let (shown, first) = (kept(drawn), kept(&all));
                        assert_eq!(shown, first, "{language:?} at {width}: something moved for \u{201c}{line}\u{201d}");
                        assert!(
                            drawn.iter().any(|(words, _)| words == line),
                            "{language:?} at {width}: \u{201c}{line}\u{201d} isn't shown"
                        );
                    }
                }
            });
        }
    }

    #[test]
    fn a_reason_for_not_being_read_goes_under_the_name_across_the_row_in_two_lines_at_most() {
        use crate::i18n::{Language, with_language};
        use sp_model::{Damage, Reason};
        let damaged = crate::load::Why::Reader(Reason::Table {
            table: "Songs".to_owned(),
            why: Box::new(Reason::Damaged(Damage::TableOutsideFile)),
        });
        // What a system can say, which is longer than two lines of any window on any system.
        let long = crate::load::Why::System(
            "The process cannot access the file because another process has locked a portion of the file, and the disk it is on is being checked for errors, so it will be read again when the check has ended and the other process has let it go (os error 33)"
                .repeat(2),
        );
        for (why, always_cut) in [(damaged, false), (long, true)] {
            let broken = Source {
                why: Some(why),
                ..source("spData.sqlite", Kind::Songbook, (Usual::Downloads, &["old laptop"]), 0, 0)
            };
            for language in Language::ALL {
                with_language(language, || {
                    let (name, line, reason) = row_words(&broken);
                    // The narrowest Settings window, and a wide one.
                    for width in [820.0, 1400.0] {
                        let mut state = state_in(Phase::Found);
                        state.find_songs.sources = vec![broken.clone()];
                        state.find_songs.ticked = vec![false];
                        let ctx = crate::studio::tests::styled();
                        let show = Show::new(Vec::new());
                        let mut drawn = Painted::default();
                        for _ in 0..2 {
                            let raw = egui::RawInput {
                                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 4000.0))),
                                ..egui::RawInput::default()
                            };
                            let output = ctx.run_ui(raw, |ui| settings_ui(ui, &mut state, &show));
                            drawn = painted(&output);
                            output.drop_without_applying_deltas();
                        }
                        let find = |words: &str| {
                            drawn
                                .texts
                                .iter()
                                .find(|(galley, _)| galley.text() == words)
                                .cloned()
                                .unwrap_or_else(|| panic!("{language:?} {width}: {words} isn't drawn"))
                        };
                        let (name_galley, name_at) = find(&name);
                        let (line_galley, line_at) = find(&line);
                        let (why_galley, why_at) = find(&reason);
                        let say = format!("{language:?} at {width}: {reason}");
                        // Under the name and the line under it, from the name's left edge.
                        assert!((why_at.x - name_at.x).abs() < 0.5, "{say}");
                        assert!(why_at.y >= line_at.y + line_galley.size().y + 8.0, "{say}");
                        assert!(name_at.y + name_galley.size().y <= line_at.y, "{say}");
                        // Across the row: wrapped in the room from there to the row's right edge (the
                        // end of the line drawn over the row).
                        let row_right = drawn
                            .rules
                            .iter()
                            .filter(|(y, _)| *y <= name_at.y)
                            .max_by(|a, b| a.0.total_cmp(&b.0))
                            .map(|(_, right)| *right)
                            .expect("the line over the row");
                        assert!((why_at.x + why_galley.job.wrap.max_width - row_right).abs() < 0.5, "{say}");
                        assert!(why_galley.rows.len() <= 2, "{say}: {} lines", why_galley.rows.len());
                        if why_galley.elided {
                            assert!(why_galley.rows[1].text().ends_with('\u{2026}'), "{say}");
                        }
                        // Cut short with "…" just where the whole reason would take more than two
                        // lines at that width, as this system's fonts measure it.
                        let mut whole_lines = 0;
                        ctx.run_ui(egui::RawInput::default(), |ui| {
                            let wrap = why_galley.job.wrap.max_width;
                            whole_lines =
                                parts::lines(ui, &reason, FontId::proportional(12.0), CARE, wrap, 16.0).rows.len();
                        })
                        .drop_without_applying_deltas();
                        assert_eq!(why_galley.elided, whole_lines > 2, "{say}: {whole_lines} lines whole");
                        if always_cut {
                            assert!(why_galley.elided, "{say}: so long a reason is cut short on every system");
                        }
                        // The row is tall enough for it: the line under the row (the foot's) is below
                        // the reason, with the row's own room under it.
                        let under_row = drawn
                            .rules
                            .iter()
                            .map(|(y, _)| *y)
                            .filter(|y| *y > name_at.y)
                            .min_by(f32::total_cmp)
                            .expect("the line under the row");
                        assert!(
                            why_at.y + why_galley.size().y + 10.0 <= under_row,
                            "{say}: the reason runs into what follows"
                        );
                        // The tick box is beside the name and the line under it, not in the row's
                        // middle, which the reason has moved down.
                        let words_middle = (name_at.y + line_at.y + line_galley.size().y) / 2.0;
                        let tick = drawn
                            .boxes
                            .iter()
                            .find(|tick| tick.max.x < name_at.x && tick.y_range().contains(words_middle))
                            .unwrap_or_else(|| panic!("{say}: no tick box beside the words"));
                        assert!(
                            (tick.center().y - words_middle).abs() < 0.5,
                            "{say}: the tick box is at {}",
                            tick.center().y
                        );
                    }
                    // The whole reason, lead-in and all, is the row's hover, before where it is.
                    assert_eq!(hover_words(&broken), format!("{reason}\nspData.sqlite"));
                });
            }
        }
    }

    #[test]
    fn only_the_rows_in_view_are_laid_out() {
        // 20,000 songbooks found, in the narrowest Settings window: the page scrolls, and only
        // the rows in view are laid out, the others taking their room.
        let mut state = state_in(Phase::Found);
        state.find_songs.sources.clear();
        state.find_songs.ticked.clear();
        for n in 0..20_000 {
            state.find_songs.add(source(&format!("Songbook {n}"), Kind::Songbook, (Usual::Downloads, &[]), 10, 0));
        }
        let ctx = crate::studio::tests::styled();
        let show = Show::new(Vec::new());
        let mut drawn = Vec::new();
        for _ in 0..2 {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(820.0, 700.0))),
                ..egui::RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| settings_ui(ui, &mut state, &show));
            drawn = crate::home::settings::tests::words_drawn(&output);
            output.drop_without_applying_deltas();
        }
        let shown = |name: &str| drawn.iter().any(|(words, _)| words == name);
        assert!(shown("Songbook 0") && shown("Songbook 3"), "the first rows are drawn");
        assert!(!shown("Songbook 100") && !shown("Songbook 19999"), "rows out of view aren't laid out");
        let laid_out = state.find_songs.heights.heights.iter().flatten().count();
        assert!(laid_out < 30, "{laid_out} rows were laid out");
        // Its count is worked out once for the ticks as they are.
        assert_eq!(state.find_songs.new_ticked(), 10);
    }

    /// What a frame drew: every piece of text, with where its top left is; every level line, by
    /// its height and where it ends at the right; and every tick box (a square of `TICK`).
    #[derive(Default)]
    struct Painted {
        texts: Vec<(Arc<egui::Galley>, Pos2)>,
        rules: Vec<(f32, f32)>,
        boxes: Vec<Rect>,
        /// Every key's block (a filled rectangle 30 high).
        keys: Vec<Rect>,
        /// Every rectangle drawn, filled or outlined, in the order drawn.
        rects: Vec<Rect>,
    }

    impl Painted {
        /// The first piece of text that says `words`, with where its top left is.
        fn text(&self, words: &str) -> Option<(Arc<egui::Galley>, Pos2)> {
            self.texts.iter().find(|(galley, _)| galley.text() == words).cloned()
        }

        /// Whether everything is where it is in `other`, at its size: the same words in the
        /// same places, and the same rectangles and lines.
        fn same_place(&self, other: &Painted) -> bool {
            let texts = |painted: &Painted| -> Vec<(String, Rect)> {
                painted
                    .texts
                    .iter()
                    .map(|(galley, at)| (galley.text().to_owned(), Rect::from_min_size(*at, galley.size())))
                    .collect()
            };
            texts(self) == texts(other) && self.rects == other.rects && self.rules == other.rules
        }
    }

    fn painted(output: &egui::FullOutput) -> Painted {
        fn walk(shape: &egui::Shape, into: &mut Painted) {
            match shape {
                egui::Shape::Text(text) => into.texts.push((text.galley.clone(), text.pos)),
                egui::Shape::LineSegment { points: [a, b], .. } if (a.y - b.y).abs() < 0.01 => {
                    into.rules.push((a.y, a.x.max(b.x)));
                }
                egui::Shape::Rect(rect) => {
                    if rect.rect.size() == Vec2::splat(crate::songbooks::TICK) {
                        into.boxes.push(rect.rect);
                    }
                    if rect.rect.height() == 30.0 && rect.fill != egui::Color32::TRANSPARENT {
                        into.keys.push(rect.rect);
                    }
                    into.rects.push(rect.rect);
                }
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| walk(shape, into)),
                _ => {}
            }
        }
        let mut into = Painted::default();
        output.shapes.iter().for_each(|clipped| walk(&clipped.shape, &mut into));
        into
    }

    #[test]
    fn a_folder_chosen_joins_the_sentence_of_where_it_looks() {
        use crate::i18n::{Language, with_language};
        use std::path::PathBuf;
        let folders = |names: &[&str]| -> Vec<PathBuf> {
            names.iter().map(|name| PathBuf::from("/Volumes/Old laptop").join(name)).collect()
        };
        let english = |names: &[&str]| with_language(Language::English, || looks_in_words(&folders(names)));
        assert_eq!(
            english(&[]),
            "Looks in Documents, Downloads, the Desktop and SoftProjector\u{2019}s folder. Nothing comes in until you choose."
        );
        assert_eq!(
            english(&["Worship songs 2019"]),
            "Looks in Documents, Downloads, the Desktop, SoftProjector\u{2019}s folder and Worship songs 2019. Nothing comes in until you choose.",
            "a folder joins the sentence by its own name"
        );
        assert_eq!(
            english(&["Worship songs 2019", "Choir"]),
            "Looks in Documents, Downloads, the Desktop, SoftProjector\u{2019}s folder, Worship songs 2019 and Choir. Nothing comes in until you choose."
        );
        // Three or more: the first two by name, and how many more.
        assert_eq!(
            english(&["Worship songs 2019", "Choir", "Youth"]),
            "Looks in Documents, Downloads, the Desktop, SoftProjector\u{2019}s folder, Worship songs 2019, Choir and 1 more folder. Nothing comes in until you choose."
        );
        assert_eq!(
            english(&["Worship songs 2019", "Choir", "Youth", "Christmas", "Easter"]),
            "Looks in Documents, Downloads, the Desktop, SoftProjector\u{2019}s folder, Worship songs 2019, Choir and 3 more folders. Nothing comes in until you choose."
        );
        // Every language has its own words for each, with the first two folders in them, and a
        // count of the others in the form its number takes.
        let five = ["Worship songs 2019", "Choir", "Youth", "Christmas", "Easter"];
        for language in [Language::Spanish, Language::Russian, Language::Ukrainian, Language::German] {
            for count in 0..=five.len() {
                let names = &five[..count];
                let said = with_language(language, || looks_in_words(&folders(names)));
                assert_ne!(said, english(names), "{language:?} has no words for {names:?}");
                assert!(!said.contains('{') && !said.contains('}'), "{language:?}: {said}");
                assert!(names.iter().take(2).all(|name| said.contains(name)), "{language:?}: {said}");
                assert!(names.iter().skip(2).all(|name| !said.contains(name)), "{language:?}: {said}");
                if count > 2 {
                    assert!(said.contains(&(count - 2).to_string()), "{language:?}: {said}");
                }
            }
        }
        let russian = |count: usize| {
            let names: Vec<String> = (0..count).map(|n| format!("Folder {n}")).collect();
            let names: Vec<&str> = names.iter().map(String::as_str).collect();
            with_language(Language::Russian, || looks_in_words(&folders(&names)))
        };
        assert!(russian(3).contains("и ещё в 1 папке"), "{}", russian(3));
        assert!(russian(5).contains("и ещё в 3 папках"), "{}", russian(5));
        assert!(russian(9).contains("и ещё в 7 папках"), "{}", russian(9));
        // The card says it, with the folder added.
        let ctx = crate::studio::tests::styled();
        let show = Show::new(Vec::new());
        let mut state = state_in(Phase::Before);
        state.find_songs.added = folders(&["Worship songs 2019"]);
        let drawn = crate::studio::tests::drawn(&ctx, vec![], |ui| settings_ui(ui, &mut state, &show));
        assert!(crate::studio::tests::place_of(&drawn, &english(&["Worship songs 2019"])).is_some());
        drawn.drop_without_applying_deltas();
    }

    /// Draws Settings before a search, `width` wide, three frames (the last with `events`, made
    /// from where the second drew things), and gives what the last drew.
    fn idle_frame(
        ctx: &egui::Context,
        state: &mut HomeState,
        width: f32,
        events: &dyn Fn(&Painted) -> Vec<egui::Event>,
    ) -> Painted {
        let show = Show::new(Vec::new());
        let mut drawn = Painted::default();
        for round in 0..3 {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(width, 4000.0))),
                events: if round == 2 { events(&drawn) } else { Vec::new() },
                ..egui::RawInput::default()
            };
            let output = ctx.run_ui(raw, |ui| settings_ui(ui, state, &show));
            drawn = painted(&output);
            output.drop_without_applying_deltas();
        }
        drawn
    }

    /// The block of the key that says `words`.
    fn key_of(drawn: &Painted, words: &str) -> Option<Rect> {
        let (galley, at) = drawn.text(words)?;
        let middle = Rect::from_min_size(at, galley.size()).center();
        drawn.keys.iter().copied().find(|key| key.contains(middle))
    }

    /// What a frame drew but the words `except`, with where it is: words, blocks and lines.
    #[allow(clippy::type_complexity)]
    fn all_but(painted: &Painted, except: &str) -> (Vec<(String, Rect)>, Vec<Rect>, Vec<(f32, f32)>) {
        let texts = painted
            .texts
            .iter()
            .filter(|(galley, _)| galley.text() != except)
            .map(|(galley, at)| (galley.text().to_owned(), Rect::from_min_size(*at, galley.size())))
            .collect();
        (texts, painted.rects.clone(), painted.rules.clone())
    }

    #[test]
    fn the_line_before_a_search_holds_still_when_its_keys_are_pointed_at_pressed_and_clicked() {
        // Before a search, in every language, in the narrowest Settings window (820), a wide one
        // (1280), and on either side of the width where the keys move beside the sentence (found
        // by measuring, as each system's fonts measure the words): the keys are where that layout
        // puts them, Find at least the design's 84 points wide; pointing at either key, pressing
        // it and letting go (a click, which asks for what it says) moves nothing on the page and
        // changes the size of nothing.
        use crate::i18n::{Language, with_language};
        for language in Language::ALL {
            with_language(language, || {
                let choose = t("settings.find.choose_folder", "Choose a Folder\u{2026}");
                let find = t("settings.find.find", "Find");
                let label = t("settings.find.look", "Look for songs you already have");
                let under_at = |width: f32| {
                    let ctx = crate::studio::tests::styled();
                    let rest = idle_frame(&ctx, &mut state_in(Phase::Before), width, &|_| Vec::new());
                    let (galley, at) = rest.text(&looks_in_words(&[])).expect("the sentence");
                    key_of(&rest, choose).expect("Choose a Folder\u{2026}").min.y > at.y + galley.size().y
                };
                let mut widths = vec![820.0, 1280.0];
                if under_at(820.0) && !under_at(1280.0) {
                    let (mut under, mut beside) = (820.0_f32, 1280.0_f32);
                    while beside - under > 1.0 {
                        let middle = ((under + beside) / 2.0).round();
                        if under_at(middle) { under = middle } else { beside = middle }
                    }
                    widths.extend([under, beside]);
                }
                for width in widths {
                    let ctx = crate::studio::tests::styled();
                    let say = |what: &str| format!("{language:?} at {width}: {what}");
                    let mut state = state_in(Phase::Before);
                    let rest = idle_frame(&ctx, &mut state, width, &|_| Vec::new());
                    let sentence = looks_in_words(&[]);
                    let (sentence_galley, sentence_at) =
                        rest.text(&sentence).unwrap_or_else(|| panic!("{}", say("no sentence")));
                    let (label_galley, label_at) = rest.text(label).unwrap_or_else(|| panic!("{}", say("no label")));
                    let key = |drawn: &Painted, words: &str| {
                        key_of(drawn, words).unwrap_or_else(|| panic!("{}", say(&format!("no key under {words}"))))
                    };
                    let (choose_key, find_key) = (key(&rest, choose), key(&rest, find));
                    assert!(find_key.width() >= 84.0 - 0.01, "{}", say(&format!("Find is {} wide", find_key.width())));
                    assert!(choose_key.max.x < find_key.min.x, "{}", say("Choose a Folder\u{2026} comes before Find"));
                    assert!(
                        sentence_galley.rows.len() <= SENTENCE_LINES && !sentence_galley.elided,
                        "{}",
                        say(&format!("the sentence takes {} lines", sentence_galley.rows.len()))
                    );
                    let row_right = rest
                        .rules
                        .iter()
                        .filter(|(y, _)| *y <= label_at.y)
                        .max_by(|a, b| a.0.total_cmp(&b.0))
                        .map(|(_, right)| *right)
                        .expect("the line over the row");
                    let under = choose_key.min.y > sentence_at.y + sentence_galley.size().y;
                    if under {
                        // Under the sentence, at its left, 8 below its three lines' room,
                        // Choose a Folder… first; the sentence has the card's whole width.
                        let room_bottom = sentence_at.y + SENTENCE_LINES as f32 * 18.0;
                        assert!((choose_key.min.x - label_at.x).abs() < 0.5, "{}", say("the keys start at the left"));
                        assert!(
                            (choose_key.min.y - room_bottom - 8.0).abs() < 0.5,
                            "{}",
                            say(&format!("the keys are at {}, not 8 under the sentence", choose_key.min.y))
                        );
                        assert_eq!(find_key.min.y, choose_key.min.y, "{}", say("the keys share a line"));
                        assert!((find_key.min.x - choose_key.max.x - 8.0).abs() < 0.5, "{}", say("8 between the keys"));
                        assert!(
                            (sentence_galley.job.wrap.max_width - (row_right - label_at.x)).abs() < 0.5,
                            "{}",
                            say("the sentence has the card\u{2019}s whole width")
                        );
                    } else {
                        // At the right of the line, beside its words, Find last.
                        let words_right =
                            (sentence_at.x + sentence_galley.size().x).max(label_at.x + label_galley.size().x);
                        assert!(
                            words_right < choose_key.min.x,
                            "{}",
                            say("the keys are beside the line\u{2019}s words")
                        );
                        assert!(
                            (find_key.max.x - row_right).abs() < 0.5,
                            "{}",
                            say("Find ends at the row\u{2019}s right")
                        );
                        let words_rows = label_at.y..=sentence_at.y + sentence_galley.size().y;
                        assert!(
                            words_rows.contains(&find_key.center().y),
                            "{}",
                            say("the keys are on the line\u{2019}s height")
                        );
                    }
                    // Pointing at a key, pressing it and letting go moves nothing; the click asks.
                    for (words, asked) in [(choose, Ask::AnotherFolder), (find, Ask::Find)] {
                        let at = |drawn: &Painted| key(drawn, words).center();
                        let button = |drawn: &Painted, pressed| egui::Event::PointerButton {
                            pos: at(drawn),
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::NONE,
                        };
                        let pointed =
                            idle_frame(&ctx, &mut state, width, &|drawn| vec![egui::Event::PointerMoved(at(drawn))]);
                        let pressed = idle_frame(&ctx, &mut state, width, &|drawn| {
                            vec![egui::Event::PointerMoved(at(drawn)), button(drawn, true)]
                        });
                        let let_go = idle_frame(&ctx, &mut state, width, &|drawn| vec![button(drawn, false)]);
                        for (drawn, how) in [(&pointed, "pointed at"), (&pressed, "pressed"), (&let_go, "clicked")] {
                            assert!(drawn.same_place(&rest), "{}", say(&format!("{words} {how} moved something")));
                        }
                        assert_eq!(state.find_songs.asks, [asked], "{}", say(&format!("a click on {words}")));
                        state.find_songs.asks.clear();
                        idle_frame(&ctx, &mut state, width, &|_| vec![egui::Event::PointerGone]);
                    }
                }
            });
        }
    }

    #[test]
    fn a_folder_chosen_moves_nothing_and_the_sentence_is_never_cut_at_any_width() {
        // In every language, at every width from the narrowest Settings window (820) to 1280, 5
        // points at a time: where the keys are depends on the width alone (under the sentence up
        // to a width, beside it from there on); and a folder chosen, or several, changes only the
        // sentence, which keeps to three lines and is never cut at its end. One folder of an
        // ordinary name (28 letters or fewer, Latin or Cyrillic) comes whole; only a very long one
        // is cut, in its middle with "…". With two folders or more, it names the first two (each
        // whole, or cut in its middle to one letter at the least where the sentence would take
        // more) and counts the others.
        use crate::i18n::{Language, with_language};
        use std::path::PathBuf;
        // About as long as a folder's name can be (255 bytes).
        let very_long = "Worship songs 2019 from the old church on Elm Street, kept by the choir director before the move to the new building across town, with the youth group's songs, the Christmas cantata and the hymns the choir sang the year the roof was mended, all together";
        let ordinary = "Youth choir songs, 2019\u{2013}2020";
        let ordinary_cyrillic = "Хвала и поклонение 2018\u{2013}2019";
        assert_eq!((ordinary.chars().count(), ordinary_cyrillic.chars().count()), (28, 28));
        // Whole, cut, or either (several folders).
        #[derive(Clone, Copy, PartialEq)]
        enum Named {
            Whole,
            Cut,
            Either,
        }
        let cases: [(&[&str], Named); 9] = [
            (&["Choir"], Named::Whole),
            (&["Worship songs"], Named::Whole),
            (&[ordinary], Named::Whole),
            (&[ordinary_cyrillic], Named::Whole),
            (&[very_long], Named::Cut),
            (&["Choir", "Worship songs"], Named::Either),
            (&["Choir", "Worship songs", "Youth"], Named::Either),
            (&["Choir", "Worship songs", "Youth", "Christmas", "Easter"], Named::Either),
            (&[very_long, ordinary_cyrillic, "Youth", "Christmas", "Easter"], Named::Either),
        ];
        for language in Language::ALL {
            with_language(language, || {
                let label = t("settings.find.look", "Look for songs you already have");
                let choose = t("settings.find.choose_folder", "Choose a Folder\u{2026}");
                let sentence = looks_in_words(&[]);
                let mut beside_from = None;
                for width in (820..=1280).step_by(5).map(|width| width as f32) {
                    let ctx = crate::studio::tests::styled();
                    let say = |what: &str| format!("{language:?} at {width}: {what}");
                    let rest = idle_frame(&ctx, &mut state_in(Phase::Before), width, &|_| Vec::new());
                    let (sentence_galley, sentence_at) =
                        rest.text(&sentence).unwrap_or_else(|| panic!("{}", say("no sentence")));
                    let under = key_of(&rest, choose).expect("Choose a Folder\u{2026}").min.y
                        > sentence_at.y + sentence_galley.size().y;
                    if width == 820.0 {
                        // At the narrowest layout, the least a cut leaves still fits in the three
                        // lines' room: one letter of each of the two folders named, and the
                        // count of the other three, so the sentence never has to be cut at its
                        // end.
                        let least = looks_in_named(&[cut_middle(very_long, 1), cut_middle(ordinary_cyrillic, 1)], 3);
                        let room = sentence_galley.job.wrap.max_width;
                        let mut lines = usize::MAX;
                        ctx.run_ui(egui::RawInput::default(), |ui| lines = parts::note_lines(ui, &least, room))
                            .drop_without_applying_deltas();
                        assert!(lines <= SENTENCE_LINES, "{}", say(&format!("{lines} lines for {least}")));
                    }
                    match (under, beside_from) {
                        (false, None) => beside_from = Some(width),
                        (true, Some(from)) => {
                            panic!("{}", say(&format!("the keys are under again, beside from {from}")))
                        }
                        _ => {}
                    }
                    for (names, named) in cases {
                        let mut chosen = state_in(Phase::Before);
                        chosen.find_songs.added =
                            names.iter().map(|name| PathBuf::from("/Volumes/Old laptop").join(name)).collect();
                        let after = idle_frame(&ctx, &mut chosen, width, &|_| Vec::new());
                        let shown = after
                            .texts
                            .iter()
                            .find(|(galley, at)| *at == sentence_at && galley.text() != label)
                            .map(|(galley, _)| galley.clone())
                            .unwrap_or_else(|| panic!("{}", say(&format!("no sentence for {names:?}"))));
                        let said = shown.text();
                        assert!(
                            shown.rows.len() <= SENTENCE_LINES && !shown.elided,
                            "{}",
                            say(&format!("{} lines, or cut at its end, for {names:?}: {said}", shown.rows.len()))
                        );
                        let whole = looks_in_words(&chosen.find_songs.added);
                        match named {
                            Named::Whole => assert_eq!(said, whole, "{}", say(&format!("{names:?} cut"))),
                            Named::Cut => assert_ne!(said, whole, "{}", say(&format!("{names:?} not cut"))),
                            Named::Either => {}
                        }
                        if said != whole {
                            // The first two names, each cut in its middle to the same letters (one
                            // at the least), and the count of the others.
                            let first_two: Vec<&str> = names.iter().take(2).copied().collect();
                            let longest = first_two.iter().map(|name| name.chars().count()).max().unwrap_or(0);
                            let more = names.len().saturating_sub(2);
                            let cut = (1..longest).any(|keep| {
                                let cut: Vec<String> = first_two.iter().map(|name| cut_middle(name, keep)).collect();
                                said == looks_in_named(&cut, more)
                            });
                            assert!(cut, "{}", say(&format!("not the first two names cut in their middle: {said}")));
                        }
                        assert_eq!(
                            all_but(&after, said),
                            all_but(&rest, &sentence),
                            "{}",
                            say(&format!("something moved for {names:?}"))
                        );
                    }
                }
            });
        }
    }

    #[test]
    fn a_folders_name_is_cut_in_its_middle_by_letter_and_its_whole_path_is_under_the_pointer() {
        assert_eq!(cut_middle("Worship songs 2019", 18), "Worship songs 2019");
        assert_eq!(cut_middle("Worship songs 2019", 7), "Wors\u{2026}019");
        assert_eq!(cut_middle("Песни хора", 4), "Пе\u{2026}ра", "letters, not bytes");
        // Never a space beside "…".
        assert_eq!(cut_middle("Worship songs 2019", 10), "Worsh\u{2026}2019");
        assert_eq!(cut_middle("Worship songs 2019", 15), "Worship\u{2026}gs 2019");
        // A letter with its accent written as two characters stays one letter.
        assert_eq!(cut_middle("ab\u{301}cd", 3), "ab\u{301}\u{2026}d");
        assert_eq!(cut_middle("Worship songs 2019", 1), "W\u{2026}");
        let added = [std::path::PathBuf::from("/Volumes/Old laptop/Choir"), std::path::PathBuf::from("/Users/a/Youth")];
        assert_eq!(added_paths(&added), "/Volumes/Old laptop/Choir\n/Users/a/Youth");
    }

    #[test]
    fn nothing_passes_the_narrowest_settings_window_in_any_language() {
        use crate::i18n::Language;
        let right = 820.0 - crate::studio::GAP - 28.0;
        for language in Language::ALL {
            crate::i18n::with_language(language, || {
                for phase in [Phase::Before, Phase::Searching, Phase::Found, Phase::Importing, Phase::Done] {
                    let mut state = state_in(phase);
                    state.find_songs.added.push(std::path::PathBuf::from("/Volumes/Old laptop/Worship songs 2019"));
                    // The longest words a search cut short says, in this language.
                    state.find_songs.ended = [Ended::TooMany, Ended::Failed]
                        .into_iter()
                        .max_by_key(|ended| ended.words().map_or(0, |words| words.chars().count()))
                        .unwrap_or(Ended::TooMany);
                    let ctx = crate::studio::tests::styled();
                    let show = Show::new(Vec::new());
                    let mut drawn = Vec::new();
                    for _ in 0..2 {
                        let raw = egui::RawInput {
                            screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(820.0, 4000.0))),
                            ..egui::RawInput::default()
                        };
                        let output = ctx.run_ui(raw, |ui| settings_ui(ui, &mut state, &show));
                        drawn = crate::home::settings::tests::words_drawn(&output);
                        output.drop_without_applying_deltas();
                    }
                    for (words, rect) in drawn.iter().filter(|(words, _)| !words.is_empty()) {
                        assert!(
                            rect.max.x <= right + 0.5,
                            "{language:?}, {phase:?}: \u{201c}{words}\u{201d} ends at {}",
                            rect.max.x
                        );
                    }
                }
            });
        }
    }
}
